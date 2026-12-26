//! Tags: list, create, rename, delete; put on or take off files and
//! folders; what a tag is on.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use gemello_core::tags::{self, TagError};
use serde::Deserialize;

use crate::{AppState, query};

fn answer<T: serde::Serialize>(
    res: Result<Result<T, TagError>, tokio::task::JoinError>,
) -> Response {
    match res {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(TagError::Invalid(m))) => (StatusCode::BAD_REQUEST, m).into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub async fn list(State(s): State<AppState>) -> Response {
    query(s, tags::list).await
}

/// Every folder's own tags, as [folder, tag] pairs (Explore shows them).
pub async fn folders(State(s): State<AppState>) -> Response {
    query(s, tags::folder_tags).await
}

#[derive(Deserialize)]
pub struct TagBody {
    name: String,
    color: Option<String>,
}

pub async fn create(State(s): State<AppState>, Json(v): Json<TagBody>) -> Response {
    answer(
        tokio::task::spawn_blocking(move || {
            let idx = s.index.get().map_err(TagError::from)?;
            tags::create(&idx, &v.name, v.color.as_deref())
                .map(|id| serde_json::json!({ "id": id }))
        })
        .await,
    )
}

pub async fn update(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Json(v): Json<TagBody>,
) -> Response {
    answer(
        tokio::task::spawn_blocking(move || {
            let idx = s.index.get().map_err(TagError::from)?;
            tags::update(&idx, id, &v.name, v.color.as_deref())
        })
        .await,
    )
}

pub async fn delete(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    answer(
        tokio::task::spawn_blocking(move || {
            let idx = s.index.get().map_err(TagError::from)?;
            tags::delete(&idx, id)
        })
        .await,
    )
}

#[derive(Deserialize)]
pub struct Apply {
    entries: Vec<i64>,
    on: bool,
}

/// Puts a tag on (or takes it off) files and folders. Files never hashed
/// are hashed now, by their agent when they are on another machine.
pub async fn apply(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Json(v): Json<Apply>,
) -> Response {
    if v.entries.len() > 100_000 {
        return (StatusCode::BAD_REQUEST, "too many entries").into_response();
    }
    answer(
        tokio::task::spawn_blocking(move || {
            // On a thread of its own: the agents' client runs its own
            // runtime, which cannot start inside this one.
            std::thread::scope(|t| {
                t.spawn(|| {
                    let idx = s.index.get().map_err(TagError::from)?;
                    let agents = gemello_agent::client::RemoteHashers::new(&s.index_path)
                        .ok()
                        .flatten();
                    tags::apply(
                        &idx,
                        &v.entries,
                        id,
                        v.on,
                        agents
                            .as_ref()
                            .map(|a| a as &dyn gemello_core::dupes::RemoteHasher),
                    )
                })
                .join()
                .unwrap_or_else(|_| Err(TagError::Invalid("tagging failed".into())))
            })
        })
        .await,
    )
}

#[derive(Deserialize)]
pub struct Entries {
    entries: Vec<i64>,
}

/// The tags of some files and folders (their own and inherited).
pub async fn of(State(s): State<AppState>, Json(v): Json<Entries>) -> Response {
    if v.entries.len() > 10_000 {
        return (StatusCode::BAD_REQUEST, "too many entries").into_response();
    }
    query(s, move |idx| {
        let m = tags::of(idx, &v.entries)?;
        Ok(m.into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect::<HashMap<_, _>>())
    })
    .await
}

#[derive(Deserialize)]
pub struct Limit {
    limit: Option<usize>,
}

pub async fn items(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Query(q): Query<Limit>,
) -> Response {
    let limit = q.limit.unwrap_or(200).min(5000);
    query(s, move |idx| tags::tagged(idx, id, limit)).await
}

/// Takes a tag off a content no copy of which is indexed any more.
pub async fn untag_content(
    State(s): State<AppState>,
    Path((id, hash)): Path<(i64, String)>,
) -> Response {
    answer(
        tokio::task::spawn_blocking(move || {
            let idx = s.index.get().map_err(TagError::from)?;
            tags::untag_content(&idx, id, &hash)
        })
        .await,
    )
}

/// Contents deleted on purpose: what is remembered, copies found again.
pub async fn deleted(State(s): State<AppState>, Query(q): Query<Limit>) -> Response {
    let limit = q.limit.unwrap_or(500).clamp(1, 5000);
    query(s, move |idx| gemello_core::deleted::view(idx, limit)).await
}

/// Forgets a deleted content: it is no longer pointed out.
pub async fn forget_deleted(State(s): State<AppState>, Path(hash): Path<String>) -> Response {
    query(s, move |idx| gemello_core::deleted::forget(idx, &hash)).await
}
