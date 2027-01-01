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
use gemello_core::{Index, alike, index::IndexError, media};
use serde::{Deserialize, Serialize};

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
    #[serde(default)]
    system: bool,
    min_size: Option<i64>,
    max_size: Option<i64>,
    min_pixels: Option<u64>,
    max_pixels: Option<u64>,
    min_side: Option<u32>,
    max_side: Option<u32>,
    min_seconds: Option<f64>,
    max_seconds: Option<f64>,
    format: Option<String>,
    disk: Option<i64>,
    dup: Option<bool>,
    dated: Option<bool>,
    /// Music; absent: songs with no artist (or no album).
    artist: Option<String>,
    album: Option<String>,
    /// The last one shown: its date and entry.
    after: Option<String>,
    limit: Option<usize>,
    /// Map: the size of a square (degrees).
    cell: Option<f64>,
}

impl ShotsQuery {
    fn criteria(&self) -> media::Criteria {
        media::Criteria {
            min_size: self.min_size,
            max_size: self.max_size,
            min_seconds: self.min_seconds,
            max_seconds: self.max_seconds,
            format: self.format.clone(),
            volume: self.disk,
            dup: self.dup,
        }
    }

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
            system: self.system,
            min_pixels: self.min_pixels,
            max_pixels: self.max_pixels,
            min_side: self.min_side,
            max_side: self.max_side,
            dated: self.dated,
            file: self.criteria(),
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

#[derive(Deserialize)]
pub(crate) struct AlikeQuery {
    /// video, audio or document.
    kind: String,
    offset: Option<usize>,
    limit: Option<usize>,
}

#[derive(Serialize)]
struct Alike {
    groups: Vec<alike::Group>,
    total: usize,
    bytes: u64,
    /// Groups of each kind: videos, sounds, documents.
    counts: [usize; 3],
    progress: alike::Progress,
    /// What is missing on this machine to compare them all.
    needs: Option<&'static str>,
}

/// Signatures come one by one, apart from the analysis: compared again at
/// most this often while they do.
const ALIKE_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

type AlikeCache = (
    (u64, u64, u64),
    std::time::Instant,
    std::sync::Arc<Vec<alike::Group>>,
);
static ALIKE: std::sync::Mutex<Option<AlikeCache>> = std::sync::Mutex::new(None);

fn alike_groups(
    idx: &gemello_core::Index,
) -> Result<std::sync::Arc<Vec<alike::Group>>, gemello_core::index::IndexError> {
    let (signs, analysis, rules) = (
        alike::state(idx)?,
        idx.analysis_generation()?,
        idx.rules_generation()?,
    );
    // Held while comparing: pages opened meanwhile wait for the result.
    let mut cache = ALIKE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((of, at, v)) = &*cache
        && (*of == (signs, analysis, rules)
            || (of.1, of.2) == (analysis, rules) && at.elapsed() < ALIKE_EVERY)
    {
        return Ok(v.clone());
    }
    let v = std::sync::Arc::new(alike::groups(idx)?);
    *cache = Some((
        (signs, analysis, rules),
        std::time::Instant::now(),
        v.clone(),
    ));
    Ok(v)
}

/// Videos, sounds and documents in several versions.
pub(crate) async fn alike(State(s): State<AppState>, Query(q): Query<AlikeQuery>) -> Response {
    use alike::Kind;
    let kind = match q.kind.as_str() {
        "audio" => Kind::Audio,
        "document" => Kind::Document,
        _ => Kind::Video,
    };
    query(s, move |idx| {
        let all = alike_groups(idx)?;
        let of = |k: Kind| all.iter().filter(move |g| g.kind == k);
        Ok(Alike {
            total: of(kind).count(),
            bytes: of(kind).map(|g| g.bytes).sum(),
            counts: [Kind::Video, Kind::Audio, Kind::Document].map(|k| of(k).count()),
            groups: of(kind)
                .skip(q.offset.unwrap_or(0))
                .take(q.limit.unwrap_or(50).clamp(1, 500))
                .cloned()
                .collect(),
            progress: alike::progress(idx, kind)?,
            needs: match kind {
                Kind::Document => (!alike::pdftotext()).then_some("pdftotext"),
                _ => {
                    use gemello_core::tools::{Level, level};
                    (level() < Level::Full).then_some("ffmpeg")
                }
            },
        })
    })
    .await
}

/// The songs that match: how many, in which formats, on which disks.
pub(crate) async fn music(State(s): State<AppState>, Query(q): Query<ShotsQuery>) -> Response {
    query(s, move |idx| media::music(idx, &q.criteria())).await
}

pub(crate) async fn artists(State(s): State<AppState>, Query(q): Query<ShotsQuery>) -> Response {
    query(s, move |idx| media::artists(idx, &q.criteria())).await
}

pub(crate) async fn albums(State(s): State<AppState>, Query(q): Query<ShotsQuery>) -> Response {
    query(s, move |idx| {
        media::albums(idx, q.artist.as_deref(), &q.criteria())
    })
    .await
}

pub(crate) async fn tracks(State(s): State<AppState>, Query(q): Query<ShotsQuery>) -> Response {
    query(s, move |idx| {
        media::tracks(idx, q.artist.as_deref(), q.album.as_deref(), &q.criteria())
    })
    .await
}
