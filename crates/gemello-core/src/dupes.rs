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
use std::time::{Duration, Instant};

use rayon::prelude::*;
use rusqlite::{OptionalExtension, params};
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
    /// Candidates loaded at once (memory bound).
    pub batch: u64,
    /// Other machines read their files for about that long, the rest is
    /// [`HashReport::postponed`]. `None`: to the end, which takes hours for
    /// a big NAS.
    pub remote_for: Option<Duration>,
}

impl Default for HashOptions {
    fn default() -> Self {
        Self {
            min_size: 1,
            jobs: 4,
            batch: BATCH,
            remote_for: None,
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
    /// Candidates are processed in batches of size ranges.
    pub batches_total: AtomicU64,
    pub batches_done: AtomicU64,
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
    /// Left for the next time (see [`HashOptions::remote_for`]).
    pub postponed: u64,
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
    /// Entry id on the agent, for remote volumes.
    remote_id: Option<i64>,
}

/// Digests of files on remote volumes, computed by their agent.
pub trait RemoteHasher {
    /// Hashes `remote_ids` (agent entry ids) of the node holding `volume_id`:
    /// partial digests (`full == false`; small files get both) or full ones.
    fn hash(
        &self,
        volume_id: i64,
        remote_ids: &[i64],
        full: bool,
    ) -> Result<Vec<RemoteDigest>, String>;
}

#[derive(Debug, Clone)]
pub struct RemoteDigest {
    pub remote_id: i64,
    pub partial: Option<Partial>,
    pub full: Option<Full>,
    /// Missing, changed or unreadable on the agent.
    pub error: Option<String>,
}

struct RemoteTask {
    members: Vec<usize>,
    volume_id: i64,
    remote_id: i64,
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

/// Candidates loaded at once. Files of different sizes are never compared,
/// so processing contiguous size ranges separately gives the same result
/// with bounded memory.
const BATCH: u64 = 100_000;

/// Computes the missing digests needed to confirm every potential duplicate
/// among the files of all online volumes.
pub fn hash_candidates(
    index: &mut Index,
    opts: &HashOptions,
    progress: &HashProgress,
) -> Result<HashReport, IndexError> {
    hash_candidates_with(index, opts, progress, None)
}

/// Like [`hash_candidates`], asking `remote` for files on other machines, so
/// duplicates across machines are found without moving any file.
pub fn hash_candidates_with(
    index: &mut Index,
    opts: &HashOptions,
    progress: &HashProgress,
    remote: Option<&dyn RemoteHasher>,
) -> Result<HashReport, IndexError> {
    let mut report = HashReport::default();
    let mut turn = Turn {
        until: opts.remote_for.map(|d| Instant::now() + d),
        asked: false,
    };
    let min_size = opts.min_size.max(1);
    // Sizes of contents deleted on purpose or tagged: a file of that size is
    // hashed even alone, so that it is recognised when it comes back.
    let watched: HashSet<u64> = index
        .conn
        .prepare("SELECT size FROM deleted UNION SELECT size FROM content_tags")?
        .query_map([], |r| r.get::<_, i64>(0))?
        .map(|s| s.map(|s| s.max(0) as u64))
        .collect::<Result<_, _>>()?;
    let sizes: Vec<(u64, u64)> = index
        .conn
        .prepare(
            "SELECT size, count(*) FROM entries WHERE kind = 0 AND size >= ?1
             GROUP BY size
             HAVING count(*) > 1
                 OR size IN (SELECT size FROM deleted UNION SELECT size FROM content_tags)
             ORDER BY size",
        )?
        .query_map([min_size as i64], |r| {
            Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64))
        })?
        .collect::<Result<_, _>>()?;

    // Contiguous size ranges of about BATCH candidates.
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    let mut acc = 0;
    for &(size, n) in &sizes {
        match ranges.last_mut() {
            Some(r) if acc < opts.batch.max(1) => r.1 = size,
            _ => {
                ranges.push((size, size));
                acc = 0;
            }
        }
        acc += n;
    }
    report.candidates = sizes.iter().map(|s| s.1).sum();
    drop(sizes);
    progress.batches_total.store(ranges.len() as u64, Relaxed);

    let locator = VolumeLocator::new(index)?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(opts.jobs.max(1))
        .build()
        .expect("thread pool");

    for (lo, hi) in ranges {
        let mut cands = load_candidates(index, lo, hi)?;

        // Stage 1: partial digests within size groups.
        progress.stage.store(1, Relaxed);
        let groups = group_by(&cands, |c| Some(c.size), |c| watched.contains(&c.size));
        let (tasks, remote_tasks) = plan(
            index,
            &mut cands,
            &groups,
            &locator,
            |c| c.partial,
            remote.is_some(),
            &mut report,
        )?;
        run(index, &pool, &mut cands, tasks, true, progress, &mut report)?;
        if let Some(r) = remote {
            run_remote(
                index,
                &mut cands,
                remote_tasks,
                false,
                r,
                &mut turn,
                &mut report,
            )?;
        }

        // Stage 2: full digests within (size, partial) groups.
        progress.stage.store(2, Relaxed);
        let groups = group_by(
            &cands,
            |c| c.partial.map(|p| (c.size, p)),
            |c| watched.contains(&c.size),
        );
        let (tasks, remote_tasks) = plan(
            index,
            &mut cands,
            &groups,
            &locator,
            |c| c.full,
            remote.is_some(),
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
        if let Some(r) = remote {
            run_remote(
                index,
                &mut cands,
                remote_tasks,
                true,
                r,
                &mut turn,
                &mut report,
            )?;
        }
        progress.batches_done.fetch_add(1, Relaxed);
    }
    Ok(report)
}

/// Files with a size in `lo..=hi` (single files of their size are dropped
/// by [`group_by`]).
fn load_candidates(index: &Index, lo: u64, hi: u64) -> Result<Vec<Cand>, IndexError> {
    let mut stmt = index.conn.prepare_cached(
        "SELECT id, volume_id, parent_id, name, size, mtime, dev, inode, partial_h, full_h, remote_id
         FROM entries
         WHERE kind = 0 AND size BETWEEN ?1 AND ?2",
    )?;
    let rows = stmt.query_map([lo as i64, hi as i64], |r| {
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
            remote_id: r.get(10)?,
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

/// Groups candidate indices by key, keeping groups of 2+ distinct physical
/// files, or of files `alone_ok` (watched sizes: hashed even when alone).
fn group_by<K: std::hash::Hash + Eq>(
    cands: &[Cand],
    key: impl Fn(&Cand) -> Option<K>,
    alone_ok: impl Fn(&Cand) -> bool,
) -> Vec<Vec<usize>> {
    let mut map: HashMap<K, Vec<usize>> = HashMap::new();
    for (i, c) in cands.iter().enumerate() {
        if let Some(k) = key(c) {
            map.entry(k).or_default().push(i);
        }
    }
    map.into_values()
        .filter(|g| {
            g.iter().all(|&i| alone_ok(&cands[i]))
                || g.iter()
                    .map(|&i| cands[i].phys)
                    .collect::<HashSet<_>>()
                    .len()
                    > 1
        })
        .collect()
}

/// One task per physical file lacking the digest `have` in each group;
/// files on remote volumes become remote tasks when `with_remote`.
fn plan<T: Copy>(
    index: &Index,
    cands: &mut [Cand],
    groups: &[Vec<usize>],
    locator: &VolumeLocator,
    have: impl Fn(&Cand) -> Option<T>,
    with_remote: bool,
    report: &mut HashReport,
) -> Result<(Vec<Task>, Vec<RemoteTask>), IndexError> {
    let mut resolver = PathResolver::new(index);
    let mut tasks = Vec::new();
    let mut remote_tasks = Vec::new();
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
            if locator.is_remote(c.volume_id) {
                match (with_remote, c.remote_id) {
                    (true, Some(remote_id)) => remote_tasks.push(RemoteTask {
                        volume_id: c.volume_id,
                        remote_id,
                        members,
                    }),
                    _ => report.skipped_offline += members.len() as u64,
                }
                continue;
            }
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
    Ok((tasks, remote_tasks))
}

/// How long other machines may still read.
struct Turn {
    until: Option<Instant>,
    /// Something was asked: each turn moves forward, however short.
    asked: bool,
}

impl Turn {
    fn over(&self) -> bool {
        self.asked && self.until.is_some_and(|t| Instant::now() >= t)
    }
}

/// Asked at once: files, and bytes to read (an answer comes when all are).
const ASKED: usize = 500;
const ASKED_BYTES: u64 = 2 << 30;

/// Asks agents for the digests of remote tasks, volume by volume.
fn run_remote(
    index: &mut Index,
    cands: &mut [Cand],
    tasks: Vec<RemoteTask>,
    full: bool,
    hasher: &dyn RemoteHasher,
    turn: &mut Turn,
    report: &mut HashReport,
) -> Result<(), IndexError> {
    let mut by_volume: HashMap<i64, Vec<RemoteTask>> = HashMap::new();
    for t in tasks {
        by_volume.entry(t.volume_id).or_default().push(t);
    }
    for (volume, tasks) in by_volume {
        let mut rest = &tasks[..];
        while !rest.is_empty() {
            if turn.over() {
                report.postponed += rest.len() as u64;
                break;
            }
            turn.asked = true;
            let mut bytes = 0;
            let n = rest
                .iter()
                .take(ASKED)
                .take_while(|t| {
                    let before = bytes;
                    if full {
                        bytes += cands[t.members[0]].size;
                    }
                    before == 0 || bytes <= ASKED_BYTES
                })
                .count();
            let (chunk, after) = rest.split_at(n);
            rest = after;
            let ids: Vec<i64> = chunk.iter().map(|t| t.remote_id).collect();
            let results = match hasher.hash(volume, &ids, full) {
                Ok(r) => r,
                Err(_) => {
                    report.errors += chunk.len() as u64;
                    continue;
                }
            };
            let by_id: HashMap<i64, &RemoteDigest> =
                results.iter().map(|r| (r.remote_id, r)).collect();
            let tx = index.conn.unchecked_transaction()?;
            {
                let mut stmt = tx.prepare_cached(
                    "UPDATE entries SET partial_h = coalesce(?2, partial_h), full_h = coalesce(?3, full_h)
                     WHERE id = ?1",
                )?;
                for t in chunk {
                    let Some(d) = by_id.get(&t.remote_id) else {
                        report.errors += 1;
                        continue;
                    };
                    if d.error.is_some() {
                        report.skipped_changed += 1;
                        continue;
                    }
                    if d.partial.is_some() {
                        report.partial_hashed += 1;
                    }
                    if d.full.is_some() {
                        report.full_hashed += 1;
                    }
                    for &i in &t.members {
                        let c = &mut cands[i];
                        c.partial = d.partial.or(c.partial);
                        c.full = d.full.or(c.full);
                        stmt.execute(params![
                            c.id,
                            d.partial.as_ref().map(|x| &x[..]),
                            d.full.as_ref().map(|x| &x[..])
                        ])?;
                    }
                }
            }
            tx.commit()?;
        }
    }
    Ok(())
}

/// Agent side of [`RemoteHasher`]: hashes the given entries of this index
/// (checking they are unchanged since indexed) and stores the digests.
pub fn hash_entries(
    index: &Index,
    ids: &[i64],
    full: bool,
) -> Result<Vec<RemoteDigest>, IndexError> {
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut out = Vec::with_capacity(ids.len());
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
        let fail = |e: &str| RemoteDigest {
            remote_id: id,
            partial: None,
            full: None,
            error: Some(e.into()),
        };
        let Some((volume, parent, name, size, mtime)) = row else {
            out.push(fail("not indexed"));
            continue;
        };
        let rel = resolver.child(parent, &name)?;
        let Some(path) = locator.resolve(volume, &rel) else {
            out.push(fail("volume not mounted"));
            continue;
        };
        let task = Task {
            members: Vec::new(),
            path,
            size: size as u64,
            mtime,
        };
        let (p, f) = match hash_task(&task, !full) {
            Outcome::Partial(p) => (Some(p), None),
            Outcome::Both(p, f) => (Some(p), Some(f)),
            Outcome::Full(f) => (None, Some(f)),
            Outcome::Changed => {
                out.push(fail("changed since indexed"));
                continue;
            }
            Outcome::Error => {
                out.push(fail("unreadable"));
                continue;
            }
        };
        index
            .conn
            .prepare_cached(
                "UPDATE entries SET partial_h = coalesce(?2, partial_h), full_h = coalesce(?3, full_h)
                 WHERE id = ?1",
            )?
            .execute(params![id, p.as_ref().map(|x| &x[..]), f.as_ref().map(|x| &x[..])])?;
        out.push(RemoteDigest {
            remote_id: id,
            partial: p,
            full: f,
            error: None,
        });
    }
    Ok(out)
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
    // Counters accumulate over stages and batches.
    progress.files_total.fetch_add(tasks.len() as u64, Relaxed);
    let bytes_to_read = |t: &Task| {
        if partial_stage && t.size > SMALL_FILE {
            2 * hash::PARTIAL_BLOCK
        } else {
            t.size
        }
    };
    progress
        .bytes_total
        .fetch_add(tasks.iter().map(bytes_to_read).sum(), Relaxed);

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

        // Short transactions, also while waiting on slow disks: other
        // writers (adding a folder, photo fingerprints…) wait at most this.
        const COMMIT_EVERY: Duration = Duration::from_millis(500);
        let conn = &index.conn;
        let mut open_since: Option<Instant> = None;
        loop {
            let (n, outcome, read) = match rx.recv_timeout(COMMIT_EVERY) {
                Ok(m) => m,
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                    if open_since.take().is_some() {
                        conn.execute_batch("COMMIT")?;
                    }
                    continue;
                }
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            };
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
            if open_since.is_none() {
                conn.execute_batch("BEGIN")?;
                open_since = Some(Instant::now());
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
            if open_since.is_some_and(|t| t.elapsed() >= COMMIT_EVERY) {
                conn.execute_batch("COMMIT")?;
                open_since = None;
            }
        }
        if open_since.is_some() {
            conn.execute_batch("COMMIT")?;
        }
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
    /// On another node.
    pub remote: bool,
    /// Shares its data with another member of the group (hard link, clone).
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

/// One page of duplicate groups plus totals over all of them.
#[derive(Debug, Clone, Serialize)]
pub struct DupPage {
    pub total: usize,
    pub reclaimable: u64,
    pub items: Vec<DupGroup>,
}

/// Groups of identical files, largest reclaimable space first, from the
/// `dup_groups` table maintained by [`crate::twins::analyze`]; only the
/// requested page is materialised.
pub fn duplicates_page(
    index: &Index,
    min_size: u64,
    offset: usize,
    limit: usize,
) -> Result<DupPage, IndexError> {
    let min = min_size.max(1) as i64;
    let (total, reclaimable): (i64, i64) = index.conn.query_row(
        "SELECT count(*), coalesce(sum(reclaim), 0) FROM dup_groups WHERE size >= ?1",
        [min],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let heads: Vec<Vec<u8>> = index
        .conn
        .prepare_cached(
            "SELECT full_h FROM dup_groups WHERE size >= ?1
             ORDER BY reclaim DESC, full_h LIMIT ?2 OFFSET ?3",
        )?
        .query_map(
            params![min, limit.min(i64::MAX as usize) as i64, offset as i64],
            |r| r.get(0),
        )?
        .collect::<Result<_, _>>()?;

    let items = materialize(index, heads, min)?;
    Ok(DupPage {
        total: total as usize,
        reclaimable: reclaimable as u64,
        items,
    })
}

/// `(id, volume_id, parent_id, name, size, dev, inode)`; `(0, -place)` for
/// shared data.
type MemberRow = (i64, i64, i64, Vec<u8>, i64, Option<i64>, Option<i64>);

/// Builds the groups for the given full digests.
fn materialize(index: &Index, heads: Vec<Vec<u8>>, min: i64) -> Result<Vec<DupGroup>, IndexError> {
    let volumes: HashMap<i64, String> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect();
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut members = index.conn.prepare_cached(
        "SELECT id, volume_id, parent_id, name, size,
                CASE WHEN place > 0 THEN 0 ELSE dev END, CASE WHEN place > 0 THEN -place ELSE inode END
         FROM entries WHERE full_h = ?1 AND kind = 0 AND size >= ?2 AND ignored = 0",
    )?;

    let mut items = Vec::with_capacity(heads.len());
    for h in heads {
        let rows: Vec<MemberRow> = members
            .query_map(params![h, min], |r| {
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
        let mut count: HashMap<Physical, usize> = HashMap::new();
        let phys_of = |row: &MemberRow| match (row.5, row.6) {
            (Some(d), Some(i)) => (row.1, d, i),
            _ => (row.1, -1, -row.0),
        };
        for row in &rows {
            *count.entry(phys_of(row)).or_default() += 1;
        }
        let size = rows.first().map_or(0, |r| r.4 as u64);
        let mut files = Vec::with_capacity(rows.len());
        for row in &rows {
            let (id, volume_id, parent, name) = (row.0, row.1, row.2, &row.3);
            let rel = resolver.child(parent, name)?;
            let volume = volumes.get(&volume_id).cloned().unwrap_or_default();
            let loc = locator.locate(volume_id, &rel);
            files.push(DupFile {
                entry_id: id,
                volume_id,
                online: loc.online,
                remote: loc.remote,
                path: loc.path,
                volume,
                hardlink: count[&phys_of(row)] > 1,
            });
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        items.push(DupGroup {
            hash: h.iter().map(|b| format!("{b:02x}")).collect(),
            size,
            reclaimable: size * (count.len() as u64 - 1),
            files,
        });
    }
    Ok(items)
}

/// Groups in digest order after `after` (keyset pagination: one pass over
/// the index, whatever its size). Returns the groups and the cursor for the
/// next call (`None` when done).
pub fn groups_after(
    index: &Index,
    min_size: u64,
    after: Option<&[u8]>,
    limit: usize,
) -> Result<(Vec<DupGroup>, Option<Vec<u8>>), IndexError> {
    let min = min_size.max(1) as i64;
    let heads: Vec<Vec<u8>> = index
        .conn
        .prepare_cached(
            "SELECT full_h FROM dup_groups WHERE full_h > ?1 AND size >= ?2
             ORDER BY full_h LIMIT ?3",
        )?
        .query_map(params![after.unwrap_or(&[]), min, limit as i64], |r| {
            r.get(0)
        })?
        .collect::<Result<_, _>>()?;
    let cursor = heads.last().cloned();
    let groups = materialize(index, heads, min)?;
    Ok((groups, cursor))
}

/// The group of identical files with this full digest (hex), if any.
pub fn group(index: &Index, hash: &str) -> Result<Option<DupGroup>, IndexError> {
    let Some(h) = crate::util::from_hex(hash) else {
        return Ok(None);
    };
    let known: bool = index.conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM dup_groups WHERE full_h = ?1)",
        [&h],
        |r| r.get(0),
    )?;
    if !known {
        return Ok(None);
    }
    Ok(materialize(index, vec![h], 1)?.pop())
}

/// All groups of identical files (see [`duplicates_page`] for large indexes).
pub fn find_duplicates(index: &Index, min_size: u64) -> Result<Vec<DupGroup>, IndexError> {
    Ok(duplicates_page(index, min_size, 0, usize::MAX)?.items)
}
