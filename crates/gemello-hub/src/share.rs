//! This machine's own files, shown to other machines: the agent service on
//! the hub's own index (`gemello serve --share`). Requests to pair are
//! answered in the web UI.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use gemello_agent::{Host, Machine, Share, ShareConfig};
use gemello_core::autoscan::{Hooks, Root};
use gemello_core::dupes::HashProgress;
use gemello_core::scan::ScanStats;
use gemello_core::settings::{self, HubOptions, ShareOptions};
use gemello_core::{Index, folders};
use serde::{Deserialize, Serialize};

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

/// The service, or why it does not run.
#[derive(Default)]
pub(crate) struct Sharing {
    running: Option<Share>,
    error: Option<String>,
    name: Arc<RwLock<String>>,
}

struct HubHost {
    hooks: HubHooks,
    name: Arc<RwLock<String>>,
    actions: Arc<AtomicBool>,
}

impl Host for HubHost {
    fn name(&self) -> String {
        self.name.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn allow_actions(&self) -> bool {
        self.actions.load(Ordering::Relaxed)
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
/// that ran on this index before, or else from the command line. Returns the
/// name shown to other machines.
pub(crate) fn first_time(
    index: &Index,
    index_path: &Path,
    args: &ShareArgs,
) -> anyhow::Result<String> {
    if let Some(o) = settings::get::<ShareOptions>(index, settings::SHARE)? {
        return Ok(o.name);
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
    settings::set(index, settings::SHARE, &ShareOptions { name: name.clone() })?;
    Ok(name)
}

/// The web UI works even when the files cannot be shared (port taken…).
pub(crate) async fn start(
    args: Option<ShareArgs>,
    name: String,
    index_path: &Path,
    page_port: u16,
    actions: Arc<AtomicBool>,
) -> Sharing {
    let Some(args) = args else {
        return Sharing::default();
    };
    let name = Arc::new(RwLock::new(name));
    let host = Arc::new(HubHost {
        hooks: HubHooks {
            index_path: index_path.to_path_buf(),
        },
        name: name.clone(),
        actions,
    });
    let cfg = ShareConfig {
        index: index_path.to_path_buf(),
        bind: args.bind,
        advertise: args.advertise,
        page_port,
        discovery: true,
    };
    let (running, error) = match gemello_agent::share(cfg, host).await {
        Ok(s) => (Some(s), None),
        Err(e) => {
            tracing::warn!("this machine's files are not shared: {e:#}");
            (None, Some(format!("{e:#}")))
        }
    };
    Sharing {
        running,
        error,
        name,
    }
}

#[derive(Serialize)]
struct View {
    /// Other machines can connect.
    on: bool,
    error: Option<String>,
    name: String,
    address: Option<String>,
    machines: Vec<Machine>,
    asking: Vec<Machine>,
}

pub(crate) async fn view(State(s): State<AppState>) -> Response {
    let sh = &s.share;
    Json(View {
        on: sh.running.is_some(),
        error: sh.error.clone(),
        name: sh.name.read().unwrap_or_else(|e| e.into_inner()).clone(),
        address: sh.running.as_ref().map(|r| r.address().to_string()),
        machines: sh.running.as_ref().map(Share::machines).unwrap_or_default(),
        asking: sh.running.as_ref().map(Share::asking).unwrap_or_default(),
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
    done(s.share.running.as_ref().map(|r| r.answer(&a.id, a.accept)))
}

pub(crate) async fn unpair(State(s): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    done(s.share.running.as_ref().map(|r| r.unpair(&id)))
}

pub(crate) async fn rename(State(s): State<AppState>, Json(o): Json<ShareOptions>) -> Response {
    let name: String = o
        .name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(40)
        .collect();
    if name.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(share) = s.share.running.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let slot = s.share.name.clone();
    crate::query(s, move |idx| {
        settings::set(idx, settings::SHARE, &ShareOptions { name: name.clone() })?;
        *slot.write().unwrap_or_else(|e| e.into_inner()) = name;
        share.renamed();
        Ok(true)
    })
    .await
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

        assert_eq!(
            first_time(&idx, &path, &args(vec![music])).unwrap(),
            "attic"
        );
        let photos = std::fs::canonicalize(&photos).unwrap();
        assert_eq!(paths(&idx), [photos]);
        let (o, saved) = settings::hub_options(&idx).unwrap();
        assert!(saved && o.actions && !o.watch);

        // Folders removed since do not come back.
        let id = folders::list(&idx).unwrap()[0].id;
        folders::remove(&idx, id, false).unwrap();
        assert_eq!(first_time(&idx, &path, &args(vec![])).unwrap(), "attic");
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
        assert_eq!(first_time(&idx, &path, &args(vec![b])).unwrap(), "nas");
        assert_eq!(folders::list(&idx).unwrap().len(), 1);
    }
}
