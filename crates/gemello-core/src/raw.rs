//! Camera raw files (NEF, CR2, ARW, DNG…) are TIFF files: the pictures they
//! carry are found from their directories, without reading the 30 MB around.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use image::metadata::Orientation;

use crate::jpeg8;

/// A JPEG inside a raw file.
#[derive(Debug, Clone)]
struct Preview {
    at: u64,
    len: u64,
    width: u32,
    height: u32,
}

/// The picture to read, and the size of the largest one.
pub(crate) struct Chosen {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub orientation: Option<Orientation>,
}

struct Tiff {
    file: File,
    len: u64,
    le: bool,
}

/// Directories looked at, and entries of each.
const DIRS: usize = 32;
const ENTRIES: usize = 512;

impl Tiff {
    fn read(&mut self, at: u64, len: u64) -> Option<Vec<u8>> {
        if at.checked_add(len)? > self.len {
            return None;
        }
        self.file.seek(SeekFrom::Start(at)).ok()?;
        let mut b = vec![0; usize::try_from(len).ok()?];
        self.file.read_exact(&mut b).ok()?;
        Some(b)
    }
    fn u16(&self, b: &[u8]) -> Option<u16> {
        let b = b.get(..2)?.try_into().ok()?;
        Some(if self.le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    }
    fn u32(&self, b: &[u8]) -> Option<u32> {
        let b = b.get(..4)?.try_into().ok()?;
        Some(if self.le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }
    /// The numbers of a directory entry (12 bytes), 64 at most.
    fn numbers(&mut self, e: &[u8]) -> Option<Vec<u32>> {
        let kind = self.u16(&e[2..])?;
        let n = self.u32(&e[4..])?.min(64);
        let size = match kind {
            3 => 2,
            4 | 13 => 4,
            _ => return None,
        };
        let data = if n * size <= 4 {
            e[8..12].to_vec()
        } else {
            let at = u64::from(self.u32(&e[8..])?);
            self.read(at, u64::from(n * size))?
        };
        data.chunks_exact(size as usize)
            .take(n as usize)
            .map(|b| {
                if size == 2 {
                    self.u16(b).map(u32::from)
                } else {
                    self.u32(b)
                }
            })
            .collect()
    }
}

/// The smallest picture good enough for `min` pixels on the short side.
pub(crate) fn preview(file: File, min: u32) -> Option<Chosen> {
    let len = file.metadata().ok()?.len();
    let mut t = Tiff {
        file,
        len,
        le: true,
    };
    let start = t.read(0, 8)?;
    t.le = match &start[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let mut todo = vec![t.u32(&start[4..])?];
    let mut seen = Vec::new();
    let mut orientation = None;
    let mut found: Vec<Preview> = Vec::new();
    while let Some(at) = todo.pop() {
        if at == 0 || seen.contains(&at) || seen.len() >= DIRS {
            continue;
        }
        seen.push(at);
        let Some(n) = t.read(at.into(), 2).and_then(|b| t.u16(&b)) else {
            continue;
        };
        let n = usize::from(n).min(ENTRIES);
        let Some(dir) = t.read(u64::from(at) + 2, n as u64 * 12 + 4) else {
            continue;
        };
        let (mut thumb, mut strip) = ([0u32; 2], [0u32; 2]);
        let mut parts = 0;
        for e in dir[..n * 12].as_chunks::<12>().0 {
            let tag = t.u16(e)?;
            if !matches!(tag, 0x0111 | 0x0112 | 0x0117 | 0x014A | 0x0201 | 0x0202) {
                continue;
            }
            let Some(v) = t.numbers(e) else { continue };
            let one = v.first().copied().unwrap_or(0);
            match tag {
                0x0112 if seen.len() == 1 => {
                    orientation = Orientation::from_exif(one as u8)
                        .filter(|o| *o != Orientation::NoTransforms);
                }
                0x0111 => (strip[0], parts) = (one, v.len()),
                0x0117 => strip[1] = one,
                0x0201 => thumb[0] = one,
                0x0202 => thumb[1] = one,
                0x014A => todo.extend(v),
                _ => {}
            }
        }
        todo.extend(t.u32(&dir[n * 12..]));
        if parts != 1 {
            strip = [0; 2];
        }
        for [at, len] in [thumb, strip] {
            let (at, len) = (u64::from(at), u64::from(len));
            if at == 0 || len < 128 {
                continue;
            }
            // Its size comes early, but after its own metadata.
            let head = t
                .read(at, len.min(1 << 16))
                .and_then(|b| jpeg8::head(&b))
                .filter(|h| h.simple);
            if let Some(h) = head {
                found.push(Preview {
                    at,
                    len,
                    width: h.width,
                    height: h.height,
                });
            }
        }
    }
    let short = |p: &Preview| p.width.min(p.height);
    let best = found.iter().max_by_key(|p| short(p))?.clone();
    // The real one is elsewhere (in the notes of the maker).
    if short(&best) < 1000 {
        return None;
    }
    // The same picture: a thumbnail may have black bands.
    let shape = |p: &Preview| f64::from(p.width) / f64::from(p.height.max(1));
    let pick = found
        .iter()
        .filter(|p| short(p) >= min && (shape(p) / shape(&best) - 1.0).abs() < 0.02)
        .min_by_key(|p| short(p))
        .unwrap_or(&best)
        .clone();
    Some(Chosen {
        jpeg: t.read(pick.at, pick.len)?,
        width: best.width,
        height: best.height,
        orientation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, 90])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        out.into_inner()
    }

    /// A little-endian raw file: a directory, one under it, `pictures`
    /// (the first one in the first directory) and 3 MB of sensor data.
    fn raw(pictures: [&[u8]; 2]) -> Vec<u8> {
        let entry = |tag: u16, v: u32| {
            let mut e = Vec::new();
            e.extend(tag.to_le_bytes());
            e.extend(4u16.to_le_bytes());
            e.extend(1u32.to_le_bytes());
            e.extend(v.to_le_bytes());
            e
        };
        let (first, second) = (8u32, 8 + 2 + 4 * 12 + 4);
        let data = second + 2 + 2 * 12 + 4;
        let after = data + pictures[0].len() as u32;
        let mut f = b"II*\0".to_vec();
        f.extend(first.to_le_bytes());
        f.extend(4u16.to_le_bytes());
        f.extend(entry(0x0112, 6));
        f.extend(entry(0x014A, second));
        f.extend(entry(0x0201, data));
        f.extend(entry(0x0202, pictures[0].len() as u32));
        f.extend(0u32.to_le_bytes());
        f.extend(2u16.to_le_bytes());
        f.extend(entry(0x0201, after));
        f.extend(entry(0x0202, pictures[1].len() as u32));
        // Back to the first one: a loop.
        f.extend(first.to_le_bytes());
        f.extend(pictures[0]);
        f.extend(pictures[1]);
        f.resize(f.len() + 3_000_000, 0x55);
        f
    }

    #[test]
    fn the_smallest_picture_good_enough() {
        let (small, large) = (jpeg(600, 400), jpeg(1500, 1000));
        let path = std::env::temp_dir().join(format!("gemello-raw-{}.nef", std::process::id()));
        std::fs::write(&path, raw([&small, &large])).unwrap();
        let open = || File::open(&path).unwrap();
        for (min, jpeg) in [(64, &small), (400, &small), (401, &large)] {
            let p = preview(open(), min).unwrap();
            assert!(p.jpeg == *jpeg, "{min}");
            assert_eq!((p.width, p.height), (1500, 1000));
            assert_eq!(p.orientation, Some(Orientation::Rotate90));
        }
        // Turned as the file says, its size too.
        let found = crate::similar::fingerprint(&path).unwrap();
        assert_eq!((found.width, found.height), (1000, 1500));

        // Black bands: not the same picture.
        std::fs::write(&path, raw([&jpeg(640, 480), &large])).unwrap();
        assert!(preview(open(), 64).unwrap().jpeg == large);
        // Only a thumbnail there, or cut short: the whole file is looked at.
        std::fs::write(&path, raw([&small, &small])).unwrap();
        assert!(preview(open(), 64).is_none());
        std::fs::write(&path, &raw([&small, &large])[..100]).unwrap();
        assert!(preview(open(), 64).is_none());
        std::fs::remove_file(&path).unwrap();
    }
}
