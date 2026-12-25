//! Similar photos: background fingerprinting, groups, thumbnails.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use gemello_core::{report, similar};
use serde::{Deserialize, Serialize};

use crate::{AppState, BUSY};

/// Fingerprinting in progress (one at a time).
#[derive(Clone, Default)]
pub(crate) struct Activity(Arc<Mutex<Option<Arc<similar::Progress>>>>);

#[derive(Deserialize)]
pub(crate) struct SimilarQuery {
    distance: Option<u32>,
    limit: Option<usize>,
}

#[derive(Serialize)]
struct SimilarView {
    #[serde(flatten)]
    report: similar::SimilarReport,
    /// Fingerprinting: (done, total) while it runs.
    running: Option<(u64, u64)>,
}

pub(crate) async fn list(State(s): State<AppState>, Query(q): Query<SimilarQuery>) -> Response {
    let running = s.similar.0.lock().ok().and_then(|g| {
        g.as_ref().map(|p| {
            (
                p.done.load(Ordering::Relaxed),
                p.total.load(Ordering::Relaxed),
            )
        })
    });
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get()?;
        similar::groups(
            &idx,
            q.distance.unwrap_or(similar::DEFAULT_DISTANCE),
            q.limit.unwrap_or(200).min(2000),
        )
    })
    .await;
    match res {
        Ok(Ok(report)) => Json(SimilarView { report, running }).into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Fingerprints new pictures in the background. The index is only locked
/// to list the work and to save each batch, so the UI stays responsive.
pub(crate) async fn scan(State(s): State<AppState>) -> Response {
    let progress = Arc::new(similar::Progress::default());
    {
        let mut cur = s.similar.0.lock().unwrap_or_else(|e| e.into_inner());
        if cur.is_some() {
            return (StatusCode::CONFLICT, "already running").into_response();
        }
        *cur = Some(progress.clone());
    }
    let state = s.clone();
    std::thread::spawn(move || {
        BUSY.store(true, Ordering::SeqCst);
        let res = (|| -> Result<usize, gemello_core::index::IndexError> {
            let jobs = {
                let idx = state.index.get()?;
                similar::pending(&idx)?
            };
            progress.total.store(jobs.len() as u64, Ordering::Relaxed);
            for chunk in jobs.chunks(128) {
                let results = similar::fingerprint_all(chunk, &progress);
                let mut idx = state.index.get()?;
                similar::store(&mut idx, &results)?;
            }
            Ok(jobs.len())
        })();
        match res {
            Ok(n) => tracing::info!("{n} pictures fingerprinted"),
            Err(e) => tracing::warn!("fingerprinting failed: {e}"),
        }
        BUSY.store(false, Ordering::SeqCst);
        *state.similar.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    });
    StatusCode::ACCEPTED.into_response()
}

#[derive(Deserialize)]
pub(crate) struct ThumbQuery {
    /// `large`: 1600 pixels, to compare details (not cached).
    size: Option<String>,
}

/// A small JPEG of a picture, cached on disk next to the index; or a large
/// one, made on demand.
pub(crate) async fn thumb(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Query(q): Query<ThumbQuery>,
) -> Response {
    let large = q.size.as_deref() == Some("large");
    let cache_dir = s
        .index_path
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .join("thumbs");
    let res = tokio::task::spawn_blocking(move || -> Option<Vec<u8>> {
        let path = {
            let idx = s.index.get().ok()?;
            report::image_path(&idx, id).ok().flatten()?
        };
        let mtime = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        if large {
            return similar::thumbnail(&path, 1600);
        }
        let cached = cache_dir.join(format!("{id}-{mtime}.jpg"));
        if let Ok(bytes) = std::fs::read(&cached) {
            return Some(bytes);
        }
        let bytes = similar::thumbnail(&path, 320)?;
        if std::fs::create_dir_all(&cache_dir).is_ok() {
            let _ = std::fs::write(&cached, &bytes);
        }
        Some(bytes)
    })
    .await;
    match res {
        Ok(Some(bytes)) => (
            [
                (header::CONTENT_TYPE, "image/jpeg"),
                (header::CACHE_CONTROL, "private, max-age=86400"),
            ],
            bytes,
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}
