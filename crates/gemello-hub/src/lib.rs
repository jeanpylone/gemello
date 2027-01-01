//! Gemello hub: aggregates indexes, runs the analysis, serves the HTTP API and
//! the embedded web UI (see SPEC §4 and §7).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::{StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use gemello_core::{Index, dupes, index::IndexError, report, twins};
use rust_embed::RustEmbed;

mod auth;
mod background;
mod browse;
mod cart;
mod files;
mod folders;
mod library;
mod local;
mod nodes;
mod ops;
mod plans;
mod pool;
mod results;
mod reveal;
mod rules;
mod share;
mod similar;
mod tags;
mod triage;
mod weekly;
use serde::{Deserialize, Serialize};

/// Default address of the hub: loopback only until authentication exists.
pub use share::ShareArgs;

pub const DEFAULT_BIND: &str = "127.0.0.1:7460";

/// Compiled web UI (`web/build`). Missing in a fresh checkout until
/// `npm run build` has been run in `web/`; the API still works without it.
#[derive(RustEmbed)]
#[folder = "../../web/build"]
#[allow_missing = true]
struct WebAssets;

#[derive(Clone)]
struct AppState {
    index: pool::Pool,
    /// Results derived from the analysis, kept until the next one.
    results: results::Results,
    timelines: library::Timelines,
    /// Excluded folders whose files are being removed from the index.
    removing: Arc<Mutex<Vec<String>>>,
    index_path: PathBuf,
    /// Files may be changed from the web UI (setting `hub.actions`).
    allow_actions: Arc<std::sync::atomic::AtomicBool>,
    /// Files can be shown in this machine's file manager (loopback hub).
    reveal: bool,
    /// Folders are watched (option read at start).
    watching: bool,
    job: Arc<Mutex<Option<plans::Job>>>,
    nodes: nodes::Activity,
    similar: similar::Activity,
    /// Agents heard on the local network (mDNS), if it could be started.
    discovery: Option<Arc<gemello_proto::discovery::Browser>>,
    /// Keeps the hub's own folders up to date.
    autoscan: Option<Arc<gemello_core::autoscan::AutoScan>>,
    /// Fingerprints and checks every file in the background.
    background: Arc<gemello_core::background::Worker>,
    /// The file operation running, if any.
    ops: Arc<gemello_core::ops::Progress>,
    /// This machine's own files, served to others.
    share: Arc<share::Sharing>,
    auth: auth::Auth,
}

/// A long operation runs: the daemon must not restart or update the hub.
pub(crate) static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Held by whatever writes the index at length (scans, hashing, analysis),
/// so they run one at a time.
pub(crate) static HEAVY: Mutex<()> = Mutex::new(());

/// Node syncs or scans in progress (they also make the hub busy).
pub(crate) static SYNCING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Runs `f` on the index in a blocking thread and serialises its result.
async fn query<T, F>(state: AppState, f: F) -> Response
where
    T: Serialize + Send + 'static,
    F: FnOnce(&Index) -> Result<T, IndexError> + Send + 'static,
{
    LAST_USE.store(now_secs(), std::sync::atomic::Ordering::Relaxed);
    let res = tokio::task::spawn_blocking(move || {
        let idx = state.index.get()?;
        f(&idx)
    })
    .await;
    match res {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
    version: &'static str,
    pid: u32,
    uptime_s: u64,
    /// A long operation is running: the daemon must not restart or update.
    busy: bool,
}

static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// Liveness: answering at all proves the async runtime is not stalled.
async fn health() -> Json<Health> {
    Json(Health {
        status: "ok",
        version: gemello_core::VERSION,
        pid: std::process::id(),
        uptime_s: STARTED.get().map_or(0, |s| s.elapsed().as_secs()),
        busy: BUSY.load(std::sync::atomic::Ordering::SeqCst)
            || similar::RUNNING.load(std::sync::atomic::Ordering::SeqCst)
            || SYNCING.load(std::sync::atomic::Ordering::SeqCst) > 0,
    })
}

fn daemon_dir() -> Option<PathBuf> {
    std::env::var_os("GEMELLO_DAEMON_DIR").map(PathBuf::from)
}

/// Daemon status as written by `gemello daemon`, or `{"supervised": false}`.
async fn system() -> Response {
    let status = daemon_dir()
        .and_then(|d| std::fs::read(d.join("status.json")).ok())
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
    match status {
        Some(mut v) => {
            v["supervised"] = true.into();
            Json(v).into_response()
        }
        None => Json(serde_json::json!({
            "supervised": false,
            "version": gemello_core::VERSION,
        }))
        .into_response(),
    }
}

#[derive(Deserialize, Serialize)]
struct SystemRequest {
    action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
}

/// Forwards a request (install, check, restart, rollback) to the daemon.
async fn system_request(Json(req): Json<SystemRequest>) -> Response {
    if !matches!(
        req.action.as_str(),
        "install" | "check" | "restart" | "rollback" | "settings"
    ) {
        return (StatusCode::BAD_REQUEST, "unknown action").into_response();
    }
    let Some(dir) = daemon_dir() else {
        return (StatusCode::CONFLICT, "not running under `gemello daemon`").into_response();
    };
    let name = format!(
        "{}-{}.json",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
        req.action
    );
    let path = dir.join("requests").join(name);
    match serde_json::to_vec(&req).map(|b| std::fs::write(&path, b)) {
        Ok(Ok(())) => StatusCode::ACCEPTED.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

impl AppState {
    /// Files may be changed (plans, operations).
    fn actions(&self) -> bool {
        self.allow_actions
            .load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// The hub's options and the ones in use until the next start.
#[derive(Serialize)]
struct OptionsView {
    #[serde(flatten)]
    saved: gemello_core::settings::HubOptions,
    /// Folders are watched now (a change applies at the next start).
    watching: bool,
}

async fn options(State(s): State<AppState>) -> Response {
    let watching = s.watching;
    query(s, move |idx| {
        Ok(OptionsView {
            saved: gemello_core::settings::hub_options(idx)?.0,
            watching,
        })
    })
    .await
}

async fn set_options(
    State(s): State<AppState>,
    Json(o): Json<gemello_core::settings::HubOptions>,
) -> Response {
    s.allow_actions
        .store(o.actions, std::sync::atomic::Ordering::SeqCst);
    query(s, move |idx| {
        gemello_core::settings::set(idx, gemello_core::settings::HUB, &o)?;
        Ok(true)
    })
    .await
}

/// The update settings (`null`: the daemon's flags apply).
async fn updates(State(s): State<AppState>) -> Response {
    query(s, |idx| {
        gemello_core::settings::get::<gemello_core::settings::Updates>(
            idx,
            gemello_core::settings::UPDATES,
        )
    })
    .await
}

/// Saves the update settings; the daemon reads them within 30 s, or at
/// once when the web UI also sends it a `settings` request.
async fn set_updates(
    State(s): State<AppState>,
    Json(u): Json<gemello_core::settings::Updates>,
) -> Response {
    query(s, move |idx| {
        gemello_core::settings::set(idx, gemello_core::settings::UPDATES, &u)?;
        Ok(true)
    })
    .await
}

#[derive(Serialize)]
struct Config {
    version: &'static str,
    allow_actions: bool,
    auth_required: bool,
    authenticated: bool,
    /// A QTS administrator session is accepted instead of the key.
    qts_sso: bool,
    /// Port of QTS's web interface, for a "sign in to QTS" link.
    qts_port: Option<u16>,
    /// "Show in the file manager" works (the browser is on this machine).
    reveal: bool,
}

async fn config(State(s): State<AppState>, headers: axum::http::HeaderMap) -> Json<Config> {
    Json(Config {
        version: gemello_core::VERSION,
        allow_actions: s.actions(),
        auth_required: s.auth.required(),
        authenticated: s.auth.authorize(&headers).await != auth::Access::Denied,
        qts_sso: s.auth.qts_enabled(),
        qts_port: s.auth.qts_port(),
        reveal: s.reveal,
    })
}

async fn summary(State(s): State<AppState>) -> Response {
    query(s, report::summary).await
}

#[derive(Serialize)]
struct Overview {
    #[serde(flatten)]
    summary: report::Summary,
    reclaim: report::Reclaim,
}

/// The home page: what is indexed and what keeping one copy of each
/// duplicate file would free.
async fn overview(State(s): State<AppState>) -> Response {
    let results = s.results.clone();
    query(s, move |idx| {
        Ok(Overview {
            summary: report::summary(idx)?,
            reclaim: (*reclaim(&results, idx)?).clone(),
        })
    })
    .await
}

/// The space used by each disk, day after day.
async fn usage(State(s): State<AppState>) -> Response {
    query(s, gemello_core::usage::history).await
}

/// Notes the space used, once an hour.
fn note_usage(s: &AppState) -> Result<(), IndexError> {
    static NOTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = now_secs();
    if now - NOTED.load(std::sync::atomic::Ordering::Relaxed) < 3600 {
        return Ok(());
    }
    let idx = s.index.get()?;
    gemello_core::usage::record(&idx, gemello_core::usage::today())?;
    // Nothing indexed yet: looked at again soon.
    if idx.volumes()?.iter().any(|v| v.files > 0) {
        NOTED.store(now, std::sync::atomic::Ordering::Relaxed);
    }
    drop(idx);
    if let Err(e) = weekly::tell(s) {
        tracing::warn!("weekly notification: {e:#}");
    }
    Ok(())
}

fn reclaim(results: &results::Results, idx: &Index) -> Result<Arc<report::Reclaim>, IndexError> {
    results.get(idx, "reclaim".into(), report::reclaim)
}

#[derive(Deserialize)]
struct TreeQuery {
    node: i64,
    #[serde(default = "default_depth")]
    depth: u32,
    #[serde(default = "default_max")]
    max: usize,
}
fn default_depth() -> u32 {
    2
}
fn default_max() -> usize {
    40
}

async fn tree(State(s): State<AppState>, Query(q): Query<TreeQuery>) -> Response {
    let depth = q.depth.min(4);
    let max = q.max.clamp(1, 200);
    query(s, move |idx| report::tree(idx, q.node, depth, max)).await
}

#[derive(Deserialize)]
struct DirsQuery {
    node: i64,
    #[serde(default)]
    order: report::ChildOrder,
    #[serde(default = "default_dirs_limit")]
    limit: usize,
}
fn default_dirs_limit() -> usize {
    200
}

/// One level of the folder tree (global tree view).
async fn dirs(State(s): State<AppState>, Query(q): Query<DirsQuery>) -> Response {
    let limit = q.limit.clamp(1, 1000);
    query(s, move |idx| {
        report::dir_children(idx, q.node, q.order, limit)
    })
    .await
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    min_size: Option<u64>,
    #[serde(default)]
    min_files: Option<u64>,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_limit")]
    limit: usize,
}
fn default_limit() -> usize {
    50
}

#[derive(Serialize)]
struct Page<T> {
    total: usize,
    reclaimable: u64,
    items: Vec<T>,
}

fn page<T: Clone>(
    all: &[T],
    reclaimable: impl Fn(&T) -> u64,
    offset: usize,
    limit: usize,
) -> Page<T> {
    Page {
        total: all.len(),
        reclaimable: all.iter().map(&reclaimable).sum(),
        items: all
            .iter()
            .skip(offset)
            .take(limit.min(500))
            .cloned()
            .collect(),
    }
}

pub(crate) fn all_twins(
    results: &results::Results,
    idx: &Index,
    opts: twins::TwinOptions,
) -> Result<Arc<Vec<twins::TwinGroup>>, IndexError> {
    let key = format!("twins/{}/{}", opts.min_bytes, opts.min_files);
    results.get(idx, key, move |idx| twins::find_twins(idx, &opts))
}

fn all_inclusions(
    results: &results::Results,
    idx: &Index,
    opts: twins::TwinOptions,
) -> Result<Arc<Vec<twins::Inclusion>>, IndexError> {
    // Computed once: a threshold only leaves some of them out.
    let all = results.get(idx, "inclusions".into(), |idx| {
        let every = twins::TwinOptions {
            min_bytes: 1,
            min_files: 1,
        };
        twins::find_inclusions(idx, &every)
    })?;
    Ok(Arc::new(
        all.iter()
            .filter(|i| i.bytes >= opts.min_bytes && i.files >= opts.min_files)
            .cloned()
            .collect(),
    ))
}

type EmptyDirs = (u64, Vec<report::EmptyDir>);

fn empty_dirs(results: &results::Results, idx: &Index) -> Result<Arc<EmptyDirs>, IndexError> {
    results.get(idx, "empty".into(), |idx| report::empty_dirs(idx, 500))
}

/// Folders worth leaving out (backups, caches…), from the last analysis.
async fn exclusion_suggestions(State(s): State<AppState>) -> Response {
    let results = s.results.clone();
    query(s, move |idx| {
        // Depends on the exclusions too: computed again when they change.
        let key = format!("suggestions/{:?}", gemello_core::folders::exclusions(idx)?);
        let all = results.get(idx, key, |idx| {
            gemello_core::folders::suggestions(idx, 50 << 20)
        })?;
        Ok(all.iter().take(30).cloned().collect::<Vec<_>>())
    })
    .await
}

/// When the web UI last asked for data (seconds since the epoch).
static LAST_USE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Computes what the web UI asks for as soon as an analysis completes (it
/// takes up to a minute on millions of files), so that pages open at once.
/// A no-op while the results are fresh, or when nobody used the UI lately
/// (no CPU spent after every analysis of an unattended NAS).
pub(crate) fn warm(state: &AppState) -> Result<(), IndexError> {
    const IDLE_AFTER: u64 = 30 * 60;
    if now_secs().saturating_sub(LAST_USE.load(std::sync::atomic::Ordering::Relaxed)) > IDLE_AFTER {
        return Ok(());
    }
    let idx = state.index.get()?;
    let r = &state.results;
    reclaim(r, &idx)?;
    // The UI's default filter, and the unfiltered count it shows next to it.
    for min_bytes in [1 << 20, 1] {
        let opts = twins::TwinOptions {
            min_bytes,
            min_files: 1,
        };
        all_twins(r, &idx, opts)?;
    }
    all_inclusions(r, &idx, twins::TwinOptions::default())?;
    all_near(r, &idx)?;
    empty_dirs(r, &idx)?;
    rules::warm(r, &idx)?;
    Ok(())
}

async fn twin_list(State(s): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    let results = s.results.clone();
    query(s, move |idx| {
        let opts = twins::TwinOptions {
            min_bytes: q.min_size.unwrap_or(1 << 20),
            min_files: q.min_files.unwrap_or(1),
        };
        let all = all_twins(&results, idx, opts)?;
        Ok(page(&all, |g| g.reclaimable, q.offset, q.limit))
    })
    .await
}

#[derive(Deserialize)]
struct CompareQuery {
    a: i64,
    b: i64,
    /// Rows at most (differences first): 5000 by default, up to 200 000 for
    /// the whole tree.
    limit: Option<usize>,
}

async fn compare(State(s): State<AppState>, Query(q): Query<CompareQuery>) -> Response {
    query(s, move |idx| {
        report::compare(idx, q.a, q.b, q.limit.unwrap_or(5000).min(200_000))
    })
    .await
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
}

async fn search(State(s): State<AppState>, Query(q): Query<SearchQuery>) -> Response {
    query(s, move |idx| report::search(idx, &q.q, 200)).await
}

#[derive(Serialize)]
struct EmptyView {
    total: u64,
    items: Vec<report::EmptyDir>,
}

async fn empty(State(s): State<AppState>) -> Response {
    let results = s.results.clone();
    query(s, move |idx| {
        let r = empty_dirs(&results, idx)?;
        Ok(EmptyView {
            total: r.0,
            items: r.1.clone(),
        })
    })
    .await
}

/// Serves a picture that is in the index and reachable locally (previews).
async fn preview(
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Response {
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get()?;
        report::image_path(&idx, id)
    })
    .await;
    let Ok(Ok(Some(path))) = res else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // Served whole: large pictures only get thumbnails.
    if tokio::fs::metadata(&path)
        .await
        .is_ok_and(|m| m.len() > 50 << 20)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    match tokio::fs::read(&path).await {
        Ok(bytes) => {
            let mime = mime_guess::from_path(&path).first_or_octet_stream();
            (
                [
                    (header::CONTENT_TYPE, mime.to_string()),
                    (header::CACHE_CONTROL, "private, max-age=3600".to_string()),
                    // Never let a served SVG run scripts.
                    (
                        header::CONTENT_SECURITY_POLICY,
                        "default-src 'none'; style-src 'unsafe-inline'; sandbox".to_string(),
                    ),
                ],
                bytes,
            )
                .into_response()
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn inclusion_list(State(s): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    let results = s.results.clone();
    query(s, move |idx| {
        let opts = twins::TwinOptions {
            min_bytes: q.min_size.unwrap_or(1 << 20),
            min_files: q.min_files.unwrap_or(1),
        };
        let all = all_inclusions(&results, idx, opts)?;
        Ok(page(&all, |i| i.reclaimable, q.offset, q.limit))
    })
    .await
}

fn all_near(
    results: &results::Results,
    idx: &Index,
) -> Result<Arc<Vec<gemello_core::near::Near>>, IndexError> {
    results.get(idx, "near".into(), |idx| {
        gemello_core::near::find_near(idx, 1 << 20)
    })
}

/// Folders nearly the same as another.
async fn near_list(State(s): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    let results = s.results.clone();
    query(s, move |idx| {
        let min = q.min_size.unwrap_or(0);
        let all: Vec<_> = all_near(&results, idx)?
            .iter()
            .filter(|n| n.common_bytes >= min)
            .cloned()
            .collect();
        Ok(page(&all, |n| n.common_bytes, q.offset, q.limit))
    })
    .await
}

async fn dupe_list(State(s): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    query(s, move |idx| {
        dupes::duplicates_page(idx, q.min_size.unwrap_or(1), q.offset, q.limit.min(500))
    })
    .await
}

async fn static_handler(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    if let Some(file) = WebAssets::get(path) {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        return ([(header::CONTENT_TYPE, mime.as_ref())], file.data).into_response();
    }
    if path.starts_with("api/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    // SPA fallback: unknown routes are handled client-side.
    match WebAssets::get("index.html") {
        Some(index) => ([(header::CONTENT_TYPE, "text/html")], index.data).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            "Web UI not built: run `npm install && npm run build` in web/",
        )
            .into_response(),
    }
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/summary", get(summary))
        .route("/api/overview", get(overview))
        .route("/api/usage", get(usage))
        .route("/api/tree", get(tree))
        .route("/api/dirs", get(dirs))
        .route("/api/twins", get(twin_list))
        .route("/api/dupes", get(dupe_list))
        .route("/api/inclusions", get(inclusion_list))
        .route("/api/near", get(near_list))
        .route("/api/alike", get(library::alike))
        .route("/api/near/complete", post(ops::complete))
        .route("/api/compare", get(compare))
        .route("/api/search", get(search))
        .route("/api/empty", get(empty))
        .route("/api/preview/{id}", get(preview))
        .route("/api/file/{id}", get(files::file))
        .route("/api/reveal", post(reveal::reveal))
        .route("/api/ls", get(browse::list))
        .route("/api/entry/{id}", get(browse::entry))
        .route("/api/find", get(browse::find))
        .route(
            "/api/background",
            get(background::status).put(background::configure),
        )
        .route("/api/damaged", get(background::damaged))
        .route("/api/damaged/{id}/accept", post(background::accept))
        .route("/api/have", post(background::have))
        .route("/api/options", get(options).put(set_options))
        .route("/api/weekly", get(weekly::get).put(weekly::put))
        .route("/api/library", get(library::summary))
        .route("/api/library/shots", get(library::shots))
        .route("/api/library/places", get(library::places))
        .route("/api/library/burst/{id}", get(library::burst))
        .route("/api/library/songs", get(library::songs))
        .route("/api/library/music", get(library::music))
        .route("/api/library/artists", get(library::artists))
        .route("/api/library/albums", get(library::albums))
        .route("/api/library/tracks", get(library::tracks))
        .route("/api/updates", get(updates).put(set_updates))
        .route("/api/ops", get(ops::list).post(ops::add))
        .route("/api/ops/rename", post(ops::rename))
        .route("/api/ops/rename/preview", post(ops::rename_preview))
        .route("/api/ops/decide", post(ops::decide))
        .route("/api/ops/{id}/cancel", post(ops::cancel))
        .route("/api/ops/{id}/undo", post(ops::undo))
        .route("/api/rules", get(ops::rules).post(ops::save_rule))
        .route("/api/rules/{id}", axum::routing::delete(ops::delete_rule))
        .route("/api/rules/{id}/run", post(ops::run_rule))
        .route("/api/find/count", get(browse::count))
        .route("/api/searches", get(browse::saved).put(browse::set_saved))
        .route("/api/elsewhere/{id}", get(files::elsewhere))
        .route("/api/thumb/{id}", get(similar::thumb))
        .route("/api/peek/{id}", get(files::peek))
        .route("/api/tags", get(tags::list).post(tags::create))
        .route("/api/tags/of", post(tags::of))
        .route("/api/tags/folders", get(tags::folders))
        .route(
            "/api/tags/{id}",
            axum::routing::put(tags::update).delete(tags::delete),
        )
        .route("/api/deleted", get(tags::deleted))
        .route(
            "/api/deleted/{hash}",
            axum::routing::delete(tags::forget_deleted),
        )
        .route("/api/tags/{id}/apply", post(tags::apply))
        .route("/api/tags/{id}/items", get(tags::items))
        .route(
            "/api/tags/{id}/content/{hash}",
            axum::routing::delete(tags::untag_content),
        )
        .route("/api/similar", get(similar::list))
        .route("/api/similar/scan", post(similar::scan))
        .route("/api/system", get(system))
        .route("/api/system/request", post(system_request))
        .route("/api/config", get(config))
        .route("/api/plans", get(plans::list).post(plans::create))
        .route("/api/plans/{id}", get(plans::show).delete(plans::delete))
        .route("/api/plans/{id}/export", get(plans::export))
        .route("/api/plans/{id}/groups/{grp}", post(plans::edit_group))
        .route("/api/plans/{id}/keep", post(plans::keep))
        .route("/api/plans/{id}/{job}", post(plans::start_job))
        .route("/api/job", get(plans::job))
        .route(
            "/api/cart",
            get(cart::show)
                .post(cart::add)
                .put(cart::set_action)
                .delete(cart::clear),
        )
        .route("/api/cart/execute", post(cart::execute))
        .route("/api/cart/clean", post(cart::clean))
        .route("/api/cart/{grp}", axum::routing::delete(cart::remove))
        .route("/api/triage", post(triage::queue))
        .route("/api/big", get(triage::big))
        .route("/api/big/folders", get(triage::big_folders))
        .route("/api/triage/dismiss", post(triage::dismiss))
        .route("/api/triage/undismiss", post(triage::undismiss))
        .route("/api/roles", get(rules::list))
        .route("/api/watch", get(rules::watch))
        .route(
            "/api/recommendations",
            get(rules::recommendations).post(rules::add_recommendation),
        )
        .route("/api/suggestions/{id}/dismiss", post(rules::dismiss))
        .route(
            "/api/roles/{id}",
            axum::routing::put(rules::set).delete(rules::clear),
        )
        .route(
            "/api/settings/local",
            get(rules::locals).put(rules::set_local),
        )
        .route(
            "/api/settings",
            get(cart::get_settings).put(cart::put_settings),
        )
        .route("/api/folders", get(folders::list).post(folders::add))
        .route("/api/folders/rescan", post(folders::rescan))
        .route("/api/folders/{id}", axum::routing::delete(folders::remove))
        .route(
            "/api/volumes/{id}",
            axum::routing::delete(folders::forget_volume),
        )
        .route("/api/fs", get(folders::browse))
        .route(
            "/api/exclusions",
            get(folders::exclusions)
                .post(folders::exclude)
                .delete(folders::include),
        )
        .route("/api/exclusions/suggestions", get(exclusion_suggestions))
        .route("/api/disks", get(folders::disks))
        .route("/api/nodes", get(nodes::list).post(nodes::pair))
        .route("/api/sources", post(nodes::add_source))
        .route("/api/sources/{id}", axum::routing::put(nodes::allow_source))
        .route("/api/nodes/ask", post(nodes::ask))
        .route("/api/nodes/{id}", axum::routing::delete(nodes::remove))
        .route("/api/nodes/{id}/{action}", post(nodes::action))
        .route("/api/share", get(share::view).put(share::change))
        .route("/api/share/answer", post(share::answer))
        .route(
            "/api/share/machines/{id}",
            axum::routing::delete(share::unpair),
        )
        .route("/api/login", post(auth::login))
        .route("/api/logout", post(auth::logout))
        .fallback(static_handler)
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::guard,
        ))
        .with_state(state)
}

/// Runs the hub on the index at `index_path` until Ctrl-C or SIGTERM.
pub async fn serve(
    addr: SocketAddr,
    index_path: PathBuf,
    allow_actions: bool,
    qts_auth: Option<String>,
    watch: bool,
    any_user: bool,
    share: Option<ShareArgs>,
) -> anyhow::Result<()> {
    STARTED.get_or_init(std::time::Instant::now);
    let index = Index::open(&index_path)?;
    // Reachable from the network: require the access key.
    let auth = if addr.ip().is_loopback() {
        auth::Auth::open()
    } else {
        let data = index_path.parent().unwrap_or(std::path::Path::new("."));
        let (a, key) = auth::Auth::with_key_file(data)?;
        // Printed for the operator (QNAP: forwarded to the admin-only system log).
        println!("Gemello hub access key: {key}");
        match &qts_auth {
            Some(base) => {
                tracing::info!("QTS administrators are signed in through {base}");
                a.with_qts(base)
            }
            None => a,
        }
    };
    if let Some(a) = &share {
        share::first_time(&index, &index_path, a, allow_actions)?;
    }
    // Options are settings; the old flags only set them the first time.
    let (mut options, saved) = gemello_core::settings::hub_options(&index)?;
    if !saved {
        options.actions |= allow_actions;
        options.watch &= watch;
        gemello_core::settings::set(&index, gemello_core::settings::HUB, &options)?;
    } else if allow_actions || !watch {
        tracing::warn!(
            "--allow-actions and --no-watch are now settings (System page): flags ignored"
        );
    }
    let actions = Arc::new(std::sync::atomic::AtomicBool::new(options.actions));
    let (share, offered) = share::new(share, &index, &index_path, addr, actions.clone())?;
    let pool = pool::Pool::new(index_path.clone(), index);
    let autoscan = folders::start(&index_path, options.watch);
    let state = AppState {
        share: Arc::new(share),
        index: pool.clone(),
        results: results::Results::with_pool(pool),
        timelines: Default::default(),
        removing: Arc::default(),
        index_path: index_path.clone(),
        allow_actions: actions.clone(),
        reveal: addr.ip().is_loopback(),
        watching: options.watch,
        job: Arc::new(Mutex::new(None)),
        nodes: nodes::Activity::default(),
        similar: similar::Activity::default(),
        discovery: match gemello_proto::discovery::Browser::start() {
            Ok(b) => Some(Arc::new(b)),
            Err(e) => {
                tracing::warn!("no local network discovery: {e:#}");
                None
            }
        },
        background: background::start(&index_path, autoscan.clone()),
        ops: ops::start(index_path.clone(), actions.clone(), autoscan.clone()),
        autoscan,
        auth,
    };
    share::follow(state.clone(), offered);
    nodes::spawn_periodic_sync(state.clone());
    nodes::spawn_decisions(state.clone());
    if options.actions {
        tracing::warn!("actions enabled: files can be changed from the web UI");
    }
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(
        "Gemello hub listening on http://{} (index {})",
        listener.local_addr()?,
        index_path.display()
    );
    // Results computed once after a start too, so that the first visit after
    // a restart or an update does not wait for them.
    LAST_USE.store(now_secs(), std::sync::atomic::Ordering::Relaxed);
    let warmer = state.clone();
    tokio::spawn(async move {
        loop {
            let s = warmer.clone();
            let p = s.clone();
            if let Ok(Err(e)) = tokio::task::spawn_blocking(move || cart::purge_expired(&p)).await {
                tracing::debug!("expired quarantines not purged: {e}");
            }
            let u = s.clone();
            if let Ok(Err(e)) = tokio::task::spawn_blocking(move || note_usage(&u)).await {
                tracing::debug!("space used not noted: {e}");
            }
            if let Ok(Err(e)) = tokio::task::spawn_blocking(move || warm(&s)).await {
                tracing::debug!("results not precomputed: {e}");
            }
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        }
    });
    let owner = local::owner(addr, any_user);
    if owner.is_some() {
        tracing::info!("only this user's programs are answered (--any-user: everybody's)");
    }
    let app = router(state)
        .layer(axum::middleware::from_fn(auth::same_user))
        .layer(axum::Extension(auth::Owner(owner)))
        .into_make_service_with_connect_info::<auth::Ends>();
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
    tracing::info!("shutting down");
}
