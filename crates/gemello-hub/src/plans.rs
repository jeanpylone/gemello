//! Plan endpoints. Jobs (execute, undo, purge) run in a background thread
//! with their own index connection, so the UI stays responsive.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use gemello_core::actions::{self, ActionError, JobProgress, JobReport};
use gemello_core::plan::{self, EditError, PlanOptions};
use gemello_core::{Index, util::now_secs};
use serde::{Deserialize, Serialize};

use crate::ops::{PLAN_WAITS, WORKING};
use crate::{AppState, BUSY, query};

pub struct Job {
    kind: String,
    plan_id: i64,
    started: i64,
    finished: Option<i64>,
    /// Waits for the operation under way.
    waiting: bool,
    progress: Arc<JobProgress>,
    report: Option<JobReport>,
    error: Option<String>,
}

#[derive(Serialize)]
pub struct JobView {
    kind: String,
    plan_id: i64,
    started: i64,
    finished: Option<i64>,
    waiting: bool,
    total: u64,
    done: u64,
    current: String,
    report: Option<JobReport>,
    error: Option<String>,
}

pub(crate) fn edit_error(e: EditError) -> Response {
    let code = match e {
        EditError::NotFound => StatusCode::NOT_FOUND,
        EditError::NotDraft => StatusCode::CONFLICT,
        EditError::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
        EditError::Index(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (code, e.to_string()).into_response()
}

pub(crate) async fn edit<F>(s: AppState, f: F) -> Response
where
    F: FnOnce(&Index) -> Result<(), EditError> + Send + 'static,
{
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get()?;
        f(&idx)
    })
    .await;
    match res {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => edit_error(e),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub async fn list(State(s): State<AppState>) -> Response {
    query(s, plan::list).await
}

#[derive(Serialize)]
struct Created {
    id: i64,
}

pub async fn create(State(s): State<AppState>, Json(opts): Json<PlanOptions>) -> Response {
    if BUSY.load(Ordering::SeqCst) {
        return (StatusCode::CONFLICT, "a job is running").into_response();
    }
    let res = tokio::task::spawn_blocking(move || {
        let mut idx = s.index.get()?;
        plan::create(&mut idx, &opts)
    })
    .await;
    match res {
        Ok(Ok(id)) => (StatusCode::CREATED, Json(Created { id })).into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub struct ShowQuery {
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_limit")]
    limit: usize,
}
fn default_limit() -> usize {
    50
}

#[derive(Serialize)]
struct PlanView {
    summary: plan::PlanSummary,
    total_groups: usize,
    groups: Vec<plan::PlanGroup>,
}

pub async fn show(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Query(q): Query<ShowQuery>,
) -> Response {
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get()?;
        let Some(summary) = plan::summary(&idx, id)? else {
            return Ok(None);
        };
        let all = plan::groups(&idx, id)?;
        Ok::<_, gemello_core::index::IndexError>(Some(PlanView {
            summary,
            total_groups: all.len(),
            groups: all
                .into_iter()
                .skip(q.offset)
                .take(q.limit.min(500))
                .collect(),
        }))
    })
    .await;
    match res {
        Ok(Ok(Some(v))) => Json(v).into_response(),
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub struct ExportQuery {
    #[serde(default)]
    format: String,
}

/// Every item of a plan, to keep or to open in a spreadsheet.
pub async fn export(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Query(q): Query<ExportQuery>,
) -> Response {
    let json = q.format == "json";
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get()?;
        let Some(summary) = plan::summary(&idx, id)? else {
            return Ok(None);
        };
        let groups = plan::groups(&idx, id)?;
        Ok::<_, gemello_core::index::IndexError>(Some(if json {
            serde_json::to_string_pretty(&PlanView {
                total_groups: groups.len(),
                summary,
                groups,
            })
            .unwrap_or_default()
        } else {
            plan::csv(&groups)
        }))
    })
    .await;
    let (kind, ext) = if json {
        ("application/json", "json")
    } else {
        ("text/csv; charset=utf-8", "csv")
    };
    match res {
        Ok(Ok(Some(body))) => (
            [
                (header::CONTENT_TYPE, kind.to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"gemello-plan-{id}.{ext}\""),
                ),
            ],
            body,
        )
            .into_response(),
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub async fn delete(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    if starting(&s, id) {
        return started();
    }
    edit(s, move |idx| plan::delete(idx, id)).await
}

/// The plan is being run, or about to be: no longer to be changed.
fn starting(s: &AppState, id: i64) -> bool {
    let job = s.job.lock().unwrap_or_else(|e| e.into_inner());
    job.as_ref()
        .is_some_and(|j| j.plan_id == id && j.finished.is_none())
}
fn started() -> Response {
    (StatusCode::CONFLICT, "this plan is about to run").into_response()
}

#[derive(Deserialize)]
pub struct GroupEdit {
    excluded: bool,
}

pub async fn edit_group(
    State(s): State<AppState>,
    Path((id, grp)): Path<(i64, i64)>,
    Json(e): Json<GroupEdit>,
) -> Response {
    if starting(&s, id) {
        return started();
    }
    edit(s, move |idx| plan::set_excluded(idx, id, grp, e.excluded)).await
}

#[derive(Deserialize)]
pub struct Keep {
    item_id: i64,
}

pub async fn keep(State(s): State<AppState>, Path(id): Path<i64>, Json(k): Json<Keep>) -> Response {
    if starting(&s, id) {
        return started();
    }
    edit(s, move |idx| plan::set_keeper(idx, id, k.item_id)).await
}

/// `POST /api/plans/{id}/{execute|undo|purge}`.
pub async fn start_job(
    State(s): State<AppState>,
    Path((id, kind)): Path<(i64, String)>,
) -> Response {
    launch(&s, id, kind)
}

/// Starts a job on a plan in the background (202), or says why not.
pub(crate) fn launch(s: &AppState, id: i64, kind: String) -> Response {
    if !matches!(kind.as_str(), "execute" | "undo" | "purge") {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !s.actions() {
        return (
            StatusCode::FORBIDDEN,
            "actions are disabled: turn them on in System",
        )
            .into_response();
    }
    // Check the plan's state now rather than failing in the background.
    let status = s.index.get().and_then(|idx| plan::status(&idx, id));
    match status {
        Ok(Some(st)) if actions::job_allowed(&kind, &st) => {}
        Ok(Some(st)) => {
            return (
                StatusCode::CONFLICT,
                format!("cannot {kind} a plan that is {st}"),
            )
                .into_response();
        }
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
    let mut slot = s.job.lock().unwrap_or_else(|e| e.into_inner());
    let busy = || (StatusCode::CONFLICT, "another job is running").into_response();
    if slot.as_ref().is_some_and(|j| j.finished.is_none()) {
        return busy();
    }
    // One thing at a time: after the operation under way, before the next.
    let waiting = BUSY.swap(true, Ordering::SeqCst);
    if waiting {
        if !WORKING.load(Ordering::SeqCst) {
            return busy();
        }
        // What was confirmed is what runs: later additions go to a new cart.
        if kind == "execute"
            && let Err(e) = s.index.get().and_then(|idx| plan::close_cart(&idx, id))
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
        }
        PLAN_WAITS.store(true, Ordering::SeqCst);
    }
    let progress = Arc::new(JobProgress::default());
    *slot = Some(Job {
        kind: kind.clone(),
        plan_id: id,
        started: now_secs(),
        finished: None,
        waiting,
        progress: progress.clone(),
        report: None,
        error: None,
    });
    drop(slot);
    let (path, job) = (s.index_path.clone(), s.job.clone());
    std::thread::spawn(move || {
        if waiting {
            while BUSY.swap(true, Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            PLAN_WAITS.store(false, Ordering::SeqCst);
            if let Some(j) = job.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                j.waiting = false;
            }
        }
        let result: Result<JobReport, String> = Index::open(&path)
            .map_err(|e| e.to_string())
            .and_then(|mut idx| {
                // Files on other machines go to their agents.
                let remote = gemello_agent::client::RemoteHashers::new(&path)
                    .ok()
                    .flatten();
                let rm = remote.as_ref().map(|r| r as &dyn actions::RemoteActor);
                let r = match kind.as_str() {
                    "execute" => actions::execute_with(&mut idx, id, &progress, rm),
                    "undo" => actions::undo_with(&mut idx, id, &progress, rm),
                    _ => actions::purge_with(&mut idx, id, &progress, rm),
                };
                let r = r.map_err(|e: ActionError| e.to_string())?;
                if !r.remote_touched.is_empty() {
                    progress_note(&progress, "rescanning other machines");
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|e| e.to_string())?;
                    if let Err(e) = rt.block_on(gemello_agent::client::refresh_remote(
                        &path,
                        &r.remote_touched,
                    )) {
                        tracing::warn!("refreshing remote nodes: {e:#}");
                    }
                }
                Ok(r)
            });
        if let Some(j) = job.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            j.finished = Some(now_secs());
            match result {
                Ok(r) => j.report = Some(r),
                Err(e) => j.error = Some(e),
            }
        }
        BUSY.store(false, Ordering::SeqCst);
    });
    StatusCode::ACCEPTED.into_response()
}

fn progress_note(p: &JobProgress, what: &str) {
    if let Ok(mut c) = p.current.lock() {
        *c = what.to_string();
    }
}

pub async fn job(State(s): State<AppState>) -> Response {
    let guard = s.job.lock().unwrap_or_else(|e| e.into_inner());
    let view = guard.as_ref().map(|j| JobView {
        kind: j.kind.clone(),
        plan_id: j.plan_id,
        started: j.started,
        finished: j.finished,
        waiting: j.waiting,
        total: j.progress.total.load(Ordering::Relaxed),
        done: j.progress.done.load(Ordering::Relaxed),
        current: j
            .progress
            .current
            .lock()
            .map(|c| c.clone())
            .unwrap_or_default(),
        report: j.report.clone(),
        error: j.error.clone(),
    });
    Json(view).into_response()
}
