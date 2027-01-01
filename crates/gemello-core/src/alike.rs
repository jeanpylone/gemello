//! The same video, sound or document in another version: another quality,
//! another format, an earlier draft. Their contents differ, so digests say
//! nothing; what they show, sound like or say does.
//!
//! Each file gets a small signature, made in the background on the machine
//! that holds it and kept with its metadata (`meta.sign`), so that it also
//! travels to the other machines:
//! - video: perceptual hashes of pictures taken all along (ffmpeg);
//! - sound: how the energy moves between bands of notes, during the first
//!   40 seconds (ffmpeg);
//! - document: a sample of its sequences of words (MinHash).
//!
//! An empty signature: looked at, nothing to compare.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::query::fold;
use crate::similar::{self, ffmpeg};
use crate::util::hex;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Audio,
    Video,
    Document,
}

impl Kind {
    /// As in `meta.kind`.
    fn from_code(c: i64) -> Option<Kind> {
        match c {
            2 => Some(Kind::Audio),
            3 => Some(Kind::Video),
            DOCUMENT => Some(Kind::Document),
            _ => None,
        }
    }
}

/// `meta.kind` of the documents compared.
pub const DOCUMENT: i64 = 4;
/// Texts written to be read. Plain text and spreadsheets are left out:
/// source trees are full of the ones, the others are mostly numbers.
const DOCUMENTS: &[&str] = &["pdf", "docx", "docm", "odt", "pptx", "pptm", "odp", "epub"];

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

pub(crate) fn is_document(name: &str) -> bool {
    DOCUMENTS.contains(&extension(name).as_str())
}

/// Reads the text of PDF files (poppler-utils), when installed.
pub fn pdftotext() -> bool {
    static F: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *F.get_or_init(|| {
        Command::new("pdftotext")
            .arg("-v")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok()
    })
}

/// What a command writes, `max` bytes at most, stopped after `secs` seconds.
pub(crate) fn output(cmd: &mut Command, secs: u64, max: u64) -> Option<Vec<u8>> {
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.take(max).read_to_end(&mut buf);
        buf
    });
    let end = Instant::now() + Duration::from_secs(secs);
    // Done when it says no more, or said enough.
    while !reader.is_finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    let whole = reader.is_finished();
    let _ = child.kill();
    let _ = child.wait();
    let buf = reader.join().ok()?;
    (whole && !buf.is_empty()).then_some(buf)
}

// ---------------------------------------------------------------------------
// Signatures

/// Pictures taken from a video.
const FRAMES: usize = 10;

fn video(path: &Path, seconds: f64) -> Vec<u8> {
    let one = |i: usize| -> Option<u64> {
        // Not the very start and end: black, or the same titles everywhere.
        let at = seconds * (0.06 + 0.88 * i as f64 / (FRAMES - 1) as f64);
        // Smoothing between blocks takes time and does not show at 64 pixels.
        let mut cmd = crate::tools::ffmpeg(
            path,
            &[
                "-v",
                "error",
                "-threads",
                "1",
                "-skip_loop_filter",
                "all",
                "-ss",
                &format!("{at:.3}"),
            ],
            &[
                "-an",
                "-sn",
                "-dn",
                "-frames:v",
                "1",
                "-vf",
                "scale=64:64:flags=area,format=gray",
                "-f",
                "rawvideo",
                "-",
            ],
        )?;
        output(&mut cmd, 30, 64 * 64)
            .and_then(|px| image::GrayImage::from_raw(64, 64, px))
            .and_then(|g| similar::phash(&image::DynamicImage::ImageLuma8(g)))
    };
    let mut out = Vec::with_capacity(FRAMES * 8);
    // Two at a time: almost twice as fast, and little memory. (All of them
    // in one run of ffmpeg: as slow as one by one, eight times the memory.)
    for i in (0..FRAMES).step_by(2) {
        let (a, b) = std::thread::scope(|s| {
            let b = s.spawn(|| one(i + 1));
            (one(i), b.join().ok().flatten())
        });
        // 0: a flat picture, or none.
        for h in [a, b] {
            out.extend_from_slice(&h.unwrap_or(0).to_le_bytes());
        }
        if i == 2 && out.iter().all(|&b| b == 0) {
            return Vec::new(); // cannot be read
        }
    }
    if out.iter().all(|&b| b == 0) {
        out.clear();
    }
    out
}

fn frames(sign: &[u8]) -> impl Iterator<Item = u64> + '_ {
    sign.as_chunks::<8>()
        .0
        .iter()
        .map(|c| u64::from_le_bytes(*c))
}

fn same_video(a: &File, b: &File) -> bool {
    // Encoders cut or pad a little; phones film many clips of a few seconds.
    let gap = (a.length - b.length).abs();
    if gap > (a.length.min(b.length) * 0.005).clamp(0.3, 2.0) {
        return false;
    }
    // Encoded again, a picture moves by 0 to 4 bits, a dozen when it is not
    // the same instant. Two takes of one setting: 8 to 16.
    let fixed = |f: &File| {
        let v: Vec<u64> = frames(&f.sign).filter(|&h| h != 0).collect();
        let still = v.windows(2).filter(|w| (w[0] ^ w[1]).count_ones() <= 8);
        still.count() * 2 > v.len()
    };
    let most = if fixed(a) || fixed(b) { 4 } else { 10 };
    let (mut seen, mut close) = (0, 0);
    for (x, y) in frames(&a.sign).zip(frames(&b.sign)) {
        if x != 0 && y != 0 {
            seen += 1;
            close += u32::from((x ^ y).count_ones() <= most);
        }
    }
    seen >= 5 && close * 5 >= seen * 4
}

const RATE: f64 = 5512.0;
const WINDOW: usize = 4096;
const HOP: usize = 512;
const BANDS: usize = 33;
/// The first seconds of a sound that are compared.
const LISTEN: u64 = 40;

/// Two words in one: the way the energy moves from a band to the next and
/// from a moment to the next (Haitsma and Kalker).
fn sound(path: &Path) -> Vec<u8> {
    let Some(mut cmd) = crate::tools::ffmpeg(
        path,
        &["-v", "error", "-threads", "1"],
        &[
            "-vn",
            "-sn",
            "-dn",
            "-t",
            &LISTEN.to_string(),
            "-ac",
            "1",
            "-ar",
            "5512",
            "-f",
            "s16le",
            "-",
        ],
    ) else {
        return Vec::new();
    };
    let max = LISTEN * RATE as u64 * 2 + 4096;
    let Some(pcm) = output(&mut cmd, 60, max) else {
        return Vec::new();
    };
    let samples: Vec<f32> = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| f32::from(i16::from_le_bytes(*c)))
        .collect();
    words(&samples)
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect()
}

fn words(samples: &[f32]) -> Vec<u32> {
    // Bands of equal musical width, from 300 to 2000 Hz.
    let edge = |b: usize| {
        let hz = 300.0 * (2000.0f64 / 300.0).powf(b as f64 / BANDS as f64);
        (hz * WINDOW as f64 / RATE).round() as usize
    };
    let hann: Vec<f32> = (0..WINDOW)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / WINDOW as f32).cos())
        .collect();
    let edges: Vec<usize> = (0..=BANDS).map(edge).collect();
    let turns: Vec<(f32, f32)> = (0..WINDOW / 2)
        .map(|k| {
            let a = -2.0 * std::f64::consts::PI * k as f64 / WINDOW as f64;
            (a.cos() as f32, a.sin() as f32)
        })
        .collect();
    let mut last: Option<[f32; BANDS]> = None;
    let mut out = Vec::new();
    let mut at = 0;
    while at + WINDOW <= samples.len() {
        let mut re: Vec<f32> = samples[at..at + WINDOW]
            .iter()
            .zip(&hann)
            .map(|(s, h)| s * h)
            .collect();
        let mut im = vec![0f32; WINDOW];
        fft(&mut re, &mut im, &turns);
        let mut e = [0f32; BANDS];
        for (b, e) in e.iter_mut().enumerate() {
            *e = (edges[b]..edges[b + 1])
                .map(|k| re[k] * re[k] + im[k] * im[k])
                .sum();
        }
        if let Some(p) = last {
            let mut w = 0u32;
            // Silence says nothing.
            if e.iter().sum::<f32>() > 1e6 {
                for b in 0..BANDS - 1 {
                    if (e[b] - e[b + 1]) - (p[b] - p[b + 1]) > 0.0 {
                        w |= 1 << b;
                    }
                }
            }
            out.push(w);
        }
        last = Some(e);
        at += HOP;
    }
    // Mostly silent, or a few seconds: nothing to go by.
    if out.iter().filter(|&&w| w != 0).count() < MIN_WORDS {
        out.clear();
    }
    out
}

/// About ten seconds of sound.
const MIN_WORDS: usize = 100;

/// In place, radix 2; `turns`: half a circle in `len / 2` steps.
fn fft(re: &mut [f32], im: &mut [f32], turns: &[(f32, f32)]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        let every = n / len;
        for from in (0..n).step_by(len) {
            for (k, (c, s)) in turns.iter().step_by(every).enumerate() {
                let (a, b) = (from + k, from + k + half);
                let (r, i) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - r, im[a] - i);
                re[a] += r;
                im[a] += i;
            }
        }
        len *= 2;
    }
}

/// Seconds two versions of a sound may differ by.
const SAME_LENGTH: f64 = 3.0;
/// ... that is, in words.
const SHIFT: isize = 33;

fn same_sound(a: &File, b: &File) -> bool {
    if (a.length - b.length).abs() > SAME_LENGTH {
        return false;
    }
    let (a, b) = (&a.words, &b.words);
    // Share of the bits that differ: a half for different sounds.
    let differ = |shift: isize, step: usize| -> Option<f64> {
        let (a, b) = if shift >= 0 {
            (a.get(shift as usize..)?, &b[..])
        } else {
            (&a[..], b.get(-shift as usize..)?)
        };
        let (mut n, mut bits) = (0u32, 0u32);
        for (x, y) in a.iter().zip(b).step_by(step) {
            if *x != 0 && *y != 0 {
                n += 1;
                bits += (x ^ y).count_ones();
            }
        }
        (n as usize * step >= MIN_WORDS).then(|| f64::from(bits) / f64::from(n * 32))
    };
    (-SHIFT..=SHIFT)
        .any(|s| differ(s, 8).is_some_and(|d| d < 0.40) && differ(s, 1).is_some_and(|d| d < 0.30))
}

/// Values kept of a document, and how they are grouped to find those that
/// have some in common.
const SAMPLE: usize = 96;
const ROWS: usize = 3;
/// Words of a document worth comparing.
const MIN_TEXT: usize = 60;

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn word_hash(w: &str) -> u64 {
    w.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Digest of its numbers, then the sample.
fn text(s: &str) -> Vec<u8> {
    let folded = fold(s);
    let words: Vec<&str> = folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() < MIN_TEXT {
        return Vec::new();
    }
    // Two invoices share all their words: their numbers tell them apart.
    let numbers = words
        .iter()
        .filter(|w| w.bytes().all(|b| b.is_ascii_digit()))
        .fold(0u64, |h, w| h.wrapping_add(mix(word_hash(w))));
    let mut least = [u32::MAX; SAMPLE];
    let hashes: Vec<u64> = words.iter().map(|w| word_hash(w)).collect();
    for w in hashes.windows(3) {
        let h = mix(w[0] ^ mix(w[1] ^ mix(w[2])));
        for (i, m) in least.iter_mut().enumerate() {
            let v = (mix(h.wrapping_add((i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15))) >> 32)
                as u32;
            *m = v.min(*m);
        }
    }
    let mut out = numbers.to_le_bytes().to_vec();
    out.extend(least.iter().flat_map(|v| v.to_le_bytes()));
    out
}

fn document(path: &Path) -> Vec<u8> {
    let is_pdf = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    let s = if is_pdf {
        let mut cmd = Command::new("pdftotext");
        cmd.args(["-q", "-l", "60"]).arg(path).arg("-");
        output(cmd.stdin(Stdio::null()), 30, 1 << 20)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    } else {
        crate::peek::words_of(path)
    };
    s.map(|s| text(&s)).unwrap_or_default()
}

/// The name without what tells versions apart: "Rapport v2 (1).docx" and
/// "rapport final.pdf" are both "rapport".
fn stem(name: &str) -> String {
    const MARKS: &[&str] = &[
        "copy",
        "copie",
        "kopie",
        "copia",
        "of",
        "de",
        "final",
        "finale",
        "draft",
        "brouillon",
        "old",
        "new",
        "ancien",
        "nouveau",
        "bak",
        "rev",
        "version",
        "ver",
        "v",
        "corrige",
        "corrected",
        "signe",
        "signed",
        "def",
        "definitif",
    ];
    let name = fold(name.rsplit_once('.').map_or(name, |(s, _)| s));
    // "(2)", put by file managers.
    let mut s = String::new();
    let mut rest = name.as_str();
    while let Some(i) = rest.find('(') {
        s.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find(')') {
            Some(j) if !after[..j].is_empty() && after[..j].bytes().all(|b| b.is_ascii_digit()) => {
                rest = &after[j + 1..];
            }
            _ => {
                s.push(' ');
                rest = after;
            }
        }
    }
    s.push_str(rest);
    let mut out: Vec<&str> = Vec::new();
    let mut after_mark = false;
    for w in s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        let number = |w: &str| w.len() <= 3 && w.bytes().all(|b| b.is_ascii_digit());
        let mark = MARKS.contains(&w)
            || w.strip_prefix('v')
                .is_some_and(|n| !n.is_empty() && number(n))
            || (after_mark && number(w));
        after_mark = matches!(w, "v" | "ver" | "version" | "rev") || (after_mark && mark);
        if !mark {
            out.push(w);
        }
    }
    out.join(" ")
}

fn same_document(a: &File, b: &File) -> bool {
    let same = a.words[2..]
        .iter()
        .zip(&b.words[2..])
        .filter(|(x, y)| x == y)
        .count() as f64
        / SAMPLE as f64;
    // Under another name, only the same text: letters and invoices look alike.
    (same >= 0.5 && !a.stem.is_empty() && a.stem == b.stem)
        || (same >= 0.95 && a.words[..2] == b.words[..2])
}

// ---------------------------------------------------------------------------
// The background work

struct Job {
    id: i64,
    kind: Kind,
    seconds: Option<f64>,
    path: PathBuf,
    full: Vec<u8>,
}

/// Files of this machine's disks to look at, `n` at most. They have a digest
/// first: copies of a file share one signature.
fn pick(index: &Index, n: usize) -> Result<Vec<Job>, IndexError> {
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let volumes: HashSet<i64> = index
        .volumes()?
        .into_iter()
        .filter(|v| !v.remote && locator.is_online(v.id))
        .map(|v| v.id)
        .collect();
    let mut q = index.conn.prepare_cached(
        "SELECT e.id, m.kind, m.duration, e.volume_id, e.parent_id, e.name, e.full_h
         FROM meta m INDEXED BY meta_unsigned JOIN entries e ON e.id = m.entry_id
         WHERE m.kind > 1 AND m.sign IS NULL AND m.mtime = e.mtime
           AND e.full_h IS NOT NULL AND e.remote_id IS NULL AND e.ignored = 0",
    )?;
    let mut rows = q.query([])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let volume: i64 = r.get(3)?;
        let Some(kind) = Kind::from_code(r.get(1)?) else {
            continue;
        };
        let name: Vec<u8> = r.get(5)?;
        let able = match kind {
            Kind::Document => pdftotext() || extension(&String::from_utf8_lossy(&name)) != "pdf",
            _ => ffmpeg(),
        };
        if !able || !volumes.contains(&volume) {
            continue;
        }
        let Some(path) = locator.resolve(volume, &resolver.child(r.get(4)?, &name)?) else {
            continue;
        };
        out.push(Job {
            id: r.get(0)?,
            kind,
            seconds: r.get(2)?,
            path,
            full: r.get(6)?,
        });
        if out.len() >= n {
            break;
        }
    }
    Ok(out)
}

/// Signs files for about `time`; `go` is asked before each one. Returns how
/// many were.
pub fn run_batch(
    index: &Index,
    time: Duration,
    go: &dyn Fn() -> bool,
) -> Result<usize, IndexError> {
    let end = Instant::now() + time;
    let mut n = 0;
    // Jingles, sounds of games, TypeScript taken for video: thousands of
    // them, all at once.
    index.conn.execute(
        "UPDATE meta SET sign = x'' WHERE sign IS NULL
           AND (kind = 2 AND coalesce(duration, 0) < 10 OR kind = 3 AND coalesce(duration, 0) < 2)",
        [],
    )?;
    for j in pick(index, 256)? {
        if Instant::now() >= end || !go() {
            break;
        }
        let known: Option<Vec<u8>> = index
            .conn
            .prepare_cached(
                "SELECT m.sign FROM entries e JOIN meta m ON m.entry_id = e.id
                 WHERE e.full_h = ?1 AND m.sign IS NOT NULL LIMIT 1",
            )?
            .query_row([&j.full], |r| r.get(0))
            .optional()?;
        let sign = known.unwrap_or_else(|| match (j.kind, j.seconds) {
            (Kind::Video, Some(s)) if s >= 2.0 => video(&j.path, s),
            (Kind::Audio, Some(s)) if s >= 10.0 => sound(&j.path),
            (Kind::Document, _) => document(&j.path),
            _ => Vec::new(),
        });
        index
            .conn
            .prepare_cached("UPDATE meta SET sign = ?2 WHERE entry_id = ?1")?
            .execute(params![j.id, sign])?;
        n += 1;
    }
    Ok(n)
}

// ---------------------------------------------------------------------------
// Groups

/// One of the versions of a file.
#[derive(Debug, Clone, Serialize)]
pub struct Version {
    /// Its copies: they go together.
    pub entries: Vec<i64>,
    pub path: String,
    pub online: bool,
    pub size: u64,
    /// Nanoseconds.
    pub mtime: i64,
    /// "MKV", "PDF"…
    pub format: String,
    pub seconds: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Versions of one file, the best first (documents: the latest).
#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub kind: Kind,
    pub versions: Vec<Version>,
    /// Freed by keeping only the first.
    pub bytes: u64,
    /// To say it is not worth showing (see [`crate::triage::dismiss`]).
    pub key: String,
}

struct File {
    kind: Kind,
    ids: Vec<i64>,
    volume: i64,
    parent: i64,
    name: Vec<u8>,
    size: u64,
    mtime: i64,
    full: Vec<u8>,
    /// Seconds.
    length: f64,
    width: Option<u32>,
    height: Option<u32>,
    sign: Vec<u8>,
    /// The same, as numbers (not videos).
    words: Vec<u32>,
    /// Documents.
    stem: String,
}

impl File {
    fn alike(&self, o: &File) -> bool {
        self.kind == o.kind
            && match self.kind {
                Kind::Video => same_video(self, o),
                Kind::Audio => same_sound(self, o),
                Kind::Document => {
                    self.words.len() == SAMPLE + 2
                        && o.words.len() == SAMPLE + 2
                        && same_document(self, o)
                }
            }
    }
    /// The one to keep has the highest.
    fn rank(&self) -> (u64, u64, i64) {
        let ext = extension(&String::from_utf8_lossy(&self.name));
        match self.kind {
            Kind::Video => (
                u64::from(self.width.unwrap_or(0)) * u64::from(self.height.unwrap_or(0)),
                self.size,
                -self.ids[0],
            ),
            Kind::Audio => (
                u64::from(matches!(
                    ext.as_str(),
                    "flac" | "wav" | "aiff" | "aif" | "ape" | "wv" | "alac"
                )),
                self.size,
                -self.ids[0],
            ),
            Kind::Document => (self.mtime.max(0) as u64, self.size, -self.ids[0]),
        }
    }
}

const COLUMNS: &str = "SELECT e.id, m.kind, e.volume_id, e.parent_id, e.name, e.size, e.mtime,
        e.full_h, coalesce(m.duration, 0), m.width, m.height, m.sign
 FROM meta m JOIN entries e ON e.id = m.entry_id";

fn file(r: &rusqlite::Row) -> rusqlite::Result<Option<File>> {
    let Some(kind) = Kind::from_code(r.get(1)?) else {
        return Ok(None);
    };
    let name: Vec<u8> = r.get(4)?;
    let sign: Vec<u8> = r.get(11)?;
    Ok(Some(File {
        kind,
        ids: vec![r.get(0)?],
        volume: r.get(2)?,
        parent: r.get(3)?,
        size: r.get::<_, i64>(5)?.max(0) as u64,
        mtime: r.get(6)?,
        full: r.get(7)?,
        length: r.get(8)?,
        width: r.get(9)?,
        height: r.get(10)?,
        words: match kind {
            Kind::Video => Vec::new(),
            _ => sign
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| u32::from_le_bytes(*c))
                .collect(),
        },
        stem: match kind {
            Kind::Document => stem(&String::from_utf8_lossy(&name)),
            _ => String::new(),
        },
        sign: match kind {
            Kind::Video => sign,
            _ => Vec::new(),
        },
        name,
    }))
}

/// Changes with the signatures (for caches).
pub fn state(index: &Index) -> Result<u64, IndexError> {
    Ok(index.conn.query_row(
        "SELECT count(*) FROM meta INDEXED BY meta_signed WHERE kind > 1 AND length(sign) > 0",
        [],
        |r| r.get::<_, i64>(0),
    )? as u64)
}

/// Files looked at, and still to look at, by kind.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Progress {
    pub done: u64,
    pub left: u64,
}

pub fn progress(index: &Index, kind: Kind) -> Result<Progress, IndexError> {
    let code = match kind {
        Kind::Audio => 2,
        Kind::Video => 3,
        Kind::Document => DOCUMENT,
    };
    let n = |sql: &str| {
        index
            .conn
            .query_row(sql, [code], |r| r.get::<_, i64>(0))
            .map(|n| n as u64)
    };
    let all = n("SELECT count(*) FROM meta WHERE kind = ?1")?;
    // Other machines sign their own.
    let left = n(
        "SELECT count(*) FROM meta m JOIN entries e ON e.id = m.entry_id
         WHERE m.kind = ?1 AND m.kind > 1 AND m.sign IS NULL AND e.remote_id IS NULL",
    )?;
    Ok(Progress {
        done: all - left,
        left,
    })
}

/// Files in several versions, what frees the most first.
pub fn groups(index: &Index) -> Result<Vec<Group>, IndexError> {
    let mut files: Vec<File> = Vec::new();
    {
        let mut by_content: HashMap<Vec<u8>, usize> = HashMap::new();
        let mut q = index.conn.prepare(&format!(
            "{COLUMNS} WHERE m.kind > 1 AND length(m.sign) > 0 AND e.full_h IS NOT NULL
               AND e.parent_id IS NOT NULL AND e.ignored = 0 ORDER BY e.id"
        ))?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let Some(f) = file(r)? else { continue };
            match by_content.get(&f.full) {
                Some(&at) => files[at].ids.push(f.ids[0]),
                None => {
                    by_content.insert(f.full.clone(), files.len());
                    files.push(f);
                }
            }
        }
    }

    // Pairs worth a look: about the same length, or some words in common.
    let mut near: Vec<Vec<u32>> = vec![Vec::new(); files.len()];
    let mut videos: Vec<u32> = (0..files.len() as u32)
        .filter(|&i| files[i as usize].kind == Kind::Video)
        .collect();
    let all = &files;
    let length = move |i: u32| all[i as usize].length;
    videos.sort_by(|&a, &b| length(a).total_cmp(&length(b)));
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    for (k, &a) in videos.iter().enumerate() {
        let close = videos[k + 1..]
            .iter()
            .take_while(|&&b| length(b) - length(a) <= 2.0);
        pairs.extend(close.map(|&b| (a, b)));
    }
    // Sounds: a word heard in both. The same quarter of all words is looked
    // up in each: enough, as versions share dozens.
    let mut heard: Vec<(u32, u32)> = files
        .iter()
        .enumerate()
        .filter(|(_, f)| f.kind == Kind::Audio)
        .flat_map(|(i, f)| {
            f.words
                .iter()
                .filter(|&&w| (6..=26).contains(&w.count_ones()) && mix(u64::from(w)) % 4 == 0)
                .map(move |&w| (w, i as u32))
        })
        .collect();
    heard.par_sort_unstable();
    heard.dedup();
    let mut sounds: Vec<(u32, u32)> = heard
        .par_chunk_by(|a, b| a.0 == b.0)
        .filter(|same| (2..=300).contains(&same.len()))
        .flat_map_iter(|same| {
            same.iter().enumerate().flat_map(move |(k, &(_, a))| {
                same[k + 1..]
                    .iter()
                    .map(move |&(_, b)| (a, b))
                    .filter(move |&(a, b)| (length(a) - length(b)).abs() <= SAME_LENGTH)
            })
        })
        .collect();
    drop(heard);
    sounds.par_sort_unstable();
    sounds.dedup();
    pairs.append(&mut sounds);
    let found: Vec<(u32, u32)> = pairs
        .into_par_iter()
        .filter(|&(a, b)| files[a as usize].alike(&files[b as usize]))
        .collect();
    for (a, b) in found {
        near[a as usize].push(b);
        near[b as usize].push(a);
    }
    let mut buckets: HashMap<(usize, &[u32; ROWS]), Vec<u32>> = HashMap::new();
    for (i, f) in files.iter().enumerate() {
        if f.kind == Kind::Document && f.words.len() == SAMPLE + 2 {
            for (b, c) in f.words[2..].as_chunks::<ROWS>().0.iter().enumerate() {
                buckets.entry((b, c)).or_default().push(i as u32);
            }
        }
    }
    let mut seen: HashSet<(u32, u32)> = HashSet::new();
    // Hundreds of documents with the same words: a letterhead, a form.
    for v in buckets.values().filter(|v| (2..=300).contains(&v.len())) {
        for (k, &a) in v.iter().enumerate() {
            for &b in &v[k + 1..] {
                if seen.insert((a, b)) && files[a as usize].alike(&files[b as usize]) {
                    near[a as usize].push(b);
                    near[b as usize].push(a);
                }
            }
        }
    }

    // Around the best: all the others are versions of that one, not of one
    // another by steps.
    let mut order: Vec<u32> = (0..files.len() as u32)
        .filter(|&i| !near[i as usize].is_empty())
        .collect();
    order.sort_by_key(|&i| std::cmp::Reverse(files[i as usize].rank()));
    let dismissed = crate::triage::dismissed(index)?;
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut taken = vec![false; files.len()];
    let mut out = Vec::new();
    for i in order {
        if std::mem::replace(&mut taken[i as usize], true) {
            continue;
        }
        let mut members = vec![i];
        for &o in &near[i as usize] {
            if !std::mem::replace(&mut taken[o as usize], true) {
                members.push(o);
            }
        }
        if members.len() < 2 {
            continue;
        }
        members[1..].sort_by_key(|&m| std::cmp::Reverse(files[m as usize].rank()));
        let mut contents: Vec<&[u8]> = members
            .iter()
            .map(|&m| &files[m as usize].full[..])
            .collect();
        contents.sort();
        let key = format!("alike:{}", hex(blake3::hash(&contents.concat()).as_bytes()));
        if dismissed.contains(&key) {
            continue;
        }
        let mut versions = Vec::with_capacity(members.len());
        for &m in &members {
            let f = &files[m as usize];
            let loc = locator.locate(f.volume, &resolver.child(f.parent, &f.name)?);
            versions.push(Version {
                entries: f.ids.clone(),
                path: loc.path,
                online: loc.online || loc.remote,
                size: f.size,
                mtime: f.mtime,
                format: extension(&String::from_utf8_lossy(&f.name)).to_ascii_uppercase(),
                seconds: (f.length > 0.0).then_some(f.length),
                width: f.width,
                height: f.height,
            });
        }
        out.push(Group {
            kind: files[i as usize].kind,
            bytes: versions[1..]
                .iter()
                .map(|v| v.size * v.entries.len() as u64)
                .sum(),
            versions,
            key,
        });
    }
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.key.cmp(&b.key)));
    Ok(out)
}

/// `other` may leave when the user keeps `keep`.
pub(crate) fn versions_of_one(index: &Index, keep: i64, other: i64) -> Result<bool, IndexError> {
    let load = |id: i64| -> Result<Option<File>, IndexError> {
        Ok(index
            .conn
            .query_row(
                &format!("{COLUMNS} WHERE e.id = ?1 AND length(m.sign) > 0 AND e.full_h IS NOT NULL AND e.parent_id IS NOT NULL"),
                [id],
                file,
            )
            .optional()?
            .flatten())
    };
    Ok(match (load(keep)?, load(other)?) {
        (Some(a), Some(b)) => a.full == b.full || a.alike(&b),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(kind: Kind, sign: Vec<u8>, length: f64, name: &str) -> File {
        File {
            kind,
            ids: vec![1],
            volume: 1,
            parent: 1,
            name: name.into(),
            size: 1,
            mtime: 1,
            full: Vec::new(),
            length,
            width: None,
            height: None,
            words: sign
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| u32::from_le_bytes(*c))
                .collect(),
            sign,
            stem: stem(name),
        }
    }

    #[test]
    fn names_of_versions() {
        for n in [
            "Rapport.docx",
            "rapport v2.docx",
            "Rapport_final (1).pdf",
            "Copie de rapport.odt",
            "rapport version 12.docx",
        ] {
            assert_eq!(stem(n), "rapport", "{n}");
        }
        assert_ne!(stem("facture 2023-01.pdf"), stem("facture 2023-02.pdf"));
        assert_ne!(stem("chapitre 2.docx"), stem("chapitre 3.docx"));
    }

    #[test]
    fn drafts_and_invoices() {
        let body = |n: usize| {
            (0..n)
                .map(|i| format!("mot{} suite{}", i * 7 % 501, i % 13))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let doc = |t: &str, n: &str| of(Kind::Document, text(t), 0.0, n);
        let first = doc(&body(400), "rapport.docx");
        let next = doc(
            &format!("{} et une conclusion", body(440)),
            "Rapport v2.docx",
        );
        assert!(first.alike(&next));
        assert!(!first.alike(&doc(&"autre chose ici ".repeat(90), "rapport.docx")));
        let bill = |n: u32, name: &str| doc(&format!("{} total {n} euros", body(400)), name);
        assert!(!bill(120, "a.pdf").alike(&bill(130, "b.pdf")));
        assert!(bill(120, "a.pdf").alike(&bill(120, "b.pdf")));
        assert!(text("trop court").is_empty());
    }

    #[test]
    fn takes_of_one_setting() {
        let film = |v: [u64; 10]| {
            let sign = v.iter().flat_map(|h| h.to_le_bytes()).collect();
            of(Kind::Video, sign, 12.0, "x.mp4")
        };
        // Pictures that change all along, then a fixed one.
        let moves: [u64; 10] = std::array::from_fn(|i| mix(i as u64 + 1));
        let still = [mix(7); 10];
        let off = |v: [u64; 10], bits: u64| film(v.map(|h| h ^ bits));
        assert!(film(moves).alike(&off(moves, 0xff)));
        assert!(!film(moves).alike(&off(moves, 0xffff)));
        assert!(film(still).alike(&off(still, 0xf)));
        assert!(!film(still).alike(&off(still, 0xff)));
        let mut late = off(moves, 0);
        late.length = 12.4;
        assert!(!film(moves).alike(&late));
    }

    #[test]
    fn a_tune_through_noise() {
        // Notes picked at random, half a second each.
        let tune = |seed: u64, noise: f32, late: usize| -> File {
            let mut s = vec![0f32; late];
            for i in 0..(40.0 * RATE) as usize {
                let n = mix(seed + (i / 2756) as u64);
                let t = i as f32 / RATE as f32;
                let v: f32 = (0..3)
                    .map(|k| {
                        let hz = 300.0 + (n >> (k * 12) & 0xfff) as f32 * 0.4;
                        (t * hz * std::f32::consts::TAU).sin() * 4000.0
                    })
                    .sum();
                let r = (mix(i as u64 ^ seed) & 0xffff) as f32 / 65536.0 - 0.5;
                s.push(v + r * noise);
            }
            let w = words(&s);
            assert!(w.len() > MIN_WORDS);
            let sign = w.iter().flat_map(|w| w.to_le_bytes()).collect();
            of(Kind::Audio, sign, 40.0, "x.mp3")
        };
        let a = tune(1, 0.0, 0);
        assert!(a.alike(&tune(1, 3000.0, 0)), "noise");
        assert!(a.alike(&tune(1, 1000.0, 5000)), "a second late");
        assert!(!a.alike(&tune(999, 0.0, 0)), "another tune");
        assert!(words(&vec![0.0; 200_000]).is_empty(), "silence");
    }
}
