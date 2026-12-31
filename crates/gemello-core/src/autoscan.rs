//! Keeps folders up to date without manual scans (SPEC §19).
//!
//! Every folder gets a full incremental scan when the engine starts (catching
//! up with what changed while it was off), then a file system watcher
//! (inotify, FSEvents, ReadDirectoryChangesW) reports changes: only the
//! folders it names are re-listed (shallow rescans), batched once things are
//! quiet. The duplicate analysis follows, throttled so a busy disk does not
//! keep it running.
//!
//! On Linux, inotify watches one directory at a time and the number of
//! watches is limited system-wide: the engine adds them itself, only on the
//! folder's own file system (never into other disks mounted below it), within
//! a budget of half the system limit, and follows folders created, moved or
//! deleted. Where watching cannot work — network file systems (changes made
//! by other machines are not reported), more folders than the budget — the
//! folder is rescanned periodically instead, more often when its scan is
//! quick. Watched folders also get a safety rescan now and then. Folders on a
//! removable drive that is not plugged in are skipped until it comes back.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, select, unbounded};
use globset::{Glob, GlobSet, GlobSetBuilder};
use notify::event::ModifyKind;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;

use crate::dupes::HashProgress;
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
    /// Folders inside it left out (canonical paths): not scanned, not watched.
    pub excludes: Vec<PathBuf>,
}

impl Root {
    fn same_folder(&self, other: &Root) -> bool {
        self.key == other.key && self.path == other.path && self.fs_uuid == other.fs_uuid
    }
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
    /// Files changed: hash the new candidates, reporting on `progress`; set
    /// its stage to [`STAGE_ANALYSING`] before analysing, if it does. Called
    /// inside [`Hooks::exclusive`].
    fn after_changes(&self, progress: &HashProgress) -> Result<(), String>;
}

/// [`HashProgress::stage`] value meaning "hashing done, analysing".
pub const STAGE_ANALYSING: u64 = 3;

#[derive(Debug, Clone)]
pub struct Settings {
    pub index_path: PathBuf,
    /// Changes below these paths are ignored (Gemello's own data).
    pub ignore: Vec<PathBuf>,
    /// Use file system watchers at all.
    pub watch: bool,
    /// Longest interval between rescans of folders that are not watched
    /// (quick ones are rescanned more often); `None`: only at start.
    pub poll_every: Option<Duration>,
    /// Safety rescan of watched folders; `None`: never.
    pub full_every: Option<Duration>,
    /// Upper bound of watched folders, whatever the system allows.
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
            max_watch_dirs: 500_000,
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
    /// Folders reported changed, waiting for the next batch.
    pub pending: usize,
    /// Folders found by the last full scan.
    pub dirs: Option<u64>,
    /// Folders watched.
    pub watched: usize,
    /// Unix seconds of the last finished scan (full or partial).
    pub last_change_scan: Option<i64>,
    /// Unix seconds of the next periodic rescan.
    pub next_scan: Option<i64>,
    pub last_error: Option<String>,
}

/// What the engine is doing right now.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum Activity {
    /// Full scan of a folder.
    Scanning { key: i64, stats: ScanStats },
    /// Setting up the watch of a folder (listing its sub-folders).
    Watching { key: i64, dirs: u64 },
    /// Hashing candidates after changes.
    Hashing {
        files_done: u64,
        files_total: u64,
        bytes_done: u64,
        bytes_total: u64,
    },
    /// Looking for duplicates and twin folders.
    Analysing,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub roots: Vec<RootStatus>,
    pub activity: Option<Activity>,
    /// Hashing or analysis after changes is running.
    pub analysing: bool,
    pub last_analysis: Option<i64>,
    /// Folders that may be watched in all (`None`: no system limit).
    pub watch_budget: Option<u64>,
}

enum Msg {
    Reload,
    RescanAll,
    Changed,
}

/// Handle on the background engine; dropping it stops the engine.
pub struct AutoScan {
    tx: Sender<Msg>,
    shared: Arc<Shared>,
}

enum Current {
    Scan(i64, Arc<ScanProgress>),
    Watch(i64, Arc<AtomicU64>),
    Hash(Arc<HashProgress>),
}

#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    current: Mutex<Option<Current>>,
}

impl Shared {
    fn set(&self, c: Option<Current>) {
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) = c;
    }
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

    /// The index changed outside the engine (files of an excluded folder
    /// removed): analyse it again.
    pub fn changed(&self) {
        let _ = self.tx.send(Msg::Changed);
    }

    pub fn status(&self) -> Status {
        let mut st = self
            .shared
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        st.activity = match &*self
            .shared
            .current
            .lock()
            .unwrap_or_else(|e| e.into_inner())
        {
            None => None,
            Some(Current::Scan(key, p)) => Some(Activity::Scanning {
                key: *key,
                stats: p.snapshot(),
            }),
            Some(Current::Watch(key, n)) => Some(Activity::Watching {
                key: *key,
                dirs: n.load(Relaxed),
            }),
            Some(Current::Hash(p)) if p.stage.load(Relaxed) >= STAGE_ANALYSING => {
                Some(Activity::Analysing)
            }
            Some(Current::Hash(p)) => Some(Activity::Hashing {
                files_done: p.files_done.load(Relaxed),
                files_total: p.files_total.load(Relaxed),
                bytes_done: p.bytes_done.load(Relaxed),
                bytes_total: p.bytes_total.load(Relaxed),
            }),
        };
        st
    }
}

// ---------------------------------------------------------------------------

/// A watcher and the folders it watches.
struct Watch {
    watcher: RecommendedWatcher,
    /// One watch per folder (inotify); empty with a recursive watcher.
    dirs: BTreeSet<PathBuf>,
}

struct RootState {
    root: Root,
    mode: Mode,
    reason: Option<Reason>,
    online: bool,
    /// Volume of the root, learnt from its scans.
    volume: Option<String>,
    watch: Option<Watch>,
    full_due: bool,
    next_full: Option<Instant>,
    last_full_took: Duration,
    dirs: Option<u64>,
    dirty: BTreeSet<PathBuf>,
    /// Paths created, moved or deleted: watches to add or remove.
    moved: BTreeSet<PathBuf>,
    first_event: Option<Instant>,
    last_event: Option<Instant>,
    last_change_scan: Option<i64>,
    last_error: Option<String>,
    /// Full scans failed in a row (retried sooner than the usual schedule).
    failures: u32,
}

impl RootState {
    fn new(root: Root) -> Self {
        Self {
            volume: root.fs_uuid.clone(),
            root,
            mode: Mode::Pending,
            reason: None,
            online: true,
            watch: None,
            full_due: true,
            next_full: None,
            last_full_took: Duration::ZERO,
            dirs: None,
            dirty: BTreeSet::new(),
            moved: BTreeSet::new(),
            first_event: None,
            last_event: None,
            last_change_scan: None,
            last_error: None,
            failures: 0,
        }
    }

    /// New exclusions: stop watching them. Folders followed again: only a
    /// full scan (and new watches) brings them back.
    fn set_excludes(&mut self, excludes: Vec<PathBuf>) {
        let old = std::mem::replace(&mut self.root.excludes, excludes);
        if old.iter().any(|e| !self.root.excludes.contains(e)) {
            self.full_due = true;
            self.watch = None;
        }
        let added: Vec<PathBuf> = self
            .root
            .excludes
            .iter()
            .filter(|e| !old.contains(e))
            .cloned()
            .collect();
        if let Some(w) = self.watch.as_mut() {
            let gone: Vec<PathBuf> = w
                .dirs
                .iter()
                .filter(|d| added.iter().any(|e| d.starts_with(e)))
                .cloned()
                .collect();
            for d in gone {
                let _ = w.watcher.unwatch(&d);
                w.dirs.remove(&d);
            }
        }
        self.dirty
            .retain(|d| !added.iter().any(|e| d.starts_with(e)));
        self.moved
            .retain(|d| !added.iter().any(|e| d.starts_with(e)));
    }

    fn watched(&self) -> usize {
        self.watch.as_ref().map_or(0, |w| w.dirs.len())
    }

    fn poll(&mut self, settings: &Settings, reason: Reason) {
        self.watch = None;
        self.reason = Some(reason);
        self.mode = Mode::Polling;
        // A scan taking 15 s is repeated every 15 min, within bounds.
        self.next_full = settings.poll_every.map(|max| {
            let every = (self.last_full_took * 60)
                .clamp(Duration::from_secs(600), max.max(Duration::from_secs(600)));
            Instant::now() + every.min(max)
        });
    }
}

/// Above this many changed folders in one batch, a full rescan is cheaper.
const MAX_SHALLOW: usize = 1000;
const ONLINE_CHECK: Duration = Duration::from_secs(30);
/// A failed full scan is retried after this, doubling up to RETRY_MAX.
const RETRY_FIRST: Duration = Duration::from_secs(60);
const RETRY_MAX: Duration = Duration::from_secs(30 * 60);

/// Watches this engine may use: half the system limit, so other programs
/// (editors, sync clients) keep theirs.
fn watch_budget(settings: &Settings) -> Option<u64> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let system = std::fs::read_to_string("/proc/sys/fs/inotify/max_user_watches")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(8192);
    Some((system / 2).min(settings.max_watch_dirs))
}

struct Engine {
    settings: Settings,
    hooks: Arc<dyn Hooks>,
    shared: Arc<Shared>,
    roots: Vec<RootState>,
    excludes: GlobSet,
    budget: Option<u64>,
    events_tx: Sender<notify::Result<notify::Event>>,
    events_rx: Receiver<notify::Result<notify::Event>>,
    changed: bool,
    last_analysis: Option<Instant>,
    analysis_took: Duration,
    last_analysis_at: Option<i64>,
    last_online_check: Instant,
    /// Files moved from one reported folder to another.
    moves: Arc<crate::moves::Moves>,
}

impl Engine {
    fn new(mut settings: Settings, hooks: Arc<dyn Hooks>, shared: Arc<Shared>) -> Self {
        // Never indexed (see `scan`): what goes there is not news.
        settings
            .ignore
            .extend(crate::trash::home().map(|t| std::fs::canonicalize(&t).unwrap_or(t)));
        let mut b = GlobSetBuilder::new();
        for p in DEFAULT_EXCLUDES {
            if let Ok(g) = Glob::new(p) {
                b.add(g);
            }
        }
        let (events_tx, events_rx) = unbounded();
        Self {
            budget: watch_budget(&settings),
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
            moves: Arc::default(),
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
                    Ok(Msg::Changed) => self.changed = true,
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
        self.roots
            .retain(|r| wanted.iter().any(|w| w.same_folder(&r.root)));
        for root in wanted {
            match self.roots.iter_mut().find(|r| r.root.same_folder(&root)) {
                Some(r) if r.root.excludes != root.excludes => r.set_excludes(root.excludes),
                Some(_) => {}
                None => self.roots.push(RootState::new(root)),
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
                r.watch = None;
                r.dirty.clear();
                r.moved.clear();
                r.mode = Mode::Offline;
            }
            r.online = online;
        }
    }

    fn excluded(&self, root: &Path, path: &Path) -> bool {
        self.settings.ignore.iter().any(|i| path.starts_with(i))
            || self
                .roots
                .iter()
                .find(|r| r.root.path == root)
                .is_some_and(|r| r.root.excludes.iter().any(|e| path.starts_with(e)))
            || path
                .strip_prefix(root)
                .unwrap_or(Path::new(""))
                .components()
                .any(|c| self.excludes.is_match(c.as_os_str()))
    }

    fn event(&mut self, ev: notify::Result<notify::Event>) {
        let Ok(ev) = ev else { return };
        if matches!(ev.kind, EventKind::Access(_)) {
            return;
        }
        let structural = matches!(
            ev.kind,
            EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
        );
        let now = Instant::now();
        for path in &ev.paths {
            let Some(i) = self
                .roots
                .iter()
                .enumerate()
                .filter(|(_, r)| r.watch.is_some() && path.starts_with(&r.root.path))
                .max_by_key(|(_, r)| r.root.path.as_os_str().len())
                .map(|(i, _)| i)
            else {
                continue;
            };
            let root = self.roots[i].root.path.clone();
            if self.excluded(&root, path) {
                continue;
            }
            let r = &mut self.roots[i];
            if ev.need_rescan() {
                r.full_due = true;
                continue;
            }
            // The listing of the parent holds the entry's metadata.
            let dir = match path.parent() {
                Some(p) if p.starts_with(&root) => p.to_path_buf(),
                _ => root.clone(),
            };
            r.dirty.insert(dir);
            if structural && r.watch.as_ref().is_some_and(|w| !w.dirs.is_empty()) {
                r.moved.insert(path.clone());
            }
            r.first_event.get_or_insert(now);
            r.last_event = Some(now);
        }
        if ev.need_rescan() && ev.paths.is_empty() {
            // Overflow without a path: every watched root may have lost events.
            for r in self.roots.iter_mut().filter(|r| r.watch.is_some()) {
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
        let progress = Arc::new(HashProgress::default());
        self.shared.set(Some(Current::Hash(progress.clone())));
        let hooks = self.hooks.clone();
        let mut result = Ok(());
        hooks.exclusive(&mut || result = hooks.after_changes(&progress));
        self.shared.set(None);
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
            self.shared.set(Some(Current::Scan(key, progress.clone())));
        }
        let opts = ScanOptions {
            shallow,
            moves: self.moves.clone(),
            skip: self
                .roots
                .iter()
                .find(|r| r.root.key == key)
                .map(|r| r.root.excludes.clone())
                .unwrap_or_default(),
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
        self.shared.set(None);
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
        let started = Instant::now();
        let result = self.scan(key, &path, false);
        let r = &mut self.roots[i];
        r.last_full_took = started.elapsed();
        match &result {
            Ok(report) => {
                self.hooks.scanned(key, Ok(&report.stats));
                r.volume = Some(report.volume.fs_uuid.clone());
                r.dirs = Some(report.stats.dirs);
                r.last_error = None;
                r.failures = 0;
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
                r.failures += 1;
            }
        }
        self.ensure_watch(i);
        // Failed (index busy, disk error…): try again soon, not in a day.
        let r = &mut self.roots[i];
        if r.failures > 0 {
            let retry = RETRY_FIRST
                .saturating_mul(1 << (r.failures - 1).min(10))
                .min(RETRY_MAX);
            let at = Instant::now() + retry;
            r.next_full = Some(r.next_full.map_or(at, |t| t.min(at)));
        }
    }

    /// Starts watching a root after its full scan, or falls back to polling.
    fn ensure_watch(&mut self, i: usize) {
        let fs_type = volume::locate(&self.roots[i].root.path)
            .map(|l| l.mount.fs_type)
            .unwrap_or_default();
        let network = volume::is_network_fs(&fs_type);
        let reason = if !self.settings.watch {
            Some(Reason::Disabled)
        } else if network {
            Some(Reason::NetworkFs)
        } else if self.roots[i].watch.is_some() {
            None
        } else {
            self.start_watch(i).err()
        };
        let settings = self.settings.clone();
        let r = &mut self.roots[i];
        match reason {
            Some(reason) => r.poll(&settings, reason),
            None => {
                r.reason = None;
                r.mode = Mode::Watching;
                r.next_full = settings.full_every.map(|d| Instant::now() + d);
            }
        }
    }

    fn new_watcher(&self) -> notify::Result<RecommendedWatcher> {
        let tx = self.events_tx.clone();
        RecommendedWatcher::new(
            move |ev| {
                let _ = tx.send(ev);
            },
            notify::Config::default().with_follow_symlinks(false),
        )
    }

    /// Watches left for root `i`.
    fn budget_for(&self, i: usize) -> Option<u64> {
        let used: usize = self
            .roots
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, r)| r.watched())
            .sum();
        self.budget.map(|b| b.saturating_sub(used as u64))
    }

    fn start_watch(&mut self, i: usize) -> Result<(), Reason> {
        let path = self.roots[i].root.path.clone();
        let mut watcher = self.new_watcher().map_err(|_| Reason::WatchFailed)?;
        let Some(budget) = self.budget_for(i) else {
            // FSEvents, ReadDirectoryChangesW: one recursive watch is cheap.
            if self.roots[i].dirs.unwrap_or(0) > self.settings.max_watch_dirs {
                return Err(Reason::TooManyDirs);
            }
            watcher
                .watch(&path, RecursiveMode::Recursive)
                .map_err(|e| self.watch_error(&path, e))?;
            self.roots[i].watch = Some(Watch {
                watcher,
                dirs: BTreeSet::new(),
            });
            return Ok(());
        };
        if self.roots[i].dirs.is_some_and(|d| d > budget) {
            return Err(Reason::TooManyDirs);
        }
        let counter = Arc::new(AtomicU64::new(0));
        self.shared.set(Some(Current::Watch(
            self.roots[i].root.key,
            counter.clone(),
        )));
        let dirs = self.list_dirs(&path, &path, budget, &counter);
        self.shared.set(None);
        let dirs = dirs.ok_or(Reason::TooManyDirs)?;
        add_watches(&mut watcher, &dirs).map_err(|e| self.watch_error(&path, e))?;
        self.roots[i].watch = Some(Watch {
            watcher,
            dirs: dirs.into_iter().collect(),
        });
        Ok(())
    }

    fn watch_error(&self, path: &Path, e: notify::Error) -> Reason {
        eprintln!(
            "[gemello] not watching {}: {e} (rescanning periodically instead)",
            path.display()
        );
        match e.kind {
            notify::ErrorKind::MaxFilesWatch => Reason::WatchLimit,
            _ => Reason::WatchFailed,
        }
    }

    /// `start` and the folders below it on the same file system, minus
    /// excluded ones; `None` beyond `limit`.
    fn list_dirs(
        &self,
        root: &Path,
        start: &Path,
        limit: u64,
        counter: &AtomicU64,
    ) -> Option<Vec<PathBuf>> {
        let dev = device(start)?;
        let mut out = vec![start.to_path_buf()];
        let mut i = 0;
        while i < out.len() {
            if out.len() as u64 > limit {
                return None;
            }
            if let Ok(rd) = std::fs::read_dir(&out[i]) {
                for e in rd.flatten() {
                    // Not following symbolic links.
                    if !e.file_type().is_ok_and(|t| t.is_dir()) {
                        continue;
                    }
                    let p = e.path();
                    if self.excluded(root, &p) || device(&p) != Some(dev) {
                        continue;
                    }
                    out.push(p);
                }
            }
            i += 1;
            counter.store(out.len() as u64, Relaxed);
        }
        (out.len() as u64 <= limit).then_some(out)
    }

    /// Follows folders created, moved or deleted (one watch per folder).
    fn update_watches(&mut self, i: usize) {
        let moved = std::mem::take(&mut self.roots[i].moved);
        let root = self.roots[i].root.path.clone();
        for p in moved {
            let Some(w) = self.roots[i].watch.as_mut() else {
                return;
            };
            // Gone (deleted, or renamed away): drop the watches below it.
            if !p.exists() {
                let gone: Vec<PathBuf> = w
                    .dirs
                    .range(p.clone()..)
                    .take_while(|d| d.starts_with(&p))
                    .cloned()
                    .collect();
                for d in gone {
                    let _ = w.watcher.unwatch(&d);
                    w.dirs.remove(&d);
                }
                continue;
            }
            if w.dirs.contains(&p) || !p.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                continue;
            }
            let Some(left) = self.budget_for(i) else {
                continue;
            };
            let left = left.saturating_sub(self.roots[i].watched() as u64);
            let found = self.list_dirs(&root, &p, left, &AtomicU64::new(0));
            let settings = self.settings.clone();
            let r = &mut self.roots[i];
            match found {
                Some(dirs) => {
                    let w = r.watch.as_mut().expect("checked above");
                    if add_watches(&mut w.watcher, &dirs).is_err() {
                        r.poll(&settings, Reason::WatchLimit);
                        return;
                    }
                    w.dirs.extend(dirs);
                }
                None => {
                    r.poll(&settings, Reason::TooManyDirs);
                    return;
                }
            }
        }
    }

    /// Re-lists the folders the watcher reported.
    fn shallow_scan(&mut self, i: usize) {
        self.update_watches(i);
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
                pending: r.dirty.len(),
                dirs: r.dirs,
                watched: r.watched(),
                last_change_scan: r.last_change_scan,
                next_scan: r
                    .next_full
                    .filter(|_| r.mode == Mode::Polling || r.failures > 0)
                    .map(|t| now_secs() + t.saturating_duration_since(now).as_secs() as i64),
                last_error: r.last_error.clone(),
            })
            .collect();
        st.last_analysis = self.last_analysis_at;
        st.watch_budget = self.budget;
    }
}

/// One non-recursive watch per folder, in batches.
fn add_watches(w: &mut RecommendedWatcher, dirs: &[PathBuf]) -> notify::Result<()> {
    let config = notify::WatchPathConfig::new(RecursiveMode::NonRecursive);
    for chunk in dirs.chunks(4096) {
        let mut ops: Vec<notify::PathOp> = chunk
            .iter()
            .map(|d| notify::PathOp::Watch(d.clone(), config.clone()))
            .collect();
        while !ops.is_empty() {
            match w.update_paths(ops) {
                Ok(()) => break,
                // Out of watches: give up. A folder deleted meanwhile (or
                // unreadable) is skipped and the rest of the batch goes on.
                Err(e) if matches!(e.source.kind, notify::ErrorKind::MaxFilesWatch) => {
                    return Err(e.source);
                }
                Err(e) => ops = e.remaining,
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
fn device(p: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(p).ok().map(|m| m.dev())
}

#[cfg(not(unix))]
fn device(_: &Path) -> Option<u64> {
    Some(0)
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
        fn after_changes(&self, _: &HashProgress) -> Result<(), String> {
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
                excludes: Vec::new(),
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

        // Folders created after the watch started are watched too, and
        // follow renames.
        fs::write(root.join("b/c/four"), b"4").unwrap();
        wait_for("change in a new folder", || {
            files(&db) == ["four", "three", "two"]
        });
        fs::rename(root.join("b"), root.join("moved")).unwrap();
        std::thread::sleep(Duration::from_millis(800));
        fs::write(root.join("moved/c/five"), b"5").unwrap();
        wait_for("change in a renamed folder", || {
            files(&db) == ["five", "four", "three", "two"]
        });

        // An unplugged root goes offline.
        drop(auto);
        let hooks = Arc::new(TestHooks {
            roots: vec![Root {
                key: 8,
                path: root.clone(),
                fs_uuid: Some("uuid:not-this-one".into()),
                excludes: Vec::new(),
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

    #[test]
    fn polls_beyond_the_watch_budget() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap().join("r");
        for i in 0..20 {
            fs::create_dir_all(root.join(format!("d{i}"))).unwrap();
        }
        let db = tmp.path().join("i.db");
        Index::open(&db).unwrap();
        let hooks = Arc::new(TestHooks {
            roots: vec![Root {
                key: 1,
                path: root.clone(),
                fs_uuid: None,
                excludes: Vec::new(),
            }],
            analyses: AtomicUsize::new(0),
        });
        let mut settings = Settings::new(db.clone());
        settings.max_watch_dirs = 5;
        let auto = AutoScan::start(settings, hooks).unwrap();
        wait_for("polling", || {
            auto.status()
                .roots
                .first()
                .is_some_and(|r| r.mode == Mode::Polling && r.reason == Some(Reason::TooManyDirs))
        });
        let st = auto.status();
        let r = &st.roots[0];
        assert_eq!(r.dirs, Some(21));
        // Rescanned soon: its scan is quick.
        assert!(r.next_scan.unwrap() - now_secs() <= 600);
    }

    #[test]
    fn retries_a_failed_scan_soon() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap().join("r");
        fs::create_dir_all(root.join("a")).unwrap();
        let hooks = Arc::new(TestHooks {
            roots: vec![Root {
                key: 1,
                path: root.clone(),
                fs_uuid: None,
                excludes: Vec::new(),
            }],
            analyses: AtomicUsize::new(0),
        });
        // No index can be opened below a file: every scan fails.
        let file = tmp.path().join("file");
        fs::write(&file, b"").unwrap();
        let auto = AutoScan::start(Settings::new(file.join("i.db")), hooks).unwrap();
        wait_for("failure", || {
            auto.status()
                .roots
                .first()
                .is_some_and(|r| r.last_error.is_some() && r.next_scan.is_some())
        });
        let r = &auto.status().roots[0];
        assert!(r.next_scan.unwrap() - now_secs() <= 60, "{r:?}");
    }
}
