//! Similar photos: background fingerprinting, groups, thumbnails.

use std::sync::atomic::{AtomicBool, Ordering};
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

/// Pictures are being fingerprinted: not the time to install an update.
pub(crate) static RUNNING: AtomicBool = AtomicBool::new(false);

/// Holds [`BUSY`]: a plan or an operation under way goes first, and can come
/// between two batches (an agent may have hours of pictures to read).
struct Turn;

impl Turn {
    fn take() -> Self {
        while BUSY.swap(true, Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        Turn
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

fn fingerprint(
    state: &AppState,
    progress: &similar::Progress,
) -> Result<usize, gemello_core::index::IndexError> {
    // Pictures of other machines: fingerprinted by their agent.
    let remote = gemello_agent::client::RemoteHashers::new(&state.index_path)
        .map_err(|e| tracing::warn!("agents: {e:#}"))
        .ok()
        .flatten();
    let (mut read, mut failed) = (0, 0);
    // Machines that did not answer for some: not asked a second time.
    let mut silent = std::collections::HashSet::new();
    // Each contents once, on this machine when it is here; then the copies
    // of what could not be read.
    for first in [true, false] {
        let (mut jobs, mut remote_jobs) = {
            let _turn = Turn::take();
            let idx = state.index.get()?;
            (similar::pending(&idx)?, similar::pending_remote(&idx)?)
        };
        if first {
            similar::unique(&mut jobs, &mut remote_jobs);
        }
        if remote.is_none() {
            remote_jobs.clear();
        }
        remote_jobs.retain(|j| !silent.contains(&j.volume_id));
        progress
            .total
            .fetch_add((jobs.len() + remote_jobs.len()) as u64, Ordering::Relaxed);
        for chunk in jobs.chunks(128) {
            let _turn = Turn::take();
            let results = similar::fingerprint_all(chunk, progress);
            let mut idx = state.index.get()?;
            similar::store(&mut idx, &results)?;
            read += results.len();
        }
        if let Some(r) = &remote {
            remote_jobs.sort_by_key(|j| j.volume_id);
            for chunk in remote_jobs.chunk_by(|a, b| a.volume_id == b.volume_id) {
                for chunk in chunk.chunks(100) {
                    let (results, f) = similar::fingerprint_remote(chunk, r, progress);
                    if f > 0 {
                        silent.insert(chunk[0].volume_id);
                    }
                    failed += f;
                    read += results.len();
                    let _turn = Turn::take();
                    let mut idx = state.index.get()?;
                    similar::store(&mut idx, &results)?;
                }
            }
        }
    }
    similar::share(&*state.index.get()?)?;
    if failed > 0 {
        tracing::info!(
            "{failed} pictures of other machines not fingerprinted (agent unreachable, older than 0.1.12, or files changed)"
        );
    }
    Ok(read)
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
        RUNNING.store(true, Ordering::SeqCst);
        let res = fingerprint(&state, &progress);
        match res {
            Ok(n) => tracing::info!("{n} pictures fingerprinted"),
            Err(e) => tracing::warn!("fingerprinting failed: {e}"),
        }
        RUNNING.store(false, Ordering::SeqCst);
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
        let (path, media, remote) = {
            let idx = s.index.get().ok()?;
            let picture = report::picture_path(&idx, id).ok().flatten();
            let media = picture
                .is_none()
                .then(|| report::media_path(&idx, id).ok().flatten())
                .flatten();
            (
                picture,
                media,
                similar::remote_picture(&idx, id).ok().flatten(),
            )
        };
        // A video's frame or a sound's cover, else a picture.
        let make = |path: &std::path::Path, max: u32, media: bool| {
            if media {
                similar::media_frame(path, max)
            } else {
                similar::thumbnail(path, max)
            }
        };
        let is_media = media.is_some();
        let path = path.or(media);
        let Some(path) = path else {
            // On another machine: made by its agent.
            let (volume, remote_id, mtime) = remote?;
            let cached = cache_dir.join(format!("{id}-r{mtime}.jpg"));
            if !large && let Ok(bytes) = std::fs::read(&cached) {
                return Some(bytes);
            }
            let agents = gemello_agent::client::RemoteHashers::new(&s.index_path).ok()??;
            let bytes = std::thread::scope(|t| {
                t.spawn(|| {
                    use gemello_core::similar::RemotePictures;
                    agents
                        .pictures(volume, &[remote_id], if large { 1600 } else { 320 })
                        .ok()?
                        .pop()?
                        .thumbnail
                })
                .join()
                .ok()
                .flatten()
            })?;
            if !large && std::fs::create_dir_all(&cache_dir).is_ok() {
                let _ = std::fs::write(&cached, &bytes);
            }
            return Some(bytes);
        };
        let mtime = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        if large {
            return make(&path, 1600, is_media);
        }
        let cached = cache_dir.join(format!("{id}-{mtime}.jpg"));
        if let Ok(bytes) = std::fs::read(&cached) {
            return Some(bytes);
        }
        let bytes = make(&path, 320, is_media)?;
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
