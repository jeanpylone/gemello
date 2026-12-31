//! The media library: photos and videos by date, camera and place, music by
//! artist and album.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::{
    extract::{Path, Query, State},
    response::Response,
};
use gemello_core::library::{self, Filter, Timeline};
use gemello_core::{Index, index::IndexError, media};
use serde::Deserialize;

use crate::{AppState, query};

/// The timelines, read again when the analysis moves on. Files being read in
/// the background only add to them: then at most once a minute.
#[derive(Clone, Default)]
pub(crate) struct Timelines(Arc<Mutex<HashMap<bool, Kept>>>);

struct Kept {
    generation: u64,
    read: u64,
    at: Instant,
    timeline: Arc<Timeline>,
}

impl Timelines {
    fn get(&self, index: &Index, video: bool) -> Result<Arc<Timeline>, IndexError> {
        let generation = index.analysis_generation()?;
        let read = media::read_count(index, video)?;
        // Held while reading: two pages do not read it twice.
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(k) = kept.get(&video)
            && k.generation == generation
            && (k.read == read || k.at.elapsed() < Duration::from_secs(60))
        {
            return Ok(k.timeline.clone());
        }
        let timeline = Arc::new(library::timeline(index, video)?);
        kept.insert(
            video,
            Kept {
                generation,
                read,
                at: Instant::now(),
                timeline: timeline.clone(),
            },
        );
        Ok(timeline)
    }
}

pub(crate) async fn summary(State(s): State<AppState>) -> Response {
    query(s, media::summary).await
}

#[derive(Deserialize)]
pub(crate) struct ShotsQuery {
    #[serde(default)]
    video: bool,
    year: Option<i64>,
    camera: Option<String>,
    /// West, south, east, north.
    area: Option<String>,
    #[serde(default)]
    small: bool,
    /// The last one shown: its date and entry.
    after: Option<String>,
    limit: Option<usize>,
    /// Map: the size of a square (degrees).
    cell: Option<f64>,
}

impl ShotsQuery {
    fn filter(&self) -> Filter {
        let area: Option<Vec<f64>> = self
            .area
            .as_ref()
            .and_then(|a| a.split(',').map(|x| x.parse().ok()).collect());
        Filter {
            year: self.year,
            camera: self.camera.clone(),
            area: area.and_then(|a| a.try_into().ok()),
            small: self.small,
        }
    }
}

pub(crate) async fn shots(State(s): State<AppState>, Query(q): Query<ShotsQuery>) -> Response {
    let timelines = s.timelines.clone();
    query(s, move |idx| {
        let after = q
            .after
            .as_ref()
            .and_then(|a| a.split_once(','))
            .and_then(|(w, i)| Some((w.parse().ok()?, i.parse().ok()?)));
        timelines.get(idx, q.video)?.page(
            idx,
            &q.filter(),
            after,
            q.limit.unwrap_or(300).clamp(1, 2000),
        )
    })
    .await
}

pub(crate) async fn places(State(s): State<AppState>, Query(q): Query<ShotsQuery>) -> Response {
    let timelines = s.timelines.clone();
    query(s, move |idx| {
        Ok(timelines
            .get(idx, q.video)?
            .places(&q.filter(), q.cell.unwrap_or(5.0)))
    })
    .await
}

pub(crate) async fn burst(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    let timelines = s.timelines.clone();
    query(s, move |idx| timelines.get(idx, false)?.burst(idx, id)).await
}

#[derive(serde::Serialize)]
struct Songs {
    total: usize,
    /// Freed by keeping only the best version of each.
    bytes: u64,
    songs: Vec<serde_json::Value>,
}

/// Songs present in several versions, those that free the most first.
pub(crate) async fn songs(State(s): State<AppState>, Query(q): Query<ShotsQuery>) -> Response {
    let results = s.results.clone();
    query(s, move |idx| {
        let all = results.get(idx, "library/songs".into(), library::songs)?;
        Ok(Songs {
            total: all.len(),
            bytes: all.iter().map(|s| s.bytes).sum(),
            songs: all
                .iter()
                .take(q.limit.unwrap_or(100).clamp(1, 5000))
                .filter_map(|s| serde_json::to_value(s).ok())
                .collect(),
        })
    })
    .await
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
