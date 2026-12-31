//! Incremental, parallel scanner (SPEC F2).
//!
//! Walker threads list directories and stat their children; a single writer
//! (the calling thread) diffs each listing against the index, applies the
//! changes in batched transactions and hands sub-directories back to the
//! walkers together with their entry id — so no path table is kept in memory.
//!
//! A file whose `(size, mtime, inode)` is unchanged keeps its digests. Entries
//! that disappeared are deleted with their whole subtree, unless they only
//! changed names; what was known of those that moved follows (`moves`).

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use globset::{Glob, GlobSet, GlobSetBuilder};
use rusqlite::{Connection, params};
use serde::Serialize;

use crate::index::{Index, IndexError, Kind};
use crate::moves::{Moves, Same};
use crate::util::{os_to_bytes, to_nanos};
use crate::volume;

/// Names excluded by default: NAS system folders, trash, quarantine (SPEC F1.5).
pub const DEFAULT_EXCLUDES: &[&str] = &[
    "@eaDir",
    "#recycle",
    "@Recycle",
    "@Recently-Snapshot",
    ".@__thumb",
    ".snapshot",
    ".gemello-quarantine",
    "$RECYCLE.BIN",
    "System Volume Information",
    "lost+found",
    ".Trash-*",
    ".Trashes",
];

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{0} is not a directory")]
    NotADirectory(PathBuf),
    #[error("invalid exclude pattern: {0}")]
    Pattern(#[from] globset::Error),
    #[error(transparent)]
    Index(#[from] IndexError),
}

impl From<rusqlite::Error> for ScanError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Index(e.into())
    }
}

#[derive(Debug, Clone)]
pub struct ScanOptions {
    /// Number of walker threads (I/O latency bound: more helps on network shares).
    pub jobs: usize,
    /// Glob patterns matched against entry names.
    pub excludes: Vec<String>,
    /// Also apply [`DEFAULT_EXCLUDES`].
    pub default_excludes: bool,
    /// Only re-list the root and the sub-folders that are new to the index
    /// (rescan of the folders a file system watcher reported as changed).
    pub shallow: bool,
    /// Folders left out (canonical paths): neither listed nor kept.
    pub skip: Vec<PathBuf>,
    /// What left and what came, to be shared by scans following each other.
    pub moves: Arc<Moves>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            jobs: 8,
            excludes: Vec::new(),
            default_excludes: true,
            shallow: false,
            skip: Vec::new(),
            moves: Arc::default(),
        }
    }
}

/// Live counters, readable from another thread for progress display.
#[derive(Debug, Default)]
pub struct ScanProgress {
    pub dirs: AtomicU64,
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub added: AtomicU64,
    pub changed: AtomicU64,
    pub removed: AtomicU64,
    pub errors: AtomicU64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ScanStats {
    pub dirs: u64,
    pub files: u64,
    pub bytes: u64,
    pub added: u64,
    pub changed: u64,
    pub removed: u64,
    pub errors: u64,
    pub elapsed_ms: u64,
}

impl ScanProgress {
    pub fn snapshot(&self) -> ScanStats {
        ScanStats {
            dirs: self.dirs.load(Relaxed),
            files: self.files.load(Relaxed),
            bytes: self.bytes.load(Relaxed),
            added: self.added.load(Relaxed),
            changed: self.changed.load(Relaxed),
            removed: self.removed.load(Relaxed),
            errors: self.errors.load(Relaxed),
            elapsed_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanReport {
    pub volume_id: i64,
    pub volume: volume::VolumeId,
    pub root: PathBuf,
    pub rev: i64,
    pub stats: ScanStats,
}

/// Scans the directory `root` into `index`.
pub fn scan(
    index: &mut Index,
    root: &Path,
    opts: &ScanOptions,
    progress: &ScanProgress,
) -> Result<ScanReport, ScanError> {
    let started = Instant::now();
    let io_err = |source| ScanError::Io {
        path: root.to_path_buf(),
        source,
    };
    let canon = fs::canonicalize(root).map_err(io_err)?;
    if !canon.is_dir() {
        return Err(ScanError::NotADirectory(canon));
    }
    let loc = volume::locate(&canon).map_err(io_err)?;
    let mut skip = volume::nested_mount_points(&canon);
    skip.extend(opts.skip.iter().cloned());
    if opts.default_excludes {
        skip.extend(crate::trash::home().and_then(|t| fs::canonicalize(t).ok()));
    }
    let filter = Filter::new(opts, skip)?;

    opts.moves.expire();
    crate::adopt::adopt(index, &loc, &opts.moves)?;

    let node = index.local_node_id()?;
    let volume_id = index.upsert_volume(node, &loc.volume, &loc.mount.mount_point)?;
    let (scan_id, rev) = index.begin_scan(volume_id)?;

    // Entry of the scan root, creating its ancestors as placeholders.
    let mut dir_id = index.volume_root(volume_id, rev)?;
    for c in loc.rel.components() {
        dir_id = index.ensure_dir(volume_id, dir_id, &os_to_bytes(c.as_os_str()), rev)?;
    }

    // The scan root is a real, scanned folder: record its metadata (unlike
    // the placeholders above it, whose mtime stays 0).
    if let Ok(m) = fs::metadata(&canon) {
        index.conn.execute(
            "UPDATE entries SET mtime = ?2 WHERE id = ?1",
            params![dir_id, to_nanos(m.modified()).max(1)],
        )?;
    }

    let result = walk(
        &index.conn,
        volume_id,
        rev,
        &canon,
        dir_id,
        opts,
        &filter,
        progress,
    );
    let mut stats = progress.snapshot();
    stats.elapsed_ms = started.elapsed().as_millis() as u64;
    let json = serde_json::to_string(&stats).unwrap_or_default();
    index.finish_scan(
        scan_id,
        if result.is_ok() { "done" } else { "failed" },
        &json,
    )?;
    result?;

    Ok(ScanReport {
        volume_id,
        volume: loc.volume,
        root: canon,
        rev,
        stats,
    })
}

// ---------------------------------------------------------------------------
// Walkers

struct Filter {
    globs: GlobSet,
    skip_dirs: HashSet<PathBuf>,
}

impl Filter {
    fn new(opts: &ScanOptions, skip_dirs: Vec<PathBuf>) -> Result<Self, globset::Error> {
        let mut b = GlobSetBuilder::new();
        if opts.default_excludes {
            for p in DEFAULT_EXCLUDES {
                b.add(Glob::new(p)?);
            }
        }
        for p in &opts.excludes {
            b.add(Glob::new(p)?);
        }
        Ok(Self {
            globs: b.build()?,
            skip_dirs: skip_dirs.into_iter().collect(),
        })
    }
}

struct Job {
    path: PathBuf,
    dir_id: i64,
    /// Walk everything below, even in a shallow scan (renamed folder).
    deep: bool,
}

struct Child {
    name: OsString,
    /// `None` when the entry could not be stat'ed: keep what the index has.
    meta: Option<Meta>,
}

#[derive(Clone, Copy)]
struct Meta {
    kind: Kind,
    size: i64,
    mtime: i64,
    inode: Option<i64>,
    dev: Option<i64>,
    nlink: Option<i64>,
}

struct Listing {
    job: Job,
    /// `Err` when the directory itself could not be read: keep its children.
    children: io::Result<Vec<Child>>,
}

fn walker(jobs: Receiver<Job>, out: Sender<Listing>, filter: &Filter, progress: &ScanProgress) {
    for job in jobs {
        let children = list_dir(&job.path, filter, progress);
        progress.dirs.fetch_add(1, Relaxed);
        if out.send(Listing { job, children }).is_err() {
            break;
        }
    }
}

fn list_dir(dir: &Path, filter: &Filter, progress: &ScanProgress) -> io::Result<Vec<Child>> {
    let mut out = Vec::new();
    #[cfg(windows)]
    let ids = crate::winid::list(dir);
    for entry in fs::read_dir(dir)? {
        let Ok(entry) = entry else {
            progress.errors.fetch_add(1, Relaxed);
            continue;
        };
        let name = entry.file_name();
        if filter.globs.is_match(&name) {
            continue;
        }
        // DirEntry::metadata does not follow symlinks.
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => {
                progress.errors.fetch_add(1, Relaxed);
                out.push(Child { name, meta: None });
                continue;
            }
        };
        let ft = meta.file_type();
        let kind = if ft.is_dir() {
            if filter.skip_dirs.contains(&entry.path()) {
                continue; // another file system is mounted here
            }
            Kind::Dir
        } else if ft.is_file() {
            Kind::File
        } else if ft.is_symlink() {
            Kind::Symlink
        } else {
            continue; // sockets, fifos, devices
        };
        // The listing may give an old date for a folder that changed lately
        // (NTFS writes it there later): a renamed one would look new.
        #[cfg(windows)]
        let meta = match kind {
            Kind::Dir => fs::symlink_metadata(entry.path()).unwrap_or(meta),
            _ => meta,
        };
        let size = if kind == Kind::File { meta.len() } else { 0 };
        if kind == Kind::File {
            progress.files.fetch_add(1, Relaxed);
            progress.bytes.fetch_add(size, Relaxed);
        }
        #[cfg(unix)]
        let (inode, dev, nlink) = {
            use std::os::unix::fs::MetadataExt;
            (
                Some(meta.ino() as i64),
                Some(meta.dev() as i64),
                Some(meta.nlink() as i64),
            )
        };
        #[cfg(windows)]
        let (inode, dev, nlink) = (ids.files.get(&name).copied(), ids.disk, None);
        #[cfg(not(any(unix, windows)))]
        let (inode, dev, nlink) = (None, None, None);
        out.push(Child {
            name,
            meta: Some(Meta {
                kind,
                size: size as i64,
                mtime: to_nanos(meta.modified()),
                inode,
                dev,
                nlink,
            }),
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Writer

#[allow(clippy::too_many_arguments)]
fn walk(
    conn: &Connection,
    volume_id: i64,
    rev: i64,
    root: &Path,
    root_id: i64,
    opts: &ScanOptions,
    filter: &Filter,
    progress: &ScanProgress,
) -> Result<(), ScanError> {
    let (job_tx, job_rx) = unbounded::<Job>();
    let (list_tx, list_rx) = bounded::<Listing>(1024);

    std::thread::scope(|s| {
        for _ in 0..opts.jobs.max(1) {
            let (jobs, out) = (job_rx.clone(), list_tx.clone());
            s.spawn(move || walker(jobs, out, filter, progress));
        }
        drop(list_tx);
        drop(job_rx);

        let result = write_loop(
            conn, volume_id, rev, root, root_id, &job_tx, &list_rx, progress, opts,
        );
        // Release the walkers whatever happened.
        drop(job_tx);
        drop(list_rx);
        result
    })
}

#[allow(clippy::too_many_arguments)]
fn write_loop(
    conn: &Connection,
    volume_id: i64,
    rev: i64,
    root: &Path,
    root_id: i64,
    jobs: &Sender<Job>,
    listings: &Receiver<Listing>,
    progress: &ScanProgress,
    opts: &ScanOptions,
) -> Result<(), ScanError> {
    const COMMIT_EVERY: Duration = Duration::from_millis(500);

    jobs.send(Job {
        path: root.to_path_buf(),
        dir_id: root_id,
        deep: !opts.shallow,
    })
    .expect("walkers alive");
    let mut pending = 1usize;

    // Short transactions, also while waiting on a slow listing (network or
    // FUSE file systems): other writers wait at most about COMMIT_EVERY.
    let mut open_since: Option<Instant> = None;
    let mut w = Writer {
        conn,
        volume_id,
        rev,
        progress,
        moves: &opts.moves,
    };
    while pending > 0 {
        let listing = match listings.recv_timeout(COMMIT_EVERY) {
            Ok(l) => l,
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                if open_since.take().is_some() {
                    conn.execute_batch("COMMIT")?;
                }
                continue;
            }
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                panic!("walkers alive while jobs are pending")
            }
        };
        pending -= 1;
        if open_since.is_none() {
            conn.execute_batch("BEGIN")?;
            open_since = Some(Instant::now());
        }
        let subdirs = match w.apply(listing) {
            Ok(s) => s,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                return Err(e);
            }
        };
        pending += subdirs.len();
        for j in subdirs {
            jobs.send(j).expect("walkers alive");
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
}

struct Writer<'a> {
    conn: &'a Connection,
    volume_id: i64,
    rev: i64,
    progress: &'a ScanProgress,
    moves: &'a Moves,
}

struct Existing {
    id: i64,
    kind: i64,
    size: i64,
    mtime: i64,
    inode: Option<i64>,
    dev: Option<i64>,
    nlink: Option<i64>,
}

impl Writer<'_> {
    /// Diffs one directory listing against the index; returns the
    /// sub-directories to walk next.
    fn apply(&mut self, listing: Listing) -> Result<Vec<Job>, ScanError> {
        let Listing { job, children } = listing;
        let Ok(children) = children else {
            self.progress.errors.fetch_add(1, Relaxed);
            return Ok(Vec::new());
        };

        let mut existing: HashMap<Vec<u8>, Existing> = HashMap::new();
        {
            let mut stmt = self.conn.prepare_cached(
                "SELECT id, name, kind, size, mtime, inode, dev, nlink FROM entries WHERE parent_id = ?1",
            )?;
            let rows = stmt.query_map([job.dir_id], |r| {
                Ok((
                    r.get::<_, Vec<u8>>(1)?,
                    Existing {
                        id: r.get(0)?,
                        kind: r.get(2)?,
                        size: r.get(3)?,
                        mtime: r.get(4)?,
                        inode: r.get(5)?,
                        dev: r.get(6)?,
                        nlink: r.get(7)?,
                    },
                ))
            })?;
            for row in rows {
                let (name, e) = row?;
                existing.insert(name, e);
            }
        }

        let mut subdirs = Vec::new();
        let mut walk = |name: &OsString, dir_id, deep| {
            subdirs.push(Job {
                path: job.path.join(name),
                dir_id,
                deep,
            })
        };
        let mut news = Vec::new();
        for child in children {
            let key = os_to_bytes(&child.name);
            let old = existing.remove(&key);
            let Some(m) = child.meta else {
                continue; // unreadable: leave the index as it is
            };
            match old {
                Some(e) if e.kind == m.kind as i64 => {
                    self.update(&e, &m)?;
                    if m.kind == Kind::Dir && job.deep {
                        walk(&child.name, e.id, true);
                    }
                }
                old => {
                    if let Some(e) = old {
                        self.remove(e.id)?;
                    }
                    news.push((child.name, key, m));
                }
            }
        }

        // Renamed: a name is gone, another came with the same inode and date.
        let mut renamed: HashMap<Same, Vec<Vec<u8>>> = HashMap::new();
        if !news.is_empty() {
            for (name, e) in &existing {
                if let Some(s) = self.same(e.kind, e.size, e.mtime, e.inode) {
                    renamed.entry(s).or_default().push(name.clone());
                }
            }
        }
        for (name, key, m) in news {
            let old = self
                .same(m.kind as i64, m.size, m.mtime, m.inode)
                .and_then(|s| renamed.get_mut(&s)?.pop())
                .and_then(|n| Some((existing.remove(&n)?, n)));
            let id = match old {
                Some((e, was)) => {
                    self.rename(&e, &was, &key, &m)?;
                    e.id
                }
                None => self.insert(job.dir_id, &key, &m)?,
            };
            if m.kind == Kind::Dir {
                walk(&name, id, true);
            }
        }
        for e in existing.into_values() {
            self.remove(e.id)?;
        }
        Ok(subdirs)
    }

    fn same(&self, kind: i64, size: i64, mtime: i64, inode: Option<i64>) -> Option<Same> {
        (mtime != 0).then_some(Same {
            volume: self.volume_id,
            inode: inode?,
            kind,
            size,
            mtime,
        })
    }

    /// Same file or folder, other name: it keeps all that is known of it.
    fn rename(&mut self, e: &Existing, was: &[u8], name: &[u8], m: &Meta) -> Result<(), ScanError> {
        self.conn
            .prepare_cached("UPDATE entries SET name = ?2, dev = ?3, nlink = ?4 WHERE id = ?1")?
            .execute(params![e.id, name, m.dev, m.nlink])?;
        // What a file says of itself is read according to its extension.
        let ext = |n: &[u8]| {
            n.rsplit(|&b| b == b'.')
                .next()
                .map(<[u8]>::to_ascii_lowercase)
        };
        if m.kind == Kind::File && ext(was) != ext(name) {
            for table in ["phashes", "meta"] {
                self.conn
                    .prepare_cached(&format!("DELETE FROM {table} WHERE entry_id = ?1"))?
                    .execute([e.id])?;
            }
        }
        self.progress.changed.fetch_add(1, Relaxed);
        Ok(())
    }

    fn insert(&mut self, parent: i64, name: &[u8], m: &Meta) -> Result<i64, ScanError> {
        self.conn
            .prepare_cached(
                "INSERT INTO entries (volume_id, parent_id, name, kind, size, mtime, inode, dev, nlink, changed_rev)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )?
            .execute(params![
                self.volume_id,
                parent,
                name,
                m.kind as i64,
                m.size,
                m.mtime,
                m.inode,
                m.dev,
                m.nlink,
                self.rev
            ])?;
        let id = self.conn.last_insert_rowid();
        if let Some(s) = self.same(m.kind as i64, m.size, m.mtime, m.inode) {
            self.moves.came(self.conn, s, id)?;
        }
        self.progress.added.fetch_add(1, Relaxed);
        Ok(id)
    }

    fn update(&mut self, e: &Existing, m: &Meta) -> Result<(), ScanError> {
        // Indexed before those numbers were known (Windows, until 0.1.45).
        let other = e.inode.is_some() && e.inode != m.inode;
        let content_changed =
            m.kind == Kind::File && (e.size != m.size || e.mtime != m.mtime || other);
        if content_changed {
            // Another file under this name: the former one may be elsewhere.
            if other {
                self.moves.leaves(self.conn, e.id)?;
            }
            self.conn
                .prepare_cached(
                    "UPDATE entries SET size = ?2, mtime = ?3, inode = ?4, dev = ?5, nlink = ?6,
                       partial_h = NULL, full_h = NULL, place = NULL, changed_rev = ?7
                     WHERE id = ?1",
                )?
                .execute(params![
                    e.id, m.size, m.mtime, m.inode, m.dev, m.nlink, self.rev
                ])?;
            if other && let Some(s) = self.same(m.kind as i64, m.size, m.mtime, m.inode) {
                self.moves.came(self.conn, s, e.id)?;
            }
            self.progress.changed.fetch_add(1, Relaxed);
        } else if e.mtime != m.mtime || e.dev != m.dev || e.nlink != m.nlink || e.inode != m.inode {
            // Metadata only (directory mtime, device number after reboot, link count).
            self.conn
                .prepare_cached(
                    "UPDATE entries SET mtime = ?2, inode = ?3, dev = ?4, nlink = ?5 WHERE id = ?1",
                )?
                .execute(params![e.id, m.mtime, m.inode, m.dev, m.nlink])?;
        }
        Ok(())
    }

    fn remove(&mut self, id: i64) -> Result<(), ScanError> {
        self.moves.leaves(self.conn, id)?;
        let n = delete_subtree(self.conn, id)?;
        self.progress.removed.fetch_add(n as u64, Relaxed);
        Ok(())
    }
}

/// Like [`delete_subtree`], in transactions of a few thousand rows, so that
/// removing millions of entries (an excluded backup folder) neither holds
/// the index for minutes nor grows the journal by gigabytes.
pub(crate) fn delete_subtree_batched(conn: &Connection, id: i64) -> Result<usize, rusqlite::Error> {
    // Top-down order; deleted bottom-up (children before their parent).
    let mut ids = vec![id];
    {
        let mut kids = conn.prepare_cached("SELECT id FROM entries WHERE parent_id = ?1")?;
        let mut i = 0;
        while i < ids.len() {
            let found: Vec<i64> = kids
                .query_map([ids[i]], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            ids.extend(found);
            i += 1;
        }
    }
    let mut del = conn.prepare_cached("DELETE FROM entries WHERE id = ?1")?;
    for chunk in ids.rchunks(5000) {
        conn.execute_batch("BEGIN")?;
        let res = chunk
            .iter()
            .rev()
            .try_for_each(|id| del.execute([id]).map(|_| ()));
        match res {
            Ok(()) => conn.execute_batch("COMMIT")?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                return Err(e);
            }
        }
    }
    Ok(ids.len())
}

/// Deletes an entry and all its descendants; returns the number of rows.
pub(crate) fn delete_subtree(conn: &Connection, id: i64) -> Result<usize, rusqlite::Error> {
    conn.prepare_cached(
        "WITH RECURSIVE sub(id) AS (
           SELECT ?1 UNION ALL SELECT e.id FROM entries e JOIN sub ON e.parent_id = sub.id
         )
         DELETE FROM entries WHERE id IN sub",
    )?
    .execute([id])
}
