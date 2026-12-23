//! Keeps folders up to date without manual scans (SPEC §19).
//!
//! Every folder gets a full incremental scan when the engine starts (catching
//! up with what changed while it was off), then a file system watcher
//! (inotify, FSEvents, ReadDirectoryChangesW) reports changes: only the
//! folders it names are re-listed (shallow rescans), batched once things are
//! quiet. The duplicate analysis follows, throttled so a busy disk does not
//! keep it running.
//!
//! Where watching cannot work — network file systems (changes made by other
//! machines are not reported), too many folders for the OS watch limit — the
//! folder is rescanned periodically instead. Watched folders also get a
//! safety rescan now and then (watchers can drop events). Folders on a
//! removable drive that is not plugged in are skipped until it comes back.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, select, unbounded};
use globset::{Glob, GlobSet, GlobSetBuilder};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;

use crate::index::Index;
use crate::scan::{self, DEFAULT_EXCLUDES, ScanOptions, ScanProgress, ScanStats};
use crate::util::now_secs;
use crate::volume;

/// A folder to keep up to date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Root {
    /// Caller's identifier (e.g. the `folders` row).
    pub key: i64,
    pub path: PathBuf,
    /// Volume it must be on to be considered plugged in; `None`: any.
    pub fs_uuid: Option<String>,
}

/// What the engine needs from its host.
pub trait Hooks: Send + Sync + 'static {
    /// Folders to keep up to date (called again after [`AutoScan::reload`]).
    fn roots(&self) -> Vec<Root>;
    /// Runs `f` while holding whatever keeps other writers away from the
    /// index (and marks the host busy).
    fn exclusive(&self, f: &mut dyn FnMut());
    /// A scan of a root finished.
    fn scanned(&self, _key: i64, _result: Result<&ScanStats, &str>) {}
    /// Files changed: hash the new candidates (and analyse). Called inside
    /// [`Hooks::exclusive`].
    fn after_changes(&self) -> Result<(), String>;
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub index_path: PathBuf,
    /// Changes below these paths are ignored (Gemello's own data).
    pub ignore: Vec<PathBuf>,
    /// Use file system watchers at all.
    pub watch: bool,
    /// Rescan of folders that are not watched; `None`: only at start.
    pub poll_every: Option<Duration>,
    /// Safety rescan of watched folders; `None`: never.
    pub full_every: Option<Duration>,
    /// Above this many folders, poll instead of watching (the watch limit
    /// and kernel memory grow with each watched folder).
    pub max_watch_dirs: u64,
    /// Rescan once changes stopped for this long…
    pub quiet: Duration,
    /// …or at the latest this long after the first one.
    pub max_delay: Duration,
}

impl Settings {
    pub fn new(index_path: PathBuf) -> Self {
        Self {
            index_path,
            ignore: Vec::new(),
            watch: true,
            poll_every: Some(Duration::from_secs(3600)),
            full_every: Some(Duration::from_secs(24 * 3600)),
            max_watch_dirs: 250_000,
            quiet: Duration::from_secs(10),
            max_delay: Duration::from_secs(120),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Not scanned yet since the engine started.
    Pending,
    /// Changes are picked up as they happen.
    Watching,
    /// Rescanned periodically (see `reason`).
    Polling,
    /// Not reachable (unplugged drive, unmounted share).
    Offline,
}

/// Why a folder is polled instead of watched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Disabled,
    NetworkFs,
    TooManyDirs,
    WatchLimit,
    WatchFailed,
}

#[derive(Debug, Clone, Serialize)]
pub struct RootStatus {
    pub key: i64,
    pub mode: Mode,
    pub reason: Option<Reason>,
    /// A scan of this folder is running: its live counters.
    pub scanning: Option<ScanStats>,
    /// Folders reported changed, waiting for the next batch.
    pub pending: usize,
    /// Unix seconds of the last finished scan (full or partial).
    pub last_change_scan: Option<i64>,
    /// Unix seconds of the next periodic rescan.
    pub next_scan: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub roots: Vec<RootStatus>,
    /// Hashing and analysis after changes are running.
    pub analysing: bool,
    pub last_analysis: Option<i64>,
}

enum Msg {
    Reload,
    RescanAll,
}

/// Handle on the background engine; dropping it stops the engine.
pub struct AutoScan {
    tx: Sender<Msg>,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    /// Root being scanned and its counters.
    current: Mutex<Option<(i64, Arc<ScanProgress>)>>,
}

impl AutoScan {
    pub fn start(settings: Settings, hooks: Arc<dyn Hooks>) -> std::io::Result<Self> {
        let (tx, rx) = unbounded();
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        std::thread::Builder::new()
            .name("autoscan".into())
            .spawn(move || Engine::new(settings, hooks, s).run(rx))?;
        Ok(Self { tx, shared })
    }

    /// The list of folders changed.
    pub fn reload(&self) {
        let _ = self.tx.send(Msg::Reload);
    }

    /// Rescan every folder now.
    pub fn rescan_all(&self) {
        let _ = self.tx.send(Msg::RescanAll);
    }

    pub fn status(&self) -> Status {
        let mut st = self
            .shared
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some((key, p)) = &*self
            .shared
            .current
            .lock()
            .unwrap_or_else(|e| e.into_inner())
        {
            for r in st.roots.iter_mut().filter(|r| r.key == *key) {
                r.scanning = Some(p.snapshot());
            }
        }
        st
    }
}

// ---------------------------------------------------------------------------

struct RootState {
    root: Root,
    mode: Mode,
    reason: Option<Reason>,
    online: bool,
    /// Volume of the root, learnt from its scans.
    volume: Option<String>,
    watcher: Option<RecommendedWatcher>,
    full_due: bool,
    next_full: Option<Instant>,
    dirty: BTreeSet<PathBuf>,
    first_event: Option<Instant>,
    last_event: Option<Instant>,
    last_change_scan: Option<i64>,
    last_error: Option<String>,
}

impl RootState {
    fn new(root: Root) -> Self {
        Self {
            volume: root.fs_uuid.clone(),
            root,
            mode: Mode::Pending,
            reason: None,
            online: true,
            watcher: None,
            full_due: true,
            next_full: None,
            dirty: BTreeSet::new(),
            first_event: None,
            last_event: None,
            last_change_scan: None,
            last_error: None,
        }
    }
}

/// Above this many changed folders in one batch, a full rescan is cheaper.
const MAX_SHALLOW: usize = 1000;
const ONLINE_CHECK: Duration = Duration::from_secs(30);

const NETWORK_FS: &[&str] = &[
    "nfs", "nfs4", "cifs", "smb3", "smbfs", "9p", "afpfs", "davfs", "sshfs", "rclone", "ncpfs",
];

struct Engine {
    settings: Settings,
    hooks: Arc<dyn Hooks>,
    shared: Arc<Shared>,
    roots: Vec<RootState>,
    excludes: GlobSet,
    events_tx: Sender<notify::Result<notify::Event>>,
    events_rx: Receiver<notify::Result<notify::Event>>,
    changed: bool,
    last_analysis: Option<Instant>,
    analysis_took: Duration,
    last_analysis_at: Option<i64>,
    last_online_check: Instant,
}

impl Engine {
    fn new(settings: Settings, hooks: Arc<dyn Hooks>, shared: Arc<Shared>) -> Self {
        let mut b = GlobSetBuilder::new();
        for p in DEFAULT_EXCLUDES {
            if let Ok(g) = Glob::new(p) {
                b.add(g);
            }
        }
        let (events_tx, events_rx) = unbounded();
        Self {
            settings,
            hooks,
            shared,
            roots: Vec::new(),
            excludes: b.build().unwrap_or_else(|_| GlobSet::empty()),
            events_tx,
            events_rx,
            changed: false,
            last_analysis: None,
            analysis_took: Duration::ZERO,
            last_analysis_at: None,
            last_online_check: Instant::now(),
        }
    }

    fn run(mut self, rx: Receiver<Msg>) {
        self.reload();
        loop {
            self.publish();
            let timeout = self.next_wake();
            select! {
                recv(rx) -> m => match m {
                    Ok(Msg::Reload) => self.reload(),
                    Ok(Msg::RescanAll) => {
                        for r in &mut self.roots {
                            r.full_due = true;
                        }
                    }
                    Err(_) => return, // handle dropped
                },
                recv(self.events_rx) -> ev => {
                    if let Ok(ev) = ev {
                        self.event(ev);
                    }
                    // Drain what queued up meanwhile.
                    while let Ok(ev) = self.events_rx.try_recv() {
                        self.event(ev);
                    }
                }
                default(timeout) => {}
            }
            self.work();
        }
    }

    /// How long to sleep before something may be due.
    fn next_wake(&self) -> Duration {
        if self.roots.iter().any(|r| !r.dirty.is_empty()) {
            Duration::from_secs(1)
        } else {
            Duration::from_secs(5)
        }
    }

    fn reload(&mut self) {
        let wanted = self.hooks.roots();
        self.roots.retain(|r| wanted.contains(&r.root));
        for root in wanted {
            if !self.roots.iter().any(|r| r.root == root) {
                self.roots.push(RootState::new(root));
            }
        }
        self.check_online();
    }

    fn check_online(&mut self) {
        self.last_online_check = Instant::now();
        for r in &mut self.roots {
            let online = r.root.path.is_dir()
                && match &r.root.fs_uuid {
                    Some(u) => volume::locate(&r.root.path).is_ok_and(|l| &l.volume.fs_uuid == u),
                    None => true,
                };
            if online && !r.online {
                r.full_due = true;
                r.mode = Mode::Pending;
            } else if !online {
                r.watcher = None;
                r.dirty.clear();
                r.mode = Mode::Offline;
            }
            r.online = online;
        }
    }

    fn event(&mut self, ev: notify::Result<notify::Event>) {
        let Ok(ev) = ev else { return };
        if matches!(ev.kind, EventKind::Access(_)) {
            return;
        }
        let now = Instant::now();
        for path in &ev.paths {
            if self.settings.ignore.iter().any(|i| path.starts_with(i)) {
                continue;
            }
            let Some(r) = self
                .roots
                .iter_mut()
                .filter(|r| r.watcher.is_some() && path.starts_with(&r.root.path))
                .max_by_key(|r| r.root.path.as_os_str().len())
            else {
                continue;
            };
            if ev.need_rescan() {
                r.full_due = true;
                continue;
            }
            let rel = path.strip_prefix(&r.root.path).unwrap_or(Path::new(""));
            if rel
                .components()
                .any(|c| self.excludes.is_match(c.as_os_str()))
            {
                continue;
            }
            // The listing of the parent holds the entry's metadata.
            let dir = match path.parent() {
                Some(p) if p.starts_with(&r.root.path) => p.to_path_buf(),
                _ => r.root.path.clone(),
            };
            r.dirty.insert(dir);
            r.first_event.get_or_insert(now);
            r.last_event = Some(now);
        }
        if ev.need_rescan() && ev.paths.is_empty() {
            // Overflow without a path: every watched root may have lost events.
            for r in self.roots.iter_mut().filter(|r| r.watcher.is_some()) {
                r.full_due = true;
            }
        }
    }

    /// Does whatever is due, one step at a time.
    fn work(&mut self) {
        if self.last_online_check.elapsed() >= ONLINE_CHECK {
            self.check_online();
        }
        let now = Instant::now();
        for i in 0..self.roots.len() {
            let r = &mut self.roots[i];
            if !r.online {
                continue;
            }
            if r.next_full.is_some_and(|t| now >= t) {
                r.full_due = true;
            }
            if r.full_due {
                self.full_scan(i);
                return; // stay responsive to messages
            }
            let quiet = r.last_event.is_some_and(|t| now - t >= self.settings.quiet);
            let late = r
                .first_event
                .is_some_and(|t| now - t >= self.settings.max_delay);
            if !r.dirty.is_empty() && (quiet || late) {
                self.shallow_scan(i);
                return;
            }
        }
        if self.changed && self.analysis_due() {
            self.analyse();
        }
    }

    fn analysis_due(&self) -> bool {
        // Not while changes are still coming in (unless they never stop).
        let settling = self.roots.iter().any(|r| {
            !r.dirty.is_empty()
                && r.first_event
                    .is_some_and(|t| t.elapsed() < self.settings.max_delay)
        });
        let gap =
            (self.analysis_took * 10).clamp(Duration::from_secs(60), Duration::from_secs(1800));
        !settling && self.last_analysis.is_none_or(|t| t.elapsed() >= gap)
    }

    fn analyse(&mut self) {
        self.set_analysing(true);
        let started = Instant::now();
        let hooks = self.hooks.clone();
        let mut result = Ok(());
        hooks.exclusive(&mut || result = hooks.after_changes());
        if let Err(e) = result {
            eprintln!("[gemello] analysis after changes failed: {e}");
        }
        self.analysis_took = started.elapsed();
        self.last_analysis = Some(Instant::now());
        self.last_analysis_at = Some(now_secs());
        self.changed = false;
        self.set_analysing(false);
    }

    fn set_analysing(&self, on: bool) {
        let mut st = self.shared.status.lock().unwrap_or_else(|e| e.into_inner());
        st.analysing = on;
        st.last_analysis = self.last_analysis_at;
    }

    /// Scans `path` (holding the index exclusively), publishing progress.
    fn scan(&self, key: i64, path: &Path, shallow: bool) -> Result<scan::ScanReport, String> {
        let progress = Arc::new(ScanProgress::default());
        if !shallow {
            *self
                .shared
                .current
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some((key, progress.clone()));
        }
        let opts = ScanOptions {
            shallow,
            ..ScanOptions::default()
        };
        let mut result = Err("not run".to_string());
        self.hooks.exclusive(&mut || {
            result = Index::open(&self.settings.index_path)
                .map_err(|e| e.to_string())
                .and_then(|mut idx| {
                    scan::scan(&mut idx, path, &opts, &progress).map_err(|e| e.to_string())
                });
        });
        *self
            .shared
            .current
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        result
    }

    fn full_scan(&mut self, i: usize) {
        let (key, path) = (self.roots[i].root.key, self.roots[i].root.path.clone());
        // A folder just added (or back online): show its duplicates now.
        let first = self.roots[i].mode == Mode::Pending;
        self.roots[i].full_due = false;
        // Events from now on are covered by this scan or come after it.
        self.roots[i].dirty.clear();
        self.roots[i].first_event = None;
        self.roots[i].last_event = None;
        let result = self.scan(key, &path, false);
        let r = &mut self.roots[i];
        match &result {
            Ok(report) => {
                self.hooks.scanned(key, Ok(&report.stats));
                r.volume = Some(report.volume.fs_uuid.clone());
                r.last_error = None;
                r.last_change_scan = Some(now_secs());
                let s = &report.stats;
                if s.added + s.changed + s.removed > 0 || self.last_analysis.is_none() {
                    self.changed = true;
                    if first {
                        self.last_analysis = None;
                    }
                }
            }
            Err(e) => {
                self.hooks.scanned(key, Err(e));
                r.last_error = Some(e.clone());
            }
        }
        let dirs = result.as_ref().map_or(0, |r| r.stats.dirs);
        self.ensure_watch(i, dirs);
    }

    /// Starts watching a root after its full scan, or falls back to polling.
    fn ensure_watch(&mut self, i: usize, dirs: u64) {
        let settings = &self.settings;
        let r = &mut self.roots[i];
        let fs_type = volume::locate(&r.root.path)
            .map(|l| l.mount.fs_type)
            .unwrap_or_default();
        let network = NETWORK_FS
            .iter()
            .any(|n| fs_type == *n || fs_type.ends_with(&format!(".{n}")));
        let reason = if !settings.watch {
            Some(Reason::Disabled)
        } else if network {
            Some(Reason::NetworkFs)
        } else if dirs > settings.max_watch_dirs {
            Some(Reason::TooManyDirs)
        } else if r.watcher.is_some() {
            None
        } else {
            let tx = self.events_tx.clone();
            let config = notify::Config::default().with_follow_symlinks(false);
            match RecommendedWatcher::new(
                move |ev| {
                    let _ = tx.send(ev);
                },
                config,
            )
            .and_then(|mut w| w.watch(&r.root.path, RecursiveMode::Recursive).map(|()| w))
            {
                Ok(w) => {
                    r.watcher = Some(w);
                    None
                }
                Err(e) => {
                    eprintln!(
                        "[gemello] not watching {}: {e} (rescanning periodically instead)",
                        r.root.path.display()
                    );
                    Some(match e.kind {
                        notify::ErrorKind::MaxFilesWatch => Reason::WatchLimit,
                        _ => Reason::WatchFailed,
                    })
                }
            }
        };
        r.reason = reason;
        if reason.is_some() {
            r.watcher = None;
            r.mode = Mode::Polling;
            r.next_full = settings.poll_every.map(|d| Instant::now() + d);
        } else {
            r.mode = Mode::Watching;
            r.next_full = settings.full_every.map(|d| Instant::now() + d);
        }
    }

    /// Re-lists the folders the watcher reported.
    fn shallow_scan(&mut self, i: usize) {
        let r = &mut self.roots[i];
        let dirty = std::mem::take(&mut r.dirty);
        r.first_event = None;
        r.last_event = None;
        if dirty.len() > MAX_SHALLOW {
            r.full_due = true;
            return;
        }
        let (key, volume) = (r.root.key, r.volume.clone());
        let mut changed = false;
        let mut error = None;
        for dir in &dirty {
            if !dir.is_dir() {
                continue; // gone: its parent is in the batch too
            }
            // Another file system mounted inside the root is not part of it.
            if let Some(v) = &volume
                && !volume::locate(dir).is_ok_and(|l| &l.volume.fs_uuid == v)
            {
                continue;
            }
            match self.scan(key, dir, true) {
                Ok(rep) => {
                    let s = rep.stats;
                    changed |= s.added + s.changed + s.removed > 0;
                }
                Err(e) => error = Some(e),
            }
        }
        let r = &mut self.roots[i];
        r.last_change_scan = Some(now_secs());
        if let Some(e) = &error {
            r.last_error = Some(e.clone());
        }
        self.changed |= changed;
    }

    fn publish(&self) {
        let mut st = self.shared.status.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        st.roots = self
            .roots
            .iter()
            .map(|r| RootStatus {
                key: r.root.key,
                mode: r.mode,
                reason: r.reason,
                scanning: None,
                pending: r.dirty.len(),
                last_change_scan: r.last_change_scan,
                next_scan: r
                    .next_full
                    .filter(|_| r.mode == Mode::Polling)
                    .map(|t| now_secs() + t.saturating_duration_since(now).as_secs() as i64),
                last_error: r.last_error.clone(),
            })
            .collect();
        st.last_analysis = self.last_analysis_at;
    }
}

/// Every key once (for hosts mapping status back to their folders).
pub fn by_key(status: &Status) -> HashMap<i64, &RootStatus> {
    status.roots.iter().map(|r| (r.key, r)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TestHooks {
        roots: Vec<Root>,
        analyses: AtomicUsize,
    }

    impl Hooks for TestHooks {
        fn roots(&self) -> Vec<Root> {
            self.roots.clone()
        }
        fn exclusive(&self, f: &mut dyn FnMut()) {
            f()
        }
        fn after_changes(&self) -> Result<(), String> {
            self.analyses.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    fn files(db: &Path) -> Vec<String> {
        let idx = Index::open(db).unwrap();
        let mut stmt = idx
            .conn
            .prepare("SELECT name FROM entries WHERE kind = 0 ORDER BY name")
            .unwrap();
        stmt.query_map([], |r| r.get::<_, Vec<u8>>(0))
            .unwrap()
            .map(|n| String::from_utf8(n.unwrap()).unwrap())
            .collect()
    }

    fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(20), "timed out: {what}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    #[test]
    fn picks_up_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap().join("r");
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(root.join("a/one"), b"1").unwrap();
        let db = tmp.path().join("i.db");
        Index::open(&db).unwrap();

        let hooks = Arc::new(TestHooks {
            roots: vec![Root {
                key: 7,
                path: root.clone(),
                fs_uuid: None,
            }],
            analyses: AtomicUsize::new(0),
        });
        let mut settings = Settings::new(db.clone());
        settings.quiet = Duration::from_millis(300);
        let auto = AutoScan::start(settings, hooks.clone()).unwrap();

        wait_for("initial scan", || files(&db) == ["one"]);
        wait_for("watching", || {
            auto.status()
                .roots
                .first()
                .is_some_and(|r| r.mode == Mode::Watching)
        });
        wait_for("first analysis", || {
            hooks.analyses.load(Ordering::SeqCst) == 1
        });

        // A new file deep down, a new folder with a file, a deletion.
        fs::write(root.join("a/two"), b"2").unwrap();
        fs::create_dir_all(root.join("b/c")).unwrap();
        fs::write(root.join("b/c/three"), b"3").unwrap();
        fs::remove_file(root.join("a/one")).unwrap();
        // Excluded names are not reported.
        fs::create_dir_all(root.join("@eaDir")).unwrap();
        fs::write(root.join("@eaDir/thumb"), b"t").unwrap();
        wait_for("changes indexed", || files(&db) == ["three", "two"]);

        // An unplugged root goes offline.
        drop(auto);
        let hooks = Arc::new(TestHooks {
            roots: vec![Root {
                key: 8,
                path: root.clone(),
                fs_uuid: Some("uuid:not-this-one".into()),
            }],
            analyses: AtomicUsize::new(0),
        });
        let auto = AutoScan::start(Settings::new(db.clone()), hooks).unwrap();
        wait_for("offline", || {
            auto.status()
                .roots
                .first()
                .is_some_and(|r| r.mode == Mode::Offline)
        });
    }
}
