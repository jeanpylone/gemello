//! Remote nodes: pairing, background sync and rescans, periodic sync.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use gemello_agent::client;
use gemello_core::{Index, sync, twins, util::now_secs};
use serde::{Deserialize, Serialize};

use crate::{AppState, SYNCING};

/// How often every paired node is synced.
const PERIOD: Duration = Duration::from_secs(15 * 60);

/// What each node is doing right now (in memory).
#[derive(Clone, Default)]
pub struct Activity(Arc<Mutex<HashMap<i64, NodeActivity>>>);

#[derive(Clone, Serialize)]
pub struct NodeActivity {
    /// "syncing" or "scanning".
    pub state: &'static str,
    pub since: i64,
    pub detail: String,
}

impl Activity {
    fn get(&self) -> HashMap<i64, NodeActivity> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn set(&self, id: i64, state: &'static str, detail: String) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(
            id,
            NodeActivity {
                state,
                since: now_secs(),
                detail,
            },
        );
    }
    fn clear(&self, id: i64) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    }
    fn busy(&self, id: i64) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&id)
    }
}

#[derive(Serialize)]
struct NodeView {
    #[serde(flatten)]
    node: sync::NodeRecord,
    activity: Option<NodeActivity>,
    /// Version and kind of the agent, as of its last sync.
    agent: Option<client::AgentInfo>,
    /// Outcome of the last update sent to it.
    update: Option<UpdateOutcome>,
}

#[derive(Clone, Serialize)]
pub struct UpdateOutcome {
    pub at: i64,
    pub ok: bool,
    /// The version sent, or why not.
    pub message: String,
}

static UPDATES: Mutex<Option<HashMap<i64, UpdateOutcome>>> = Mutex::new(None);

#[derive(Serialize)]
struct NodesView {
    hub_device_id: String,
    hub_version: &'static str,
    nodes: Vec<NodeView>,
    /// Agents announced on the local network and not paired yet.
    discovered: Vec<DiscoveredView>,
}

#[derive(Serialize)]
struct DiscoveredView {
    name: String,
    device_id: String,
    addr: String,
    version: String,
}

pub async fn list(State(s): State<AppState>) -> Response {
    let activity = s.nodes.get();
    let heard = s.discovery.as_ref().map(|b| b.list()).unwrap_or_default();
    let path = s.index_path.clone();
    let res = tokio::task::spawn_blocking(move || {
        let idx = Index::open(&path).map_err(|e| e.to_string())?;
        let nodes = sync::nodes(&idx).map_err(|e| e.to_string())?;
        let id = client::identity(&path).map_err(|e| e.to_string())?;
        Ok::<_, String>((id.device_id.to_string(), nodes))
    })
    .await;
    match res {
        Ok(Ok((hub, nodes))) => Json(NodesView {
            discovered: heard
                .into_iter()
                // Nor this machine itself, when it shares its files.
                .filter(|d| d.device_id != hub)
                .filter(|d| !nodes.iter().any(|n| n.device_id == d.device_id))
                .map(|d| DiscoveredView {
                    name: d.name,
                    device_id: d.device_id,
                    addr: d.addr,
                    version: d.version,
                })
                .collect(),
            hub_device_id: hub,
            hub_version: gemello_core::VERSION,
            nodes: {
                let agents = client::agents();
                let updates = UPDATES
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone()
                    .unwrap_or_default();
                nodes
                    .into_iter()
                    .map(|n| NodeView {
                        activity: activity.get(&n.id).cloned(),
                        agent: agents.get(&n.id).cloned(),
                        update: updates.get(&n.id).cloned(),
                        node: n,
                    })
                    .collect()
            },
        })
        .into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub struct PairBody {
    line: String,
}

#[derive(Serialize)]
struct Paired {
    id: i64,
    name: String,
    device_id: String,
}

pub async fn pair(State(s): State<AppState>, Json(b): Json<PairBody>) -> Response {
    match client::pair(&s.index_path, &b.line).await {
        Ok((id, info)) => {
            start(s, id, "syncing", Vec::new());
            (
                StatusCode::CREATED,
                Json(Paired {
                    id,
                    name: info.name,
                    device_id: info.device_id,
                }),
            )
                .into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
    }
}

#[derive(Deserialize)]
pub struct AskBody {
    addr: String,
    device_id: String,
    /// A new request; otherwise what became of the last one.
    start: bool,
}

/// `POST /api/nodes/ask`: pairing approved on the agent's page.
pub async fn ask(State(s): State<AppState>, Json(b): Json<AskBody>) -> Response {
    match client::ask_pairing(&s.index_path, &b.addr, &b.device_id, b.start).await {
        Ok(a) => {
            if let client::Asked::Accepted { id, .. } = a {
                sync_soon(&s, id);
            }
            Json(a).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
    }
}

/// `POST /api/nodes/{id}/{sync|scan}`.
pub async fn action(
    State(s): State<AppState>,
    Path((id, action)): Path<(i64, String)>,
) -> Response {
    let kind = match action.as_str() {
        "sync" => "syncing",
        "scan" => "scanning",
        "update" => "updating",
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    if s.nodes.busy(id) {
        return (StatusCode::CONFLICT, "this node is already busy").into_response();
    }
    if kind == "updating" {
        s.nodes.set(id, kind, String::new());
        tokio::spawn(async move {
            let r = client::push_update(&s.index_path, id, &client::update_sources()).await;
            let outcome = match r {
                Ok(v) => {
                    tracing::info!("node {id}: update {v} sent");
                    UpdateOutcome {
                        at: now_secs(),
                        ok: true,
                        message: v,
                    }
                }
                Err(e) => {
                    tracing::warn!("node {id}: update: {e:#}");
                    UpdateOutcome {
                        at: now_secs(),
                        ok: false,
                        message: format!("{e:#}"),
                    }
                }
            };
            UPDATES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_or_insert_default()
                .insert(id, outcome);
            s.nodes.clear(id);
        });
        return StatusCode::ACCEPTED.into_response();
    }
    start(s, id, kind, Vec::new());
    StatusCode::ACCEPTED.into_response()
}

pub async fn remove(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    if s.nodes.busy(id) {
        return (StatusCode::CONFLICT, "this node is busy").into_response();
    }
    let path = s.index_path.clone();
    let share = s.share.clone();
    let res = tokio::task::spawn_blocking(move || {
        let mut idx = Index::open(&path)?;
        // It may still see this machine's files: not added again by itself.
        if let (Some(r), Some(n)) = (share.running(), sync::node(&idx, id)?) {
            r.one_way(&n.device_id);
        }
        sync::remove_node(&idx, id)?;
        twins::analyze(&mut idx).map(|_| ())
    })
    .await;
    match res {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Syncs node `id` in the background, unless it is busy.
pub(crate) fn sync_soon(s: &AppState, id: i64) {
    if !s.nodes.busy(id) {
        start(s.clone(), id, "syncing", Vec::new());
    }
}

/// Runs a sync (or a rescan followed by a sync) of node `id` in the background.
fn start(s: AppState, id: i64, kind: &'static str, roots: Vec<String>) {
    s.nodes.set(id, kind, String::new());
    SYNCING.fetch_add(1, Ordering::SeqCst);
    tokio::spawn(async move {
        let result = async {
            if kind == "scanning" {
                let activity = s.nodes.clone();
                client::scan_node(&s.index_path, id, roots, |ev| {
                    if !ev.root.is_empty() {
                        activity.set(id, "scanning", format!("{} files in {}", ev.files, ev.root));
                    }
                })
                .await?;
                s.nodes.set(id, "syncing", String::new());
            }
            let report = client::sync_node(&s.index_path, id).await?;
            if !client::worth_comparing(&report) {
                return Ok(());
            }
            s.nodes.set(
                id,
                "syncing",
                format!("analysing ({} entries received)", report.stats.upserted),
            );
            s.nodes
                .set(id, "syncing", "comparing across machines".into());
            let path = s.index_path.clone();
            tokio::task::spawn_blocking(move || {
                let _g = crate::HEAVY.lock().unwrap_or_else(|e| e.into_inner());
                client::hash_and_analyze(&path)
            })
            .await??;
            Ok::<_, anyhow::Error>(())
        }
        .await;
        if let Err(e) = result {
            tracing::warn!("node {id}: {e:#}");
        }
        s.nodes.clear(id);
        SYNCING.fetch_sub(1, Ordering::SeqCst);
    });
}

/// Syncs every node now.
pub(crate) async fn sync_all(s: &AppState) {
    let path = s.index_path.clone();
    let ids = tokio::task::spawn_blocking(move || {
        Index::open(&path)
            .and_then(|i| sync::nodes(&i))
            .map(|n| n.into_iter().map(|n| n.id).collect::<Vec<_>>())
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default();
    for id in ids {
        sync_soon(s, id);
    }
}

/// How often decisions are exchanged: seen on the other machines soon after.
const DECISIONS: Duration = Duration::from_secs(20);
/// Folders come back or move without a decision being made: looked at less often.
const DECISIONS_AGAIN: Duration = Duration::from_secs(5 * 60);

/// Records the tags, roles and triage decisions made here, and takes in
/// those of the paired machines.
pub fn spawn_decisions(s: AppState) {
    use gemello_core::decisions;
    tokio::spawn(async move {
        let mut last: Option<std::time::Instant> = None;
        loop {
            tokio::time::sleep(DECISIONS).await;
            let path = s.index_path.clone();
            let ids = tokio::task::spawn_blocking(move || {
                let idx = Index::open(&path)?;
                let nodes = sync::nodes(&idx)?;
                let shown = gemello_core::settings::get::<gemello_core::settings::ShareOptions>(
                    &idx,
                    gemello_core::settings::SHARE,
                )?
                .is_some();
                // Alone: nobody to tell, nobody to listen to.
                if (nodes.is_empty() && !shown) || !decisions::enabled(&idx)? {
                    return Ok((Vec::new(), None));
                }
                let ids = nodes.into_iter().map(|n| n.id).collect();
                if last.is_some_and(|at| at.elapsed() < DECISIONS_AGAIN)
                    && !decisions::pending(&idx)?
                {
                    return Ok((ids, last));
                }
                let me = client::identity(&path)?.device_id.to_string();
                decisions::capture(&idx, &me)?;
                Ok::<_, anyhow::Error>((ids, Some(std::time::Instant::now())))
            })
            .await;
            let ids = match ids {
                Ok(Ok((ids, seen))) => {
                    last = seen;
                    ids
                }
                Ok(Err(e)) => {
                    tracing::debug!("decisions: {e:#}");
                    continue;
                }
                Err(_) => continue,
            };
            for id in ids {
                let one = client::sync_decisions(&s.index_path, id);
                match tokio::time::timeout(Duration::from_secs(60), one).await {
                    Ok(Ok(0)) => {}
                    Ok(Ok(n)) => tracing::info!("node {id}: {n} decisions taken in"),
                    // Off or asleep: its regular sync says so.
                    Ok(Err(e)) => tracing::debug!("node {id}: decisions: {e:#}"),
                    Err(_) => tracing::debug!("node {id}: decisions: no answer"),
                }
            }
        }
    });
}

/// Syncs every node every [`PERIOD`].
pub fn spawn_periodic_sync(s: AppState) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(PERIOD).await;
            sync_all(&s).await;
        }
    });
}
