//! This machine's own files, shown to other machines: the agent service on
//! the hub's own index, turned on in the web UI or by `gemello serve
//! --share`. Requests to pair are answered in the web UI.
//!
//! A machine that sees these files and shows its own is asked to pair back,
//! by itself: its user accepts there, as for any machine.

use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use gemello_agent::client::{self, Asked};
use gemello_agent::{DEFAULT_AGENT_PORT, Host, Machine, Offer, Share, ShareConfig};
use gemello_core::autoscan::{Hooks, Root};
use gemello_core::dupes::HashProgress;
use gemello_core::scan::ScanStats;
use gemello_core::settings::{self, HubOptions, ShareOptions};
use gemello_core::{Index, folders, sync};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::AppState;
use crate::folders::HubHooks;

/// `gemello serve --share …`.
#[derive(Debug, Clone)]
pub struct ShareArgs {
    pub bind: SocketAddr,
    /// Address to tell other machines [default: found from `bind`].
    pub advertise: Option<String>,
    /// Name and folders the first time; afterwards they are settings.
    pub name: String,
    pub roots: Vec<PathBuf>,
}

#[derive(Clone, Default)]
enum Service {
    #[default]
    Off,
    /// A large index takes a while the first time.
    Starting,
    On(Box<Share>),
    Failed(String),
}

pub(crate) struct Sharing {
    service: Mutex<Service>,
    /// One start or stop at a time.
    switching: tokio::sync::Mutex<()>,
    host: Arc<HubHost>,
    index_path: PathBuf,
    /// The command line decides, not the web UI.
    forced: bool,
    bind: SocketAddr,
    advertise: Option<String>,
    page_port: u16,
}

impl Sharing {
    fn service(&self) -> Service {
        self.service
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn set(&self, s: Service) {
        *self.service.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }

    pub(crate) fn running(&self) -> Option<Share> {
        match self.service() {
            Service::On(s) => Some(*s),
            _ => None,
        }
    }

    /// The web UI works even when the files cannot be shared (port taken…).
    async fn start(&self) {
        let _one = self.switching.lock().await;
        if self.running().is_some() {
            return;
        }
        self.set(Service::Starting);
        let cfg = ShareConfig {
            index: self.index_path.clone(),
            bind: self.bind,
            advertise: self.advertise.clone(),
            page_port: self.page_port,
            discovery: true,
        };
        self.set(match gemello_agent::share(cfg, self.host.clone()).await {
            Ok(s) => Service::On(Box::new(s)),
            Err(e) => {
                tracing::warn!("this machine's files are not shared: {e:#}");
                Service::Failed(format!("{e:#}"))
            }
        });
    }

    async fn stop(&self) {
        let _one = self.switching.lock().await;
        if let Some(s) = self.running() {
            s.stop().await;
        }
        self.set(Service::Off);
    }
}

struct HubHost {
    hooks: HubHooks,
    name: Arc<RwLock<String>>,
    /// File actions are on at all, and for other machines.
    actions: Arc<AtomicBool>,
    changes: AtomicBool,
    offers: mpsc::UnboundedSender<Offer>,
}

impl Host for HubHost {
    fn name(&self) -> String {
        self.name.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn allow_actions(&self) -> bool {
        self.actions.load(Ordering::Relaxed) && self.changes.load(Ordering::Relaxed)
    }

    fn offered(&self, offer: Offer) {
        let _ = self.offers.send(offer);
    }
}

impl Hooks for HubHost {
    fn roots(&self) -> Vec<Root> {
        self.hooks.roots()
    }
    fn exclusive(&self, f: &mut dyn FnMut()) {
        self.hooks.exclusive(f);
    }
    fn scanned(&self, key: i64, result: Result<&ScanStats, &str>) {
        self.hooks.scanned(key, result);
    }
    fn after_changes(&self, progress: &HashProgress) -> Result<(), String> {
        self.hooks.after_changes(progress)
    }
}

/// Settings of the first start with `--share`, from the page of the agent
/// that ran on this index before, or else from the command line.
pub(crate) fn first_time(
    index: &Index,
    index_path: &Path,
    args: &ShareArgs,
    allow_actions: bool,
) -> anyhow::Result<()> {
    // Before the scans start: quick, but not while they write.
    index.enable_sync_tracking()?;
    if settings::get::<ShareOptions>(index, settings::SHARE)?.is_some() {
        return Ok(());
    }
    let data = index_path.parent().unwrap_or(Path::new("."));
    let agent = gemello_agent::server::Options::load(data);
    let name = agent.as_ref().map_or(&args.name, |a| &a.name).clone();
    let roots = agent.as_ref().map_or(&args.roots, |a| &a.roots);
    // A hub that has its folders keeps them.
    if folders::list(index)?.is_empty() {
        for r in roots {
            if let Err(e) = folders::add(index, r) {
                tracing::warn!("{} is not indexed: {e}", r.display());
            }
        }
    }
    if let Some(a) = &agent
        && !settings::hub_options(index)?.1
    {
        let o = HubOptions {
            actions: a.allow_actions,
            watch: a.watch,
        };
        settings::set(index, settings::HUB, &o)?;
    }
    settings::set(
        index,
        settings::SHARE,
        &ShareOptions {
            name,
            on: false,
            changes: agent.as_ref().map_or(allow_actions, |a| a.allow_actions),
        },
    )?;
    Ok(())
}

/// What `--share` or the settings ask for; started by [`follow`].
pub(crate) fn new(
    args: Option<ShareArgs>,
    index: &Index,
    index_path: &Path,
    page: SocketAddr,
    actions: Arc<AtomicBool>,
) -> anyhow::Result<(Sharing, mpsc::UnboundedReceiver<Offer>)> {
    let o = settings::get::<ShareOptions>(index, settings::SHARE)?;
    let (offers, offered) = mpsc::unbounded_channel();
    let forced = args.is_some();
    let service = if forced || o.as_ref().is_some_and(|o| o.on) {
        Service::Starting
    } else {
        Service::Off
    };
    Ok((
        Sharing {
            service: Mutex::new(service),
            switching: tokio::sync::Mutex::default(),
            host: Arc::new(HubHost {
                hooks: HubHooks {
                    index_path: index_path.to_path_buf(),
                },
                changes: AtomicBool::new(o.as_ref().is_some_and(|o| o.changes)),
                name: Arc::new(RwLock::new(
                    o.map_or_else(|| client::hub_name(index_path), |o| o.name),
                )),
                actions,
                offers,
            }),
            index_path: index_path.to_path_buf(),
            forced,
            bind: args.as_ref().map_or(
                SocketAddr::from((Ipv4Addr::UNSPECIFIED, DEFAULT_AGENT_PORT)),
                |a| a.bind,
            ),
            advertise: args.and_then(|a| a.advertise),
            page_port: if page.ip().is_loopback() {
                0
            } else {
                page.port()
            },
        },
        offered,
    ))
}

/// Starts sharing if it should, then asks the machines that show their own
/// files to pair back.
pub(crate) fn follow(s: AppState, mut offered: mpsc::UnboundedReceiver<Offer>) {
    if matches!(s.share.service(), Service::Starting) {
        let share = s.share.clone();
        tokio::spawn(async move { share.start().await });
    }
    tokio::spawn(async move {
        let asking: Arc<Mutex<HashSet<String>>> = Arc::default();
        while let Some(o) = offered.recv().await {
            let id = o.device_id.clone();
            if !asking
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.clone())
            {
                continue;
            }
            let (s, asking) = (s.clone(), asking.clone());
            tokio::spawn(async move {
                if let Err(e) = pair_back(&s, &o).await {
                    tracing::warn!("{} shows its files, but not to this machine: {e:#}", o.name);
                }
                asking.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
            });
        }
    });
}

async fn pair_back(s: &AppState, o: &Offer) -> anyhow::Result<()> {
    let (path, offer) = (s.index_path.clone(), o.clone());
    let known = tokio::task::spawn_blocking(move || {
        let idx = Index::open(&path)?;
        let node = sync::nodes(&idx)?
            .into_iter()
            .find(|n| n.device_id == offer.device_id);
        if let Some(n) = &node
            && n.address.as_deref() != Some(&offer.addr)
        {
            // It moved (DHCP).
            sync::upsert_node(&idx, &n.device_id, &n.name, &offer.addr)?;
        }
        Ok::<_, gemello_core::index::IndexError>(node.is_some())
    })
    .await??;
    if known {
        return Ok(());
    }
    // Its user may take a while; asked again at its next sync otherwise.
    let mut start = true;
    for _ in 0..200 {
        match client::ask_pairing(&s.index_path, &o.addr, &o.device_id, start).await? {
            Asked::Waiting { .. } => {}
            Asked::Accepted { id, name } => {
                tracing::info!("paired back with {name}");
                crate::nodes::sync_soon(s, id);
                return Ok(());
            }
            Asked::Refused => {
                if let Some(r) = s.share.running() {
                    r.one_way(&o.device_id);
                }
                return Ok(());
            }
            Asked::Code | Asked::Expired => return Ok(()),
        }
        start = false;
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    Ok(())
}

#[derive(Serialize)]
struct View {
    /// `off`, `starting`, `on` or `failed`.
    state: &'static str,
    error: Option<String>,
    /// Turned on from the command line: not in the web UI.
    forced: bool,
    name: String,
    changes: bool,
    /// Tags, roles and triage decisions are exchanged with paired machines.
    decisions: bool,
    port: u16,
    machines: Vec<Machine>,
    asking: Vec<Machine>,
}

pub(crate) async fn view(State(s): State<AppState>) -> Response {
    let decisions = s
        .index
        .get()
        .and_then(|idx| gemello_core::decisions::enabled(&idx))
        .unwrap_or(true);
    let sh = &s.share;
    let service = sh.service();
    let running = sh.running();
    Json(View {
        state: match &service {
            Service::Off => "off",
            Service::Starting => "starting",
            Service::On(_) => "on",
            Service::Failed(_) => "failed",
        },
        error: match service {
            Service::Failed(e) => Some(e),
            _ => None,
        },
        forced: sh.forced,
        name: sh.host.name(),
        changes: sh.host.changes.load(Ordering::Relaxed),
        decisions,
        port: sh.bind.port(),
        machines: running.as_ref().map(Share::machines).unwrap_or_default(),
        asking: running.as_ref().map(Share::asking).unwrap_or_default(),
    })
    .into_response()
}

fn done(r: Option<anyhow::Result<()>>) -> Response {
    match r {
        Some(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Some(Err(e)) => (StatusCode::CONFLICT, format!("{e:#}")).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
pub(crate) struct Answer {
    id: String,
    accept: bool,
}

pub(crate) async fn answer(State(s): State<AppState>, Json(a): Json<Answer>) -> Response {
    done(s.share.running().map(|r| r.answer(&a.id, a.accept)))
}

pub(crate) async fn unpair(State(s): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    done(s.share.running().map(|r| r.unpair(&id)))
}

#[derive(Deserialize)]
pub(crate) struct Change {
    name: Option<String>,
    on: Option<bool>,
    changes: Option<bool>,
    decisions: Option<bool>,
}

/// `PUT /api/share`: changes what is given.
pub(crate) async fn change(State(s): State<AppState>, Json(c): Json<Change>) -> Response {
    let name: Option<String> = c.name.map(|n| {
        n.trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect()
    });
    if name.as_deref() == Some("") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if c.on.is_some() && s.share.forced {
        return StatusCode::CONFLICT.into_response();
    }
    let sh = s.share.clone();
    let renamed = name.is_some();
    let saved = crate::query(s.clone(), move |idx| {
        if let Some(d) = c.decisions {
            settings::set(idx, gemello_core::decisions::SHARED, &d)?;
        }
        if c.on.is_none() && c.changes.is_none() && name.is_none() {
            return Ok(true);
        }
        let old = settings::get::<ShareOptions>(idx, settings::SHARE)?;
        let new = ShareOptions {
            name: name.unwrap_or_else(|| sh.host.name()),
            on: c.on.unwrap_or(old.as_ref().is_some_and(|o| o.on)),
            changes: c.changes.unwrap_or(old.as_ref().is_some_and(|o| o.changes)),
        };
        settings::set(idx, settings::SHARE, &new)?;
        sh.host.changes.store(new.changes, Ordering::SeqCst);
        *sh.host.name.write().unwrap_or_else(|e| e.into_inner()) = new.name;
        Ok(true)
    })
    .await;
    if !saved.status().is_success() {
        return saved;
    }
    if renamed && let Some(r) = s.share.running() {
        r.renamed();
    }
    match c.on {
        Some(true) => {
            // The page follows: `starting`, then `on` or `failed`.
            if s.share.running().is_none() {
                s.share.set(Service::Starting);
            }
            tokio::spawn(async move {
                s.share.start().await;
                // Paired machines learn it now rather than at the next sync.
                if s.share.running().is_some() {
                    crate::nodes::sync_all(&s).await;
                }
            });
        }
        Some(false) => s.share.stop().await,
        None => {}
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(roots: Vec<PathBuf>) -> ShareArgs {
        ShareArgs {
            bind: "127.0.0.1:0".parse().unwrap(),
            advertise: None,
            name: "nas".into(),
            roots,
        }
    }

    #[test]
    fn takes_over_from_the_agent_once() {
        let d = tempfile::tempdir().unwrap();
        let (photos, music) = (d.path().join("photos"), d.path().join("music"));
        for p in [&photos, &music, &d.path().join("agent")] {
            std::fs::create_dir_all(p).unwrap();
        }
        let old = gemello_agent::server::Options {
            name: "attic".into(),
            roots: vec![photos.clone(), d.path().join("gone")],
            allow_actions: true,
            watch: false,
            rescan_hours: 6,
        };
        std::fs::write(
            d.path().join("agent/options.json"),
            serde_json::to_vec(&old).unwrap(),
        )
        .unwrap();
        let path = d.path().join("index.db");
        let idx = Index::open(&path).unwrap();
        let paths = |i: &Index| -> Vec<PathBuf> {
            folders::list(i)
                .unwrap()
                .into_iter()
                .map(|f| f.path)
                .collect()
        };

        first_time(&idx, &path, &args(vec![music]), false).unwrap();
        let o: ShareOptions = settings::get(&idx, settings::SHARE).unwrap().unwrap();
        assert_eq!(o.name, "attic");
        assert!(o.changes);
        let photos = std::fs::canonicalize(&photos).unwrap();
        assert_eq!(paths(&idx), [photos]);
        let (o, saved) = settings::hub_options(&idx).unwrap();
        assert!(saved && o.actions && !o.watch);

        // Folders removed since do not come back.
        let id = folders::list(&idx).unwrap()[0].id;
        folders::remove(&idx, id, false).unwrap();
        first_time(&idx, &path, &args(vec![]), false).unwrap();
        assert!(paths(&idx).is_empty());
    }

    #[test]
    fn a_hub_keeps_its_folders() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let path = d.path().join("index.db");
        let idx = Index::open(&path).unwrap();
        folders::add(&idx, &a).unwrap();
        first_time(&idx, &path, &args(vec![b]), false).unwrap();
        assert_eq!(folders::list(&idx).unwrap().len(), 1);
    }
}
