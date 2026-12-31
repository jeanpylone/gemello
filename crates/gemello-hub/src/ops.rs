//! File operations (rename, new folder, move, copy, undo) run one at a time
//! in the background, and the rules that queue them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use gemello_core::Index;
use gemello_core::ops::{self, NewOp, OpError, Progress, Rule};
use gemello_core::rename;
use serde::{Deserialize, Serialize};

use crate::{AppState, BUSY, HEAVY, SYNCING};

/// Rules to run now (one was saved).
static RULES_NOW: AtomicBool = AtomicBool::new(true);

/// The worker holds [`BUSY`] for one of its operations: a plan waits for it
/// (see `plans::launch`) instead of being refused.
pub(crate) static WORKING: AtomicBool = AtomicBool::new(false);
/// A plan waits for its turn: it goes before the next operation.
pub(crate) static PLAN_WAITS: AtomicBool = AtomicBool::new(false);

/// Starts the worker: operations (when actions are allowed) and rules.
pub(crate) fn start(
    index_path: std::path::PathBuf,
    allow_actions: Arc<std::sync::atomic::AtomicBool>,
    autoscan: Option<Arc<gemello_core::autoscan::AutoScan>>,
) -> Arc<Progress> {
    let progress = Arc::new(Progress::default());
    let p = progress.clone();
    let _ = std::thread::Builder::new()
        .name("operations".into())
        .spawn(move || {
            let mut rules_at: Option<Instant> = None;
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let Ok(mut idx) = Index::open(&index_path) else {
                    continue;
                };
                if RULES_NOW.swap(false, Ordering::SeqCst)
                    || rules_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(300))
                {
                    rules_at = Some(Instant::now());
                    match ops::run_rules(&idx, None) {
                        Ok(0) => {}
                        Ok(n) => tracing::info!("rules: {n} items"),
                        Err(e) => tracing::warn!("rules: {e}"),
                    }
                }
                if !allow_actions.load(Ordering::Relaxed) {
                    continue;
                }
                let mut ran = false;
                let remote = gemello_agent::client::RemoteHashers::new(&index_path)
                    .ok()
                    .flatten();
                loop {
                    // A plan or a photo analysis is at work, or a plan is
                    // next: look again later.
                    if PLAN_WAITS.load(Ordering::SeqCst) || BUSY.swap(true, Ordering::SeqCst) {
                        break;
                    }
                    WORKING.store(true, Ordering::SeqCst);
                    let r = ops::run_next(
                        &mut idx,
                        remote
                            .as_ref()
                            .map(|r| r as &dyn gemello_core::actions::RemoteActor),
                        &p,
                        &|f| {
                            SYNCING.fetch_add(1, Ordering::SeqCst);
                            {
                                let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
                                f();
                            }
                            SYNCING.fetch_sub(1, Ordering::SeqCst);
                        },
                    );
                    WORKING.store(false, Ordering::SeqCst);
                    BUSY.store(false, Ordering::SeqCst);
                    match r {
                        Ok(Some(_)) => ran = true,
                        Ok(None) => break,
                        Err(e) => {
                            tracing::warn!("operation: {e}");
                            break;
                        }
                    }
                }
                // Copies make duplicates: the analysis catches up.
                if ran && let Some(a) = &autoscan {
                    a.changed();
                }
            }
        });
    progress
}

fn bad(e: OpError) -> Response {
    match e {
        OpError::Invalid(m) => (StatusCode::BAD_REQUEST, m).into_response(),
        OpError::Index(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn blocking<T: Serialize + Send + 'static>(
    s: AppState,
    f: impl FnOnce(&Index) -> Result<T, OpError> + Send + 'static,
) -> Response {
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get().map_err(OpError::from)?;
        f(&idx)
    })
    .await;
    match res {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => bad(e),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Serialize)]
struct OpsView {
    ops: Vec<ops::Op>,
    /// The running one and the bytes it has copied.
    running: Option<(i64, u64)>,
    /// Operations can run (`--allow-actions`).
    actions: bool,
}

pub(crate) async fn list(State(s): State<AppState>) -> Response {
    let p = s.ops.clone();
    let actions = s.actions();
    blocking(s, move |idx| {
        let id = p.op.load(Ordering::Relaxed) as i64;
        Ok(OpsView {
            ops: ops::list(idx, 300)?,
            running: (id > 0).then(|| (id, p.bytes.load(Ordering::Relaxed))),
            actions,
        })
    })
    .await
}

fn refused() -> Response {
    (
        StatusCode::FORBIDDEN,
        "file operations are off: turn them on in System",
    )
        .into_response()
}

pub(crate) async fn add(State(s): State<AppState>, Json(op): Json<NewOp>) -> Response {
    if !s.actions() {
        return refused();
    }
    blocking(s, move |idx| ops::queue(idx, &op, None, false)).await
}

/// The names files would get, nothing changed.
pub(crate) async fn rename_preview(
    State(s): State<AppState>,
    Json(r): Json<rename::Request>,
) -> Response {
    blocking(s, move |idx| rename::preview(idx, &r)).await
}

pub(crate) async fn rename(State(s): State<AppState>, Json(r): Json<rename::Request>) -> Response {
    if !s.actions() {
        return refused();
    }
    blocking(s, move |idx| rename::queue(idx, &r)).await
}

#[derive(Deserialize)]
pub(crate) struct Complete {
    from: i64,
    into: i64,
}

/// Copies into a folder what only another one holds.
pub(crate) async fn complete(State(s): State<AppState>, Json(c): Json<Complete>) -> Response {
    if !s.actions() {
        return refused();
    }
    blocking(s, move |idx| {
        gemello_core::near::complete(idx, c.from, c.into)
    })
    .await
}

#[derive(Deserialize)]
pub(crate) struct Decision {
    ids: Vec<i64>,
    approve: bool,
}

pub(crate) async fn decide(State(s): State<AppState>, Json(d): Json<Decision>) -> Response {
    blocking(s, move |idx| Ok(ops::decide(idx, &d.ids, d.approve)?)).await
}

pub(crate) async fn cancel(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    if s.ops.op.load(Ordering::Relaxed) as i64 == id {
        s.ops.cancel.store(true, Ordering::SeqCst);
        return Json(true).into_response();
    }
    blocking(s, move |idx| Ok(ops::cancel(idx, id)?)).await
}

pub(crate) async fn undo(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    if !s.actions() {
        return refused();
    }
    blocking(s, move |idx| ops::undo(idx, id)).await
}

pub(crate) async fn rules(State(s): State<AppState>) -> Response {
    blocking(s, |idx| Ok(ops::rules(idx)?)).await
}

pub(crate) async fn save_rule(State(s): State<AppState>, Json(r): Json<Rule>) -> Response {
    let res = blocking(s, move |idx| ops::save_rule(idx, &r)).await;
    RULES_NOW.store(true, Ordering::SeqCst);
    res
}

pub(crate) async fn delete_rule(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    blocking(s, move |idx| Ok(ops::delete_rule(idx, id)?)).await
}

pub(crate) async fn run_rule(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    blocking(s, move |idx| Ok(ops::run_rules(idx, Some(id))?)).await
}
