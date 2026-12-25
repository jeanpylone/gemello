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
use rusqlite::params;
use serde::Serialize;

use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};

/// Extensions of the pictures that get a fingerprint.
pub const EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff"];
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
        .map(|e| format!("lower(CAST(e.name AS TEXT)) LIKE '%.{e}'"))
        .collect::<Vec<_>>()
        .join(" OR ")
}

/// Local, reachable pictures without an up-to-date fingerprint. Also forgets
/// fingerprints of pictures that changed.
pub fn pending(index: &Index) -> Result<Vec<Job>, IndexError> {
    index.conn.execute(
        "DELETE FROM phashes WHERE entry_id IN (
           SELECT p.entry_id FROM phashes p JOIN entries e ON e.id = p.entry_id
           WHERE e.size != p.size OR e.mtime != p.mtime)",
        [],
    )?;
    let sql = format!(
        "SELECT e.id, e.volume_id, e.parent_id, e.name, e.size, e.mtime FROM entries e
         LEFT JOIN phashes p ON p.entry_id = e.id
         WHERE e.kind = 0 AND p.entry_id IS NULL AND e.size BETWEEN ?1 AND ?2 AND ({})",
        ext_filter()
    );
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut stmt = index.conn.prepare(&sql)?;
    let rows: Vec<(i64, i64, i64, Vec<u8>, i64, i64)> = stmt
        .query_map(params![MIN_SIZE, MAX_SIZE], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut jobs = Vec::with_capacity(rows.len());
    for (id, vol, parent, name, size, mtime) in rows {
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
            });
        }
    }
    Ok(jobs)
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
    let jobs = pending(index)?;
    progress.total.store(jobs.len() as u64, Ordering::Relaxed);
    for chunk in jobs.chunks(256) {
        let results = fingerprint_all(chunk, progress);
        store(index, &results)?;
    }
    Ok(jobs.len())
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
    let mut d = jpeg_decoder::Decoder::new(reader);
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
