//! Duplicate files: the hashing funnel (SPEC F3) and the report.
//!
//! 1. group by size (no I/O);
//! 2. partial digest of same-size files;
//! 3. full digest of files whose partial digests collide.
//!
//! Digests are persisted, so later runs only hash what changed. Hard links
//! (same device and inode) are hashed once and never count as reclaimable.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use rayon::prelude::*;
use rusqlite::params;
use serde::Serialize;

use crate::hash::{self, Full, Partial, SMALL_FILE};
use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::util::to_nanos;

/// Files never reported as duplicates (SPEC F1.5).
pub fn is_junk(name: &[u8]) -> bool {
    matches!(name, b"Thumbs.db" | b".DS_Store" | b"desktop.ini") || name.starts_with(b"._")
}

#[derive(Debug, Clone)]
pub struct HashOptions {
    /// Files smaller than this are ignored (at least 1: empty files are never duplicates).
    pub min_size: u64,
    /// Parallel readers. Keep low on spinning disks.
    pub jobs: usize,
}

impl Default for HashOptions {
    fn default() -> Self {
        Self {
            min_size: 1,
            jobs: 4,
        }
    }
}

#[derive(Debug, Default)]
pub struct HashProgress {
    /// 1 = partial digests, 2 = full digests.
    pub stage: AtomicU64,
    pub files_total: AtomicU64,
    pub files_done: AtomicU64,
    pub bytes_total: AtomicU64,
    pub bytes_done: AtomicU64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct HashReport {
    pub candidates: u64,
    pub partial_hashed: u64,
    pub full_hashed: u64,
    pub bytes_read: u64,
    /// On a volume that is not mounted right now.
    pub skipped_offline: u64,
    /// Changed since the scan: the next scan will pick them up.
    pub skipped_changed: u64,
    pub errors: u64,
}

type Physical = (i64, i64, i64);

struct Cand {
    id: i64,
    volume_id: i64,
    parent_id: i64,
    name: Vec<u8>,
    size: u64,
    mtime: i64,
    phys: Physical,
    partial: Option<Partial>,
    full: Option<Full>,
}

struct Task {
    /// Indices into the candidate list sharing this physical file.
    members: Vec<usize>,
    path: PathBuf,
    size: u64,
    mtime: i64,
}

enum Outcome {
    Partial(Partial),
    Both(Partial, Full),
    Full(Full),
    Changed,
    Error,
}

/// Computes the missing digests needed to confirm every potential duplicate
/// among the files of all online volumes.
pub fn hash_candidates(
    index: &mut Index,
    opts: &HashOptions,
    progress: &HashProgress,
) -> Result<HashReport, IndexError> {
    let mut report = HashReport::default();
    let mut cands = load_candidates(index, opts.min_size.max(1))?;
    report.candidates = cands.len() as u64;
    let locator = VolumeLocator::new(index)?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(opts.jobs.max(1))
        .build()
        .expect("thread pool");

    // Stage 1: partial digests within size groups.
    progress.stage.store(1, Relaxed);
    let groups = group_by(&cands, |c| Some(c.size));
    let tasks = plan(
        index,
        &mut cands,
        &groups,
        &locator,
        |c| c.partial,
        &mut report,
    )?;
    run(index, &pool, &mut cands, tasks, true, progress, &mut report)?;

    // Stage 2: full digests within (size, partial) groups.
    progress.stage.store(2, Relaxed);
    let groups = group_by(&cands, |c| c.partial.map(|p| (c.size, p)));
    let tasks = plan(
        index,
        &mut cands,
        &groups,
        &locator,
        |c| c.full,
        &mut report,
    )?;
    run(
        index,
        &pool,
        &mut cands,
        tasks,
        false,
        progress,
        &mut report,
    )?;

    Ok(report)
}

fn load_candidates(index: &Index, min_size: u64) -> Result<Vec<Cand>, IndexError> {
    let mut stmt = index.conn.prepare(
        "SELECT id, volume_id, parent_id, name, size, mtime, dev, inode, partial_h, full_h
         FROM entries
         WHERE kind = 0 AND size >= ?1 AND size IN (
           SELECT size FROM entries WHERE kind = 0 AND size >= ?1 GROUP BY size HAVING count(*) > 1
         )
         ORDER BY size",
    )?;
    let rows = stmt.query_map([min_size as i64], |r| {
        let id: i64 = r.get(0)?;
        let volume_id: i64 = r.get(1)?;
        let dev: Option<i64> = r.get(6)?;
        let inode: Option<i64> = r.get(7)?;
        Ok(Cand {
            id,
            volume_id,
            parent_id: r.get(2)?,
            name: r.get(3)?,
            size: r.get::<_, i64>(4)? as u64,
            mtime: r.get(5)?,
            phys: match (dev, inode) {
                (Some(d), Some(i)) => (volume_id, d, i),
                _ => (volume_id, -1, -id),
            },
            partial: r
                .get::<_, Option<Vec<u8>>>(8)?
                .and_then(|v| v.try_into().ok()),
            full: r
                .get::<_, Option<Vec<u8>>>(9)?
                .and_then(|v| v.try_into().ok()),
        })
    })?;
    let mut out = Vec::new();
    for c in rows {
        let c = c?;
        if !is_junk(&c.name) {
            out.push(c);
        }
    }
    Ok(out)
}

/// Groups candidate indices by key, keeping groups of 2+ distinct physical files.
fn group_by<K: std::hash::Hash + Eq>(
    cands: &[Cand],
    key: impl Fn(&Cand) -> Option<K>,
) -> Vec<Vec<usize>> {
    let mut map: HashMap<K, Vec<usize>> = HashMap::new();
    for (i, c) in cands.iter().enumerate() {
        if let Some(k) = key(c) {
            map.entry(k).or_default().push(i);
        }
    }
    map.into_values()
        .filter(|g| {
            g.iter()
                .map(|&i| cands[i].phys)
                .collect::<HashSet<_>>()
                .len()
                > 1
        })
        .collect()
}

/// One task per physical file lacking the digest `have` in each group.
fn plan<T: Copy>(
    index: &Index,
    cands: &mut [Cand],
    groups: &[Vec<usize>],
    locator: &VolumeLocator,
    have: impl Fn(&Cand) -> Option<T>,
    report: &mut HashReport,
) -> Result<Vec<Task>, IndexError> {
    let mut resolver = PathResolver::new(index);
    let mut tasks = Vec::new();
    for g in groups {
        let mut by_phys: HashMap<Physical, Vec<usize>> = HashMap::new();
        for &i in g {
            by_phys.entry(cands[i].phys).or_default().push(i);
        }
        for members in by_phys.into_values() {
            if members.iter().all(|&i| have(&cands[i]).is_some()) {
                continue;
            }
            let c = &cands[members[0]];
            let rel = resolver.child(c.parent_id, &c.name)?;
            match locator.resolve(c.volume_id, &rel) {
                Some(path) => tasks.push(Task {
                    path,
                    size: c.size,
                    mtime: c.mtime,
                    members,
                }),
                None => report.skipped_offline += members.len() as u64,
            }
        }
    }
    // Rough on-disk order helps spinning disks.
    tasks.sort_by_key(|t| cands[t.members[0]].phys);
    Ok(tasks)
}

fn run(
    index: &mut Index,
    pool: &rayon::ThreadPool,
    cands: &mut [Cand],
    tasks: Vec<Task>,
    partial_stage: bool,
    progress: &HashProgress,
    report: &mut HashReport,
) -> Result<(), IndexError> {
    progress.files_done.store(0, Relaxed);
    progress.bytes_done.store(0, Relaxed);
    progress.files_total.store(tasks.len() as u64, Relaxed);
    let bytes_to_read = |t: &Task| {
        if partial_stage && t.size > SMALL_FILE {
            2 * hash::PARTIAL_BLOCK
        } else {
            t.size
        }
    };
    progress
        .bytes_total
        .store(tasks.iter().map(bytes_to_read).sum(), Relaxed);

    let (tx, rx) = crossbeam_channel::bounded::<(usize, Outcome, u64)>(4096);
    std::thread::scope(|s| -> Result<(), IndexError> {
        let tasks = &tasks;
        s.spawn(move || {
            pool.install(|| {
                tasks
                    .par_iter()
                    .enumerate()
                    .for_each_with(tx, |tx, (n, t)| {
                        let outcome = hash_task(t, partial_stage);
                        let read = bytes_to_read(t);
                        progress.files_done.fetch_add(1, Relaxed);
                        progress.bytes_done.fetch_add(read, Relaxed);
                        let _ = tx.send((n, outcome, read));
                    });
            });
        });

        let conn = &index.conn;
        conn.execute_batch("BEGIN")?;
        let mut since_commit = 0;
        for (n, outcome, read) in rx {
            let (p, f) = match outcome {
                Outcome::Partial(p) => (Some(p), None),
                Outcome::Both(p, f) => (Some(p), Some(f)),
                Outcome::Full(f) => (None, Some(f)),
                Outcome::Changed => {
                    report.skipped_changed += 1;
                    continue;
                }
                Outcome::Error => {
                    report.errors += 1;
                    continue;
                }
            };
            report.bytes_read += read;
            if p.is_some() {
                report.partial_hashed += 1;
            }
            if f.is_some() {
                report.full_hashed += 1;
            }
            let mut stmt = conn.prepare_cached(
                "UPDATE entries SET partial_h = coalesce(?2, partial_h), full_h = coalesce(?3, full_h)
                 WHERE id = ?1",
            )?;
            for &i in &tasks[n].members {
                let c = &mut cands[i];
                c.partial = p.or(c.partial);
                c.full = f.or(c.full);
                stmt.execute(params![
                    c.id,
                    p.as_ref().map(|x| &x[..]),
                    f.as_ref().map(|x| &x[..])
                ])?;
            }
            since_commit += 1;
            if since_commit >= 1000 {
                conn.execute_batch("COMMIT; BEGIN")?;
                since_commit = 0;
            }
        }
        conn.execute_batch("COMMIT")?;
        Ok(())
    })
}

fn hash_task(t: &Task, partial_stage: bool) -> Outcome {
    // Skip files modified since the scan: their digest would not match the index.
    match std::fs::symlink_metadata(&t.path) {
        Ok(m) if m.len() == t.size && to_nanos(m.modified()) == t.mtime => {}
        Ok(_) => return Outcome::Changed,
        Err(_) => return Outcome::Error,
    }
    let r = if partial_stage && t.size <= SMALL_FILE {
        hash::full(&t.path).map(|f| Outcome::Both(hash::truncate(&f), f))
    } else if partial_stage {
        hash::partial(&t.path, t.size).map(Outcome::Partial)
    } else {
        hash::full(&t.path).map(Outcome::Full)
    };
    r.unwrap_or(Outcome::Error)
}

// ---------------------------------------------------------------------------
// Report

#[derive(Debug, Clone, Serialize)]
pub struct DupFile {
    pub entry_id: i64,
    pub volume_id: i64,
    pub volume: String,
    /// Absolute path if the volume is online, otherwise `[volume] relative/path`.
    pub path: String,
    pub online: bool,
    /// Shares its data with another member of the group (hard link).
    pub hardlink: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DupGroup {
    pub hash: String,
    pub size: u64,
    /// Bytes freed by keeping one copy (hard links count once).
    pub reclaimable: u64,
    pub files: Vec<DupFile>,
}

/// Groups of identical files, largest reclaimable space first.
pub fn find_duplicates(index: &Index, min_size: u64) -> Result<Vec<DupGroup>, IndexError> {
    let volumes: HashMap<i64, String> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect();
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);

    let mut stmt = index.conn.prepare(
        "SELECT id, volume_id, parent_id, name, size, dev, inode, full_h FROM entries
         WHERE kind = 0 AND size >= ?1 AND full_h IN (
           SELECT full_h FROM entries WHERE full_h IS NOT NULL AND kind = 0
           GROUP BY full_h HAVING count(*) > 1
         )
         ORDER BY full_h",
    )?;
    type Row = (
        i64,
        i64,
        i64,
        Vec<u8>,
        i64,
        Option<i64>,
        Option<i64>,
        Vec<u8>,
    );
    let rows = stmt.query_map([min_size.max(1) as i64], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
            r.get(6)?,
            r.get(7)?,
        ))
    })?;

    type HashGroup = (Vec<u8>, u64, Vec<(Row, Physical)>);
    let mut by_hash: Vec<HashGroup> = Vec::new();
    for row in rows {
        let row: Row = row?;
        if is_junk(&row.3) {
            continue;
        }
        let phys = match (row.5, row.6) {
            (Some(d), Some(i)) => (row.1, d, i),
            _ => (row.1, -1, -row.0),
        };
        match by_hash.last_mut() {
            Some((h, _, members)) if *h == row.7 => members.push((row, phys)),
            _ => by_hash.push((row.7.clone(), row.4 as u64, vec![(row, phys)])),
        }
    }

    let mut groups = Vec::new();
    for (h, size, members) in by_hash {
        let mut count: HashMap<Physical, usize> = HashMap::new();
        for (_, p) in &members {
            *count.entry(*p).or_default() += 1;
        }
        if count.len() < 2 {
            continue; // only hard links of one file
        }
        let mut files = Vec::with_capacity(members.len());
        for (row, phys) in members {
            let (id, volume_id, parent, name) = (row.0, row.1, row.2, row.3);
            let rel = resolver.child(parent, &name)?;
            let volume = volumes.get(&volume_id).cloned().unwrap_or_default();
            let abs = locator.resolve(volume_id, &rel);
            files.push(DupFile {
                entry_id: id,
                volume_id,
                online: abs.is_some(),
                path: match abs {
                    Some(p) => p.display().to_string(),
                    None => format!("[{volume}] {}", rel.display()),
                },
                volume,
                hardlink: count[&phys] > 1,
            });
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        groups.push(DupGroup {
            hash: h.iter().map(|b| format!("{b:02x}")).collect(),
            size,
            reclaimable: size * (count.len() as u64 - 1),
            files,
        });
    }
    groups.sort_by(|a, b| b.reclaimable.cmp(&a.reclaimable).then(a.hash.cmp(&b.hash)));
    Ok(groups)
}
