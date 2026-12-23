//! The supervised worker process (`gemello serve`) and its health probe.

use std::net::SocketAddr;
use std::path::Path;
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::Deserialize;

pub struct Worker {
    child: Child,
    pub version: String,
    pub started: Instant,
}

/// What the worker's `/api/health` returns.
#[derive(Debug, Clone, Deserialize)]
pub struct Health {
    pub status: String,
    pub version: String,
    /// A scan or an action plan is running: do not restart or update now.
    #[serde(default)]
    pub busy: bool,
}

impl Worker {
    pub fn spawn(
        bin: &Path,
        version: &str,
        bind: SocketAddr,
        index: &Path,
        daemon_dir: &Path,
        extra: &[String],
    ) -> Result<Self> {
        let child = Command::new(bin)
            .arg("--index")
            .arg(index)
            .args(["serve", "--bind", &bind.to_string()])
            .args(extra)
            .env("GEMELLO_DAEMON_DIR", daemon_dir)
            .spawn()
            .with_context(|| format!("starting {}", bin.display()))?;
        Ok(Self {
            child,
            version: version.into(),
            started: Instant::now(),
        })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Exit status if the process has ended.
    pub fn exited(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    /// Asks the worker to stop (SIGTERM), then kills it after `grace`.
    pub fn stop(mut self, grace: Duration) -> Option<ExitStatus> {
        #[cfg(unix)]
        if let Some(pid) = rustix::process::Pid::from_raw(self.child.id() as i32) {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        }
        let deadline = Instant::now() + grace;
        while Instant::now() < deadline {
            if let Some(s) = self.exited() {
                return Some(s);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = self.child.kill();
        self.child.wait().ok()
    }

    /// Resident memory (Linux only).
    pub fn rss_bytes(&self) -> Option<u64> {
        let status = std::fs::read_to_string(format!("/proc/{}/status", self.child.id())).ok()?;
        let line = status.lines().find(|l| l.starts_with("VmRSS:"))?;
        let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb * 1024)
    }
}

/// Address to probe: a wildcard bind is reached through loopback.
pub fn probe_addr(bind: SocketAddr) -> SocketAddr {
    let mut a = bind;
    if a.ip().is_unspecified() {
        a.set_ip(if a.is_ipv4() {
            std::net::Ipv4Addr::LOCALHOST.into()
        } else {
            std::net::Ipv6Addr::LOCALHOST.into()
        });
    }
    a
}

pub fn check_health(addr: SocketAddr) -> Result<Health> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(3)))
        .build()
        .into();
    let mut resp = agent.get(format!("http://{addr}/api/health")).call()?;
    let body = resp.body_mut().read_to_string()?;
    let h: Health = serde_json::from_str(&body).context("bad health response")?;
    anyhow::ensure!(h.status == "ok", "worker reports status {:?}", h.status);
    Ok(h)
}
