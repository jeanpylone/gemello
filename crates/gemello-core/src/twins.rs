//! Directory digests and twin folders (SPEC F4).
//!
//! Two digests per directory, computed bottom-up in one pass:
//!
//! - **content**: an order-independent multiset hash of the identities of all
//!   files in the subtree (lane-wise wrapping sum of their digests). Equal for
//!   folders holding the same files, whatever their names and layout.
//! - **strict**: the same over the children (name, kind, identity /
//!   sub-directory strict digest). Equal for exact copies.
//!
//! A file's identity is its full digest. Files never hashed by the funnel had
//! no candidate twin anywhere, so they get a unique identity: they can never
//! make two folders look alike.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::dupes::{self, HashOptions, HashProgress, HashReport, RemoteHasher, is_junk};
use crate::index::{Index, IndexError, Kind};
use crate::paths::{PathResolver, VolumeLocator};
use crate::settings::{self, IGNORED_STATS, IgnoredStats};
use crate::util::now_secs;

type Digest = [u8; 32];

#[derive(Debug, Clone, Default, Serialize)]
pub struct AnalyzeReport {
    pub dirs: u64,
    pub files: u64,
    pub elapsed_ms: u64,
}

struct Dir {
    id: i64,
    parent: Option<usize>,
    name: Vec<u8>,
    /// Sum of the hashes of the directory's own files (name and identity).
    listing: [u64; 4],
    content: [u64; 4],
    bytes: u64,
    files: u64,
    dup_bytes: u64,
    /// Bytes of files with other hard links: removing this folder does not
    /// free them (timeshift-like snapshots share most of their files).
    linked_bytes: u64,
    /// Bytes met again through another hard link in the folder.
    shared_bytes: u64,
    /// The same, in `dup_bytes`.
    dup_shared: u64,
    /// Bytes of files all the hard links of which are in the folder.
    whole_bytes: u64,
    /// Left out by the settings (an ignored pattern): with all its content.
    ignored: bool,
    strict: Digest,
}

impl Dir {
    fn dup_on_disk(&self) -> u64 {
        self.dup_bytes.saturating_sub(self.dup_shared)
    }

    /// Bytes on disk that removing the folder does not free.
    fn held_bytes(&self) -> u64 {
        self.linked_bytes
            .saturating_sub(self.shared_bytes)
            .saturating_sub(self.whole_bytes)
    }
}

/// A file that has other hard links, or may have clones.
struct Link {
    phys: u64,
    size: u64,
    dir: u32,
    nlink: u32,
    /// Known by its place (see [`crate::extents`]).
    clone: bool,
}

/// Where folders are in the tree, to find what two of them have in common.
struct Places {
    /// Rank of each folder, going down each branch in turn.
    at: Vec<u32>,
    depth: Vec<u32>,
}

impl Places {
    /// `order`: top-down.
    fn new(dirs: &[Dir], order: &[usize], children: &[Vec<usize>]) -> Self {
        let mut below = vec![1u32; dirs.len()];
        let mut depth = vec![0u32; dirs.len()];
        for &i in order.iter().rev() {
            if let Some(p) = dirs[i].parent {
                below[p] += below[i];
            }
        }
        let mut at = vec![0u32; dirs.len()];
        let mut next = 0;
        for &i in order {
            if dirs[i].parent.is_none() {
                at[i] = next;
                next += below[i];
            }
            let mut k = at[i] + 1;
            for &c in &children[i] {
                at[c] = k;
                k += below[c];
                depth[c] = depth[i] + 1;
            }
        }
        Self { at, depth }
    }

    /// The deepest folder holding both (one may be the other).
    fn common(&self, dirs: &[Dir], a: u32, b: u32) -> Option<usize> {
        let (mut a, mut b) = (a as usize, b as usize);
        while a != b {
            if self.depth[a] >= self.depth[b] {
                a = dirs[a].parent?;
            } else {
                b = dirs[b].parent?;
            }
        }
        Some(a)
    }
}

/// Bytes removing folder `id` frees: data also linked from elsewhere stays.
pub(crate) fn freed(index: &Index, id: i64) -> Result<u64, IndexError> {
    Ok(index
        .conn
        .prepare_cached(
            "SELECT total_bytes - shared_bytes - held_bytes FROM dir_digests WHERE entry_id = ?1",
        )?
        .query_row([id], |r| r.get::<_, i64>(0))
        .optional()?
        .unwrap_or(0)
        .max(0) as u64)
}

/// Fills `dup_groups` when migrating to schema v4.
pub(crate) const DUP_GROUPS_SQL_V4: &str = "DELETE FROM dup_groups;
     INSERT INTO dup_groups (full_h, size, phys, reclaim)
       SELECT full_h, size, phys, size * (phys - 1) FROM (
         SELECT full_h, max(size) AS size,
                count(DISTINCT volume_id || ':' || coalesce(dev, '') || ':' || coalesce(inode, -id)) AS phys
         FROM entries WHERE kind = 0 AND full_h IS NOT NULL
         GROUP BY full_h
       ) WHERE phys > 1;";

/// Folders without a size from which they are counted before files are read.
const UNCOUNTED: i64 = 1000;

/// Reads what may have copies (see [`dupes::hash_candidates_with`]), then
/// analyses. Many new folders (a disk or a machine just added) are counted
/// first: their sizes must not wait for hours of reading.
pub fn compare(
    index: &mut Index,
    opts: &HashOptions,
    progress: &HashProgress,
    remote: Option<&dyn RemoteHasher>,
) -> Result<HashReport, IndexError> {
    let uncounted: i64 = index.conn.query_row(
        "SELECT count(*) FROM entries e WHERE kind = 1
           AND NOT EXISTS (SELECT 1 FROM dir_digests d WHERE d.entry_id = e.id)",
        [],
        |r| r.get(0),
    )?;
    if uncounted >= UNCOUNTED {
        analyze(index)?;
    }
    let report = dupes::hash_candidates_with(index, opts, progress, remote)?;
    progress
        .stage
        .store(crate::autoscan::STAGE_ANALYSING, Relaxed);
    analyze(index)?;
    Ok(report)
}

/// Recomputes `dir_digests` and `dup_groups`.
///
/// The table of files is read twice, in its own order (a disk reads that
/// fast; following an index would jump around in it), with a few bytes kept
/// in memory per file. Only rows that differ are written.
pub fn analyze(index: &mut Index) -> Result<AnalyzeReport, IndexError> {
    let started = Instant::now();
    let mut report = analyze_once(index)?;
    // Copies turn out to share their data: count again.
    if crate::extents::refresh(index)? {
        report = analyze_once(index)?;
    }
    report.elapsed_ms = started.elapsed().as_millis() as u64;
    Ok(report)
}

fn analyze_once(index: &mut Index) -> Result<AnalyzeReport, IndexError> {
    let started = Instant::now();
    let conn = &index.conn;

    // All directories.
    let mut dirs: Vec<Dir> = Vec::new();
    let mut idx_of: HashMap<i64, usize> = HashMap::new();
    let mut parent_ids: Vec<Option<i64>> = Vec::new();
    let mut dir_volume: Vec<i64> = Vec::new();
    let mut dir_was_ignored: Vec<bool> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, parent_id, name, volume_id, ignored FROM entries WHERE kind = 1",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let id = r.get(0)?;
            idx_of.insert(id, dirs.len());
            parent_ids.push(r.get(1)?);
            dir_volume.push(r.get(3)?);
            dir_was_ignored.push(r.get(4)?);
            dirs.push(Dir {
                id,
                parent: None,
                name: r.get(2)?,
                listing: [0; 4],
                content: [0; 4],
                bytes: 0,
                files: 0,
                dup_bytes: 0,
                linked_bytes: 0,
                shared_bytes: 0,
                dup_shared: 0,
                whole_bytes: 0,
                ignored: false,
                strict: [0; 32],
            });
        }
    }
    for (d, p) in dirs.iter_mut().zip(&parent_ids) {
        d.parent = p.and_then(|p| idx_of.get(&p).copied());
    }
    drop(parent_ids);

    // Directories top-down (BFS); walked backwards for the bottom-up digests.
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); dirs.len()];
    let mut order: Vec<usize> = Vec::with_capacity(dirs.len());
    for (i, d) in dirs.iter().enumerate() {
        match d.parent {
            Some(p) => children[p].push(i),
            None => order.push(i),
        }
    }
    let mut k = 0;
    while k < order.len() {
        order.extend_from_slice(&children[order[k]]);
        k += 1;
    }

    // What the settings leave out (Global › Machine › Disk › Folder).
    let settings = InEffect::new(index, &mut dirs, &order, &children, &dir_volume)?;
    let mut changed: Vec<(i64, bool)> = dirs
        .iter()
        .zip(&dir_was_ignored)
        .filter(|(d, was)| d.ignored != **was)
        .map(|(d, _)| (d.id, d.ignored))
        .collect();
    drop(dir_was_ignored);

    // First reading: every folder's own files, and the start of every digest.
    let mut stats = IgnoredStats::default();
    let mut file_count = 0u64;
    let mut starts: Vec<u64> = Vec::new();
    let mut links: Vec<Link> = Vec::new();
    let hasher = RandomState::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, parent_id, name, kind, size, full_h, nlink, ignored, volume_id, dev, inode, place
             FROM entries NOT INDEXED
             WHERE kind IN (0, 2)",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            let name = r.get_ref(2)?.as_blob().unwrap_or_default();
            let is_file = r.get::<_, i64>(3)? == Kind::File as i64;
            let size = r.get::<_, i64>(4)?.max(0) as u64;
            let full = digest_of(r.get_ref(5)?);
            let was_ignored: bool = r.get(7)?;
            let di = r
                .get::<_, Option<i64>>(1)?
                .and_then(|p| idx_of.get(&p).copied());
            let ignored = match di {
                Some(di) => {
                    let ignored = settings.ignores(&dirs, di, name, size, is_file, &mut stats);
                    if ignored != was_ignored {
                        changed.push((id, ignored));
                    }
                    ignored
                }
                None => was_ignored,
            };
            if let Some(f) = &full
                && is_file
                && !ignored
            {
                starts.push(lanes(f)[0]);
            }
            let Some(di) = di else { continue };
            let d = &mut dirs[di];
            if !is_file {
                add_lanes(&mut d.listing, &listed(b"L", name, &[0; 32]));
            } else if !ignored && !is_junk(name) {
                let identity = file_identity(id, size, full);
                add_lanes(&mut d.listing, &listed(b"F", name, &identity));
                add_lanes(&mut d.content, &lanes(&identity));
                d.bytes += size;
                d.files += 1;
                let nlink = r.get::<_, Option<i64>>(6)?.unwrap_or(1);
                let place = r.get::<_, Option<i64>>(11)?.filter(|p| *p > 0);
                if let Some(place) = place {
                    links.push(Link {
                        phys: hasher.hash_one((r.get::<_, i64>(8)?, None::<i64>, -place)),
                        size,
                        dir: di as u32,
                        nlink: nlink.min(u32::MAX.into()) as u32,
                        clone: true,
                    });
                } else if nlink > 1 {
                    d.linked_bytes += size;
                    if let Some(inode) = r.get::<_, Option<i64>>(10)? {
                        let (volume, dev): (i64, Option<i64>) = (r.get(8)?, r.get(9)?);
                        links.push(Link {
                            phys: hasher.hash_one((volume, dev, inode)),
                            size,
                            dir: di as u32,
                            nlink: nlink.min(u32::MAX.into()) as u32,
                            clone: false,
                        });
                    }
                }
                file_count += 1;
            }
        }
    }
    if settings::get::<IgnoredStats>(index, IGNORED_STATS)?.as_ref() != Some(&stats) {
        settings::set(index, IGNORED_STATS, &stats)?;
    }
    if !changed.is_empty() {
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached("UPDATE entries SET ignored = ?2 WHERE id = ?1")?;
            for (id, flag) in changed {
                stmt.execute(params![id, flag])?;
            }
        }
        tx.commit()?;
    }

    // Hard links and clones: a folder holds their data once.
    let places = Places::new(&dirs, &order, &children);
    links.sort_unstable_by_key(|l| (l.phys, places.at[l.dir as usize]));
    for l in links.chunk_by(|a, b| a.phys == b.phys) {
        // A clone alone (its like is in a snapshot, or gone) counts as any file.
        if l[0].clone && l.len() == 1 && l[0].nlink == 1 {
            continue;
        }
        for one in l.iter().filter(|l| l.clone) {
            dirs[one.dir as usize].linked_bytes += one.size;
        }
        for two in l.windows(2) {
            if let Some(top) = places.common(&dirs, two[0].dir, two[1].dir) {
                dirs[top].shared_bytes += two[1].size;
            }
        }
        let (first, last) = (&l[0], &l[l.len() - 1]);
        if l.len() >= first.nlink as usize
            && let Some(top) = places.common(&dirs, first.dir, last.dir)
        {
            dirs[top].whole_bytes += first.size;
        }
    }
    drop(links);

    // Second reading: the files whose digest seems shared.
    let groups = duplicate_groups(conn, starts, &idx_of, &mut dirs, &places)?;

    for &i in order.iter().rev() {
        let d = &dirs[i];
        let mut listing = d.listing;
        let (mut content, mut bytes, mut files, mut dup_bytes, mut linked) =
            (d.content, d.bytes, d.files, d.dup_bytes, d.linked_bytes);
        let (mut shared, mut dup_shared, mut whole) = (d.shared_bytes, d.dup_shared, d.whole_bytes);
        for &c in children[i].iter().filter(|&&c| !dirs[c].ignored) {
            let c = &dirs[c];
            add_lanes(&mut listing, &listed(b"D", &c.name, &c.strict));
            add_lanes(&mut content, &c.content);
            bytes += c.bytes;
            files += c.files;
            dup_bytes += c.dup_bytes;
            linked += c.linked_bytes;
            shared += c.shared_bytes;
            dup_shared += c.dup_shared;
            whole += c.whole_bytes;
        }
        let d = &mut dirs[i];
        d.strict = *blake3::hash(&lanes_to_bytes(&listing)).as_bytes();
        (d.content, d.bytes, d.files, d.dup_bytes, d.linked_bytes) =
            (content, bytes, files, dup_bytes, linked);
        (d.shared_bytes, d.dup_shared, d.whole_bytes) = (shared, dup_shared, whole);
    }

    conn.execute_batch("BEGIN IMMEDIATE")?;
    let saved = save_groups(conn, &groups)
        .and_then(|()| save_dirs(conn, &dirs, &idx_of))
        // Tells readers caching results (the hub) that they changed.
        .and_then(|()| {
            Ok(conn.execute_batch(
                "INSERT INTO counters (name, value) VALUES ('analysis', 1)
                   ON CONFLICT(name) DO UPDATE SET value = value + 1;
                 COMMIT",
            )?)
        });
    if let Err(e) = saved {
        let _ = conn.execute_batch("ROLLBACK");
        return Err(e);
    }

    Ok(AnalyzeReport {
        dirs: dirs.len() as u64,
        files: file_count,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

/// A digest shared by at least two distinct physical files (hard links count
/// once).
struct DupGroup {
    full: Digest,
    size: u64,
    phys: u64,
}

/// Finds the duplicate groups, by digest, and adds up every folder's own
/// duplicated bytes. `starts`: the first 8 bytes of every digest.
fn duplicate_groups(
    conn: &rusqlite::Connection,
    mut starts: Vec<u64>,
    idx_of: &HashMap<i64, usize>,
    dirs: &mut [Dir],
    places: &Places,
) -> Result<Vec<DupGroup>, IndexError> {
    starts.sort_unstable();
    let mut shared: Vec<u64> = starts
        .chunk_by(|a, b| a == b)
        .filter(|c| c.len() > 1)
        .map(|c| c[0])
        .collect();
    drop(starts);
    shared.shrink_to_fit();

    struct Copy {
        group: u32,
        /// `u32::MAX`: not counted in a folder.
        dir: u32,
        phys: u64,
        size: u64,
    }
    let mut groups: Vec<DupGroup> = shared
        .iter()
        .map(|_| DupGroup {
            full: [0; 32],
            size: 0,
            phys: 0,
        })
        .collect();
    let mut met = vec![false; groups.len()];
    // Different digests that start alike (as good as never).
    let mut twins: HashMap<Digest, usize> = HashMap::new();
    let mut copies: Vec<Copy> = Vec::new();
    let hasher = RandomState::new();
    let mut stmt = conn.prepare(
        "SELECT id, parent_id, name, size, full_h, volume_id, dev, inode, place
         FROM entries NOT INDEXED
         WHERE kind = 0 AND full_h IS NOT NULL AND ignored = 0",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let Some(full) = digest_of(r.get_ref(4)?) else {
            continue;
        };
        let Ok(mut g) = shared.binary_search(&lanes(&full)[0]) else {
            continue;
        };
        if !met[g] {
            met[g] = true;
            groups[g].full = full;
        } else if groups[g].full != full {
            g = *twins.entry(full).or_insert_with(|| {
                groups.push(DupGroup {
                    full,
                    size: 0,
                    phys: 0,
                });
                groups.len() - 1
            });
        }
        let size = r.get::<_, i64>(3)?.max(0) as u64;
        groups[g].size = groups[g].size.max(size);
        let (volume, mut dev): (i64, Option<i64>) = (r.get(5)?, r.get(6)?);
        let place = r.get::<_, Option<i64>>(8)?.filter(|p| *p > 0);
        if place.is_some() {
            dev = None;
        }
        let file = match place.map(|p| -p).or(r.get(7)?) {
            Some(inode) => (true, inode),
            None => (false, r.get(0)?),
        };
        let dir = r
            .get::<_, Option<i64>>(1)?
            .and_then(|p| idx_of.get(&p))
            .filter(|_| {
                !r.get_ref(2)
                    .is_ok_and(|n| is_junk(n.as_blob().unwrap_or_default()))
            });
        copies.push(Copy {
            group: g as u32,
            dir: dir.map_or(u32::MAX, |&d| d as u32),
            phys: hasher.hash_one((volume, dev, file)),
            size,
        });
    }
    copies.sort_unstable_by_key(|c| {
        let at = places.at.get(c.dir as usize).copied();
        (c.group, c.phys, at.unwrap_or(u32::MAX))
    });
    for c in copies.chunk_by(|a, b| a.group == b.group) {
        let phys = c.chunk_by(|a, b| a.phys == b.phys).count() as u64;
        groups[c[0].group as usize].phys = phys;
        if phys > 1 {
            for c in c.iter().filter(|c| c.dir != u32::MAX) {
                dirs[c.dir as usize].dup_bytes += c.size;
            }
            // Hard links of one copy count once in a folder.
            for two in c.windows(2).filter(|t| t[0].phys == t[1].phys) {
                if two[1].dir != u32::MAX
                    && let Some(top) = places.common(dirs, two[0].dir, two[1].dir)
                {
                    dirs[top].dup_shared += two[1].size;
                }
            }
        }
    }
    groups.retain(|g| g.phys > 1);
    groups.sort_unstable_by_key(|g| g.full);
    Ok(groups)
}

/// Brings `dup_groups` up to date with `groups` (sorted by digest).
fn save_groups(conn: &rusqlite::Connection, groups: &[DupGroup]) -> Result<(), IndexError> {
    let mut gone: Vec<Vec<u8>> = Vec::new();
    let mut fresh: Vec<&DupGroup> = Vec::new();
    {
        let mut stmt = conn.prepare("SELECT full_h, size, phys FROM dup_groups ORDER BY full_h")?;
        let mut rows = stmt.query([])?;
        let mut new = groups.iter().peekable();
        while let Some(r) = rows.next()? {
            let old = r.get_ref(0)?.as_blob().unwrap_or_default();
            while let Some(g) = new.next_if(|g| g.full[..] < *old) {
                fresh.push(g);
            }
            match new.next_if(|g| g.full[..] == *old) {
                Some(g) => {
                    if (g.size as i64, g.phys as i64) != (r.get(1)?, r.get(2)?) {
                        fresh.push(g);
                    }
                }
                None => gone.push(old.to_vec()),
            }
        }
        fresh.extend(new);
    }
    let mut del = conn.prepare("DELETE FROM dup_groups WHERE full_h = ?1")?;
    for h in gone {
        del.execute([h])?;
    }
    let mut ins = conn.prepare(
        "INSERT OR REPLACE INTO dup_groups (full_h, size, phys, reclaim) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for g in fresh {
        ins.execute(params![
            &g.full[..],
            g.size as i64,
            g.phys as i64,
            (g.size * (g.phys - 1)) as i64
        ])?;
    }
    Ok(())
}

/// Brings `dir_digests` up to date with `dirs`.
fn save_dirs(
    conn: &rusqlite::Connection,
    dirs: &[Dir],
    idx_of: &HashMap<i64, usize>,
) -> Result<(), IndexError> {
    let mut same = vec![false; dirs.len()];
    let mut gone: Vec<i64> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT entry_id, strict_h, content_h, total_bytes, file_count, dup_bytes, linked_bytes,
                    shared_bytes, held_bytes
             FROM dir_digests",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            let Some(&i) = idx_of.get(&id) else {
                gone.push(id);
                continue;
            };
            let d = &dirs[i];
            same[i] = r.get_ref(1)?.as_blob().is_ok_and(|b| *b == d.strict)
                && r.get_ref(2)?
                    .as_blob()
                    .is_ok_and(|b| *b == lanes_to_bytes(&d.content))
                && r.get::<_, i64>(3)? == d.bytes as i64
                && r.get::<_, i64>(4)? == d.files as i64
                && r.get::<_, i64>(5)? == d.dup_on_disk() as i64
                && r.get::<_, i64>(6)? == d.linked_bytes as i64
                && r.get::<_, i64>(7)? == d.shared_bytes as i64
                && r.get::<_, i64>(8)? == d.held_bytes() as i64;
        }
    }
    // The latest `analysis_rev` tells when the analysis was done.
    if let Some(first) = same.first_mut() {
        *first = false;
    }
    let mut del = conn.prepare("DELETE FROM dir_digests WHERE entry_id = ?1")?;
    for id in gone {
        del.execute([id])?;
    }
    let rev = now_secs();
    // A folder may be gone since it was read.
    let mut ins = conn.prepare(
        "INSERT OR REPLACE INTO dir_digests (entry_id, strict_h, content_h, total_bytes, file_count, dup_bytes, analysis_rev, linked_bytes,
           shared_bytes, held_bytes)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10 WHERE EXISTS (SELECT 1 FROM entries WHERE id = ?1)",
    )?;
    for d in dirs.iter().zip(&same).filter(|(_, s)| !**s).map(|(d, _)| d) {
        ins.execute(params![
            d.id,
            &d.strict[..],
            &lanes_to_bytes(&d.content)[..],
            d.bytes as i64,
            d.files as i64,
            d.dup_on_disk() as i64,
            rev,
            d.linked_bytes as i64,
            d.shared_bytes as i64,
            d.held_bytes() as i64
        ])?;
    }
    Ok(())
}

pub(crate) fn digest_of(v: rusqlite::types::ValueRef<'_>) -> Option<Digest> {
    v.as_blob().ok()?.try_into().ok()
}

/// One line of a folder's listing, to be added to the others.
fn listed(kind: &[u8; 1], name: &[u8], identity: &Digest) -> [u64; 4] {
    let mut h = blake3::Hasher::new();
    h.update(kind);
    h.update(&(name.len() as u64).to_le_bytes());
    h.update(name);
    h.update(identity);
    lanes(h.finalize().as_bytes())
}

fn file_identity(id: i64, size: u64, full: Option<Digest>) -> Digest {
    match full {
        Some(f) => f,
        None if size == 0 => *blake3::hash(b"gemello:empty").as_bytes(),
        None => {
            let mut h = blake3::Hasher::new();
            h.update(b"gemello:unique:");
            h.update(&id.to_le_bytes());
            *h.finalize().as_bytes()
        }
    }
}

pub(crate) fn lanes(d: &Digest) -> [u64; 4] {
    std::array::from_fn(|i| u64::from_le_bytes(d[i * 8..i * 8 + 8].try_into().expect("8 bytes")))
}

pub(crate) fn add_lanes(acc: &mut [u64; 4], x: &[u64; 4]) {
    for (a, b) in acc.iter_mut().zip(x) {
        *a = a.wrapping_add(*b);
    }
}

fn lanes_to_bytes(l: &[u64; 4]) -> Digest {
    let mut out = [0u8; 32];
    for (i, v) in l.iter().enumerate() {
        out[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
    }
    out
}

// ---------------------------------------------------------------------------
// Twin folders

#[derive(Debug, Clone)]
pub struct TwinOptions {
    /// Ignore folders smaller than this.
    pub min_bytes: u64,
    pub min_files: u64,
}

impl Default for TwinOptions {
    fn default() -> Self {
        Self {
            min_bytes: 1 << 20,
            min_files: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TwinKind {
    /// Same names, same layout, same content.
    Identical,
    /// Same files, but renamed or organised differently.
    SameContent,
}

#[derive(Debug, Clone, Serialize)]
pub struct TwinDir {
    pub entry_id: i64,
    pub volume_id: i64,
    pub volume: String,
    pub path: String,
    pub online: bool,
    /// On another node.
    pub remote: bool,
    /// Folders with the same variant are exact copies of each other (same
    /// names and layout); different variants hold the same files differently.
    pub variant: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TwinGroup {
    pub kind: TwinKind,
    pub bytes: u64,
    pub files: u64,
    pub reclaimable: u64,
    pub dirs: Vec<TwinDir>,
}

struct Member {
    id: i64,
    volume_id: i64,
    strict: Vec<u8>,
    /// Bytes not freed by removing it (hard links).
    linked: u64,
}

/// Groups of twin folders, largest reclaimable space first.
///
/// Only maximal twins are reported: a group is dropped when all members'
/// parents are twins of each other (the parents' group already says it all),
/// and a folder that merely wraps another member is replaced by it.
pub fn find_twins(index: &Index, opts: &TwinOptions) -> Result<Vec<TwinGroup>, IndexError> {
    let conn = &index.conn;
    let mut stmt = conn.prepare(
        "SELECT d.entry_id, e.volume_id, d.content_h, d.strict_h, d.total_bytes, d.file_count,
                d.linked_bytes
         FROM dir_digests d JOIN entries e ON e.id = d.entry_id AND e.ignored = 0
         WHERE d.file_count >= ?2 AND d.total_bytes >= ?1 AND d.content_h IN (
           SELECT content_h FROM dir_digests
           WHERE file_count >= ?2 AND total_bytes >= ?1
           GROUP BY content_h HAVING count(*) > 1
         )
         ORDER BY d.content_h, d.total_bytes",
    )?;
    let rows = stmt.query_map(
        params![opts.min_bytes as i64, opts.min_files.max(1) as i64],
        |r| {
            Ok((
                Member {
                    id: r.get(0)?,
                    volume_id: r.get(1)?,
                    strict: r.get(3)?,
                    linked: r.get::<_, i64>(6)?.max(0) as u64,
                },
                r.get::<_, Vec<u8>>(2)?,
                r.get::<_, i64>(4)? as u64,
                r.get::<_, i64>(5)? as u64,
            ))
        },
    )?;

    let mut raw: Vec<(Vec<u8>, u64, u64, Vec<Member>)> = Vec::new();
    for row in rows {
        let (m, content, bytes, files) = row?;
        match raw.last_mut() {
            Some((c, b, f, ms)) if *c == content && *b == bytes && *f == files => ms.push(m),
            _ => raw.push((content, bytes, files, vec![m])),
        }
    }
    // Raw group of every folder appearing in one.
    let group_of: HashMap<i64, usize> = raw
        .iter()
        .enumerate()
        .flat_map(|(g, r)| r.3.iter().map(move |m| (m.id, g)))
        .collect();

    let mut parents = ParentCache::new(index);
    let volumes: HashMap<i64, String> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect();
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);

    let mut groups = Vec::new();
    for (g, (_, bytes, files, members)) in raw.into_iter().enumerate() {
        // A folder that merely wraps another member (`Backup/old/Photos`):
        // keep the deepest one, which is the actual copy.
        let ids: HashSet<i64> = members.iter().map(|m| m.id).collect();
        let mut wrappers = HashSet::new();
        for m in &members {
            let mut cur = parents.get(m.id)?;
            while let Some(p) = cur {
                if ids.contains(&p) {
                    wrappers.insert(p);
                }
                cur = parents.get(p)?;
            }
        }
        let kept: Vec<Member> = members
            .into_iter()
            .filter(|m| !wrappers.contains(&m.id))
            .collect();
        if kept.len() < 2 {
            continue;
        }
        // Implied when the parents are distinct folders, all twins of each
        // other in another group (siblings in one folder are never implied).
        let mut parent_ids = HashSet::new();
        let mut parent_groups = HashSet::new();
        for m in &kept {
            let p = parents.get(m.id)?;
            parent_ids.insert(p);
            parent_groups.insert(p.and_then(|p| group_of.get(&p).copied()));
        }
        if parent_ids.len() == kept.len()
            && parent_groups.len() == 1
            && let Some(Some(pg)) = parent_groups.iter().next()
            && *pg != g
        {
            continue;
        }

        let mut variants: Vec<&[u8]> = Vec::new();
        let mut kinds: Vec<usize> = Vec::with_capacity(kept.len());
        for m in &kept {
            let v = match variants.iter().position(|v| *v == m.strict.as_slice()) {
                Some(i) => i,
                None => {
                    variants.push(&m.strict);
                    variants.len() - 1
                }
            };
            kinds.push(v);
        }
        let kind = if variants.len() == 1 {
            TwinKind::Identical
        } else {
            TwinKind::SameContent
        };
        // Hard-linked files take space once: each copy owns its unlinked
        // bytes, and the linked ones count as one more copy (snapshots of
        // one another are a single physical copy). One copy is kept.
        let unlinked: u64 = kept.iter().map(|m| bytes.saturating_sub(m.linked)).sum();
        let linked = kept.iter().map(|m| m.linked.min(bytes)).max().unwrap_or(0);
        let reclaimable = (unlinked + linked).saturating_sub(bytes);
        let mut dirs = Vec::with_capacity(kept.len());
        for (m, &variant) in kept.iter().zip(&kinds) {
            let rel = resolver.dir(m.id)?;
            let volume = volumes.get(&m.volume_id).cloned().unwrap_or_default();
            let loc = locator.locate(m.volume_id, &rel);
            dirs.push(TwinDir {
                entry_id: m.id,
                volume_id: m.volume_id,
                online: loc.online,
                remote: loc.remote,
                path: loc.path,
                volume,
                variant,
            });
        }
        dirs.sort_by(|a, b| a.variant.cmp(&b.variant).then(a.path.cmp(&b.path)));
        groups.push(TwinGroup {
            kind,
            bytes,
            files,
            reclaimable,
            dirs,
        });
    }
    groups.sort_by(|a, b| {
        b.reclaimable
            .cmp(&a.reclaimable)
            .then(a.dirs[0].path.cmp(&b.dirs[0].path))
    });
    Ok(groups)
}

/// Cached `entries.parent_id` lookups.
pub(crate) struct ParentCache<'a> {
    index: &'a Index,
    map: HashMap<i64, Option<i64>>,
}

impl<'a> ParentCache<'a> {
    pub(crate) fn new(index: &'a Index) -> Self {
        Self {
            index,
            map: HashMap::new(),
        }
    }

    /// `a` is a strict ancestor of `b`.
    pub(crate) fn is_ancestor(&mut self, a: i64, b: i64) -> Result<bool, IndexError> {
        let mut cur = self.get(b)?;
        while let Some(p) = cur {
            if p == a {
                return Ok(true);
            }
            cur = self.get(p)?;
        }
        Ok(false)
    }

    pub(crate) fn get(&mut self, id: i64) -> Result<Option<i64>, IndexError> {
        if let Some(p) = self.map.get(&id) {
            return Ok(*p);
        }
        let p: Option<i64> = self
            .index
            .conn
            .prepare_cached("SELECT parent_id FROM entries WHERE id = ?1")?
            .query_row([id], |r| r.get(0))?;
        self.map.insert(id, p);
        Ok(p)
    }
}

// ---------------------------------------------------------------------------
// Inclusions: folders whose every file also exists elsewhere

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum InclusionKind {
    /// Every file has a copy inside one other folder (which holds more).
    Contained,
    /// Every file has a copy elsewhere, but spread over several places.
    Scattered,
}

#[derive(Debug, Clone, Serialize)]
pub struct Inclusion {
    pub kind: InclusionKind,
    pub dir: TwinDir,
    pub bytes: u64,
    pub files: u64,
    /// The smallest folder holding a copy of every file (contained only).
    pub container: Option<TwinDir>,
    pub container_bytes: u64,
    pub container_files: u64,
    /// Bytes freed by removing `dir`.
    pub reclaimable: u64,
}

/// Every folder of the index, as of the last analysis, by position in the
/// order of ids.
pub(crate) struct Tree {
    pub ids: Vec<i64>,
    pub nodes: Vec<TreeDir>,
    /// Folders inside each folder: `children[first..last]` of its position.
    pub children: Vec<u32>,
    pub spans: Vec<(u32, u32)>,
}

pub(crate) struct TreeDir {
    /// `u32::MAX`: none.
    pub parent: u32,
    pub depth: u32,
    pub volume: i64,
    pub bytes: u64,
    pub files: u64,
    pub dup_bytes: u64,
    /// The first bytes of its content digest: folders with others differ.
    pub content: u64,
}

impl Tree {
    pub(crate) fn load(conn: &rusqlite::Connection) -> Result<Self, IndexError> {
        let (mut ids, mut nodes, mut parents) = (Vec::new(), Vec::new(), Vec::new());
        let mut stmt = conn.prepare(
            "SELECT d.entry_id, e.parent_id, e.volume_id, d.total_bytes, d.file_count, d.dup_bytes, d.content_h
             FROM dir_digests d CROSS JOIN entries e ON e.id = d.entry_id ORDER BY d.entry_id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            ids.push(r.get::<_, i64>(0)?);
            parents.push(r.get::<_, Option<i64>>(1)?);
            nodes.push(TreeDir {
                parent: u32::MAX,
                depth: 0,
                volume: r.get(2)?,
                bytes: r.get::<_, i64>(3)?.max(0) as u64,
                files: r.get::<_, i64>(4)?.max(0) as u64,
                dup_bytes: r.get::<_, i64>(5)?.max(0) as u64,
                content: digest_of(r.get_ref(6)?).map_or(0, |d| lanes(&d)[0]),
            });
        }
        let mut spans = vec![(0u32, 0u32); ids.len()];
        for (n, p) in nodes.iter_mut().zip(&parents) {
            if let Some(p) = p.and_then(|p| ids.binary_search(&p).ok()) {
                n.parent = p as u32;
                spans[p].1 += 1;
            }
        }
        let mut at = 0;
        for s in &mut spans {
            let n = s.1;
            *s = (at, at);
            at += n;
        }
        let mut children = vec![0; at as usize];
        for (i, n) in nodes.iter().enumerate() {
            if n.parent != u32::MAX {
                let s = &mut spans[n.parent as usize];
                children[s.1 as usize] = i as u32;
                s.1 += 1;
            }
        }
        let mut t = Self {
            ids,
            nodes,
            children,
            spans,
        };
        let mut todo: Vec<u32> = (0..t.nodes.len() as u32)
            .filter(|&i| t.nodes[i as usize].parent == u32::MAX)
            .collect();
        while let Some(i) = todo.pop() {
            let depth = t.nodes[i as usize].depth + 1;
            let (a, b) = t.spans[i as usize];
            for k in a..b {
                let c = t.children[k as usize];
                t.nodes[c as usize].depth = depth;
                todo.push(c);
            }
        }
        Ok(t)
    }

    pub(crate) fn find(&self, id: i64) -> Option<u32> {
        self.ids.binary_search(&id).ok().map(|i| i as u32)
    }

    pub(crate) fn inside(&self, i: u32) -> &[u32] {
        let (a, b) = self.spans[i as usize];
        &self.children[a as usize..b as usize]
    }

    /// `i`, its parent, and so on up to the root of the disk.
    pub(crate) fn up(&self, i: u32) -> impl Iterator<Item = u32> {
        std::iter::successors(Some(i), |&i| {
            Some(self.nodes[i as usize].parent).filter(|&p| p != u32::MAX)
        })
    }

    pub(crate) fn is_within(&self, i: u32, above: u32) -> bool {
        self.up(i).any(|p| p == above)
    }
}

/// Folders entirely duplicated elsewhere but not twins of another folder
/// (renamed subsets, sorted copies, partial backups), largest first.
/// Only the highest such folder of a branch is reported.
pub fn find_inclusions(index: &Index, opts: &TwinOptions) -> Result<Vec<Inclusion>, IndexError> {
    const MAX_CANDIDATES: usize = 2000;
    const MAX_FILES: usize = 20_000;
    let conn = &index.conn;
    let tree = Tree::load(conn)?;
    let wanted = |n: &TreeDir| {
        n.bytes >= opts.min_bytes && n.files >= opts.min_files.max(1) && n.dup_bytes == n.bytes
    };
    // Fully duplicated folders whose parent is not fully duplicated.
    let mut cands: Vec<u32> = (0..tree.nodes.len() as u32)
        .filter(|&i| {
            let n = &tree.nodes[i as usize];
            wanted(n)
                && tree
                    .nodes
                    .get(n.parent as usize)
                    .is_none_or(|p| p.dup_bytes != p.bytes || p.bytes <= n.bytes)
        })
        .collect();
    cands.sort_by_key(|&i| std::cmp::Reverse(tree.nodes[i as usize].bytes));
    cands.truncate(MAX_CANDIDATES);
    let mut by_content: Vec<(u64, u32)> = tree
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.content, i as u32))
        .collect();
    by_content.sort_unstable();

    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let volumes: HashMap<i64, String> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect();
    let mut digest = conn.prepare("SELECT content_h FROM dir_digests WHERE entry_id = ?1")?;
    let mut digest = |i: u32| -> Result<Vec<u8>, IndexError> {
        Ok(digest.query_row([tree.ids[i as usize]], |r| r.get(0))?)
    };
    let mut files_in = conn.prepare(
        "SELECT full_h FROM entries WHERE parent_id = ?1 AND kind = 0 AND full_h IS NOT NULL",
    )?;
    let mut copies_of =
        conn.prepare("SELECT parent_id FROM entries WHERE full_h = ?1 AND kind = 0")?;
    let mut describe = |i: u32| -> Result<TwinDir, IndexError> {
        let (id, volume_id) = (tree.ids[i as usize], tree.nodes[i as usize].volume);
        let loc = locator.locate(volume_id, &resolver.dir(id)?);
        Ok(TwinDir {
            entry_id: id,
            volume_id,
            volume: volumes.get(&volume_id).cloned().unwrap_or_default(),
            online: loc.online,
            remote: loc.remote,
            path: loc.path,
            variant: 0,
        })
    };

    // Marks on folders, all cleared at once by moving to the next number.
    let mut own = Marks::new(tree.nodes.len());
    let mut held = Marks::new(tree.nodes.len());

    // Worklist: maximal candidates first; a scattered folder is explored
    // further, since a sub-folder of it may be fully contained somewhere.
    let mut work: std::collections::VecDeque<(u32, bool)> =
        cands.into_iter().map(|i| (i, true)).collect();
    let mut evaluated = 0usize;
    let mut out = Vec::new();
    while let Some((dir, top)) = work.pop_front() {
        evaluated += 1;
        if evaluated > 5 * MAX_CANDIDATES {
            break;
        }
        let me = &tree.nodes[dir as usize];
        // A folder that only wraps a sub-folder: report the sub-folder.
        if tree.inside(dir).iter().any(|&c| {
            let c = &tree.nodes[c as usize];
            c.bytes == me.bytes && c.files == me.files
        }) {
            continue;
        }
        // Exact twins (other than its own wrappers) are reported by `find_twins`.
        let first = by_content.partition_point(|&(c, _)| c < me.content);
        let mut is_twin = false;
        for &(_, other) in by_content[first..]
            .iter()
            .take_while(|&&(c, _)| c == me.content)
        {
            if !tree.is_within(other, dir)
                && !tree.is_within(dir, other)
                && digest(other)? == digest(dir)?
            {
                is_twin = true;
                break;
            }
        }
        if is_twin {
            continue;
        }
        // The digests of the files below it.
        own.clear();
        let mut hashes: Vec<Digest> = Vec::new();
        let mut count = 0;
        let mut todo = vec![dir];
        while let Some(i) = todo.pop() {
            own.set(i);
            todo.extend_from_slice(tree.inside(i));
            let mut rows = files_in.query([tree.ids[i as usize]])?;
            while let Some(r) = rows.next()? {
                count += 1;
                hashes.extend(digest_of(r.get_ref(0)?));
            }
            if count > MAX_FILES {
                break;
            }
        }
        if count == 0 || count > MAX_FILES {
            continue;
        }
        hashes.sort_unstable();
        hashes.dedup();

        // Folders holding a copy of every file, outside this folder. (Those
        // above it trivially do: left out.)
        let mut common: Option<Vec<u32>> = None;
        let mut complete = true;
        for h in &hashes {
            held.clear();
            let mut elsewhere = false;
            // Once no folder holds them all, only that copies exist matters.
            let hopeless = common.as_ref().is_some_and(Vec::is_empty);
            let mut met = Vec::new();
            let mut rows = copies_of.query([&h[..]])?;
            while let Some(r) = rows.next()? {
                let Some(at) = r.get::<_, Option<i64>>(0)?.and_then(|p| tree.find(p)) else {
                    // In a folder newer than the last analysis.
                    elsewhere = true;
                    continue;
                };
                if own.has(at) {
                    continue;
                }
                elsewhere = true;
                if hopeless {
                    break;
                }
                for p in tree.up(at) {
                    if !held.set(p) {
                        break;
                    }
                    if common.is_none() {
                        met.push(p);
                    }
                }
            }
            if !elsewhere {
                complete = false; // only duplicated inside the folder itself
                break;
            }
            match &mut common {
                None => {
                    met.retain(|&p| !tree.is_within(dir, p));
                    common = Some(met);
                }
                Some(c) => c.retain(|&p| held.has(p)),
            }
        }
        if !complete {
            continue;
        }
        // The deepest holder, i.e. the smallest folder holding them all.
        let best = common
            .unwrap_or_default()
            .into_iter()
            .max_by_key(|&i| (tree.nodes[i as usize].depth, i));
        if best.is_none() {
            work.extend(
                tree.inside(dir)
                    .iter()
                    .filter(|&&c| wanted(&tree.nodes[c as usize]))
                    .map(|&c| (c, false)),
            );
            // Below the top, only containments are worth reporting.
            if !top {
                continue;
            }
        }
        out.push(Inclusion {
            kind: if best.is_some() {
                InclusionKind::Contained
            } else {
                InclusionKind::Scattered
            },
            dir: describe(dir)?,
            bytes: me.bytes,
            files: me.files,
            container: best.map(&mut describe).transpose()?,
            container_bytes: best.map_or(0, |b| tree.nodes[b as usize].bytes),
            container_files: best.map_or(0, |b| tree.nodes[b as usize].files),
            reclaimable: me.bytes,
        });
    }
    out.sort_by(|a, b| {
        b.reclaimable
            .cmp(&a.reclaimable)
            .then(a.dir.path.cmp(&b.dir.path))
    });
    Ok(out)
}

/// A set of folders, emptied at no cost.
pub(crate) struct Marks {
    marks: Vec<u32>,
    now: u32,
}

impl Marks {
    pub(crate) fn new(n: usize) -> Self {
        Self {
            marks: vec![0; n],
            now: 0,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.now = self.now.wrapping_add(1);
        if self.now == 0 {
            self.marks.fill(0);
            self.now = 1;
        }
    }

    /// False when it was there already.
    pub(crate) fn set(&mut self, i: u32) -> bool {
        std::mem::replace(&mut self.marks[i as usize], self.now) != self.now
    }

    pub(crate) fn has(&self, i: u32) -> bool {
        self.marks[i as usize] == self.now
    }
}

/// The settings in effect in every folder: which files are left out (below
/// the minimum size or matching an ignored pattern), and which folders
/// (matching one, with all their content).
struct InEffect<'a> {
    nothing: bool,
    /// Settings shared between folders that have none of their own.
    table: Vec<settings::Effective>,
    of: Vec<usize>,
    /// The closest folder above (or at) each folder with settings of its own,
    /// and the one above that: ignored files are counted for all of them.
    scope: Vec<Option<usize>>,
    scope_up: HashMap<usize, Option<usize>>,
    volume: &'a [i64],
}

impl<'a> InEffect<'a> {
    /// Also sets [`Dir::ignored`].
    fn new(
        index: &Index,
        dirs: &mut [Dir],
        order: &[usize],
        children: &[Vec<usize>],
        volume: &'a [i64],
    ) -> Result<Self, IndexError> {
        let resolver = settings::Resolver::load(index)?;
        let mut s = Self {
            nothing: resolver.is_default(),
            table: Vec::new(),
            of: Vec::new(),
            scope: Vec::new(),
            scope_up: HashMap::new(),
            volume,
        };
        if s.nothing {
            return Ok(s);
        }
        s.of = vec![0; dirs.len()];
        s.scope = vec![None; dirs.len()];
        let nodes: HashMap<i64, i64> = index
            .volumes()?
            .into_iter()
            .map(|v| (v.id, v.node_id))
            .collect();
        for &i in order {
            let base = match dirs[i].parent {
                Some(p) => s.of[p],
                None => {
                    let v = volume[i];
                    s.table
                        .push(resolver.volume(nodes.get(&v).copied().unwrap_or(0), v));
                    s.table.len() - 1
                }
            };
            let above = dirs[i].parent.and_then(|p| s.scope[p]);
            s.of[i] = match resolver.dir(&s.table[base], dirs[i].id) {
                Some(e) => {
                    s.table.push(e);
                    s.scope[i] = Some(i);
                    s.scope_up.insert(i, above);
                    s.table.len() - 1
                }
                None => {
                    s.scope[i] = above;
                    base
                }
            };
            for &c in &children[i] {
                dirs[c].ignored = dirs[i].ignored || s.table[s.of[i]].ignores(&dirs[c].name);
            }
        }
        Ok(s)
    }

    /// Whether a file (or link) of the folder `dir` is left out; counts it.
    fn ignores(
        &self,
        dirs: &[Dir],
        dir: usize,
        name: &[u8],
        size: u64,
        is_file: bool,
        stats: &mut IgnoredStats,
    ) -> bool {
        if self.nothing {
            return false;
        }
        let e = &self.table[self.of[dir]];
        let named = dirs[dir].ignored || (!e.ignore.is_empty() && e.ignores(name));
        let ignored = named || size < e.min_file_size;
        if ignored && is_file {
            stats
                .volumes
                .entry(self.volume[dir])
                .or_default()
                .add(!named, size);
            let mut at = self.scope[dir];
            while let Some(d) = at {
                stats.dirs.entry(dirs[d].id).or_default().add(!named, size);
                at = self.scope_up.get(&d).copied().flatten();
            }
        }
        ignored
    }
}
