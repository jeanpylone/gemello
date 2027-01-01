//! Similar pictures: the same photo resized, recompressed, rotated by its
//! EXIF orientation or lightly edited. Each picture gets a 64-bit perceptual
//! fingerprint (DCT hash); pictures whose fingerprints differ by only a few
//! bits are grouped.
//!
//! Fingerprints are computed incrementally (new or modified pictures only)
//! and outside any long-held lock: [`pending`] lists the work, [`fingerprint`]
//! is pure, [`store`] writes a batch.

use std::collections::HashMap;
use std::io::{BufReader, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use image::{DynamicImage, GenericImageView, ImageDecoder, ImageReader, imageops::FilterType};
use rayon::prelude::*;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::index::{Index, IndexError};
use crate::jpeg8;
use crate::paths::{PathResolver, VolumeLocator};

/// Extensions of the pictures that get a fingerprint.
pub const EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff"];
/// Camera raw files: read through the JPEG preview they carry.
pub const RAW: &[&str] = &[
    "nef", "nrw", "cr2", "cr3", "arw", "srf", "sr2", "dng", "orf", "rw2", "raf", "pef", "srw",
    "x3f", "3fr", "iiq", "erf", "kdc", "mrw",
];
/// HEIF pictures (iPhone).
pub const HEIF: &[&str] = &["heic", "heif", "hif"];
/// Videos: a frame is shown, taken by ffmpeg when it is installed.
pub const VIDEO: &[&str] = &[
    "mp4", "m4v", "mov", "qt", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "m2ts", "mts", "ts",
    "3gp", "3g2", "flv", "ogv", "vob", "asf", "dv", "mxf",
];
/// Sounds: their cover, if they carry one.
pub const AUDIO: &[&str] = &[
    "mp3", "m4a", "m4b", "aac", "flac", "ogg", "oga", "opus", "wav", "wma", "aiff", "aif", "ape",
    "wv", "alac", "mka",
];
/// Smaller files are icons and the like, not photos.
pub const MIN_SIZE: i64 = 16 << 10;
/// Larger files are not decoded (memory on a small NAS).
pub const MAX_SIZE: i64 = 200 << 20;
/// Default and maximum Hamming distance between similar fingerprints (of 64
/// bits). The maximum keeps the 8-way multi-index search exact.
pub const DEFAULT_DISTANCE: u32 = 6;
pub const MAX_DISTANCE: u32 = 7;

#[derive(Debug, Default)]
pub struct Progress {
    pub total: AtomicU64,
    pub done: AtomicU64,
}

/// A picture to fingerprint.
#[derive(Debug, Clone)]
pub struct Job {
    pub entry_id: i64,
    pub path: PathBuf,
    pub size: i64,
    pub mtime: i64,
    /// Digest of the contents, if known: copies share one fingerprint.
    pub full: Option<Vec<u8>>,
}

/// Result for one picture (`phash` is `None` when it cannot be decoded).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fingerprint {
    pub phash: Option<u64>,
    pub width: u32,
    pub height: u32,
}

fn ext_filter() -> String {
    EXTENSIONS
        .iter()
        .chain(RAW)
        .chain(HEIF)
        .map(|e| format!("lower(CAST(e.name AS TEXT)) LIKE '%.{e}'"))
        .collect::<Vec<_>>()
        .join(" OR ")
}

/// Gives pictures the fingerprint of an identical file, wherever it is, and
/// forgets those of pictures that changed. Returns how many were given.
pub fn share(index: &Index) -> Result<usize, IndexError> {
    index.conn.execute(
        "DELETE FROM phashes WHERE entry_id IN (
           SELECT p.entry_id FROM phashes p JOIN entries e ON e.id = p.entry_id
           WHERE e.size != p.size OR e.mtime != p.mtime)",
        [],
    )?;
    // Not decoded: the name or the machine may be why, each is tried.
    Ok(index.conn.execute(
        &format!(
            "INSERT OR IGNORE INTO phashes (entry_id, size, mtime, phash, width, height)
             SELECT e.id, e.size, e.mtime, p.phash, p.width, p.height
             FROM phashes p CROSS JOIN entries o ON o.id = p.entry_id
             CROSS JOIN entries e ON e.full_h = o.full_h
             WHERE p.width > 0 AND o.full_h IS NOT NULL AND e.kind = 0
               AND e.size BETWEEN ?1 AND ?2 AND ({})
               AND NOT EXISTS (SELECT 1 FROM phashes x WHERE x.entry_id = e.id)",
            ext_filter()
        ),
        params![MIN_SIZE, MAX_SIZE],
    )?)
}

/// One picture of each contents, those of `local` left out: [`share`] gives
/// the others its fingerprint (those it cannot are asked for on their own).
pub fn unique(local: &mut Vec<Job>, remote: &mut Vec<RemoteJob>) {
    let mut seen = std::collections::HashSet::new();
    local.retain(|j| j.full.as_ref().is_none_or(|h| seen.insert(h.clone())));
    remote.retain(|j| j.full.as_ref().is_none_or(|h| seen.insert(h.clone())));
}

/// Local, reachable pictures without an up-to-date fingerprint. Also forgets
/// fingerprints of pictures that changed.
pub fn pending(index: &Index) -> Result<Vec<Job>, IndexError> {
    share(index)?;
    let sql = format!(
        "SELECT e.id, e.volume_id, e.parent_id, e.name, e.size, e.mtime, e.full_h FROM entries e
         LEFT JOIN phashes p ON p.entry_id = e.id
         WHERE e.kind = 0 AND p.entry_id IS NULL AND e.size BETWEEN ?1 AND ?2 AND ({})",
        ext_filter()
    );
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut stmt = index.conn.prepare(&sql)?;
    type Row = (i64, i64, i64, Vec<u8>, i64, i64, Option<Vec<u8>>);
    let rows: Vec<Row> = stmt
        .query_map(params![MIN_SIZE, MAX_SIZE], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut jobs = Vec::with_capacity(rows.len());
    for (id, vol, parent, name, size, mtime, full) in rows {
        if locator.is_remote(vol) || !locator.is_online(vol) {
            continue;
        }
        let rel = resolver.child(parent, &name)?;
        if let Some(path) = locator.resolve(vol, &rel) {
            jobs.push(Job {
                entry_id: id,
                path,
                size,
                mtime,
                full,
            });
        }
    }
    Ok(jobs)
}

/// A picture on another machine, fingerprinted by its agent.
#[derive(Debug, Clone)]
pub struct RemoteJob {
    pub entry_id: i64,
    pub volume_id: i64,
    pub remote_id: i64,
    pub size: i64,
    pub mtime: i64,
    /// HEIF: agents older than 0.1.45 cannot always decode it.
    pub heif: bool,
    /// As in [`Job`].
    pub full: Option<Vec<u8>>,
}

/// What an agent answers for one of its pictures.
#[derive(Debug, Clone)]
pub struct RemotePicture {
    pub remote_id: i64,
    /// `None` with an error; a fingerprint without `phash` when the
    /// picture cannot be decoded.
    pub fingerprint: Option<Fingerprint>,
    /// Asked for: a JPEG of the picture.
    pub thumbnail: Option<Vec<u8>>,
    /// Missing, changed since indexed, or the volume is not mounted.
    pub error: Option<String>,
}

/// Fingerprints and thumbnails made by the agents, on their machine.
pub trait RemotePictures {
    /// Fingerprints `remote_ids` (agent entry ids) of the node holding
    /// `volume_id`; with `thumbnail > 0`, JPEGs of at most that size instead.
    fn pictures(
        &self,
        volume_id: i64,
        remote_ids: &[i64],
        thumbnail: u32,
    ) -> Result<Vec<RemotePicture>, String>;
}

/// Pictures of other machines without an up-to-date fingerprint.
pub fn pending_remote(index: &Index) -> Result<Vec<RemoteJob>, IndexError> {
    let heif = HEIF
        .iter()
        .map(|e| format!("lower(CAST(e.name AS TEXT)) LIKE '%.{e}'"))
        .collect::<Vec<_>>()
        .join(" OR ");
    // Not decoded by a former agent: asked again.
    index.conn.execute(
        &format!(
            "DELETE FROM phashes WHERE phash IS NULL AND entry_id IN (
               SELECT e.id FROM phashes p JOIN entries e ON e.id = p.entry_id
               WHERE p.phash IS NULL AND p.width = 0 AND e.remote_id IS NOT NULL AND ({heif}))"
        ),
        [],
    )?;
    let sql = format!(
        "SELECT e.id, e.volume_id, e.remote_id, e.size, e.mtime, ({heif}), e.full_h FROM entries e
         JOIN volumes v ON v.id = e.volume_id
         LEFT JOIN phashes p ON p.entry_id = e.id
         WHERE v.remote_id IS NOT NULL AND e.remote_id IS NOT NULL AND e.kind = 0
           AND p.entry_id IS NULL AND e.size BETWEEN ?1 AND ?2 AND ({})
           AND v.fs_uuid NOT LIKE '{}%'",
        ext_filter(),
        crate::roles::SOURCE
    );
    let mut stmt = index.conn.prepare(&sql)?;
    let rows = stmt
        .query_map(params![MIN_SIZE, MAX_SIZE], |r| {
            Ok(RemoteJob {
                entry_id: r.get(0)?,
                volume_id: r.get(1)?,
                remote_id: r.get(2)?,
                size: r.get(3)?,
                mtime: r.get(4)?,
                heif: r.get(5)?,
                full: r.get(6)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// Asks the agents for the fingerprints of `jobs` (a batch), as rows for
/// [`store`]. Pictures that changed or could not be reached are left out
/// (asked again next time); the count of those is returned too.
pub fn fingerprint_remote(
    jobs: &[RemoteJob],
    remote: &dyn RemotePictures,
    progress: &Progress,
) -> (Vec<(Job, Fingerprint)>, usize) {
    let mut by_volume: HashMap<i64, Vec<&RemoteJob>> = HashMap::new();
    for j in jobs {
        by_volume.entry(j.volume_id).or_default().push(j);
    }
    let mut out = Vec::with_capacity(jobs.len());
    let mut failed = 0;
    for (volume, jobs) in by_volume {
        let ids: Vec<i64> = jobs.iter().map(|j| j.remote_id).collect();
        let answers = match remote.pictures(volume, &ids, 0) {
            Ok(a) => a,
            Err(_) => {
                failed += jobs.len();
                progress
                    .done
                    .fetch_add(jobs.len() as u64, Ordering::Relaxed);
                continue;
            }
        };
        let by_id: HashMap<i64, &RemotePicture> =
            answers.iter().map(|a| (a.remote_id, a)).collect();
        for j in jobs {
            progress.done.fetch_add(1, Ordering::Relaxed);
            match by_id.get(&j.remote_id).and_then(|a| a.fingerprint) {
                Some(fp) if fp.width > 0 || !j.heif => out.push((
                    Job {
                        entry_id: j.entry_id,
                        path: PathBuf::new(),
                        size: j.size,
                        mtime: j.mtime,
                        full: None,
                    },
                    fp,
                )),
                _ => failed += 1,
            }
        }
    }
    (out, failed)
}

/// Agent side: fingerprints (or thumbnails, `thumbnail > 0`) of its own
/// entries, checked against the index first (same size and date).
pub fn pictures_of(
    index: &Index,
    ids: &[i64],
    thumbnail: u32,
) -> Result<Vec<RemotePicture>, IndexError> {
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut found = Vec::with_capacity(ids.len());
    let mut out = Vec::with_capacity(ids.len());
    let fail = |id: i64, e: &str| RemotePicture {
        remote_id: id,
        fingerprint: None,
        thumbnail: None,
        error: Some(e.into()),
    };
    for &id in ids {
        let row: Option<(i64, i64, Vec<u8>, i64, i64)> = index
            .conn
            .prepare_cached(
                "SELECT volume_id, parent_id, name, size, mtime FROM entries
                 WHERE id = ?1 AND kind = 0 AND remote_id IS NULL",
            )?
            .query_row([id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .optional()?;
        let Some((volume, parent, name, size, mtime)) = row else {
            out.push(fail(id, "not indexed"));
            continue;
        };
        let rel = resolver.child(parent, &name)?;
        match locator.resolve(volume, &rel) {
            Some(path) => found.push((id, path, size, mtime)),
            None => out.push(fail(id, "volume not mounted")),
        }
    }
    let one = |(id, path, size, mtime): &(i64, PathBuf, i64, i64)| {
        let unchanged = std::fs::metadata(path).is_ok_and(|m| {
            m.len() == *size as u64 && crate::util::to_nanos(m.modified()) == *mtime
        });
        if !unchanged {
            return fail(*id, "changed since indexed");
        }
        if thumbnail > 0 {
            return RemotePicture {
                remote_id: *id,
                fingerprint: None,
                thumbnail: if is_media(path) {
                    media_frame(path, thumbnail)
                } else {
                    self::thumbnail(path, thumbnail)
                },
                error: None,
            };
        }
        RemotePicture {
            remote_id: *id,
            fingerprint: Some(fingerprint(path).unwrap_or(Fingerprint {
                phash: None,
                width: 0,
                height: 0,
            })),
            thumbnail: None,
            error: None,
        }
    };
    out.extend(found.par_iter().map(one).collect::<Vec<_>>());
    Ok(out)
}

/// Where a picture of another machine is: `(volume, agent entry id,
/// modification time)`.
pub fn remote_picture(index: &Index, entry_id: i64) -> Result<Option<(i64, i64, i64)>, IndexError> {
    Ok(index
        .conn
        .query_row(
            "SELECT e.volume_id, e.remote_id, e.mtime FROM entries e JOIN volumes v ON v.id = e.volume_id
             WHERE e.id = ?1 AND e.remote_id IS NOT NULL AND v.remote_id IS NOT NULL",
            [entry_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?)
}

/// Saves fingerprints computed for `jobs`.
pub fn store(index: &mut Index, results: &[(Job, Fingerprint)]) -> Result<(), IndexError> {
    let tx = index.conn.transaction()?;
    {
        let mut ins = tx.prepare_cached(
            "INSERT OR REPLACE INTO phashes (entry_id, size, mtime, phash, width, height)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6 WHERE EXISTS (SELECT 1 FROM entries WHERE id = ?1)",
        )?;
        for (job, fp) in results {
            ins.execute(params![
                job.entry_id,
                job.size,
                job.mtime,
                fp.phash.map(|h| h as i64),
                fp.width,
                fp.height
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Fingerprints every pending picture (in parallel, in batches).
pub fn compute(index: &mut Index, progress: &Progress) -> Result<usize, IndexError> {
    let mut n = 0;
    // Then the copies of those that could not be read.
    for first in [true, false] {
        let mut jobs = pending(index)?;
        if first {
            unique(&mut jobs, &mut Vec::new());
        }
        n += jobs.len();
        progress
            .total
            .fetch_add(jobs.len() as u64, Ordering::Relaxed);
        for chunk in jobs.chunks(256) {
            let results = fingerprint_all(chunk, progress);
            store(index, &results)?;
        }
    }
    share(index)?;
    Ok(n)
}

/// Fingerprints a batch (no index access). JPEGs are decoded at a reduced
/// size, in parallel; other large pictures are decoded whole, so they go one
/// at a time to bound memory (a 33-megapixel PNG needs ~100 MiB).
pub fn fingerprint_all(jobs: &[Job], progress: &Progress) -> Vec<(Job, Fingerprint)> {
    let one = |j: &Job| {
        let fp = fingerprint(&j.path).unwrap_or(Fingerprint {
            phash: None,
            width: 0,
            height: 0,
        });
        progress.done.fetch_add(1, Ordering::Relaxed);
        (j.clone(), fp)
    };
    jobs.par_iter().map(one).collect()
}

/// Decoder allocation cap (decompression bombs).
const MAX_ALLOC: u64 = 512 << 20;

/// Memory that concurrent decodes may use together. Each decode estimates
/// its needs from the file header and waits for room; one larger than the
/// whole budget runs alone.
pub const MEMORY_BUDGET: u64 = 256 << 20;

struct Budget {
    used: std::sync::Mutex<u64>,
    freed: std::sync::Condvar,
}

static BUDGET: Budget = Budget {
    used: std::sync::Mutex::new(0),
    freed: std::sync::Condvar::new(),
};

struct Reservation(u64);

fn reserve(bytes: u64) -> Reservation {
    let bytes = bytes.clamp(1, MEMORY_BUDGET);
    let mut used = BUDGET.used.lock().unwrap_or_else(|e| e.into_inner());
    while *used + bytes > MEMORY_BUDGET {
        used = BUDGET.freed.wait(used).unwrap_or_else(|e| e.into_inner());
    }
    *used += bytes;
    Reservation(bytes)
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut used = BUDGET.used.lock().unwrap_or_else(|e| e.into_inner());
        *used -= self.0;
        BUDGET.freed.notify_all();
    }
}

// ---------------------------------------------------------------------------
// Decoding and hashing

/// Decodes `path` at a reduced size (at least `min` pixels on the short
/// side when possible), upright according to its EXIF orientation.
/// Returns the picture and its full dimensions.
pub fn load_small(path: &Path, min: u16) -> Option<(DynamicImage, u32, u32)> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if RAW.contains(&ext.as_str()) {
        return load_raw(path, min);
    }
    if HEIF.contains(&ext.as_str()) {
        return load_heif(path, min).or_else(|| load_heif_tool(path, min));
    }
    let file = std::fs::File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let mut magic = [0u8; 3];
    reader.read_exact(&mut magic).ok()?;
    reader.rewind().ok()?;
    if magic == [0xFF, 0xD8, 0xFF] {
        return load_jpeg(reader, min);
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    let mut decoder = ImageReader::new(reader).with_guessed_format().ok()?;
    decoder.limits(limits);
    let mut decoder = decoder.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let (w, h) = decoder.dimensions();
    // Decoded whole, plus the grey copy made for hashing.
    let _room = reserve(decoder.total_bytes().saturating_mul(3) / 2);
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let (w, h) = oriented(w, h, orientation);
    Some((img, w, h))
}

fn oriented(w: u32, h: u32, o: Option<image::metadata::Orientation>) -> (u32, u32) {
    use image::metadata::Orientation::*;
    match o {
        Some(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) => (h, w),
        _ => (w, h),
    }
}

/// JPEG through DCT scaling: decoding at 1/2, 1/4 or 1/8 is several times
/// faster than a full decode, which matters for large photo libraries on a
/// NAS.
fn load_jpeg<R: Read>(reader: R, min: u16) -> Option<(DynamicImage, u32, u32)> {
    let mut data = Vec::new();
    reader.take(MAX_SIZE as u64).read_to_end(&mut data).ok()?;
    decode_jpeg(&data, min)
}

/// An eighth of the picture is enough: see [`jpeg8`].
fn load_eighth(data: &[u8], min: u16) -> Option<(DynamicImage, u32, u32)> {
    let head = jpeg8::head(data).filter(|h| h.simple)?;
    if head.width.min(head.height) < u32::from(min) * 8 {
        return None;
    }
    let _room = reserve(u64::from(head.width) * u64::from(head.height) / 8);
    let e = jpeg8::decode(data)?;
    let mut img = match e.channels {
        1 => DynamicImage::ImageLuma8(image::GrayImage::from_raw(e.width, e.height, e.pixels)?),
        _ => DynamicImage::ImageRgb8(image::RgbImage::from_raw(e.width, e.height, e.pixels)?),
    };
    let o = jpeg8::exif(data).and_then(image::metadata::Orientation::from_exif_chunk);
    if let Some(o) = o {
        img.apply_orientation(o);
    }
    let (w, h) = oriented(head.width, head.height, o);
    Some((img, w, h))
}

fn decode_jpeg(data: &[u8], min: u16) -> Option<(DynamicImage, u32, u32)> {
    if let Some(found) = load_eighth(data, min) {
        return Some(found);
    }
    let mut d = jpeg_decoder::Decoder::new(data);
    d.read_info().ok()?;
    let info = d.info()?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    // Progressive JPEGs keep every DCT coefficient of the full picture
    // (~3 bytes per pixel at 4:2:0); sequential ones decode in a stream.
    let pixels = u64::from(w) * u64::from(h);
    let _room = reserve(
        if info.coding_process == jpeg_decoder::CodingProcess::DctProgressive {
            pixels * 3 + pixels / 8
        } else {
            pixels / 8 + (4 << 20)
        },
    );
    // Requested size: the decoder picks the smallest scale at least this big.
    let scale = |v: u16| v.min(min.max(1));
    let (sw, sh) = if info.width <= info.height {
        (scale(info.width), ((u32::from(min) * h) / w.max(1)) as u16)
    } else {
        (((u32::from(min) * w) / h.max(1)) as u16, scale(info.height))
    };
    let (rw, rh) = d.scale(sw.max(1), sh.max(1)).ok()?;
    let pixels = d.decode().ok()?;
    let orientation = d
        .exif_data()
        .and_then(image::metadata::Orientation::from_exif_chunk);
    let info = d.info()?;
    let (rw, rh) = (u32::from(rw), u32::from(rh));
    let img = match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => {
            DynamicImage::ImageLuma8(image::GrayImage::from_raw(rw, rh, pixels)?)
        }
        jpeg_decoder::PixelFormat::RGB24 => {
            DynamicImage::ImageRgb8(image::RgbImage::from_raw(rw, rh, pixels)?)
        }
        jpeg_decoder::PixelFormat::CMYK32 => {
            // Inverted CMYK as written by Photoshop; approximate RGB.
            let rgb: Vec<u8> = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| {
                    let k = u16::from(p[3]);
                    [0, 1, 2].map(|i| ((u16::from(p[i]) * k) / 255) as u8)
                })
                .collect();
            DynamicImage::ImageRgb8(image::RgbImage::from_raw(rw, rh, rgb)?)
        }
        jpeg_decoder::PixelFormat::L16 => return None,
    };
    let mut img = img;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let (w, h) = oriented(w, h, orientation);
    Some((img, w, h))
}

/// A camera raw file through the largest JPEG it carries (cameras embed a
/// preview, usually full size: what the camera showed). The orientation
/// comes from the raw file's own TIFF header when the preview has none.
fn load_raw(path: &Path, min: u16) -> Option<(DynamicImage, u32, u32)> {
    let len = std::fs::metadata(path).ok()?.len();
    if len > MAX_SIZE as u64 {
        return None;
    }
    let found = std::fs::File::open(path)
        .ok()
        .and_then(|f| crate::raw::preview(f, min.into()));
    if let Some(p) = found
        && let Some((img, w, h)) = decode_jpeg(&p.jpeg, min)
    {
        return Some(upright(img, w, h, (p.width, p.height), p.orientation));
    }
    let _room = reserve(len);
    let data = std::fs::read(path).ok()?;
    let mut best: Option<(u64, usize)> = None;
    let mut at = 0;
    while let Some(i) = memchr_soi(&data[at..]) {
        let start = at + i;
        let mut d = jpeg_decoder::Decoder::new(std::io::Cursor::new(&data[start..]));
        if d.read_info().is_ok()
            && let Some(info) = d.info()
            && info.coding_process != jpeg_decoder::CodingProcess::Lossless
        {
            let px = u64::from(info.width) * u64::from(info.height);
            if best.is_none_or(|(b, _)| px > b) {
                best = Some((px, start));
            }
        }
        at = start + 3;
    }
    let (_, start) = best?;
    let (img, w, h) = decode_jpeg(&data[start..], min)?;
    Some(upright(img, w, h, (w, h), tiff_orientation(&data)))
}

/// The preview of a raw file (`w`×`h`, upright if it says how) turned as the
/// raw file says; the size becomes that of its largest one, `full`.
fn upright(
    mut img: DynamicImage,
    w: u32,
    h: u32,
    full: (u32, u32),
    o: Option<image::metadata::Orientation>,
) -> (DynamicImage, u32, u32) {
    let turned = (w >= h) != (full.0 >= full.1);
    let (mut w, mut h) = if turned { (full.1, full.0) } else { full };
    // Most previews have no orientation of their own.
    if let Some(o) = o.filter(|_| !turned) {
        img.apply_orientation(o);
        (w, h) = oriented(w, h, Some(o));
    }
    (img, w, h)
}

/// Next JPEG start (FF D8 FF).
fn memchr_soi(b: &[u8]) -> Option<usize> {
    b.windows(3).position(|w| w == [0xFF, 0xD8, 0xFF])
}

/// The orientation tag (0x0112) of the first directory of a TIFF-based raw
/// file (NEF, CR2, ARW, DNG, ORF, PEF…).
fn tiff_orientation(d: &[u8]) -> Option<image::metadata::Orientation> {
    let le = match d.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |i: usize| -> Option<u16> {
        let b: [u8; 2] = d.get(i..i + 2)?.try_into().ok()?;
        Some(if le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32_at = |i: usize| -> Option<u32> {
        let b: [u8; 4] = d.get(i..i + 4)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    let ifd = u32_at(4)? as usize;
    let n = u16_at(ifd)? as usize;
    (0..n.min(512)).find_map(|k| {
        let e = ifd + 2 + 12 * k;
        (u16_at(e)? == 0x0112)
            .then(|| u16_at(e + 8))
            .flatten()
            .and_then(|v| image::metadata::Orientation::from_exif(v as u8))
            .filter(|o| *o != image::metadata::Orientation::NoTransforms)
    })
}

/// An installed program that turns HEIF into JPEG: libheif's `heif-dec`
/// (or the older `heif-convert`), or ImageMagick.
pub fn heif_tool() -> Option<&'static str> {
    static TOOL: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    *TOOL.get_or_init(|| {
        ["heif-dec", "heif-convert", "magick"]
            .into_iter()
            .find(|t| {
                std::process::Command::new(t)
                    .arg(if *t == "magick" {
                        "-version"
                    } else {
                        "--version"
                    })
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok()
            })
    })
}

/// ffmpeg is installed (frames of videos, sounds), see [`crate::tools`].
pub fn ffmpeg() -> bool {
    crate::tools::level() > crate::tools::Level::Missing
}

/// Runs a command, stopped after `secs` seconds; true if it succeeded.
pub fn run_for(cmd: &mut std::process::Command, secs: u64) -> bool {
    let Ok(mut child) = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return false;
    };
    let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return st.success(),
            Ok(None) if std::time::Instant::now() < end => {
                std::thread::sleep(std::time::Duration::from_millis(50))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn is_media(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .is_some_and(|e| VIDEO.contains(&e.as_str()) || AUDIO.contains(&e.as_str()))
}

/// A frame of a video (a few seconds in), or the cover of a sound file, as a
/// JPEG at most `max` pixels wide, through ffmpeg.
pub fn media_frame(path: &Path, max: u32) -> Option<Vec<u8>> {
    static N: AtomicU64 = AtomicU64::new(0);
    let out = std::env::temp_dir().join(format!(
        "gemello-frame-{}-{}.jpg",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let video = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO.contains(&e.to_lowercase().as_str()));
    // Past a black first frame when the video is long enough, else its start
    // (a sound's cover is lost when seeking).
    let starts: &[Option<&str>] = if video { &[Some("3"), None] } else { &[None] };
    let mut res = None;
    for ss in starts {
        let mut cmd = crate::tools::ffmpeg()?;
        cmd.args(["-v", "error", "-y"]);
        if let Some(ss) = ss {
            cmd.args(["-ss", ss]);
        }
        cmd.arg("-i")
            .arg(path)
            .args(["-an", "-sn", "-dn", "-frames:v", "1", "-vf"])
            .arg(format!("scale='min({max},iw)':-2"))
            .args(["-q:v", "4"])
            .arg(&out);
        if run_for(&mut cmd, 30) {
            res = std::fs::read(&out).ok().filter(|b| !b.is_empty());
        }
        let _ = std::fs::remove_file(&out);
        if res.is_some() {
            break;
        }
    }
    res
}

/// HEIF, its tiles decoded one after the other straight to the size asked
/// for. A file made to harm must not stop the others.
fn load_heif(path: &Path, min: u16) -> Option<(DynamicImage, u32, u32)> {
    let open = || std::fs::File::open(path).ok().map(BufReader::new);
    std::panic::catch_unwind(|| {
        let info = heifer::read_info_reader(open()?).ok()?;
        let (w, h) = (info.width, info.height);
        let scale = (f64::from(min.max(1)) / f64::from(w.min(h).max(1))).min(1.0);
        let max = |v: u32| (f64::from(v) * scale).ceil() as u32;
        let mut opts = heifer::PreviewOptions::new(max(w), max(h));
        opts.decode = heifer::Options::new()
            .with_max_threads(1)
            .with_max_pixels(100_000_000);
        let _room = reserve(u64::from(w) * u64::from(h) * 3);
        let img = heifer::decode_reader_preview_rgba8(open()?, &opts).ok()?;
        let img = image::RgbaImage::from_raw(img.width, img.height, img.data)?;
        Some((DynamicImage::ImageRgba8(img), w, h))
    })
    .ok()
    .flatten()
}

/// The few HEIF files read by the external tool only (a temporary JPEG,
/// deleted at once).
fn load_heif_tool(path: &Path, min: u16) -> Option<(DynamicImage, u32, u32)> {
    let tool = heif_tool()?;
    static N: AtomicU64 = AtomicU64::new(0);
    // Its own folder: a file holding several pictures gives `x-1.jpg`,
    // `x-2.jpg`... instead of the name asked for.
    let dir = std::env::temp_dir().join(format!(
        "gemello-heif-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&dir).ok()?;
    let out = dir.join("x.jpg");
    let mut cmd = std::process::Command::new(tool);
    match tool {
        // The first picture only.
        "magick" => {
            let mut first = path.as_os_str().to_owned();
            first.push("[0]");
            cmd.arg(first).arg(&out)
        }
        _ => cmd.arg("-q").arg("90").arg(path).arg(&out),
    };
    let res = run_for(&mut cmd, 60)
        .then(|| {
            [out, dir.join("x-1.jpg")]
                .iter()
                .find_map(|p| std::fs::File::open(p).ok())
        })
        .flatten()
        .and_then(|f| load_jpeg(BufReader::new(f), min));
    let _ = std::fs::remove_dir_all(&dir);
    res
}

/// Perceptual fingerprint of the picture at `path`.
pub fn fingerprint(path: &Path) -> Option<Fingerprint> {
    let (img, width, height) = load_small(path, 64)?;
    Some(Fingerprint {
        phash: phash(&img),
        width,
        height,
    })
}

/// DCT hash: 32×32 grey levels, 2-D DCT, the 8×8 lowest frequencies
/// compared to their median. `None` for flat pictures (no information).
pub fn phash(img: &DynamicImage) -> Option<u64> {
    const N: usize = 32;
    let small = img
        .grayscale()
        .resize_exact(N as u32, N as u32, FilterType::Triangle);
    let mut px = [[0f64; N]; N];
    for (x, y, p) in small.pixels() {
        px[y as usize][x as usize] = f64::from(p.0[0]);
    }
    let cos = dct_table::<N>();
    // Rows then columns, keeping only the 8 lowest frequencies.
    let mut rows = [[0f64; 8]; N];
    for y in 0..N {
        for u in 0..8 {
            rows[y][u] = (0..N).map(|x| px[y][x] * cos[u][x]).sum();
        }
    }
    let mut coeffs = [0f64; 64];
    for v in 0..8 {
        for u in 0..8 {
            coeffs[v * 8 + u] = (0..N).map(|y| rows[y][u] * cos[v][y]).sum();
        }
    }
    // Median without the DC term (overall brightness).
    let mut sorted: Vec<f64> = coeffs[1..].to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    if sorted[sorted.len() - 1] - sorted[0] < 1e-3 {
        return None;
    }
    let mut h = 0u64;
    for (i, c) in coeffs.iter().enumerate() {
        if *c > median {
            h |= 1 << i;
        }
    }
    let ones = h.count_ones();
    (2..=62).contains(&ones).then_some(h)
}

fn dct_table<const N: usize>() -> [[f64; N]; 8] {
    let mut t = [[0f64; N]; 8];
    for (u, row) in t.iter_mut().enumerate() {
        for (x, c) in row.iter_mut().enumerate() {
            *c = (std::f64::consts::PI / N as f64 * (x as f64 + 0.5) * u as f64).cos();
        }
    }
    t
}

/// JPEG thumbnail (longest side `max` pixels), upright.
pub fn thumbnail(path: &Path, max: u32) -> Option<Vec<u8>> {
    let (img, _, _) = load_small(path, max.min(u32::from(u16::MAX)) as u16)?;
    let img = img.thumbnail(max, max).to_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80)
        .encode_image(&img)
        .ok()?;
    Some(out.into_inner())
}

// ---------------------------------------------------------------------------
// Grouping

#[derive(Debug, Clone, Serialize)]
pub struct SimilarPhoto {
    pub entry_id: i64,
    pub path: String,
    pub volume: String,
    pub online: bool,
    /// On another machine (its agent acts on it).
    pub remote: bool,
    pub size: u64,
    pub mtime: i64,
    pub width: u32,
    pub height: u32,
    /// Bits differing from the group's best picture (0 for itself).
    pub distance: u32,
    /// Exact copies of this picture (same content) elsewhere.
    pub copies: u32,
    /// Highest resolution, then largest file: the one to keep.
    pub best: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SimilarGroup {
    pub photos: Vec<SimilarPhoto>,
    /// Bytes freed by keeping only the best picture.
    pub reclaimable: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SimilarReport {
    /// Pictures with a fingerprint / not decodable.
    pub fingerprinted: u64,
    pub undecodable: u64,
    pub distance: u32,
    pub groups: Vec<SimilarGroup>,
}

struct Pic {
    entry_id: i64,
    volume_id: i64,
    parent_id: i64,
    name: Vec<u8>,
    size: i64,
    mtime: i64,
    phash: u64,
    width: u32,
    height: u32,
    full_h: Option<Vec<u8>>,
}

/// Groups of similar (not identical) pictures, largest savings first.
/// Changes whenever fingerprints are added or dropped (for caches).
pub fn state(index: &Index) -> Result<String, IndexError> {
    let (n, sum): (i64, i64) = index.conn.query_row(
        "SELECT count(*), coalesce(sum(entry_id), 0) FROM phashes",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(format!("{n}:{sum}"))
}

pub fn groups(index: &Index, distance: u32, limit: usize) -> Result<SimilarReport, IndexError> {
    let distance = distance.min(MAX_DISTANCE);
    let (fingerprinted, undecodable): (u64, u64) = index.conn.query_row(
        "SELECT count(phash), count(*) - count(phash) FROM phashes",
        [],
        |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)),
    )?;
    let mut stmt = index.conn.prepare(
        "SELECT e.id, e.volume_id, e.parent_id, e.name, e.size, e.mtime, p.phash, p.width,
                p.height, e.full_h
         FROM phashes p JOIN entries e ON e.id = p.entry_id WHERE p.phash IS NOT NULL",
    )?;
    let all: Vec<Pic> = stmt
        .query_map([], |r| {
            Ok(Pic {
                entry_id: r.get(0)?,
                volume_id: r.get(1)?,
                parent_id: r.get(2)?,
                name: r.get(3)?,
                size: r.get(4)?,
                mtime: r.get(5)?,
                phash: r.get::<_, i64>(6)? as u64,
                width: r.get(7)?,
                height: r.get(8)?,
                full_h: r.get(9)?,
            })
        })?
        .collect::<Result<_, _>>()?;

    // Exact copies are the duplicates screen's business: one picture each.
    let mut reps: Vec<usize> = Vec::new();
    let mut copies: HashMap<usize, u32> = HashMap::new();
    let mut by_content: HashMap<&[u8], usize> = HashMap::new();
    for (i, p) in all.iter().enumerate() {
        match p.full_h.as_deref() {
            Some(h) => match by_content.get(h) {
                Some(&r) => *copies.entry(r).or_default() += 1,
                None => {
                    by_content.insert(h, i);
                    reps.push(i);
                }
            },
            None => reps.push(i),
        }
    }

    let clusters = cluster(
        &reps.iter().map(|&i| all[i].phash).collect::<Vec<_>>(),
        distance,
    );

    let volumes: HashMap<i64, String> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect();
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut out = Vec::new();
    for members in clusters {
        let mut pics: Vec<usize> = members.into_iter().map(|m| reps[m]).collect();
        pics.sort_by_key(|&i| {
            let p = &all[i];
            (
                std::cmp::Reverse(u64::from(p.width) * u64::from(p.height)),
                std::cmp::Reverse(p.size),
                p.mtime,
            )
        });
        let best = all[pics[0]].phash;
        let mut photos = Vec::with_capacity(pics.len());
        for (k, &i) in pics.iter().enumerate() {
            let p = &all[i];
            let rel = resolver.child(p.parent_id, &p.name)?;
            let loc = locator.locate(p.volume_id, &rel);
            photos.push(SimilarPhoto {
                entry_id: p.entry_id,
                path: loc.path,
                volume: volumes.get(&p.volume_id).cloned().unwrap_or_default(),
                online: loc.online,
                remote: loc.remote,
                size: p.size as u64,
                mtime: p.mtime,
                width: p.width,
                height: p.height,
                distance: (p.phash ^ best).count_ones(),
                copies: copies.get(&i).copied().unwrap_or(0),
                best: k == 0,
            });
        }
        let reclaimable = photos.iter().skip(1).map(|p| p.size).sum();
        out.push(SimilarGroup {
            photos,
            reclaimable,
        });
    }
    out.sort_by_key(|g| std::cmp::Reverse(g.reclaimable));
    out.truncate(limit);
    Ok(SimilarReport {
        fingerprinted,
        undecodable,
        distance,
        groups: out,
    })
}

/// Clusters (indices into `hashes`, at least two each) of fingerprints
/// within `distance` bits of another member.
///
/// Multi-index hashing: with `distance` <= 7, two fingerprints that close
/// share at least one of their 8 bytes (pigeonhole), so only fingerprints in
/// the same byte bucket are compared.
pub fn cluster(hashes: &[u64], distance: u32) -> Vec<Vec<usize>> {
    let distance = distance.min(MAX_DISTANCE);
    let mut uf = UnionFind::new(hashes.len());
    for block in 0..8 {
        let mut buckets: HashMap<u8, Vec<usize>> = HashMap::new();
        for (i, h) in hashes.iter().enumerate() {
            buckets.entry((h >> (block * 8)) as u8).or_default().push(i);
        }
        for members in buckets.values() {
            for (k, &a) in members.iter().enumerate() {
                for &b in &members[k + 1..] {
                    if (hashes[a] ^ hashes[b]).count_ones() <= distance {
                        uf.union(a, b);
                    }
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..hashes.len() {
        groups.entry(uf.find(i)).or_default().push(i);
    }
    groups.into_values().filter(|g| g.len() > 1).collect()
}

struct UnionFind(Vec<usize>);

impl UnionFind {
    fn new(n: usize) -> Self {
        Self((0..n).collect())
    }
    fn find(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[a.max(b)] = a.min(b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(w: u32, h: u32) -> DynamicImage {
        // A smooth gradient with a few shapes: photo-like low frequencies.
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, y| {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let disc = ((fx - 0.3).powi(2) + (fy - 0.6).powi(2)) < 0.04;
            let bar = (0.6..0.8).contains(&fx) && fy < 0.5;
            let v = (fx * 120.0 + fy * 60.0) as u8;
            if disc {
                image::Rgb([230, 40, 40])
            } else if bar {
                image::Rgb([20, 20, 120])
            } else {
                image::Rgb([v, v / 2 + 40, 200 - v / 2])
            }
        }))
    }

    #[test]
    fn heif_without_any_tool() {
        let at = |n: &str| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/data")
                .join(n)
        };
        let (img, w, h) = load_heif(&at("photo.heic"), 64).unwrap();
        assert_eq!((w, h), (320, 240));
        assert!(img.width() >= 64 && img.width() < 200, "{}", img.width());
        let (a, b) = (
            fingerprint(&at("photo.heic")).unwrap(),
            fingerprint(&at("photo.png")).unwrap(),
        );
        let bits = (a.phash.unwrap() ^ b.phash.unwrap()).count_ones();
        assert!(bits <= 4, "{bits}");
        // Cut short or altered anywhere: an answer, never a panic.
        let tmp = tempfile::tempdir().unwrap();
        let data = std::fs::read(at("photo.heic")).unwrap();
        for i in 0..200 {
            let p = tmp.path().join("x.heic");
            let mut d = data.clone();
            let at = i * d.len() / 200;
            if i % 2 == 0 {
                d.truncate(at);
            } else {
                d[at] ^= 0xFF;
            }
            std::fs::write(&p, d).unwrap();
            let _ = load_heif(&p, 64);
        }
    }

    #[test]
    fn agents_fingerprint_their_own_pictures() {
        use crate::scan::{self, ScanOptions, ScanProgress};
        let dir = tempfile::tempdir().unwrap();
        let pic = dir.path().join("a.jpg");
        photo(800, 600).save(&pic).unwrap();
        let mut idx = Index::open_in_memory().unwrap();
        scan::scan(
            &mut idx,
            dir.path(),
            &ScanOptions::default(),
            &ScanProgress::default(),
        )
        .unwrap();
        let id: i64 = idx
            .conn
            .query_row("SELECT id FROM entries WHERE kind = 0", [], |r| r.get(0))
            .unwrap();
        let got = pictures_of(&idx, &[id, 999_999], 0).unwrap();
        let mine = got.iter().find(|p| p.remote_id == id).unwrap();
        let fp = mine.fingerprint.unwrap();
        assert_eq!((fp.width, fp.height), (800, 600));
        assert!(fp.phash.is_some());
        assert!(
            got.iter()
                .any(|p| p.remote_id == 999_999 && p.error.is_some())
        );
        let thumb = pictures_of(&idx, &[id], 100).unwrap();
        assert!(thumb[0].thumbnail.as_ref().is_some_and(|t| !t.is_empty()));
        // Changed since indexed: refused.
        photo(400, 300).save(&pic).unwrap();
        let got = pictures_of(&idx, &[id], 0).unwrap();
        assert!(got[0].error.is_some() && got[0].fingerprint.is_none());
    }

    #[test]
    fn raw_files_through_their_preview() {
        let dir = tempfile::tempdir().unwrap();
        let big = photo(1600, 1200);
        let jpg = dir.path().join("p.jpg");
        big.save(&jpg).unwrap();
        let preview = std::fs::read(&jpg).unwrap();
        // A small thumbnail first, then the full preview, after a TIFF
        // header whose first directory says "rotate 90° clockwise".
        let mut thumb = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut thumb)
            .encode_image(&big.resize(160, 120, FilterType::Triangle).to_rgb8())
            .unwrap();
        let mut raw = b"II*\0".to_vec();
        raw.extend(8u32.to_le_bytes());
        raw.extend(1u16.to_le_bytes());
        raw.extend(0x0112u16.to_le_bytes());
        raw.extend(3u16.to_le_bytes());
        raw.extend(1u32.to_le_bytes());
        raw.extend(6u16.to_le_bytes());
        raw.extend([0, 0]);
        raw.extend(0u32.to_le_bytes());
        raw.extend(vec![0x55; 4096]); // raw sensor data
        raw.extend(&thumb);
        raw.extend(vec![0x55; 4096]);
        raw.extend(&preview);
        let nef = dir.path().join("p.NEF");
        std::fs::write(&nef, &raw).unwrap();

        let f = fingerprint(&nef).unwrap();
        assert_eq!(
            (f.width, f.height),
            (1200, 1600),
            "the camera's orientation"
        );
        // The same picture as the JPEG, turned.
        let turned = dir.path().join("turned.jpg");
        big.rotate90().save(&turned).unwrap();
        let g = fingerprint(&turned).unwrap();
        assert!((f.phash.unwrap() ^ g.phash.unwrap()).count_ones() <= DEFAULT_DISTANCE);
        assert!(thumbnail(&nef, 200).is_some());
    }

    #[test]
    fn similar_pictures_have_close_fingerprints() {
        let dir = tempfile::tempdir().unwrap();
        let big = photo(1600, 1200);
        let orig = dir.path().join("orig.jpg");
        big.save(&orig).unwrap();
        // Resized and recompressed.
        let small = dir.path().join("small.jpg");
        let mut out = std::fs::File::create(&small).unwrap();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 40)
            .encode_image(&big.resize(400, 300, FilterType::Lanczos3).to_rgb8())
            .unwrap();
        // Lossless PNG, half size.
        let png = dir.path().join("half.png");
        big.resize(800, 600, FilterType::Triangle)
            .save(&png)
            .unwrap();
        // A different picture.
        let other = dir.path().join("other.png");
        photo(1600, 1200).fliph().save(&other).unwrap();

        let fp = |p: &Path| fingerprint(p).unwrap();
        let (a, b, c, d) = (fp(&orig), fp(&small), fp(&png), fp(&other));
        assert_eq!((a.width, a.height), (1600, 1200));
        assert_eq!((b.width, b.height), (400, 300));
        let dist =
            |x: Fingerprint, y: Fingerprint| (x.phash.unwrap() ^ y.phash.unwrap()).count_ones();
        assert!(dist(a, b) <= 4, "{}", dist(a, b));
        assert!(dist(a, c) <= 4, "{}", dist(a, c));
        assert!(dist(a, d) > 12, "{}", dist(a, d));

        let thumb = thumbnail(&orig, 256).unwrap();
        let t = image::load_from_memory(&thumb).unwrap();
        assert_eq!(t.dimensions(), (256, 192));
    }

    #[test]
    fn copies_share_one_fingerprint() {
        use crate::scan::{self, ScanOptions, ScanProgress};
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n);
        photo(800, 600).save(at("a.jpg")).unwrap();
        std::fs::copy(at("a.jpg"), at("b.jpg")).unwrap();
        // Two copies of something that is not a picture.
        for n in ["x.jpg", "y.jpg"] {
            std::fs::write(at(n), vec![7u8; 20_000]).unwrap();
        }
        let mut idx = Index::open_in_memory().unwrap();
        let (o, p) = (ScanOptions::default(), ScanProgress::default());
        scan::scan(&mut idx, dir.path(), &o, &p).unwrap();
        idx.conn
            .execute(
                "UPDATE entries SET full_h = CAST(size AS BLOB) WHERE kind = 0",
                [],
            )
            .unwrap();
        // The same pictures on another machine, and one only there.
        idx.conn
            .execute_batch(
                "INSERT OR IGNORE INTO nodes (id, device_id, name) VALUES (1, 'x', 'x');
                 INSERT INTO volumes (id, node_id, fs_uuid, remote_id) VALUES (90, 1, 'nas', 1);
                 INSERT INTO entries (id, volume_id, name, kind, size, mtime, changed_rev)
                   VALUES (900, 90, x'', 1, 0, 0, 0);
                 INSERT INTO entries (id, parent_id, volume_id, name, kind, size, mtime, full_h, changed_rev, remote_id)
                   SELECT id + 1000, 900, 90, name, 0, size, mtime, full_h, 0, id FROM entries WHERE kind = 0;
                 INSERT INTO entries (id, parent_id, volume_id, name, kind, size, mtime, full_h, changed_rev, remote_id)
                   VALUES (3000, 900, 90, CAST('z.jpg' AS BLOB), 0, 30000, 5, x'0102', 0, 99999);",
            )
            .unwrap();
        let (mut local, mut remote) = (pending(&idx).unwrap(), pending_remote(&idx).unwrap());
        assert_eq!((local.len(), remote.len()), (4, 5));
        unique(&mut local, &mut remote);
        assert_eq!((local.len(), remote.len()), (2, 1));
        assert_eq!(remote[0].entry_id, 3000);
        // Two read, then the copy of the one that cannot be.
        assert_eq!(compute(&mut idx, &Progress::default()).unwrap(), 3);
        let same: i64 = idx
            .conn
            .query_row(
                "SELECT count(*) FROM phashes p JOIN entries e ON e.id = p.entry_id
                 WHERE p.width = 800 AND CAST(e.name AS TEXT) IN ('a.jpg', 'b.jpg')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(same, 4, "here and on the other machine");
        // What this machine cannot read, the other is asked.
        assert!(pending(&idx).unwrap().is_empty());
        assert_eq!(pending_remote(&idx).unwrap().len(), 3);
    }

    #[test]
    fn flat_pictures_have_no_fingerprint() {
        let img =
            DynamicImage::ImageRgb8(image::RgbImage::from_pixel(100, 100, image::Rgb([9, 9, 9])));
        assert_eq!(phash(&img), None);
    }

    #[test]
    fn clusters_by_hamming_distance() {
        let a = 0x0123_4567_89ab_cdefu64;
        let b = a ^ 0b111; // 3 bits away
        let c = b ^ (0b1111 << 40); // 4 more: chained to a through b
        let far = !a;
        let mut g = cluster(&[a, far, b, c], 4);
        assert_eq!(g.len(), 1);
        g[0].sort();
        assert_eq!(g[0], vec![0, 2, 3]);
        assert!(cluster(&[a, far], 7).is_empty());
    }
}
