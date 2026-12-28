//! The media library: photos and videos by date, music by artist and album.

use axum::{
    extract::{Query, State},
    response::Response,
};
use gemello_core::media;
use serde::Deserialize;

use crate::{AppState, query};

pub(crate) async fn summary(State(s): State<AppState>) -> Response {
    query(s, media::summary).await
}

#[derive(Deserialize)]
pub(crate) struct ShotsQuery {
    /// Seconds: items taken strictly before.
    before: Option<i64>,
    limit: Option<usize>,
}

pub(crate) async fn photos(State(s): State<AppState>, Query(q): Query<ShotsQuery>) -> Response {
    let limit = q.limit.unwrap_or(300).min(2000);
    query(s, move |idx| media::shots(idx, false, q.before, limit)).await
}

pub(crate) async fn videos(State(s): State<AppState>, Query(q): Query<ShotsQuery>) -> Response {
    let limit = q.limit.unwrap_or(300).min(2000);
    query(s, move |idx| media::shots(idx, true, q.before, limit)).await
}

pub(crate) async fn artists(State(s): State<AppState>) -> Response {
    query(s, media::artists).await
}

#[derive(Deserialize)]
pub(crate) struct MusicQuery {
    /// Absent: songs with no artist (or no album).
    artist: Option<String>,
    album: Option<String>,
}

pub(crate) async fn albums(State(s): State<AppState>, Query(q): Query<MusicQuery>) -> Response {
    query(s, move |idx| media::albums(idx, q.artist.as_deref())).await
}

pub(crate) async fn tracks(State(s): State<AppState>, Query(q): Query<MusicQuery>) -> Response {
    query(s, move |idx| {
        media::tracks(idx, q.artist.as_deref(), q.album.as_deref())
    })
    .await
}
