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
    routing::get,
};
use gemello_core::{Index, dupes, index::IndexError, report, twins};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};

/// Default address of the hub: loopback only until authentication exists.
pub const DEFAULT_BIND: &str = "127.0.0.1:7460";

/// Compiled web UI (`web/build`). Missing in a fresh checkout until
/// `npm run build` has been run in `web/`; the API still works without it.
#[derive(RustEmbed)]
#[folder = "../../web/build"]
#[allow_missing = true]
struct WebAssets;

#[derive(Clone)]
struct AppState {
    index: Arc<Mutex<Index>>,
}

/// Runs `f` on the index in a blocking thread and serialises its result.
async fn query<T, F>(state: AppState, f: F) -> Response
where
    T: Serialize + Send + 'static,
    F: FnOnce(&Index) -> Result<T, IndexError> + Send + 'static,
{
    let res = tokio::task::spawn_blocking(move || {
        let idx = state.index.lock().unwrap_or_else(|e| e.into_inner());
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
}

async fn health() -> Json<Health> {
    Json(Health {
        status: "ok",
        version: gemello_core::VERSION,
    })
}

async fn summary(State(s): State<AppState>) -> Response {
    query(s, report::summary).await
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

fn page<T>(all: Vec<T>, reclaimable: impl Fn(&T) -> u64, offset: usize, limit: usize) -> Page<T> {
    let total = all.len();
    let sum = all.iter().map(&reclaimable).sum();
    Page {
        total,
        reclaimable: sum,
        items: all.into_iter().skip(offset).take(limit.min(500)).collect(),
    }
}

async fn twin_list(State(s): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    query(s, move |idx| {
        let opts = twins::TwinOptions {
            min_bytes: q.min_size.unwrap_or(1 << 20),
            min_files: q.min_files.unwrap_or(1),
        };
        let all = twins::find_twins(idx, &opts)?;
        Ok(page(all, |g| g.reclaimable, q.offset, q.limit))
    })
    .await
}

async fn dupe_list(State(s): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    query(s, move |idx| {
        let all = dupes::find_duplicates(idx, q.min_size.unwrap_or(1))?;
        Ok(page(all, |g| g.reclaimable, q.offset, q.limit))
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
        .route("/api/tree", get(tree))
        .route("/api/twins", get(twin_list))
        .route("/api/dupes", get(dupe_list))
        .fallback(static_handler)
        .with_state(state)
}

/// Runs the hub on the index at `index_path` until Ctrl-C.
pub async fn serve(addr: SocketAddr, index_path: PathBuf) -> anyhow::Result<()> {
    let index = Index::open(&index_path)?;
    let state = AppState {
        index: Arc::new(Mutex::new(index)),
    };
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(
        "Gemello hub listening on http://{} (index {})",
        listener.local_addr()?,
        index_path.display()
    );
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
