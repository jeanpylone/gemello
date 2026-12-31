//! Copies that share their data on disk without being hard links: clones
//! (`cp --reflink`, Finder), snapshots, deduplicated files.
//!
//! `entries.place` tells where the data of a file lies: two files of a
//! volume with the same place take the room of one. 0: data of its own,
//! NULL: not looked at (or not knowable: ZFS and Windows do not tell).

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use rusqlite::{OptionalExtension, params};

use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::settings;

/// Reading places stops there: the rest waits for the next analysis.
const BUDGET: Duration = Duration::from_secs(120);
/// Places of all duplicates are read again after that: deduplication tools
/// and defragmentation change them without a trace.
const AGAIN_SECS: i64 = 7 * 86400;
/// Setting: when that was last done.
const READ_AT: &str = "places_read";
/// Smaller files are often stored with the file system's own records.
const MIN_SIZE: i64 = 4096;

/// File systems where files can share data, and tell so. The name is not
/// known on macOS: those that cannot answer with an error.
pub fn shares(fs_type: &str) -> bool {
    cfg!(target_os = "macos") || matches!(fs_type, "btrfs" | "xfs" | "bcachefs" | "ocfs2")
}

/// Reads the places of duplicates that lack one. Returns whether any
/// changed: the analysis is then to be done again.
pub(crate) fn refresh(index: &Index) -> Result<bool, IndexError> {
    let volumes: Vec<i64> = index
        .conn
        .prepare("SELECT id, fs_type FROM volumes WHERE id IN (SELECT volume_id FROM entries WHERE parent_id IS NULL AND remote_id IS NULL)")?
        .query_map([], |r| Ok((r.get(0)?, r.get::<_, Option<String>>(1)?)))?
        .filter_map(|r| match r {
            Ok((id, fs)) => fs.is_some_and(|f| shares(&f)).then_some(Ok(id)),
            Err(e) => Some(Err(e)),
        })
        .collect::<Result<_, _>>()?;
    if volumes.is_empty() {
        return Ok(false);
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let again = settings::get::<i64>(index, READ_AT)?.is_none_or(|t| now - t > AGAIN_SECS);

    let started = Instant::now();
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut changed = Vec::new();
    'volumes: for volume in volumes {
        // Largest first. Two copies at least on the volume, one not looked at.
        let groups: Vec<Vec<u8>> = index
            .conn
            .prepare_cached(
                "SELECT g.full_h FROM (
                   SELECT full_h, size FROM dup_groups WHERE size >= ?2
                   UNION
                   SELECT full_h, size FROM entries WHERE ?3 AND place > 0 AND full_h IS NOT NULL
                 ) g JOIN entries e ON e.full_h = g.full_h
                 WHERE e.volume_id = ?1 AND e.kind = 0
                 GROUP BY g.full_h
                 HAVING count(*) > 1 AND (?3 OR sum(e.place IS NULL) > 0)
                 ORDER BY max(g.size) DESC",
            )?
            .query_map(params![volume, MIN_SIZE, again], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut copies = index.conn.prepare_cached(
            "SELECT id, parent_id, name, place FROM entries
             WHERE full_h = ?1 AND volume_id = ?2 AND kind = 0 AND parent_id IS NOT NULL",
        )?;
        for full in groups {
            let rows: Vec<(i64, i64, Vec<u8>, Option<i64>)> = copies
                .query_map(params![full, volume], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })?
                .collect::<Result<_, _>>()?;
            for (id, parent, name, before) in rows {
                if started.elapsed() > BUDGET {
                    break 'volumes;
                }
                let rel = resolver.child(parent, &name)?;
                let Some(path) = locator.resolve(volume, &rel) else {
                    continue 'volumes;
                };
                // Unreadable: not asked for again before long.
                let place = place(&path).unwrap_or(Some(0));
                if let Some(p) = place
                    && before != place
                {
                    changed.push((id, p));
                }
            }
        }
    }
    if again {
        settings::set(index, READ_AT, &now)?;
    }
    if changed.is_empty() {
        return Ok(false);
    }
    let mut shared = false;
    let tx = index.conn.unchecked_transaction()?;
    {
        let mut before = tx.prepare_cached("SELECT place FROM entries WHERE id = ?1")?;
        let mut set = tx.prepare_cached("UPDATE entries SET place = ?2 WHERE id = ?1")?;
        for (id, place) in changed {
            let was: Option<Option<i64>> = before.query_row([id], |r| r.get(0)).optional()?;
            // From unknown to its own: nothing new.
            shared |= was.is_some_and(|w| w.unwrap_or(0) != place);
            set.execute(params![id, place])?;
        }
    }
    tx.commit()?;
    Ok(shared)
}

/// Where the data of a file lies: a number that files sharing all their data
/// have in common, 0 if it has some of its own, `None` if not known yet
/// (just written).
#[cfg(target_os = "linux")]
pub fn place(path: &Path) -> io::Result<Option<i64>> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;

    /// `struct fiemap_extent` of linux/fiemap.h.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Extent {
        logical: u64,
        physical: u64,
        length: u64,
        reserved64: [u64; 2],
        flags: u32,
        reserved: [u32; 3],
    }
    const COUNT: usize = 256;
    /// `struct fiemap`, with room for the answer.
    #[repr(C)]
    struct Map {
        start: u64,
        length: u64,
        flags: u32,
        mapped: u32,
        count: u32,
        reserved: u32,
        extents: [Extent; COUNT],
    }
    const FS_IOC_FIEMAP: u32 = 0xC020_660B;
    const LAST: u32 = 0x1;
    const UNKNOWN: u32 = 0x2;
    const DELALLOC: u32 = 0x4;
    const ENCODED: u32 = 0x8;
    const SHARED: u32 = 0x2000;

    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let mut hash = blake3::Hasher::new();
    // The run being built: file systems cut the same data differently.
    let mut run: Option<Extent> = None;
    let mut add = |e: &Extent| {
        for n in [e.logical, e.physical, e.length] {
            hash.update(&n.to_le_bytes());
        }
    };
    let mut start = 0;
    loop {
        let mut map = Map {
            start,
            length: u64::MAX - start,
            flags: 0,
            mapped: 0,
            count: COUNT as u32,
            reserved: 0,
            extents: [Extent::default(); COUNT],
        };
        // SAFETY: `map` is laid out as the kernel expects, with room for the
        // `count` extents it announces, and outlives the call.
        let r = unsafe { libc::ioctl(f.as_raw_fd(), FS_IOC_FIEMAP as _, &raw mut map) };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
        let found = &map.extents[..(map.mapped as usize).min(COUNT)];
        for e in found {
            if e.flags & (UNKNOWN | DELALLOC) != 0 {
                return Ok(None);
            }
            if e.flags & SHARED == 0 {
                return Ok(Some(0));
            }
            match &mut run {
                Some(p)
                    if (p.flags | e.flags) & ENCODED == 0
                        && p.logical + p.length == e.logical
                        && p.physical + p.length == e.physical =>
                {
                    p.length += e.length;
                }
                _ => {
                    if let Some(p) = run.replace(*e) {
                        add(&p);
                    }
                }
            }
        }
        match found.last() {
            Some(e) if e.flags & LAST == 0 && e.length > 0 => start = e.logical + e.length,
            _ => break,
        }
    }
    let Some(last) = run else {
        return Ok(Some(0));
    };
    add(&last);
    let mut n = [0; 8];
    n.copy_from_slice(&hash.finalize().as_bytes()[..8]);
    Ok(Some((i64::from_le_bytes(n) & i64::MAX) | 1))
}

/// On APFS, clones have the same number until one is modified.
#[cfg(target_os = "macos")]
pub fn place(path: &Path) -> io::Result<Option<i64>> {
    use std::os::unix::ffi::OsStrExt;

    let path = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: plain data, filled below.
    let mut list: libc::attrlist = unsafe { std::mem::zeroed() };
    list.bitmapcount = 5; // ATTR_BIT_MAP_COUNT
    list.forkattr = libc::ATTR_CMNEXT_CLONEID;
    // Its length on 4 bytes, then the number.
    let mut out = [0u8; 16];
    // SAFETY: `path` ends with a zero; the call writes at most `out.len()`.
    let r = unsafe {
        libc::getattrlist(
            path.as_ptr(),
            (&raw mut list).cast(),
            out.as_mut_ptr().cast(),
            out.len(),
            libc::FSOPT_NOFOLLOW | libc::FSOPT_ATTR_CMN_EXTENDED,
        )
    };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut n = [0; 8];
    n.copy_from_slice(&out[4..12]);
    Ok(Some(i64::from_le_bytes(n) & i64::MAX))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn place(_: &Path) -> io::Result<Option<i64>> {
    Err(io::ErrorKind::Unsupported.into())
}
