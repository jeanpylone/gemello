//! Every file fingerprinted, in the background, and checked again from time
//! to time (SPEC F7, lot C): a file whose contents changed while its size and
//! date did not is damaged.
//!
//! One reader at a time, at a limited speed, only while the machine's index
//! is otherwise idle; results are saved in small batches.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::hash::{self, Full, SMALL_FILE};
use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::settings;
use crate::util::{now_secs, to_nanos};

const KEY: &str = "background";
/// Files read before the results are saved.
const BATCH: usize = 64;
/// Metadata of photos, music and videos: that long at a time.
const MEDIA: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Fingerprint every file (not only possible duplicates).
    pub enabled: bool,
    /// Read every file again after this many days to check it (0: never).
    pub verify_days: u32,
    /// Reading speed, MiB per second (0: as fast as the disk goes).
    pub mib_per_s: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            verify_days: 180,
            mib_per_s: 40,
        }
    }
}

pub fn config(index: &Index) -> Result<Config, IndexError> {
    Ok(settings::get(index, KEY)?.unwrap_or_default())
}

pub fn set_config(index: &Index, c: &Config) -> Result<(), IndexError> {
    settings::set(index, KEY, c)
}

/// What the worker is doing.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Live {
    pub running: bool,
    /// Waiting for the machine to be idle (scan, analysis, actions).
    pub paused: bool,
    /// The file being read.
    pub current: Option<String>,
    /// Since the worker started.
    pub hashed: u64,
    pub verified: u64,
    pub damaged: u64,
    pub bytes: u64,
}

/// The background worker; dropping it stops it.
pub struct Worker {
    stop: Arc<AtomicBool>,
    live: Arc<Mutex<Live>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Worker {
    /// Starts it on the index at `index_path`; `idle` says whether it may
    /// read now.
    pub fn start(index_path: PathBuf, idle: Box<dyn Fn() -> bool + Send + Sync>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let live = Arc::new(Mutex::new(Live {
            running: true,
            ..Live::default()
        }));
        let (s, l) = (stop.clone(), live.clone());
        let _ = std::thread::Builder::new()
            .name("fingerprints".into())
            .spawn(move || run(&index_path, &*idle, &s, &l));
        Self { stop, live }
    }

    pub fn live(&self) -> Live {
        self.live.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

fn run(path: &std::path::Path, idle: &dyn Fn() -> bool, stop: &AtomicBool, live: &Mutex<Live>) {
    let set = |f: &mut dyn FnMut(&mut Live)| f(&mut live.lock().unwrap_or_else(|e| e.into_inner()));
    let mut wait = Duration::from_secs(20);
    // Media metadata: looked for again 5 min after a pass that found none.
    let mut media_at = Instant::now();
    let mut signs_at = Instant::now();
    loop {
        let until = Instant::now() + wait;
        while Instant::now() < until {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let idx = match Index::open(path) {
            Ok(i) => i,
            Err(e) => {
                eprintln!("[gemello] fingerprints: {e}");
                wait = Duration::from_secs(60);
                continue;
            }
        };
        let cfg = config(&idx).unwrap_or_default();
        if !cfg.enabled {
            set(&mut |l| {
                l.paused = false;
                l.current = None;
            });
            wait = Duration::from_secs(60);
            continue;
        }
        if !idle() {
            set(&mut |l| {
                l.paused = true;
                l.current = None;
            });
            wait = Duration::from_secs(15);
            continue;
        }
        set(&mut |l| l.paused = false);
        let mut media_read = 0;
        if Instant::now() >= media_at {
            let go = || !stop.load(Ordering::SeqCst) && idle();
            // A few KB of each: thousands of them pass while the contents of
            // one batch below are read.
            let end = Instant::now() + MEDIA;
            match crate::media::read_again(&idx) {
                Ok(0) => {}
                Ok(n) => {
                    eprintln!("[gemello] a better ffmpeg: {n} videos and sounds read again");
                    signs_at = Instant::now();
                }
                Err(e) => eprintln!("[gemello] media: {e}"),
            }
            while go() && Instant::now() < end {
                match crate::media::run_batch(&idx, BATCH, &go) {
                    Ok(0) => {
                        media_at = Instant::now() + Duration::from_secs(300);
                        break;
                    }
                    Ok(n) => media_read += n,
                    Err(e) => {
                        eprintln!("[gemello] media: {e}");
                        media_at = Instant::now() + Duration::from_secs(600);
                        break;
                    }
                }
            }
        }
        // Then what tells versions of a file apart, for a while at a time.
        if Instant::now() >= signs_at {
            let go = || !stop.load(Ordering::SeqCst) && idle();
            match crate::alike::run_batch(&idx, Duration::from_secs(10), &go) {
                Ok(0) => signs_at = Instant::now() + Duration::from_secs(300),
                Ok(n) => media_read += n,
                Err(e) => {
                    eprintln!("[gemello] versions: {e}");
                    signs_at = Instant::now() + Duration::from_secs(600);
                }
            }
        }
        let due = (cfg.verify_days > 0).then(|| now_secs() - i64::from(cfg.verify_days) * 86_400);
        let jobs = match pick(&idx, due, BATCH) {
            Ok(j) => j,
            Err(e) => {
                eprintln!("[gemello] fingerprints: {e}");
                wait = Duration::from_secs(60);
                continue;
            }
        };
        if jobs.is_empty() {
            set(&mut |l| l.current = None);
            wait = Duration::from_secs(if media_read > 0 { 1 } else { 600 });
            if media_read == 0 {
                // Wake up for new media files sooner than for fingerprints.
                wait = wait.min(
                    media_at
                        .min(signs_at)
                        .saturating_duration_since(Instant::now())
                        .max(Duration::from_secs(30)),
                );
            }
            continue;
        }
        let mut throttle = Throttle::new(cfg.mib_per_s);
        let mut done = Vec::with_capacity(jobs.len());
        for job in jobs {
            if stop.load(Ordering::SeqCst) || !idle() {
                break;
            }
            set(&mut |l| l.current = Some(job.path.display().to_string()));
            let mut blocks = 0u32;
            let outcome = read(&job, &mut |n| {
                throttle.took(n);
                blocks += 1;
                // Give way quickly to a scan or an action.
                !(blocks % 16 == 0 && (stop.load(Ordering::SeqCst) || !idle()))
            });
            if matches!(outcome, Outcome::Stopped) {
                break;
            }
            set(&mut |l| {
                l.bytes += job.size;
                match &outcome {
                    Outcome::Hashed(..) => l.hashed += 1,
                    Outcome::Same => l.verified += 1,
                    Outcome::Damaged(_) => l.damaged += 1,
                    _ => {}
                }
            });
            done.push((job, outcome));
        }
        if let Err(e) = store(&idx, &done) {
            eprintln!("[gemello] fingerprints: {e}");
        } else if !done.is_empty() {
            // Files are signed once they have their digest.
            signs_at = signs_at.min(Instant::now() + Duration::from_secs(30));
        }
        set(&mut |l| l.current = None);
        wait = Duration::from_secs(1);
    }
}

struct Throttle {
    per_s: f64,
    start: Instant,
    bytes: f64,
}

impl Throttle {
    fn new(mib_per_s: u32) -> Self {
        Self {
            per_s: f64::from(mib_per_s) * 1_048_576.0,
            start: Instant::now(),
            bytes: 0.0,
        }
    }
    fn took(&mut self, n: usize) {
        if self.per_s <= 0.0 {
            return;
        }
        self.bytes += n as f64;
        let due = Duration::from_secs_f64(self.bytes / self.per_s);
        if let Some(d) = due.checked_sub(self.start.elapsed()) {
            std::thread::sleep(d);
        }
    }
}

#[derive(Debug)]
pub(crate) struct Job {
    id: i64,
    path: PathBuf,
    size: u64,
    mtime: i64,
    /// Known digest: this is a check.
    expected: Option<Full>,
    has_partial: bool,
}

#[derive(Debug)]
pub(crate) enum Outcome {
    Hashed(Option<[u8; 16]>, Full),
    Same,
    Damaged(Full),
    /// Modified since the scan, gone or unreadable: tried again later.
    Skipped,
    Stopped,
}

/// The next files to read on this machine's disks: never fingerprinted
/// first, then those due for a check.
pub(crate) fn pick(index: &Index, due: Option<i64>, n: usize) -> Result<Vec<Job>, IndexError> {
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let now = now_secs();
    // Unreadable files are tried again after a week.
    let retry = now - 7 * 86_400;
    let volumes: Vec<i64> = index
        .volumes()?
        .into_iter()
        .filter(|v| !v.remote && locator.is_online(v.id))
        .map(|v| v.id)
        .collect();
    type Row = (i64, i64, Vec<u8>, i64, i64, Option<Vec<u8>>, bool);
    let mut rows: Vec<(i64, Row)> = Vec::new();
    for &v in &volumes {
        let mut q = index.conn.prepare_cached(
            "SELECT id, parent_id, name, size, mtime, NULL, partial_h IS NOT NULL FROM entries
             WHERE volume_id = ?1 AND kind = 0 AND full_h IS NULL AND size > 0
               AND (checked IS NULL OR checked < ?2)
             ORDER BY checked LIMIT ?3",
        )?;
        let found = q.query_map(params![v, retry, n as i64], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?;
        for r in found {
            rows.push((v, r?));
        }
        if rows.len() >= n {
            break;
        }
    }
    if rows.is_empty()
        && let Some(due) = due
    {
        for &v in &volumes {
            let mut q = index.conn.prepare_cached(
                "SELECT e.id, e.parent_id, e.name, e.size, e.mtime, e.full_h, 1 FROM entries e
                 WHERE e.volume_id = ?1 AND e.kind = 0 AND e.full_h IS NOT NULL
                   AND (e.checked IS NULL OR e.checked < ?2)
                   AND NOT EXISTS (SELECT 1 FROM integrity i WHERE i.entry_id = e.id)
                 ORDER BY e.checked LIMIT ?3",
            )?;
            let found = q.query_map(params![v, due, n as i64], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            })?;
            for r in found {
                rows.push((v, r?));
            }
            if rows.len() >= n {
                break;
            }
        }
    }
    let mut jobs = Vec::new();
    for (volume, (id, parent, name, size, mtime, full, has_partial)) in rows.into_iter().take(n) {
        let rel = resolver.child(parent, &name)?;
        let Some(path) = locator.resolve(volume, &rel) else {
            continue;
        };
        jobs.push(Job {
            id,
            path,
            size: size.max(0) as u64,
            mtime,
            expected: full.and_then(|f| f.try_into().ok()),
            has_partial,
        });
    }
    Ok(jobs)
}

/// Reads one file.
pub(crate) fn read(job: &Job, each: &mut dyn FnMut(usize) -> bool) -> Outcome {
    let unchanged = || {
        std::fs::symlink_metadata(&job.path)
            .is_ok_and(|m| m.len() == job.size && to_nanos(m.modified()) == job.mtime)
    };
    if !unchanged() {
        return Outcome::Skipped;
    }
    let full = match hash::full_with(&job.path, each) {
        Ok(Some(f)) => f,
        Ok(None) => return Outcome::Stopped,
        Err(_) => return Outcome::Skipped,
    };
    // Modified while being read: the digest is of nothing in particular.
    if !unchanged() {
        return Outcome::Skipped;
    }
    match job.expected {
        Some(e) if e == full => Outcome::Same,
        Some(_) => Outcome::Damaged(full),
        None => {
            let partial = if job.has_partial {
                None
            } else if job.size <= SMALL_FILE {
                Some(hash::truncate(&full))
            } else {
                match hash::partial(&job.path, job.size) {
                    Ok(p) => Some(p),
                    Err(_) => return Outcome::Skipped,
                }
            };
            Outcome::Hashed(partial, full)
        }
    }
}

pub(crate) fn store(index: &Index, done: &[(Job, Outcome)]) -> Result<(), IndexError> {
    if done.is_empty() {
        return Ok(());
    }
    let now = now_secs();
    let tx = index.conn.unchecked_transaction()?;
    for (job, outcome) in done {
        // Only if the index still describes the file that was read.
        let same = "id = ?1 AND size = ?2 AND mtime = ?3";
        match outcome {
            Outcome::Hashed(p, f) => {
                tx.prepare_cached(&format!(
                    "UPDATE entries SET partial_h = coalesce(?4, partial_h), full_h = ?5, checked = ?6
                     WHERE {same} AND full_h IS NULL"
                ))?
                .execute(params![
                    job.id,
                    job.size as i64,
                    job.mtime,
                    p.as_ref().map(|x| &x[..]),
                    &f[..],
                    now
                ])?;
            }
            Outcome::Same => {
                tx.prepare_cached(&format!("UPDATE entries SET checked = ?4 WHERE {same}"))?
                    .execute(params![job.id, job.size as i64, job.mtime, now])?;
            }
            Outcome::Damaged(found) => {
                let n = tx
                    .prepare_cached(&format!("UPDATE entries SET checked = ?4 WHERE {same}"))?
                    .execute(params![job.id, job.size as i64, job.mtime, now])?;
                if n > 0
                    && let Some(e) = job.expected
                {
                    tx.prepare_cached(
                        "INSERT OR REPLACE INTO integrity (entry_id, expected, found, seen)
                         VALUES (?1, ?2, ?3, ?4)",
                    )?
                    .execute(params![job.id, &e[..], &found[..], now])?;
                }
            }
            Outcome::Skipped => {
                tx.prepare_cached("UPDATE entries SET checked = ?2 WHERE id = ?1")?
                    .execute(params![job.id, now])?;
            }
            Outcome::Stopped => {}
        }
    }
    tx.commit()?;
    Ok(())
}

/// Reads now, without throttling, every file never fingerprinted and every
/// one last checked before `due` (unix seconds; tests, command line).
pub fn run_once(index: &Index, due: Option<i64>) -> Result<Live, IndexError> {
    let mut live = Live::default();
    // Files read by this run come last (checked now): once only they are
    // left, everything was read.
    let mut seen = std::collections::HashSet::new();
    loop {
        let jobs: Vec<Job> = pick(index, due, BATCH)?
            .into_iter()
            .filter(|j| seen.insert(j.id))
            .collect();
        if jobs.is_empty() {
            return Ok(live);
        }
        let done: Vec<_> = jobs
            .into_iter()
            .map(|j| {
                let o = read(&j, &mut |_| true);
                match &o {
                    Outcome::Hashed(..) => live.hashed += 1,
                    Outcome::Same => live.verified += 1,
                    Outcome::Damaged(_) => live.damaged += 1,
                    _ => {}
                }
                (j, o)
            })
            .collect();
        store(index, &done)?;
    }
}

/// How far the fingerprints and checks are, on every disk.
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub config: Config,
    /// Files with contents (not empty).
    pub files: u64,
    pub hashed: u64,
    /// Checked within the period (or fingerprinted within it).
    pub checked: u64,
    pub damaged: u64,
}

pub fn progress(index: &Index) -> Result<Progress, IndexError> {
    let config = config(index)?;
    let due = now_secs() - i64::from(config.verify_days.max(1)) * 86_400;
    // Counted on the indexes alone (the page asks every few seconds). Empty
    // files have no fingerprint.
    let (hashed, checked, unhashed, empty): (i64, i64, i64, i64) = index.conn.query_row(
        "SELECT count(*), coalesce(sum(checked >= ?1), 0),
                (SELECT count(*) FROM entries INDEXED BY entries_unhashed
                 WHERE kind = 0 AND full_h IS NULL),
                (SELECT count(*) FROM entries INDEXED BY entries_size WHERE kind = 0 AND size = 0)
         FROM entries INDEXED BY entries_checked WHERE kind = 0 AND full_h IS NOT NULL",
        [due],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let files = hashed + (unhashed - empty).max(0);
    Ok(Progress {
        config,
        files: files as u64,
        hashed: hashed as u64,
        checked: checked as u64,
        damaged: damaged_count(index)?,
    })
}

fn damaged_count(index: &Index) -> Result<u64, IndexError> {
    Ok(index.conn.query_row(
        "SELECT count(*) FROM integrity i JOIN entries e ON e.id = i.entry_id AND e.full_h = i.expected",
        [],
        |r| r.get::<_, i64>(0),
    )? as u64)
}

/// A damaged file.
#[derive(Debug, Clone, Serialize)]
pub struct Damaged {
    pub entry_id: i64,
    pub name: String,
    pub path: String,
    pub volume: String,
    pub size: u64,
    pub mtime: i64,
    pub seen: i64,
    /// Healthy copies (the expected contents) elsewhere.
    pub copies: Vec<crate::browse::Copy>,
}

pub fn damaged(index: &Index) -> Result<Vec<Damaged>, IndexError> {
    type Row = (i64, i64, i64, Vec<u8>, i64, i64, i64, Vec<u8>);
    let rows: Vec<Row> = index
        .conn
        .prepare(
            "SELECT e.id, e.volume_id, e.parent_id, e.name, e.size, e.mtime, i.seen, i.expected
             FROM integrity i JOIN entries e ON e.id = i.entry_id AND e.full_h = i.expected
             ORDER BY i.seen DESC LIMIT 1000",
        )?
        .query_map([], |r| {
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
        })?
        .collect::<Result<_, _>>()?;
    let locator = VolumeLocator::new(index)?;
    let names = crate::browse::volume_names(index)?;
    let mut resolver = PathResolver::new(index);
    let mut out = Vec::new();
    for (id, volume, parent, name, size, mtime, seen, expected) in rows {
        let rel = resolver.child(parent, &name)?;
        let at = locator.locate(volume, &rel);
        let copies = crate::browse::copies_of(index, &expected, id)?;
        out.push(Damaged {
            entry_id: id,
            name: String::from_utf8_lossy(&name).into_owned(),
            path: at.path,
            volume: names.get(&volume).cloned().unwrap_or_default(),
            size: size.max(0) as u64,
            mtime,
            seen,
            copies,
        });
    }
    Ok(out)
}

/// The digest found in a file reported damaged.
pub fn found(index: &Index, entry_id: i64) -> Result<Option<Vec<u8>>, IndexError> {
    Ok(index
        .conn
        .query_row(
            "SELECT found FROM integrity WHERE entry_id = ?1",
            [entry_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// [`accept`], asked by another machine about a file of this one: only the
/// contents its user saw. False when others were found since.
pub fn accept_found(index: &Index, entry_id: i64, seen: &[u8]) -> Result<bool, IndexError> {
    type Digests = (Option<Vec<u8>>, Option<Vec<u8>>);
    let row: Option<Digests> = index
        .conn
        .query_row(
            "SELECT e.full_h, i.found FROM entries e LEFT JOIN integrity i ON i.entry_id = e.id
             WHERE e.id = ?1 AND e.remote_id IS NULL",
            [entry_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match row {
        Some((_, Some(f))) if f == seen => accept(index, entry_id)?,
        // Accepted already.
        Some((Some(h), None)) => h == seen,
        _ => false,
    })
}

/// The user says the new contents are right (edited on purpose): they
/// become the file's fingerprint.
pub fn accept(index: &Index, entry_id: i64) -> Result<bool, IndexError> {
    let Some(found) = found(index, entry_id)? else {
        return Ok(false);
    };
    let tx = index.conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE entries SET full_h = ?2, partial_h = NULL, checked = ?3 WHERE id = ?1",
        params![entry_id, found, now_secs()],
    )?;
    tx.execute("DELETE FROM integrity WHERE entry_id = ?1", [entry_id])?;
    tx.commit()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepted_from_another_machine() {
        let idx = Index::open_in_memory().unwrap();
        let node = idx.local_node_id().unwrap();
        idx.conn
            .execute_batch(&format!(
                "INSERT INTO volumes (id, node_id, fs_uuid) VALUES (1, {node}, 'u');
                 INSERT INTO entries (id, volume_id, name, kind, size, mtime, full_h, changed_rev)
                   VALUES (5, 1, x'61', 0, 1, 1, x'01', 1);
                 INSERT INTO integrity VALUES (5, x'01', x'02', 42);"
            ))
            .unwrap();
        assert!(
            !accept_found(&idx, 5, &[3]).unwrap(),
            "other contents since"
        );
        assert!(accept_found(&idx, 5, &[2]).unwrap());
        assert!(accept_found(&idx, 5, &[2]).unwrap(), "asked twice");
        assert_eq!(found(&idx, 5).unwrap(), None);
        assert!(!accept_found(&idx, 6, &[2]).unwrap(), "unknown file");
    }

    #[test]
    fn throttle_waits() {
        let mut t = Throttle::new(1);
        let s = Instant::now();
        t.took(1_048_576 / 4);
        assert!(s.elapsed() >= Duration::from_millis(200));
        let mut t = Throttle::new(0);
        let s = Instant::now();
        t.took(1 << 30);
        assert!(s.elapsed() < Duration::from_millis(50));
    }
}
