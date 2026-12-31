//! Content digests (SPEC F3).

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// Bytes read at each end of a file for the partial digest.
pub const PARTIAL_BLOCK: u64 = 64 * 1024;

pub type Partial = [u8; 16];
pub type Full = [u8; 32];

/// Files up to this size are read whole at the partial stage: their partial
/// digest is a prefix of their full digest, which is stored at once.
pub const SMALL_FILE: u64 = 2 * PARTIAL_BLOCK;

/// BLAKE3 over the size and the first and last [`PARTIAL_BLOCK`] bytes,
/// truncated to 128 bits. Only meaningful between files of the same size.
pub fn partial(path: &Path, size: u64) -> io::Result<Partial> {
    let mut f = File::open(path)?;
    let mut h = blake3::Hasher::new();
    h.update(&size.to_le_bytes());
    let mut buf = vec![0u8; PARTIAL_BLOCK as usize];
    let n = read_up_to(&mut f, &mut buf)?;
    h.update(&buf[..n]);
    f.seek(SeekFrom::Start(size - PARTIAL_BLOCK))?;
    let n = read_up_to(&mut f, &mut buf)?;
    h.update(&buf[..n]);
    Ok(truncate(h.finalize().as_bytes()))
}

/// BLAKE3-256 of the whole file, read sequentially in 1 MiB blocks.
pub fn full(path: &Path) -> io::Result<Full> {
    let mut f = File::open(path)?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(*h.finalize().as_bytes())
}

/// Like [`full`], calling `each` with the size of every block read; stops
/// (`Ok(None)`) when it returns false (throttling, pausing).
pub fn full_with(path: &Path, each: &mut dyn FnMut(usize) -> bool) -> io::Result<Option<Full>> {
    let mut f = File::open(path)?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        if !each(n) {
            return Ok(None);
        }
    }
    Ok(Some(*h.finalize().as_bytes()))
}

/// [`partial`] of a file that comes by pieces.
pub struct Ends {
    hasher: blake3::Hasher,
    size: u64,
}

impl Ends {
    pub fn new(size: u64) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(&size.to_le_bytes());
        Self { hasher, size }
    }

    /// The next bytes of the first block, then of the last one.
    pub fn add(&mut self, data: &[u8]) {
        self.hasher.update(data);
    }

    /// Bytes of the whole file, found at `at`: keeps those of the ends.
    pub fn add_at(&mut self, at: u64, data: &[u8]) {
        let end = at + data.len() as u64;
        let last = self.size.saturating_sub(PARTIAL_BLOCK).max(PARTIAL_BLOCK);
        for (from, to) in [(0, PARTIAL_BLOCK), (last, self.size)] {
            let (a, b) = (from.max(at), to.min(end));
            if a < b {
                self.hasher
                    .update(&data[(a - at) as usize..(b - at) as usize]);
            }
        }
    }

    pub fn finish(&self) -> Partial {
        truncate(self.hasher.finalize().as_bytes())
    }
}

pub fn truncate(full: &Full) -> Partial {
    full[..16].try_into().expect("16 bytes")
}

fn read_up_to(f: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_ignores_the_middle() {
        let dir = tempfile::tempdir().unwrap();
        let size = 3 * PARTIAL_BLOCK as usize;
        let a = vec![7u8; size];
        let mut b = a.clone();
        b[size / 2] = 8; // differs only in the middle
        std::fs::write(dir.path().join("a"), &a).unwrap();
        std::fs::write(dir.path().join("b"), &b).unwrap();
        let pa = partial(&dir.path().join("a"), size as u64).unwrap();
        let pb = partial(&dir.path().join("b"), size as u64).unwrap();
        assert_eq!(pa, pb);
        let mut ends = Ends::new(size as u64);
        for (i, c) in a.chunks(70_001).enumerate() {
            ends.add_at(i as u64 * 70_001, c);
        }
        assert_eq!(ends.finish(), pa);
        assert_ne!(
            full(&dir.path().join("a")).unwrap(),
            full(&dir.path().join("b")).unwrap()
        );
        assert_eq!(
            full(&dir.path().join("a")).unwrap(),
            *blake3::hash(&a).as_bytes()
        );
    }
}
