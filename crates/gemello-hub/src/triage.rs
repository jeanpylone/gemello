//! The triage queue (`/api/triage`).

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use gemello_core::plan::EditError;
use gemello_core::similar;
use gemello_core::triage::{self, QueueOptions, Which};
use serde::Deserialize;

use crate::AppState;
use crate::plans::edit_error;

#[derive(Deserialize)]
pub struct QueueRequest {
    #[serde(default)]
    which: Option<String>,
    #[serde(default)]
    min_size: Option<u64>,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    skip: Vec<String>,
    #[serde(default)]
    system: bool,
    /// Big files: video, archive, image, audio or other.
    file_kind: Option<String>,
    /// Big files: not modified for this many days.
    older_days: Option<i64>,
}

/// The next items of the queue (POST: the ids put off for later can be
/// many).
pub async fn queue(State(s): State<AppState>, Json(v): Json<QueueRequest>) -> Response {
    let results = s.results.clone();
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get().map_err(EditError::from)?;
        let which = match v.which.as_deref() {
            Some("folders") => Which::Folders,
            Some("files") => Which::Files,
            Some("photos") => Which::Photos,
            Some("deleted") => Which::Deleted,
            Some("big") => Which::Big,
            _ => Which::All,
        };
        let twins = crate::rules::twins(&results, &idx)?;
        let photos = if which == Which::Photos {
            // Fingerprints are computed apart from the analysis: their state
            // is part of the key, so new groups show up at once.
            let state = similar::state(&idx)?;
            results.get(&idx, format!("triage_photos:{state}"), |i| {
                similar::groups(i, similar::DEFAULT_DISTANCE, 5000).map(|r| r.groups)
            })?
        } else {
            Default::default()
        };
        let opts = QueueOptions {
            which,
            min_size: v.min_size.unwrap_or(1 << 20),
            limit: v.limit.unwrap_or(20).clamp(1, 100),
            skip: v.skip.into_iter().collect(),
            system: v.system,
            file_kind: v.file_kind,
            older_than: v
                .older_days
                .filter(|d| *d > 0)
                .map(|d| gemello_core::util::now_secs() - d * 86_400),
        };
        triage::queue(&idx, &twins, &photos, &opts)
    })
    .await;
    match res {
        Ok(Ok(q)) => Json(q).into_response(),
        Ok(Err(e)) => edit_error(e),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub struct Key {
    id: String,
}

/// "Not a duplicate" (`undo`: changed one's mind).
pub async fn dismiss(State(s): State<AppState>, Json(v): Json<Key>) -> Response {
    set(s, v.id, true).await
}

pub async fn undismiss(State(s): State<AppState>, Json(v): Json<Key>) -> Response {
    set(s, v.id, false).await
}

async fn set(s: AppState, id: String, on: bool) -> Response {
    let all = !on && id == "*";
    if !(all || id.starts_with("files:") || id.starts_with("folders:")) {
        return (StatusCode::BAD_REQUEST, "unknown group").into_response();
    }
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get()?;
        if on {
            triage::dismiss(&idx, &id)
        } else {
            triage::undismiss(&idx, &id)
        }
    })
    .await;
    match res {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub struct BigRequest {
    min_size: Option<u64>,
    file_kind: Option<String>,
    older_days: Option<i64>,
    #[serde(default)]
    system: bool,
    sort: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}

/// Big files as a list (`/api/big`): one row per content, biggest first.
pub async fn big(
    State(s): State<AppState>,
    axum::extract::Query(v): axum::extract::Query<BigRequest>,
) -> Response {
    use gemello_core::big::{self, BigOptions, Sort};
    let o = BigOptions {
        min_size: v.min_size.unwrap_or(100 << 20),
        file_kind: v.file_kind.filter(|k| !k.is_empty()),
        older_than: v
            .older_days
            .filter(|d| *d > 0)
            .map(|d| gemello_core::util::now_secs() - d * 86_400),
        system: v.system,
        sort: if v.sort.as_deref() == Some("oldest") {
            Sort::Oldest
        } else {
            Sort::Size
        },
        offset: v.offset.unwrap_or(0),
        limit: v.limit.unwrap_or(100).clamp(1, 500),
    };
    crate::query(s, move |idx| big::list(idx, &o)).await
}
