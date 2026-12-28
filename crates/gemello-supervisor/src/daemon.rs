//! `gemello daemon`: keeps the worker alive and healthy, installs updates
//! with a probation period and automatic rollback.
//!
//! The daemon talks to the worker (and through it to the web UI) with files
//! in `<data>/daemon/`: it writes `status.json` and consumes requests dropped
//! in `requests/` (`{"action": "install" | "check" | "restart" | "rollback"}`).

use std::collections::VecDeque;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::release::TARGET;
use crate::source::{Candidate, Source};
use crate::store::{BuildInfo, State, Store, cmp_versions, write_atomic};
use crate::worker::{self, Worker};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    /// Announce updates, install on request (web UI button).
    Notify,
    /// Install as soon as found (outside busy periods).
    Auto,
    /// Never look for updates.
    Off,
}

/// What the supervised worker is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// `gemello serve`: web UI and API on `bind`.
    Hub,
    /// `gemello agent`: serves its index to hubs; health on `bind` (loopback).
    Agent,
}

#[derive(Debug, Clone)]
pub struct DaemonOptions {
    pub role: Role,
    /// Hub: address of the web UI. Agent: loopback health endpoint.
    pub bind: SocketAddr,
    pub index: PathBuf,
    /// Release directories or `http(s)://` feeds.
    pub sources: Vec<String>,
    pub policy: Policy,
    pub check_interval: Duration,
    pub health_interval: Duration,
    pub probation: Duration,
    /// Restart the worker (when idle) above this resident size.
    pub max_rss: Option<u64>,
    /// Accept unsigned releases (development only).
    pub allow_unsigned: bool,
    /// Extra arguments for the worker (`--allow-actions`, agent `--root`…).
    pub worker_args: Vec<String>,
}

impl DaemonOptions {
    pub fn new(role: Role, bind: SocketAddr, index: PathBuf) -> Self {
        Self {
            role,
            bind,
            index,
            sources: Vec::new(),
            policy: Policy::Notify,
            check_interval: Duration::from_secs(3600),
            health_interval: Duration::from_secs(10),
            probation: Duration::from_secs(60),
            max_rss: None,
            allow_unsigned: false,
            worker_args: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Status (written to status.json, read by the web UI)

#[derive(Debug, Clone, Serialize)]
pub struct Event {
    pub at: i64,
    pub level: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkerStatus {
    pub version: String,
    pub pid: u32,
    pub started_at: i64,
    pub healthy: bool,
    pub last_health_ok: Option<i64>,
    pub consecutive_failures: u32,
    pub rss_bytes: Option<u64>,
    pub busy: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Available {
    pub version: String,
    pub released: i64,
    pub source: String,
    pub schema_change: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateRecord {
    pub from: Option<String>,
    pub to: String,
    pub at: i64,
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Integrity {
    pub at: i64,
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub daemon_version: String,
    pub target: String,
    pub pid: u32,
    pub started_at: i64,
    pub updated_at: i64,
    pub state: &'static str,
    pub role: Role,
    pub policy: Policy,
    pub sources: Vec<String>,
    pub current: Option<String>,
    pub previous: Option<String>,
    pub installed: Vec<String>,
    pub bad: Vec<String>,
    pub worker: Option<WorkerStatus>,
    pub restarts: u32,
    pub last_exit: Option<String>,
    pub available: Option<Available>,
    pub last_check: Option<i64>,
    pub check_problems: Vec<String>,
    pub last_update: Option<UpdateRecord>,
    pub disk_free_bytes: Option<u64>,
    pub index_bytes: Option<u64>,
    pub integrity: Option<Integrity>,
    pub events: VecDeque<Event>,
}

#[derive(Debug, Deserialize)]
struct Request {
    action: String,
    #[serde(default)]
    version: Option<String>,
}

// ---------------------------------------------------------------------------

struct Probation {
    from: Option<String>,
    to: String,
    since: Instant,
    healthy_checks: u32,
    backup: Option<PathBuf>,
}

struct Daemon {
    opts: DaemonOptions,
    dir: PathBuf,
    store: Store,
    state: State,
    sources: Vec<Box<dyn Source>>,
    status: Status,
    worker: Option<Worker>,
    probation: Option<Probation>,
    crashes: Vec<Instant>,
    next_start: Instant,
    next_health: Instant,
    next_check: Instant,
    next_disk: Instant,
    /// Next look at the update settings in the index.
    next_settings: Instant,
    next_integrity: Instant,
    next_status: Instant,
    integrity_job: Option<JoinHandle<Integrity>>,
    candidates: Vec<Candidate>,
    healthy: bool,
    failures: u32,
    last_ok: Option<i64>,
    busy: bool,
}

fn now() -> i64 {
    gemello_core::util::now_secs()
}

/// Runs the daemon until SIGINT/SIGTERM.
pub fn run(opts: DaemonOptions) -> Result<()> {
    let stop = Arc::new(AtomicBool::new(false));
    {
        let stop = stop.clone();
        ctrlc::set_handler(move || stop.store(true, Ordering::SeqCst))
            .context("installing signal handler")?;
    }

    let data = opts
        .index
        .parent()
        .context("index path has no parent directory")?
        .to_path_buf();
    let dir = data.join("daemon");
    fs::create_dir_all(dir.join("requests"))?;
    fs::create_dir_all(dir.join(crate::source::INBOX))?;
    let store = Store::open(&dir)?;
    let mut d = Daemon::new(opts, dir, store)?;
    d.boot()?;

    while !stop.load(Ordering::SeqCst) {
        if let Err(e) = d.tick() {
            d.event("error", format!("{e:#}"));
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    d.status.state = "stopping";
    d.event("info", "stopping".into());
    if let Some(w) = d.worker.take() {
        w.stop(Duration::from_secs(10));
    }
    d.write_status();
    Ok(())
}

impl Daemon {
    fn new(opts: DaemonOptions, dir: PathBuf, store: Store) -> Result<Self> {
        let mut sources: Vec<Box<dyn Source>> = opts
            .sources
            .iter()
            .map(|p| crate::source::from_spec(p))
            .collect();
        // Releases sent by a hub (agents).
        sources.push(Box::new(crate::source::LocalDir {
            dir: dir.join(crate::source::INBOX),
        }));
        let t = Instant::now();
        let status = Status {
            daemon_version: gemello_core::VERSION.into(),
            target: TARGET.into(),
            pid: std::process::id(),
            started_at: now(),
            updated_at: now(),
            state: "starting",
            role: opts.role,
            policy: opts.policy,
            sources: sources.iter().map(|s| s.name()).collect(),
            current: None,
            previous: None,
            installed: Vec::new(),
            bad: Vec::new(),
            worker: None,
            restarts: 0,
            last_exit: None,
            available: None,
            last_check: None,
            check_problems: Vec::new(),
            last_update: None,
            disk_free_bytes: None,
            index_bytes: None,
            integrity: None,
            events: VecDeque::new(),
        };
        Ok(Self {
            state: store.load_state(),
            next_check: t + Duration::from_secs(5),
            next_integrity: t + Duration::from_secs(600),
            opts,
            dir,
            store,
            sources,
            status,
            worker: None,
            probation: None,
            crashes: Vec::new(),
            next_start: t,
            next_health: t,
            next_disk: t,
            next_settings: t,
            next_status: t,
            integrity_job: None,
            candidates: Vec::new(),
            healthy: false,
            failures: 0,
            last_ok: None,
            busy: false,
        })
    }

    fn event(&mut self, level: &'static str, message: String) {
        eprintln!("[gemello daemon] {level}: {message}");
        self.status.events.push_front(Event {
            at: now(),
            level,
            message,
        });
        self.status.events.truncate(100);
        self.next_status = Instant::now();
    }

    fn boot(&mut self) -> Result<()> {
        let own = self.store.install_self()?;
        let use_own = match &self.state.current {
            None => true,
            Some(c) if !self.store.is_installed(c) => true,
            // A newer bootstrap (e.g. a new container image) takes precedence.
            Some(c) => cmp_versions(&own, c).is_gt(),
        };
        if use_own && self.state.current.as_deref() != Some(&own) {
            self.state.previous = self.state.current.take();
            self.state.current = Some(own.clone());
            self.store.save_state(&self.state)?;
        }
        self.event(
            "info",
            format!(
                "daemon {} started; worker version {}; updates: {:?}",
                own,
                self.state.current.as_deref().unwrap_or("?"),
                self.opts.policy
            ),
        );
        Ok(())
    }

    fn tick(&mut self) -> Result<()> {
        let t = Instant::now();
        self.handle_requests()?;

        // Worker lifecycle.
        match self.worker.as_mut().map(|w| w.exited()) {
            None if t >= self.next_start => self.start_worker()?,
            Some(Some(status)) => {
                self.worker = None;
                self.on_failure(format!("worker exited ({status})"))?;
            }
            _ => {}
        }

        if self.worker.is_some() && t >= self.next_health {
            self.health()?;
        }
        if let Some(p) = &self.probation
            && p.since.elapsed() >= self.opts.probation
        {
            if p.healthy_checks >= 3 {
                self.commit_probation()?;
            } else if p.since.elapsed() >= self.opts.probation * 2 {
                self.rollback("never became healthy".into())?;
            }
        }

        if t >= self.next_settings {
            self.settings();
            self.next_settings = t + Duration::from_secs(30);
        }
        if self.opts.policy != Policy::Off && t >= self.next_check {
            self.check_updates();
            self.next_check = t + self.opts.check_interval;
        }
        if t >= self.next_disk {
            self.disk();
            self.next_disk = t + Duration::from_secs(60);
        }
        self.integrity(t);
        if t >= self.next_status {
            self.write_status();
            self.next_status = t + Duration::from_secs(2);
        }
        Ok(())
    }

    fn start_worker(&mut self) -> Result<()> {
        let v = self.state.current.clone().context("no current version")?;
        let bin = self.store.bin(&v);
        let bind = self.opts.bind.to_string();
        let mut args: Vec<String> = match self.opts.role {
            Role::Hub => vec!["serve".into(), "--bind".into(), bind],
            Role::Agent => vec!["agent".into(), "--health".into(), bind],
        };
        args.extend(self.opts.worker_args.iter().cloned());
        match Worker::spawn(&bin, &v, &self.opts.index, &self.dir, &args) {
            Ok(w) => {
                self.event("info", format!("worker {v} started (pid {})", w.pid()));
                self.worker = Some(w);
                self.healthy = false;
                self.failures = 0;
                self.next_health = Instant::now() + Duration::from_secs(2);
                self.status.state = if self.probation.is_some() {
                    "probation"
                } else {
                    "running"
                };
            }
            Err(e) => self.on_failure(format!("cannot start worker {v}: {e:#}"))?,
        }
        Ok(())
    }

    /// Worker died or became unresponsive: roll back if on probation,
    /// otherwise restart with exponential backoff.
    fn on_failure(&mut self, reason: String) -> Result<()> {
        self.status.last_exit = Some(reason.clone());
        if self.probation.is_some() {
            return self.rollback(reason);
        }
        let t = Instant::now();
        self.crashes
            .retain(|c| t.duration_since(*c) < Duration::from_secs(600));
        self.crashes.push(t);
        self.status.restarts += 1;
        let n = self.crashes.len() as u32;
        let delay = Duration::from_secs((1u64 << (n - 1).min(6)).min(60));
        self.status.state = if n >= 5 { "degraded" } else { "restarting" };
        self.event(
            if n >= 5 { "error" } else { "warn" },
            format!(
                "{reason}; restart in {}s ({n} failures in 10 min)",
                delay.as_secs()
            ),
        );
        self.next_start = t + delay;
        Ok(())
    }

    fn health(&mut self) -> Result<()> {
        let interval = if self.probation.is_some() {
            Duration::from_secs(3)
        } else {
            self.opts.health_interval
        };
        self.next_health = Instant::now() + interval;
        match worker::check_health(worker::probe_addr(self.opts.bind)) {
            Ok(h) => {
                if !self.healthy {
                    self.event("info", format!("worker {} healthy", h.version));
                }
                self.healthy = true;
                self.failures = 0;
                self.busy = h.busy;
                self.last_ok = Some(now());
                if let Some(p) = &mut self.probation {
                    p.healthy_checks += 1;
                }
                if self.status.state == "degraded" || self.status.state == "restarting" {
                    self.status.state = "running";
                }
                self.crashes
                    .retain(|c| c.elapsed() < Duration::from_secs(600));
            }
            Err(e) => {
                self.healthy = false;
                self.failures += 1;
                let started = self.worker.as_ref().map(|w| w.started.elapsed());
                // Give a fresh worker time to open its index.
                if started.is_some_and(|s| s > Duration::from_secs(15)) && self.failures >= 3 {
                    if let Some(w) = self.worker.take() {
                        w.stop(Duration::from_secs(5));
                    }
                    return self.on_failure(format!("worker unresponsive: {e:#}"));
                }
            }
        }

        if let (Some(max), Some(w)) = (self.opts.max_rss, &self.worker)
            && let Some(rss) = w.rss_bytes()
            && rss > max
            && !self.busy
            && self.probation.is_none()
        {
            self.event(
                "warn",
                format!(
                    "worker uses {} MiB (> {} MiB): restarting",
                    rss >> 20,
                    max >> 20
                ),
            );
            if let Some(w) = self.worker.take() {
                w.stop(Duration::from_secs(10));
            }
            self.next_start = Instant::now();
        }
        Ok(())
    }

    /// Applies the update settings saved from the web UI (System page);
    /// without them the daemon's flags stay in force.
    fn settings(&mut self) {
        use gemello_core::settings::UpdatePolicy;
        let Some(u) = gemello_core::settings::read_updates(&self.opts.index) else {
            return;
        };
        let policy = match u.policy {
            UpdatePolicy::Notify => Policy::Notify,
            UpdatePolicy::Auto => Policy::Auto,
            UpdatePolicy::Off => Policy::Off,
        };
        let interval = Duration::from_secs(u64::from(u.check_minutes.max(1)) * 60);
        if policy == self.opts.policy && interval == self.opts.check_interval {
            return;
        }
        let was_off = self.opts.policy == Policy::Off;
        self.opts.policy = policy;
        self.opts.check_interval = interval;
        self.status.policy = policy;
        let now = Instant::now();
        if was_off && policy != Policy::Off {
            self.next_check = now;
        } else if self.next_check > now + interval {
            self.next_check = now + interval;
        }
        if policy == Policy::Off {
            self.status.available = None;
        }
        self.event(
            "info",
            format!(
                "updates: {policy:?}, every {} min (settings)",
                u.check_minutes.max(1)
            ),
        );
    }

    fn handle_requests(&mut self) -> Result<()> {
        let Ok(rd) = fs::read_dir(self.dir.join("requests")) else {
            return Ok(());
        };
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        files.sort();
        for p in files {
            let req: Option<Request> = fs::read(&p)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok());
            let _ = fs::remove_file(&p);
            let Some(req) = req else { continue };
            match req.action.as_str() {
                "check" => self.next_check = Instant::now(),
                "settings" => self.next_settings = Instant::now(),
                "install" => {
                    if self.candidates.is_empty() {
                        self.check_updates();
                    }
                    let c = match &req.version {
                        Some(v) => self.candidates.iter().find(|c| &c.manifest.version == v),
                        None => self.candidates.first(),
                    }
                    .cloned();
                    match c {
                        Some(c) => self.install(c)?,
                        None => {
                            self.event("warn", "install requested but no update available".into())
                        }
                    }
                }
                "restart" => {
                    self.event("info", "restart requested".into());
                    if let Some(w) = self.worker.take() {
                        w.stop(Duration::from_secs(10));
                    }
                    self.next_start = Instant::now();
                }
                "rollback" => match self.state.previous.clone() {
                    Some(prev) if self.store.is_installed(&prev) => {
                        self.event("info", format!("rollback to {prev} requested"));
                        let cur = self.state.current.clone();
                        self.switch_to(&prev, cur)?;
                    }
                    _ => self.event("warn", "rollback requested but no previous version".into()),
                },
                other => self.event("warn", format!("unknown request {other:?}")),
            }
        }
        Ok(())
    }

    fn check_updates(&mut self) {
        let mut all = Vec::new();
        let mut problems = Vec::new();
        for s in &self.sources {
            match s.candidates(TARGET, self.opts.allow_unsigned) {
                Ok((c, p)) => {
                    all.extend(c);
                    problems.extend(p);
                }
                Err(e) => problems.push(format!("{}: {e:#}", s.name())),
            }
        }
        let current = self.state.current.clone().unwrap_or_default();
        all.retain(|c| {
            cmp_versions(&c.manifest.version, &current).is_gt()
                && !self.state.bad.contains(&c.manifest.version)
        });
        all.sort_by(|a, b| cmp_versions(&b.manifest.version, &a.manifest.version));
        self.status.last_check = Some(now());
        for p in &problems {
            if !self.status.check_problems.contains(p) {
                self.event("warn", format!("update source: {p}"));
            }
        }
        self.status.check_problems = problems;

        self.candidates = all;
        self.refresh_available();

        if self.opts.policy == Policy::Auto
            && self.probation.is_none()
            && let Some(c) = self.candidates.first().cloned()
        {
            if self.busy {
                self.event(
                    "info",
                    format!("update {} postponed: worker busy", c.manifest.version),
                );
            } else if let Err(e) = self.install(c) {
                self.event("error", format!("update failed: {e:#}"));
            }
        }
    }

    /// Announces the newest candidate (if any) as available.
    fn refresh_available(&mut self) {
        let bad = &self.state.bad;
        self.candidates
            .retain(|c| !bad.contains(&c.manifest.version));
        let current = self.state.current.clone().unwrap_or_default();
        let cur_schema = self.store.schema_of(&current).unwrap_or(0);
        let newest = self.candidates.first().map(|c| Available {
            version: c.manifest.version.clone(),
            released: c.manifest.released,
            source: c.source.clone(),
            schema_change: c.manifest.schema > cur_schema,
        });
        if let Some(n) = &newest
            && self.status.available.as_ref().map(|a| &a.version) != Some(&n.version)
        {
            let msg = format!("update {} available from {}", n.version, n.source);
            self.event("info", msg);
        }
        self.status.available = newest;
    }

    fn install(&mut self, c: Candidate) -> Result<()> {
        let to = c.manifest.version.clone();
        if self.busy {
            self.event("warn", format!("update {to} postponed: worker busy"));
            return Ok(());
        }
        self.status.state = "updating";
        self.event("info", format!("installing {to} from {}", c.source));
        let res = self
            .sources
            .iter()
            .find(|s| s.name() == c.source)
            .context("source vanished")
            .and_then(|s| s.fetch(&c))
            .and_then(|bytes| self.store.install_archive(&c.manifest, &bytes));
        if let Err(e) = res {
            self.state.bad.push(to.clone());
            self.store.save_state(&self.state)?;
            self.refresh_available();
            self.record_update(None, &to, false, format!("install failed: {e:#}"));
            self.status.state = if self.worker.is_some() {
                "running"
            } else {
                "restarting"
            };
            return Ok(());
        }
        let from = self.state.current.clone();
        self.switch_to(&to, from)
    }

    /// Stops the worker and starts `to` on probation, backing up the index
    /// first when `to` migrates its schema.
    fn switch_to(&mut self, to: &str, from: Option<String>) -> Result<()> {
        if let Some(w) = self.worker.take() {
            w.stop(Duration::from_secs(15));
        }
        let from_schema = from
            .as_deref()
            .and_then(|v| self.store.schema_of(v))
            .unwrap_or(0);
        let to_schema = self.store.schema_of(to).unwrap_or(0);
        let mut backup = None;
        if to_schema > from_schema && self.opts.index.exists() {
            let path = self.dir.join("backups").join(format!(
                "index-{}-{}.db",
                from.as_deref().unwrap_or("none"),
                now()
            ));
            backup_index(&self.opts.index, &path)?;
            self.event(
                "info",
                format!(
                    "index backed up to {} (schema {from_schema} → {to_schema})",
                    path.display()
                ),
            );
            backup = Some(path);
        }
        self.state.previous = from.clone();
        self.state.current = Some(to.into());
        self.store.save_state(&self.state)?;
        self.probation = Some(Probation {
            from,
            to: to.into(),
            since: Instant::now(),
            healthy_checks: 0,
            backup,
        });
        self.status.state = "probation";
        self.next_start = Instant::now();
        Ok(())
    }

    fn commit_probation(&mut self) -> Result<()> {
        let Some(p) = self.probation.take() else {
            return Ok(());
        };
        self.status.state = "running";
        self.status.available = None;
        self.candidates
            .retain(|c| cmp_versions(&c.manifest.version, &p.to).is_gt());
        self.record_update(p.from.clone(), &p.to, true, "update successful".into());
        for v in self.store.prune(&self.state, 3) {
            self.event("info", format!("removed old version {v}"));
        }
        Ok(())
    }

    fn rollback(&mut self, reason: String) -> Result<()> {
        let Some(p) = self.probation.take() else {
            return Ok(());
        };
        if let Some(w) = self.worker.take() {
            w.stop(Duration::from_secs(5));
        }
        self.event(
            "error",
            format!("version {} failed its probation: {reason}", p.to),
        );
        if !self.state.bad.contains(&p.to) {
            self.state.bad.push(p.to.clone());
        }
        if let Some(b) = &p.backup {
            restore_index(b, &self.opts.index)?;
            self.event("info", "index restored from backup".into());
        }
        match &p.from {
            Some(f) if self.store.is_installed(f) => {
                self.state.current = Some(f.clone());
                self.state.previous = None;
            }
            _ => {
                self.state.current = Some(self.store.install_self()?);
            }
        }
        self.store.save_state(&self.state)?;
        self.refresh_available();
        self.record_update(p.from, &p.to, false, format!("rolled back: {reason}"));
        self.status.state = "running";
        self.next_start = Instant::now();
        Ok(())
    }

    fn record_update(&mut self, from: Option<String>, to: &str, ok: bool, message: String) {
        self.event(
            if ok { "info" } else { "error" },
            format!("{to}: {message}"),
        );
        self.status.last_update = Some(UpdateRecord {
            from,
            to: to.into(),
            at: now(),
            ok,
            message,
        });
    }

    fn disk(&mut self) {
        self.status.index_bytes = fs::metadata(&self.opts.index).ok().map(|m| m.len());
        #[cfg(unix)]
        {
            self.status.disk_free_bytes = rustix::fs::statvfs(&self.dir)
                .ok()
                .map(|s| s.f_bavail.saturating_mul(s.f_frsize));
            if let Some(free) = self.status.disk_free_bytes
                && free < 512 << 20
            {
                self.event(
                    "warn",
                    format!("low disk space for the index: {} MiB free", free >> 20),
                );
            }
        }
    }

    /// Daily `PRAGMA quick_check`, in a background thread.
    fn integrity(&mut self, t: Instant) {
        if let Some(job) = &self.integrity_job
            && job.is_finished()
        {
            let r = self.integrity_job.take().expect("checked").join();
            let rec = r.unwrap_or_else(|_| Integrity {
                at: now(),
                ok: false,
                message: "integrity check panicked".into(),
            });
            if !rec.ok {
                let msg = format!("index integrity: {}", rec.message);
                self.event("error", msg);
            }
            self.status.integrity = Some(rec);
        }
        if self.integrity_job.is_none() && t >= self.next_integrity && self.opts.index.exists() {
            let index = self.opts.index.clone();
            self.integrity_job = Some(std::thread::spawn(move || quick_check(&index)));
            self.next_integrity = t + Duration::from_secs(86400);
        }
    }

    fn write_status(&mut self) {
        self.status.updated_at = now();
        self.status.current = self.state.current.clone();
        self.status.previous = self.state.previous.clone();
        self.status.bad = self.state.bad.clone();
        self.status.installed = self.store.installed();
        self.status.worker = self.worker.as_ref().map(|w| WorkerStatus {
            version: w.version.clone(),
            pid: w.pid(),
            started_at: now() - w.started.elapsed().as_secs() as i64,
            healthy: self.healthy,
            last_health_ok: self.last_ok,
            consecutive_failures: self.failures,
            rss_bytes: w.rss_bytes(),
            busy: self.busy,
        });
        if let Ok(b) = serde_json::to_vec_pretty(&self.status) {
            let _ = write_atomic(&self.dir.join("status.json"), &b);
        }
    }
}

fn quick_check(index: &Path) -> Integrity {
    let res = rusqlite::Connection::open_with_flags(
        index,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .and_then(|c| c.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)));
    match res {
        Ok(s) => Integrity {
            at: now(),
            ok: s == "ok",
            message: s,
        },
        Err(e) => Integrity {
            at: now(),
            ok: false,
            message: e.to_string(),
        },
    }
}

/// Consistent copy of the index (works while other processes read it).
fn backup_index(index: &Path, dest: &Path) -> Result<()> {
    let _ = fs::remove_file(dest);
    let conn = rusqlite::Connection::open(index)?;
    conn.execute("VACUUM INTO ?1", [dest.to_string_lossy()])?;
    Ok(())
}

fn restore_index(backup: &Path, index: &Path) -> Result<()> {
    for ext in ["db-wal", "db-shm"] {
        let _ = fs::remove_file(index.with_extension(ext));
    }
    fs::copy(backup, index)?;
    Ok(())
}

/// Info printed by `gemello version --json`.
pub fn build_info() -> BuildInfo {
    BuildInfo::current()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_and_restore_index() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("index.db");
        {
            let c = rusqlite::Connection::open(&index).unwrap();
            c.pragma_update(None, "journal_mode", "WAL").unwrap();
            c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);")
                .unwrap();
        }
        let backup = dir.path().join("b.db");
        backup_index(&index, &backup).unwrap();
        {
            let c = rusqlite::Connection::open(&index).unwrap();
            c.execute_batch("DROP TABLE t; CREATE TABLE migrated(y);")
                .unwrap();
        }
        restore_index(&backup, &index).unwrap();
        let c = rusqlite::Connection::open(&index).unwrap();
        let x: i64 = c.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap();
        assert_eq!(x, 1);
        assert!(quick_check(&index).ok);
    }
}
