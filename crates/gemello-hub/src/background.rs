//! Every file fingerprinted and checked in the background; damaged files;
//! "do I have it already?".

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::{
    Json,
    extract::{Path, State},
    response::{IntoResponse, Response},
};
use gemello_core::background::{self, Config, Worker};
use gemello_core::have;
use serde::Serialize;

use crate::{AppState, BUSY, HEAVY, SYNCING};

/// Starts the worker; it reads only while nothing else works on the index.
pub(crate) fn start(
    index_path: &std::path::Path,
    autoscan: Option<Arc<gemello_core::autoscan::AutoScan>>,
) -> Arc<Worker> {
    Arc::new(Worker::start(
        index_path.to_path_buf(),
        Box::new(move || {
            !BUSY.load(Ordering::SeqCst)
                && SYNCING.load(Ordering::SeqCst) == 0
                && HEAVY.try_lock().is_ok()
                && autoscan.as_ref().is_none_or(|a| {
                    let s = a.status();
                    !s.analysing && s.activity.is_none()
                })
        }),
    ))
}

#[derive(Serialize)]
struct View {
    #[serde(flatten)]
    progress: background::Progress,
    live: background::Live,
}

pub(crate) async fn status(State(s): State<AppState>) -> Response {
    let live = s.background.live();
    crate::query(s, move |idx| {
        Ok(View {
            progress: background::progress(idx)?,
            live,
        })
    })
    .await
}

pub(crate) async fn configure(State(s): State<AppState>, Json(c): Json<Config>) -> Response {
    crate::query(s, move |idx| {
        let c = Config {
            verify_days: c.verify_days.min(3650),
            mib_per_s: c.mib_per_s.min(10_000),
            ..c
        };
        background::set_config(idx, &c)?;
        Ok(c)
    })
    .await
}

pub(crate) async fn damaged(State(s): State<AppState>) -> Response {
    crate::query(s, background::damaged).await
}

pub(crate) async fn accept(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    // On another machine: it must know too, or it would report it again.
    let at = s.clone();
    let there = tokio::task::spawn_blocking(move || {
        let idx = at.index.get()?;
        Ok::<_, gemello_core::index::IndexError>((
            gemello_core::report::remote_file(&idx, id)?,
            background::found(&idx, id)?,
        ))
    })
    .await;
    if let Ok(Ok((Some(f), Some(found)))) = there {
        let told =
            gemello_agent::client::accept_damage(&s.index_path, f.volume_id, f.remote_id, found);
        if let Err(e) = told.await {
            return (axum::http::StatusCode::BAD_GATEWAY, format!("{e:#}")).into_response();
        }
    }
    crate::query(s, move |idx| background::accept(idx, id)).await
}

pub(crate) async fn have(State(s): State<AppState>, Json(asks): Json<Vec<have::Ask>>) -> Response {
    crate::query(s, move |idx| have::check(idx, &asks)).await
}
