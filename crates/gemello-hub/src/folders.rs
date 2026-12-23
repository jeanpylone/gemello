//! Folders indexed by the hub itself, kept up to date by the autoscan engine
//! (SPEC §19), and a folder picker for adding them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::{
    Json,
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use gemello_core::autoscan::{self, AutoScan, Hooks, Mode, Reason, Root};
use gemello_core::folders::{self, FolderError};
use gemello_core::scan::ScanStats;
use gemello_core::{Index, volume};
use serde::{Deserialize, Serialize};

use crate::{AppState, HEAVY, SYNCING};

struct HubHooks {
    index_path: PathBuf,
}

impl Hooks for HubHooks {
    fn roots(&self) -> Vec<Root> {
        Index::open(&self.index_path)
            .and_then(|i| folders::list(&i))
            .unwrap_or_default()
            .into_iter()
            .map(|f| Root {
                key: f.id,
                path: f.path,
                fs_uuid: Some(f.fs_uuid),
            })
            .collect()
    }

    fn exclusive(&self, f: &mut dyn FnMut()) {
        SYNCING.fetch_add(1, Ordering::SeqCst);
        {
            let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
            f();
        }
        SYNCING.fetch_sub(1, Ordering::SeqCst);
    }

    fn scanned(&self, key: i64, result: Result<&ScanStats, &str>) {
        if let Ok(idx) = Index::open(&self.index_path) {
            let _ = folders::scanned(&idx, key, result.err());
        }
        if let Err(e) = result {
            tracing::warn!("scan of folder {key} failed: {e}");
        }
    }

    fn after_changes(&self) -> Result<(), String> {
        gemello_agent::client::hash_and_analyze(&self.index_path)
            .map(|_| ())
            .map_err(|e| format!("{e:#}"))
    }
}

/// Starts keeping the hub's folders up to date.
pub fn start(index_path: &Path, watch: bool) -> Option<Arc<AutoScan>> {
    let mut settings = autoscan::Settings::new(index_path.to_path_buf());
    settings.watch = watch;
    // The index, thumbnails… must not trigger rescans of themselves.
    if let Some(data) = index_path.parent() {
        settings.ignore.push(data.to_path_buf());
    }
    let hooks = Arc::new(HubHooks {
        index_path: index_path.to_path_buf(),
    });
    match AutoScan::start(settings, hooks) {
        Ok(a) => Some(Arc::new(a)),
        Err(e) => {
            tracing::warn!("folders will not be kept up to date: {e}");
            None
        }
    }
}

#[derive(Serialize)]
struct FolderView {
    id: i64,
    path: String,
    added: i64,
    last_scan: Option<i64>,
    last_error: Option<String>,
    mode: Mode,
    reason: Option<Reason>,
    /// Live counters of a running full scan.
    scanning: Option<ScanStats>,
    /// Changed folders waiting to be re-listed.
    pending: usize,
    next_scan: Option<i64>,
}

#[derive(Serialize)]
struct FoldersView {
    folders: Vec<FolderView>,
    analysing: bool,
    last_analysis: Option<i64>,
}

pub async fn list(State(s): State<AppState>) -> Response {
    let path = s.index_path.clone();
    let rows =
        tokio::task::spawn_blocking(move || Index::open(&path).and_then(|i| folders::list(&i)))
            .await;
    let rows = match rows {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    let status = s.autoscan.as_ref().map(|a| a.status()).unwrap_or_default();
    let by_key = autoscan::by_key(&status);
    Json(FoldersView {
        folders: rows
            .into_iter()
            .map(|f| {
                let st = by_key.get(&f.id);
                FolderView {
                    id: f.id,
                    path: f.path.display().to_string(),
                    added: f.added,
                    last_scan: f.last_scan,
                    last_error: st.and_then(|s| s.last_error.clone()).or(f.last_error),
                    mode: st.map_or(Mode::Pending, |s| s.mode),
                    reason: st.and_then(|s| s.reason),
                    scanning: st.and_then(|s| s.scanning.clone()),
                    pending: st.map_or(0, |s| s.pending),
                    next_scan: st.and_then(|s| s.next_scan),
                }
            })
            .collect(),
        analysing: status.analysing,
        last_analysis: status.last_analysis,
    })
    .into_response()
}

#[derive(Deserialize)]
pub struct AddBody {
    path: String,
}

/// Error the web UI can translate.
#[derive(Serialize)]
struct AddError {
    code: &'static str,
    path: Option<String>,
    detail: String,
}

pub async fn add(State(s): State<AppState>, Json(b): Json<AddBody>) -> Response {
    let path = s.index_path.clone();
    let wanted = PathBuf::from(b.path.trim());
    let res =
        tokio::task::spawn_blocking(move || folders::add(&Index::open(&path)?, &wanted)).await;
    match res {
        Ok(Ok(f)) => {
            if let Some(a) = &s.autoscan {
                a.reload();
            }
            (
                StatusCode::CREATED,
                Json(serde_json::json!({ "id": f.id, "path": f.path.display().to_string() })),
            )
                .into_response()
        }
        Ok(Err(e)) => {
            let (code, path) = match &e {
                FolderError::NotADirectory(_) => ("not_a_folder", None),
                FolderError::Inside { parent, .. } => {
                    ("inside", Some(parent.display().to_string()))
                }
                FolderError::Io(..) => ("unreachable", None),
                FolderError::Index(_) => ("internal", None),
            };
            (
                StatusCode::BAD_REQUEST,
                Json(AddError {
                    code,
                    path,
                    detail: e.to_string(),
                }),
            )
                .into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub struct RemoveQuery {
    #[serde(default)]
    forget: bool,
}

pub async fn remove(
    State(s): State<AppState>,
    UrlPath(id): UrlPath<i64>,
    Query(q): Query<RemoveQuery>,
) -> Response {
    let scanning = s.autoscan.as_ref().is_some_and(|a| {
        a.status()
            .roots
            .iter()
            .any(|r| r.key == id && r.scanning.is_some())
    });
    if scanning {
        return (StatusCode::CONFLICT, "this folder is being scanned").into_response();
    }
    let path = s.index_path.clone();
    let res = tokio::task::spawn_blocking(move || {
        // Not while it is being scanned (the scan would put files back).
        let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
        let mut idx = Index::open(&path)?;
        let found = folders::remove(&idx, id, q.forget)?;
        if found && q.forget {
            gemello_core::twins::analyze(&mut idx)?;
        }
        Ok::<_, gemello_core::index::IndexError>(found)
    })
    .await;
    if let Some(a) = &s.autoscan {
        a.reload();
    }
    match res {
        Ok(Ok(true)) => StatusCode::NO_CONTENT.into_response(),
        Ok(Ok(false)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// `POST /api/folders/rescan`: rescan every folder now.
pub async fn rescan(State(s): State<AppState>) -> Response {
    match &s.autoscan {
        Some(a) => {
            a.rescan_all();
            StatusCode::ACCEPTED.into_response()
        }
        None => (StatusCode::CONFLICT, "automatic scans are not running").into_response(),
    }
}

#[derive(Deserialize)]
pub struct BrowseQuery {
    path: Option<String>,
}

#[derive(Serialize)]
struct Dir {
    name: String,
    path: String,
}

#[derive(Serialize)]
struct BrowseView {
    /// Folder listed; `None` for the starting points.
    path: Option<String>,
    parent: Option<String>,
    dirs: Vec<Dir>,
}

/// `GET /api/fs?path=`: sub-folders of `path`, or good starting points
/// (home, NAS shares, removable drives) without it.
pub async fn browse(Query(q): Query<BrowseQuery>) -> Response {
    let res = tokio::task::spawn_blocking(move || match q.path {
        None => Ok(BrowseView {
            path: None,
            parent: None,
            dirs: starting_points(),
        }),
        Some(p) => {
            let p = std::fs::canonicalize(&p)?;
            let mut dirs: Vec<Dir> = std::fs::read_dir(&p)?
                .filter_map(|e| e.ok())
                .filter(|e| e.path().is_dir())
                .filter_map(|e| {
                    let name = e.file_name().to_str()?.to_string();
                    (!name.starts_with('.')).then(|| Dir {
                        path: e.path().display().to_string(),
                        name,
                    })
                })
                .collect();
            dirs.sort_by_key(|d| d.name.to_lowercase());
            Ok::<_, std::io::Error>(BrowseView {
                parent: p.parent().map(|d| d.display().to_string()),
                path: Some(p.display().to_string()),
                dirs,
            })
        }
    })
    .await;
    match res {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

fn starting_points() -> Vec<Dir> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        out.push(PathBuf::from(home));
    }
    // QNAP shares.
    if let Ok(rd) = std::fs::read_dir("/share") {
        let mut shares: Vec<PathBuf> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| !n.starts_with(['.', '@']) && !n.contains("_DATA"))
            })
            .collect();
        shares.sort();
        out.extend(shares);
    }
    // Removable drives and other mounted volumes worth indexing.
    if let Ok(mounts) = volume::mounted() {
        for (v, m) in mounts {
            let p = &m.mount_point;
            let user_mount = ["/media", "/run/media", "/mnt", "/Volumes"]
                .iter()
                .any(|r| p.starts_with(r));
            if (v.removable || user_mount) && p.is_dir() && !out.contains(p) {
                out.push(p.clone());
            }
        }
    }
    out.push(PathBuf::from("/"));
    out.dedup();
    out.into_iter()
        .filter(|p| p.is_dir())
        .map(|p| Dir {
            name: p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.display().to_string()),
            path: p.display().to_string(),
        })
        .collect()
}
