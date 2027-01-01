//! What files say of themselves: when and with what a photo was taken, and
//! where; the artist, album and title of a song; how long a video lasts.
//! Read from their headers only (EXIF, tags, ffprobe), in the background,
//! for files on this machine's disks. Kept per file (table `meta`) and read
//! again when the file changes.

use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::query::civil_days;
use crate::similar::{AUDIO, EXTENSIONS, HEIF, RAW, VIDEO};

/// What kind of media a file is, from its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Photo,
    Audio,
    Video,
}

impl Kind {
    pub fn of(name: &str) -> Option<Kind> {
        let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
        let e = ext.as_str();
        if EXTENSIONS.contains(&e) || RAW.contains(&e) || HEIF.contains(&e) {
            Some(Kind::Photo)
        } else if AUDIO.contains(&e) {
            Some(Kind::Audio)
        } else if VIDEO.contains(&e) {
            Some(Kind::Video)
        } else {
            None
        }
    }
    fn code(self) -> i64 {
        match self {
            Kind::Photo => 1,
            Kind::Audio => 2,
            Kind::Video => 3,
        }
    }
}

/// What a file says of itself; every field may be missing.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Meta {
    /// When the photo or video was taken: seconds since 1970 of the civil
    /// time written by the camera (its time zone is mostly unknown).
    pub taken: Option<i64>,
    /// "Canon EOS 80D", "Apple iPhone 12".
    pub camera: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Seconds.
    pub duration: Option<f64>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
    pub year: Option<i32>,
    pub track: Option<u32>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

/// Reads what `path` says of itself (headers only).
pub fn read(path: &Path, kind: Kind) -> Meta {
    match kind {
        Kind::Photo => photo(path),
        Kind::Audio => audio(path),
        Kind::Video => video(path),
    }
}

fn clean(s: &str) -> Option<String> {
    let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    (!s.is_empty()).then(|| s.chars().take(200).collect())
}

fn civil_secs(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> Option<i64> {
    ((1800..2200).contains(&y) && (1..=12).contains(&mo) && (1..=31).contains(&d))
        .then(|| civil_days(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s)
}

/// What the first megabyte of a raw file says, when its date is there: the
/// 30 others are the picture.
fn raw_start(path: &Path) -> Option<exif::Exif> {
    const START: u64 = 1 << 20;
    let f = std::fs::File::open(path).ok()?;
    if f.metadata().ok()?.len() <= START {
        return None;
    }
    let mut b = vec![0; 4];
    let mut f = f;
    f.read_exact(&mut b).ok()?;
    if !matches!(&b[..], b"II*\0" | b"MM\0*") {
        return None;
    }
    f.take(START - 4).read_to_end(&mut b).ok()?;
    let x = exif::Reader::new()
        .continue_on_error(true)
        .read_raw(b)
        .or_else(|e| e.distill_partial_result(|_| {}))
        .ok()?;
    x.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)?;
    Some(x)
}

fn photo(path: &Path) -> Meta {
    let mut m = Meta::default();
    let exif = raw_start(path).or_else(|| {
        let f = std::fs::File::open(path).ok()?;
        exif::Reader::new()
            .read_from_container(&mut BufReader::new(f))
            .ok()
    });
    if let Some(x) = &exif {
        use exif::{In, Tag, Value};
        let ascii = |t: Tag| match x.get_field(t, In::PRIMARY).map(|f| &f.value) {
            Some(Value::Ascii(v)) => v.first().and_then(|b| clean(&String::from_utf8_lossy(b))),
            _ => None,
        };
        let uint = |t: Tag| {
            x.get_field(t, In::PRIMARY)
                .and_then(|f| f.value.get_uint(0))
        };
        for t in [Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::DateTime] {
            if let Some(Value::Ascii(v)) = x.get_field(t, In::PRIMARY).map(|f| &f.value)
                && let Some(b) = v.first()
                && let Ok(d) = exif::DateTime::from_ascii(b)
            {
                m.taken = civil_secs(
                    d.year.into(),
                    d.month.into(),
                    d.day.into(),
                    d.hour.into(),
                    d.minute.into(),
                    d.second.into(),
                );
                if m.taken.is_some() {
                    break;
                }
            }
        }
        let make = ascii(Tag::Make);
        let model = ascii(Tag::Model);
        m.camera = match (make, model) {
            // "Canon" + "Canon EOS 80D": the model says it all.
            (Some(a), Some(b)) if b.to_lowercase().starts_with(&a.to_lowercase()) => Some(b),
            (Some(a), Some(b)) => Some(format!("{a} {b}")),
            (a, b) => a.or(b),
        };
        m.width = uint(Tag::PixelXDimension);
        m.height = uint(Tag::PixelYDimension);
        let coord = |t: Tag, r: Tag, neg: &str| -> Option<f64> {
            let Value::Rational(v) = &x.get_field(t, In::PRIMARY)?.value else {
                return None;
            };
            let part = |i: usize| v.get(i).map(|r| r.to_f64()).filter(|f| f.is_finite());
            let deg = part(0)? + part(1).unwrap_or(0.0) / 60.0 + part(2).unwrap_or(0.0) / 3600.0;
            let sign = if ascii(r).is_some_and(|s| s.eq_ignore_ascii_case(neg)) {
                -1.0
            } else {
                1.0
            };
            Some(sign * deg)
        };
        let lat = coord(Tag::GPSLatitude, Tag::GPSLatitudeRef, "S");
        let lon = coord(Tag::GPSLongitude, Tag::GPSLongitudeRef, "W");
        // 0,0 is a camera without a fix, not the Gulf of Guinea.
        if let (Some(a), Some(o)) = (lat, lon)
            && (a.abs() > 1e-6 || o.abs() > 1e-6)
            && a.abs() <= 90.0
            && o.abs() <= 180.0
        {
            m.lat = Some(a);
            m.lon = Some(o);
        }
        // Turned a quarter: width and height swap.
        if let (Some(5..=8), Some(w), Some(h)) = (uint(Tag::Orientation), m.width, m.height) {
            m.width = Some(h);
            m.height = Some(w);
        }
    }
    if m.width.is_none()
        && let Ok(r) = image::ImageReader::open(path).and_then(|r| r.with_guessed_format())
        && let Ok((w, h)) = r.into_dimensions()
    {
        let turned = exif.as_ref().is_some_and(|x| {
            x.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
                .and_then(|f| f.value.get_uint(0))
                .is_some_and(|o| (5..=8).contains(&o))
        });
        (m.width, m.height) = if turned {
            (Some(h), Some(w))
        } else {
            (Some(w), Some(h))
        };
    }
    m
}

fn audio(path: &Path) -> Meta {
    use lofty::prelude::*;
    let mut m = Meta::default();
    let Ok(f) = lofty::read_from_path(path) else {
        return m;
    };
    let d = f.properties().duration().as_secs_f64();
    m.duration = (d > 0.0).then_some(d);
    if let Some(t) = f.primary_tag().or_else(|| f.first_tag()) {
        m.artist = t.artist().and_then(|s| clean(&s));
        m.album = t.album().and_then(|s| clean(&s));
        m.title = t.title().and_then(|s| clean(&s));
        m.track = t.track();
        m.year = t
            .date()
            .map(|d| i32::from(d.year))
            .filter(|y| (1000..3000).contains(y));
    }
    m
}

fn video(path: &Path) -> Meta {
    let mut m = Meta::default();
    let Some(mut probe) = crate::tools::ffprobe() else {
        if let Some(f) = crate::tools::describe(path) {
            m.duration = f.seconds;
            (m.width, m.height) = f.size.unzip();
            video_tags(&mut m, &|k| {
                f.tags
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(k))
                    .map(|(_, v)| v.as_str())
            });
        }
        return m;
    };
    let Ok(out) = probe
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:format_tags:stream=codec_type,width,height:stream_disposition=attached_pic",
            "-of",
            "json",
        ])
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return m;
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return m;
    };
    let format = &v["format"];
    m.duration = format["duration"]
        .as_str()
        .and_then(|d| d.parse().ok())
        .filter(|d: &f64| *d > 0.0);
    if let Some(s) = v["streams"].as_array().and_then(|a| {
        a.iter().find(|s| {
            s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_u64() != Some(1)
        })
    }) {
        m.width = s["width"].as_u64().map(|w| w as u32);
        m.height = s["height"].as_u64().map(|h| h as u32);
    }
    let tags = &format["tags"];
    video_tags(&mut m, &|k| {
        tags.as_object().and_then(|o| {
            o.iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(k))
                .and_then(|(_, v)| v.as_str())
        })
    });
    m
}

/// Date, place and camera, as phones and cameras write them.
fn video_tags<'a>(m: &mut Meta, tag: &dyn Fn(&str) -> Option<&'a str>) {
    // The phone's local time first, else the UTC creation time.
    m.taken = tag("com.apple.quicktime.creationdate")
        .or_else(|| tag("creation_time"))
        .and_then(iso_secs);
    if let Some(loc) = tag("com.apple.quicktime.location.ISO6709").or_else(|| tag("location"))
        && let Some((a, o)) = iso6709(loc)
    {
        (m.lat, m.lon) = (Some(a), Some(o));
    }
    m.camera = match (
        tag("com.apple.quicktime.make"),
        tag("com.apple.quicktime.model"),
    ) {
        (Some(a), Some(b)) if b.to_lowercase().starts_with(&a.to_lowercase()) => clean(b),
        (Some(a), Some(b)) => clean(&format!("{a} {b}")),
        (a, b) => a.or(b).and_then(clean),
    };
}

/// `2023-06-01T10:20:30.000000Z` or `2023-06-01T10:20:30+0200`: the civil
/// time written (zone ignored).
fn iso_secs(s: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let secs = civil_secs(
        n(0..4)?,
        n(5..7)?,
        n(8..10)?,
        n(11..13).unwrap_or(0),
        n(14..16).unwrap_or(0),
        n(17..19).unwrap_or(0),
    )?;
    // 1970 or 1904: a camera that never knew the date.
    (secs > 86_400 * 366).then_some(secs)
}

/// `+48.8566+002.3522+035.000/`: latitude and longitude.
fn iso6709(s: &str) -> Option<(f64, f64)> {
    let mut nums = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if (c == '+' || c == '-') && !cur.is_empty() {
            nums.push(cur.clone());
            cur.clear();
        }
        if c == '/' {
            break;
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        nums.push(cur);
    }
    let lat: f64 = nums.first()?.parse().ok()?;
    let lon: f64 = nums.get(1)?.parse().ok()?;
    (lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat != 0.0 || lon != 0.0)).then_some((lat, lon))
}

/// A file to read.
#[derive(Debug)]
pub struct Job {
    pub id: i64,
    pub path: PathBuf,
    pub mtime: i64,
    pub kind: Kind,
}

/// The next media files of this machine's disks never read, or changed
/// since (at most `n`).
pub fn pick(index: &Index, n: usize) -> Result<Vec<Job>, IndexError> {
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let volumes: Vec<i64> = index
        .volumes()?
        .into_iter()
        .filter(|v| !v.remote && locator.is_online(v.id))
        .map(|v| v.id)
        .collect();
    let mut jobs = Vec::new();
    // Other files get a row with no kind, so that they are not looked at
    // again until they change.
    let mut others: Vec<(i64, i64, i64)> = Vec::new();
    // Entries are walked by id from where the last pick stopped, so that
    // each call looks at new rows instead of the same non-media files.
    let mut q = index.conn.prepare_cached(
        "SELECT e.id, e.parent_id, e.name, e.mtime FROM entries e
         LEFT JOIN meta m ON m.entry_id = e.id
         WHERE e.volume_id = ?1 AND e.kind = 0 AND e.size > 0 AND e.id > ?2
           AND (m.entry_id IS NULL OR m.mtime <> e.mtime)
         ORDER BY e.id LIMIT 2000",
    )?;
    for &v in &volumes {
        let mut after = 0i64;
        loop {
            let rows: Vec<(i64, i64, Vec<u8>, i64)> = q
                .query_map(params![v, after], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })?
                .collect::<Result<_, _>>()?;
            let Some(last) = rows.last() else { break };
            after = last.0;
            let more = rows.len() == 2000;
            for (id, parent, name, mtime) in rows {
                let label = String::from_utf8_lossy(&name);
                let Some(kind) = Kind::of(&label) else {
                    let doc = crate::alike::is_document(&label);
                    others.push((id, mtime, if doc { crate::alike::DOCUMENT } else { 0 }));
                    continue;
                };
                let rel = resolver.child(parent, &name)?;
                let Some(path) = locator.resolve(v, &rel) else {
                    continue;
                };
                jobs.push(Job {
                    id,
                    path,
                    mtime,
                    kind,
                });
                if jobs.len() >= n {
                    break;
                }
            }
            if !more || jobs.len() >= n {
                break;
            }
        }
        if jobs.len() >= n {
            break;
        }
    }
    let tx = index.conn.unchecked_transaction()?;
    {
        let mut q = tx.prepare_cached(
            "INSERT OR REPLACE INTO meta (entry_id, mtime, kind) VALUES (?1, ?2, ?3)",
        )?;
        for (id, mtime, kind) in others {
            q.execute(params![id, mtime, kind])?;
        }
    }
    tx.commit()?;
    Ok(jobs)
}

/// Keeps what was read.
pub fn store(index: &Index, done: &[(Job, Meta)]) -> Result<(), IndexError> {
    let tx = index.conn.unchecked_transaction()?;
    {
        let mut q = tx.prepare_cached(
            "INSERT OR REPLACE INTO meta
               (entry_id, mtime, kind, taken, camera, width, height, duration,
                artist, album, title, year, track, lat, lon)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15
             WHERE EXISTS (SELECT 1 FROM entries WHERE id = ?1)",
        )?;
        for (j, m) in done {
            q.execute(params![
                j.id,
                j.mtime,
                j.kind.code(),
                m.taken,
                m.camera,
                m.width,
                m.height,
                m.duration,
                m.artist,
                m.album,
                m.title,
                m.year,
                m.track,
                m.lat,
                m.lon
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Videos and sounds looked at with a lesser ffmpeg than the one found now
/// (see [`crate::tools`]) are read again. Called before each pass.
pub fn read_again(index: &Index) -> Result<usize, IndexError> {
    again(index, crate::tools::level())
}

fn again(index: &Index, now: crate::tools::Level) -> Result<usize, IndexError> {
    use crate::tools::Level;
    const KEY: &str = "ffmpeg";
    let last: Option<Level> = crate::settings::get(index, KEY)?;
    if last == Some(now) {
        return Ok(0);
    }
    // Never noted (before 0.1.52): complete if it told the length of a video.
    let before = match last {
        Some(l) => l,
        None => {
            let told: bool = index.conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM meta m JOIN entries e ON e.id = m.entry_id
                   WHERE m.kind = 3 AND m.duration IS NOT NULL AND e.remote_id IS NULL)",
                [],
                |r| r.get(0),
            )?;
            if told { Level::Full } else { Level::Missing }
        }
    };
    let mut n = 0;
    if now > before {
        let mine = "entry_id IN (SELECT id FROM entries WHERE remote_id IS NULL)";
        n += index.conn.execute(
            &format!(
                "DELETE FROM meta WHERE kind = 3 AND (duration IS NULL OR taken IS NULL) AND {mine}"
            ),
            [],
        )?;
        n += index.conn.execute(
            &format!(
                "UPDATE meta SET sign = NULL WHERE kind IN (2, 3) AND length(sign) = 0 AND {mine}"
            ),
            [],
        )?;
    }
    crate::settings::note(index, KEY, &now)?;
    Ok(n)
}

/// Reads and keeps up to `n` files; `go` is asked before each one.
pub fn run_batch(index: &Index, n: usize, go: &dyn Fn() -> bool) -> Result<usize, IndexError> {
    let jobs = pick(index, n)?;
    let mut done = Vec::with_capacity(jobs.len());
    for j in jobs {
        if !go() {
            break;
        }
        let m = read(&j.path, j.kind);
        done.push((j, m));
    }
    store(index, &done)?;
    Ok(done.len())
}

/// The metadata of one file, if read.
pub fn of(index: &Index, entry_id: i64) -> Result<Option<Meta>, IndexError> {
    Ok(index
        .conn
        .query_row(
            "SELECT taken, camera, width, height, duration, artist, album, title, year, track,
                    lat, lon
             FROM meta WHERE entry_id = ?1 AND kind > 0",
            [entry_id],
            |r| {
                Ok(Meta {
                    taken: r.get(0)?,
                    camera: r.get(1)?,
                    width: r.get(2)?,
                    height: r.get(3)?,
                    duration: r.get(4)?,
                    artist: r.get(5)?,
                    album: r.get(6)?,
                    title: r.get(7)?,
                    year: r.get(8)?,
                    track: r.get(9)?,
                    lat: r.get(10)?,
                    lon: r.get(11)?,
                })
            },
        )
        .optional()?
        .filter(|m| *m != Meta::default()))
}

/// Photos (or videos) read so far.
pub fn read_count(index: &Index, video: bool) -> Result<u64, IndexError> {
    Ok(index.conn.query_row(
        "SELECT count(*) FROM meta WHERE kind = ?1",
        [if video { 3 } else { 1 }],
        |r| r.get::<_, i64>(0),
    )? as u64)
}

/// Counts for the library page.
#[derive(Debug, Serialize, Default)]
pub struct Summary {
    pub photos: u64,
    pub videos: u64,
    pub tracks: u64,
    pub artists: u64,
    pub albums: u64,
    /// Photos with a place.
    pub located: u64,
}

pub fn summary(index: &Index) -> Result<Summary, IndexError> {
    let n = |sql: &str| -> Result<u64, IndexError> {
        Ok(index
            .conn
            .query_row(sql, [], |r| r.get::<_, i64>(0))?
            .max(0) as u64)
    };
    Ok(Summary {
        photos: n("SELECT count(*) FROM meta WHERE kind = 1")?,
        videos: n("SELECT count(*) FROM meta WHERE kind = 3")?,
        tracks: n("SELECT count(*) FROM meta WHERE kind = 2")?,
        artists: n(
            "SELECT count(DISTINCT lower(artist)) FROM meta WHERE kind = 2 AND artist IS NOT NULL",
        )?,
        albums: n(
            "SELECT count(*) FROM (SELECT 1 FROM meta WHERE kind = 2 AND album IS NOT NULL
             GROUP BY lower(coalesce(artist, '')), lower(album))",
        )?,
        located: n("SELECT count(*) FROM meta WHERE kind IN (1, 3) AND lat IS NOT NULL")?,
    })
}

/// A photo or a video of the library.
#[derive(Debug, Serialize)]
pub struct Shot {
    pub entry_id: i64,
    pub name: String,
    pub size: i64,
    /// When it was taken, else the file's date (seconds).
    pub when: i64,
    pub taken: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration: Option<f64>,
    pub camera: Option<String>,
    /// Physical copies of its contents (1: the only one).
    pub copies: i64,
}

/// One month of a timeline: `2023-06` and how many it holds.
#[derive(Debug, Serialize)]
pub struct Month {
    pub month: String,
    pub count: u64,
}

/// An artist of the music library.
#[derive(Debug, Serialize)]
pub struct Artist {
    pub name: Option<String>,
    pub albums: u64,
    pub tracks: u64,
    pub seconds: f64,
}

/// An album.
#[derive(Debug, Serialize)]
pub struct Album {
    pub artist: Option<String>,
    pub name: Option<String>,
    pub year: Option<i32>,
    pub tracks: u64,
    pub seconds: f64,
    /// A track to show the cover of.
    pub cover: i64,
}

/// A song.
#[derive(Debug, Serialize)]
pub struct Track {
    pub entry_id: i64,
    pub name: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<u32>,
    pub year: Option<i32>,
    pub duration: Option<f64>,
    pub size: i64,
}

/// Criteria on the files themselves, for photos, videos and music. What is
/// unknown of a file (its duration...) does not match.
#[derive(Debug, Clone, Default)]
pub struct Criteria {
    pub min_size: Option<i64>,
    pub max_size: Option<i64>,
    pub min_seconds: Option<f64>,
    pub max_seconds: Option<f64>,
    /// As told by its name ([`crate::query::format_of`]).
    pub format: Option<String>,
    pub volume: Option<i64>,
    /// With other copies, or the only one.
    pub dup: Option<bool>,
}

impl Criteria {
    /// For SQL, `e` being the entry and `m` what it says of itself.
    fn sql(&self) -> String {
        use std::fmt::Write;
        let mut s = String::from(" AND NOT e.ignored");
        let mut add = |what: std::fmt::Arguments| {
            let _ = write!(s, " AND {what}");
        };
        if let Some(v) = self.min_size {
            add(format_args!("e.size >= {v}"));
        }
        if let Some(v) = self.max_size {
            add(format_args!("e.size <= {v}"));
        }
        if let Some(v) = self.min_seconds.filter(|v| v.is_finite()) {
            add(format_args!("m.duration >= {v}"));
        }
        if let Some(v) = self.max_seconds.filter(|v| v.is_finite()) {
            add(format_args!("m.duration > 0 AND m.duration <= {v}"));
        }
        if let Some(f) = &self.format {
            add(format_args!(
                "format_of(e.name) = '{}'",
                f.replace('\'', "''")
            ));
        }
        if let Some(v) = self.volume {
            add(format_args!("e.volume_id = {v}"));
        }
        if let Some(d) = self.dup {
            add(format_args!(
                "{} EXISTS (SELECT 1 FROM dup_groups d WHERE d.full_h = e.full_h)",
                if d { "" } else { "NOT" }
            ));
        }
        s
    }
}

#[derive(Debug, Serialize)]
pub struct FormatCount {
    /// Empty: no extension.
    pub format: String,
    pub count: u64,
}

#[derive(Debug, Serialize)]
pub struct DiskCount {
    pub id: i64,
    pub name: String,
    pub count: u64,
}

/// The formats, those with the most files first.
pub(crate) fn formats(counts: impl IntoIterator<Item = (String, u64)>) -> Vec<FormatCount> {
    let mut v: Vec<FormatCount> = counts
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(format, count)| FormatCount { format, count })
        .collect();
    v.sort_by(|a, b| (b.count, &a.format).cmp(&(a.count, &b.format)));
    v
}

/// The same for disks.
pub(crate) fn disks(
    index: &Index,
    counts: impl IntoIterator<Item = (i64, u64)>,
) -> Result<Vec<DiskCount>, IndexError> {
    let names = crate::browse::volume_names(index)?;
    let mut v: Vec<DiskCount> = counts
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(id, count)| DiskCount {
            id,
            name: names.get(&id).cloned().unwrap_or_default(),
            count,
        })
        .collect();
    v.sort_by(|a, b| (b.count, a.id).cmp(&(a.count, b.id)));
    Ok(v)
}

/// What the songs that match are, to choose further.
#[derive(Debug, Serialize)]
pub struct Music {
    pub total: u64,
    pub formats: Vec<FormatCount>,
    pub disks: Vec<DiskCount>,
}

/// Each list says what choosing another line would show.
pub fn music(index: &Index, c: &Criteria) -> Result<Music, IndexError> {
    let rest = Criteria {
        format: None,
        volume: None,
        ..c.clone()
    };
    let mut stmt = index.conn.prepare(&format!(
        "SELECT format_of(e.name), e.volume_id, count(*)
         FROM meta m JOIN entries e ON e.id = m.entry_id
         WHERE m.kind = 2{} GROUP BY 1, 2",
        rest.sql()
    ))?;
    let mut rows = stmt.query([])?;
    let mut total = 0;
    let (mut by_format, mut by_disk) = (HashMap::new(), HashMap::new());
    while let Some(r) = rows.next()? {
        let (format, volume): (String, i64) = (r.get(0)?, r.get(1)?);
        let n = r.get::<_, i64>(2)?.max(0) as u64;
        let in_format = c.format.as_ref().is_none_or(|f| *f == format);
        let in_disk = c.volume.is_none_or(|v| v == volume);
        if in_format && in_disk {
            total += n;
        }
        if in_disk {
            *by_format.entry(format).or_default() += n;
        }
        if in_format {
            *by_disk.entry(volume).or_default() += n;
        }
    }
    Ok(Music {
        total,
        formats: formats(by_format),
        disks: disks(index, by_disk)?,
    })
}

pub fn artists(index: &Index, c: &Criteria) -> Result<Vec<Artist>, IndexError> {
    // Spellings that differ only by case are one artist (the most used).
    let rows: Vec<(Option<String>, Option<String>, f64)> = index
        .conn
        .prepare(&format!(
            "SELECT m.artist, m.album, coalesce(m.duration, 0)
             FROM meta m JOIN entries e ON e.id = m.entry_id WHERE m.kind = 2{}",
            c.sql()
        ))?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    struct Acc {
        names: HashMap<String, u64>,
        albums: std::collections::HashSet<String>,
        tracks: u64,
        seconds: f64,
    }
    let mut by: HashMap<Option<String>, Acc> = HashMap::new();
    for (artist, album, secs) in rows {
        let key = artist.as_ref().map(|a| a.to_lowercase());
        let acc = by.entry(key).or_insert_with(|| Acc {
            names: HashMap::new(),
            albums: Default::default(),
            tracks: 0,
            seconds: 0.0,
        });
        if let Some(a) = artist {
            *acc.names.entry(a).or_default() += 1;
        }
        if let Some(al) = album {
            acc.albums.insert(al.to_lowercase());
        }
        acc.tracks += 1;
        acc.seconds += secs;
    }
    let mut out: Vec<Artist> = by
        .into_values()
        .map(|a| Artist {
            name: a
                .names
                .into_iter()
                .max_by(|x, y| x.1.cmp(&y.1).then_with(|| y.0.cmp(&x.0)))
                .map(|(n, _)| n),
            albums: a.albums.len() as u64,
            tracks: a.tracks,
            seconds: a.seconds,
        })
        .collect();
    out.sort_by(|a, b| match (&a.name, &b.name) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, _) => std::cmp::Ordering::Greater,
        (_, None) => std::cmp::Ordering::Less,
        (Some(x), Some(y)) => crate::query::fold(x).cmp(&crate::query::fold(y)),
    });
    Ok(out)
}

/// The albums of `artist` (`None`: songs with no artist).
pub fn albums(index: &Index, artist: Option<&str>, c: &Criteria) -> Result<Vec<Album>, IndexError> {
    let rows = index
        .conn
        .prepare(&format!(
            "SELECT max(m.artist), max(m.album), max(m.year), count(*),
                    sum(coalesce(m.duration, 0)), min(m.entry_id)
             FROM meta m JOIN entries e ON e.id = m.entry_id WHERE m.kind = 2
               AND (CASE WHEN ?1 IS NULL THEN m.artist IS NULL ELSE lower(m.artist) = lower(?1) END)
               {} GROUP BY lower(m.album) ORDER BY max(m.year), lower(m.album)",
            c.sql()
        ))?
        .query_map([artist], |r| {
            Ok(Album {
                artist: r.get(0)?,
                name: r.get(1)?,
                year: r.get(2)?,
                tracks: r.get::<_, i64>(3)?.max(0) as u64,
                seconds: r.get(4)?,
                cover: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// The songs of an album of `artist` (`album` `None`: songs with no album).
pub fn tracks(
    index: &Index,
    artist: Option<&str>,
    album: Option<&str>,
    c: &Criteria,
) -> Result<Vec<Track>, IndexError> {
    let rows = index
        .conn
        .prepare(&format!(
            "SELECT e.id, e.name, m.title, m.artist, m.album, m.track, m.year, m.duration, e.size
             FROM meta m JOIN entries e ON e.id = m.entry_id
             WHERE m.kind = 2
               AND (CASE WHEN ?1 IS NULL THEN m.artist IS NULL ELSE lower(m.artist) = lower(?1) END)
               AND (CASE WHEN ?2 IS NULL THEN m.album IS NULL ELSE lower(m.album) = lower(?2) END)
               {} ORDER BY coalesce(m.track, 9999), lower(coalesce(m.title, CAST(e.name AS TEXT)))
             LIMIT 2000",
            c.sql()
        ))?
        .query_map(params![artist, album], |r| {
            Ok(Track {
                entry_id: r.get(0)?,
                name: String::from_utf8_lossy(&r.get::<_, Vec<u8>>(1)?).into_owned(),
                title: r.get(2)?,
                artist: r.get(3)?,
                album: r.get(4)?,
                track: r.get(5)?,
                year: r.get(6)?,
                duration: r.get(7)?,
                size: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// `5min`, `1h30`, `90s`, `2:30`: seconds.
pub(crate) fn duration_of(v: &str) -> Option<f64> {
    let v = v.trim().to_lowercase().replace(',', ".");
    if let Some((a, b)) = v.split_once(':') {
        return Some(a.parse::<f64>().ok()? * 60.0 + b.parse::<f64>().ok()?);
    }
    let mut total = 0.0;
    let mut num = String::new();
    let mut any = false;
    let mut chars = v.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
            continue;
        }
        let mut unit = String::from(c);
        while let Some(&n) = chars.peek() {
            if n.is_ascii_alphabetic() {
                unit.push(n);
                chars.next();
            } else {
                break;
            }
        }
        let n: f64 = num.parse().ok()?;
        num.clear();
        total += n * match unit.as_str() {
            "h" | "hr" | "hour" | "hours" | "heure" | "heures" => 3600.0,
            "m" | "min" | "mn" | "minute" | "minutes" => 60.0,
            "s" | "sec" | "seconde" | "secondes" | "second" | "seconds" => 1.0,
            _ => return None,
        };
        any = true;
    }
    if !num.is_empty() {
        // `1h30`: minutes after hours; a bare number: minutes.
        total += num.parse::<f64>().ok()? * 60.0;
        any = true;
    }
    any.then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_dates() {
        assert_eq!(Kind::of("IMG_0001.JPG"), Some(Kind::Photo));
        assert_eq!(Kind::of("a.HEIC"), Some(Kind::Photo));
        assert_eq!(Kind::of("song.flac"), Some(Kind::Audio));
        assert_eq!(Kind::of("clip.MOV"), Some(Kind::Video));
        assert_eq!(Kind::of("notes.txt"), None);
        assert_eq!(
            iso_secs("2023-06-01T10:20:30.000000Z"),
            civil_secs(2023, 6, 1, 10, 20, 30)
        );
        assert_eq!(iso_secs("1970-01-01T00:00:00Z"), None);
        let (a, o) = iso6709("+48.8566+002.3522+035.000/").unwrap();
        assert!((a - 48.8566).abs() < 1e-9 && (o - 2.3522).abs() < 1e-9);
        assert_eq!(iso6709("-33.8688+151.2093/"), Some((-33.8688, 151.2093)));
    }

    #[test]
    fn a_better_ffmpeg_reads_again() {
        use crate::tools::Level;
        let idx = Index::open_in_memory().unwrap();
        idx.conn
            .execute_batch(
                "INSERT OR IGNORE INTO nodes (id, device_id, name) VALUES (1, 'x', 'x');
                 INSERT INTO volumes (id, node_id, fs_uuid) VALUES (1, 1, 'd');
                 INSERT INTO entries (id, volume_id, name, kind, size, mtime, changed_rev, remote_id)
                   VALUES (1, 1, x'61', 0, 9, 1, 0, NULL), (2, 1, x'62', 0, 9, 1, 0, NULL),
                          (3, 1, x'63', 0, 9, 1, 0, 7);
                 INSERT INTO meta (entry_id, mtime, kind, duration, sign)
                   VALUES (1, 1, 3, NULL, x''), (2, 1, 2, 60.0, x''), (3, 1, 3, NULL, x'');",
            )
            .unwrap();
        let count = |sql: &str| -> i64 { idx.conn.query_row(sql, [], |r| r.get(0)).unwrap() };
        // The video forgotten, the sound signed again; not another machine's.
        assert_eq!(again(&idx, Level::Limited).unwrap(), 2);
        assert_eq!(count("SELECT count(*) FROM meta WHERE kind = 3"), 1);
        assert_eq!(count("SELECT count(*) FROM meta WHERE sign IS NULL"), 1);
        assert_eq!(again(&idx, Level::Limited).unwrap(), 0);
        idx.conn.execute("UPDATE meta SET sign = x''", []).unwrap();
        assert_eq!(again(&idx, Level::Missing).unwrap(), 0);
        assert_eq!(again(&idx, Level::Full).unwrap(), 1);
        assert_eq!(again(&idx, Level::Full).unwrap(), 0);
    }

    #[test]
    fn durations() {
        assert_eq!(duration_of("5min"), Some(300.0));
        assert_eq!(duration_of("1h30"), Some(5400.0));
        assert_eq!(duration_of("90s"), Some(90.0));
        assert_eq!(duration_of("2:30"), Some(150.0));
        assert_eq!(duration_of("10"), Some(600.0));
        assert_eq!(duration_of("abc"), None);
    }
}
