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
use gemello_core::autoscan::{self, Activity, AutoScan, Hooks, Mode, Reason, Root};
use gemello_core::folders::{self, FolderError};
use gemello_core::scan::ScanStats;
use gemello_core::{Index, volume};
use serde::{Deserialize, Serialize};

use crate::{AppState, HEAVY, SYNCING};

pub(crate) struct HubHooks {
    pub(crate) index_path: PathBuf,
}

impl Hooks for HubHooks {
    fn roots(&self) -> Vec<Root> {
        let Ok(idx) = Index::open(&self.index_path) else {
            return Vec::new();
        };
        let excluded = folders::exclusions(&idx).unwrap_or_default();
        folders::list(&idx)
            .unwrap_or_default()
            .into_iter()
            .map(|f| Root {
                key: f.id,
                excludes: folders::exclusions_in(&excluded, &f.path),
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

    fn after_changes(&self, progress: &gemello_core::dupes::HashProgress) -> Result<(), String> {
        gemello_agent::client::hash_and_analyze_some(&self.index_path, progress)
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
    /// Folders found by the last full scan, and how many are watched.
    dirs: Option<u64>,
    watched: usize,
}

#[derive(Serialize)]
struct FoldersView {
    folders: Vec<FolderView>,
    /// What the engine is doing now (scan, watch set-up, hashing, analysis).
    activity: Option<Activity>,
    analysing: bool,
    last_analysis: Option<i64>,
    watch_budget: Option<u64>,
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
                let scanning = match &status.activity {
                    Some(Activity::Scanning { key, stats }) if *key == f.id => Some(stats.clone()),
                    _ => None,
                };
                FolderView {
                    id: f.id,
                    path: f.path.display().to_string(),
                    added: f.added,
                    last_scan: f.last_scan,
                    last_error: st.and_then(|s| s.last_error.clone()).or(f.last_error),
                    mode: st.map_or(Mode::Pending, |s| s.mode),
                    reason: st.and_then(|s| s.reason),
                    scanning,
                    pending: st.map_or(0, |s| s.pending),
                    next_scan: st.and_then(|s| s.next_scan),
                    dirs: st.and_then(|s| s.dirs),
                    watched: st.map_or(0, |s| s.watched),
                }
            })
            .collect(),
        activity: status.activity.clone(),
        analysing: status.analysing,
        last_analysis: status.last_analysis,
        watch_budget: status.watch_budget,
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
    let res = tokio::task::spawn_blocking(move || {
        let idx = Index::open(&path)?;
        // The analysis of duplicates writes for a while: wait for it.
        idx.set_busy_timeout(std::time::Duration::from_secs(120))?;
        folders::add(&idx, &wanted)
    })
    .await;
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
        Ok(Err(e)) => folder_error(e),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

fn folder_error(e: FolderError) -> Response {
    let (code, path) = match &e {
        FolderError::NotADirectory(_) => ("not_a_folder", None),
        FolderError::Inside { parent, .. } => ("inside", Some(parent.display().to_string())),
        FolderError::NotFollowed(_) => ("not_followed", None),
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

#[derive(Serialize)]
struct ExclusionsView {
    exclusions: Vec<String>,
    /// Excluded folders whose files are being removed from the index.
    removing: Vec<String>,
}

/// `GET /api/exclusions`
pub async fn exclusions(State(s): State<AppState>) -> Response {
    let path = s.index_path.clone();
    let res = tokio::task::spawn_blocking(move || {
        Index::open(&path).and_then(|i| folders::exclusions(&i))
    })
    .await;
    match res {
        Ok(Ok(list)) => Json(ExclusionsView {
            exclusions: list.iter().map(|p| p.display().to_string()).collect(),
            removing: s.removing.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        })
        .into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub struct PathBody {
    path: String,
}

/// `POST /api/exclusions {path}`: leaves a folder out; its files leave the
/// index in the background (millions of entries for a backup folder).
pub async fn exclude(State(s): State<AppState>, Json(b): Json<PathBody>) -> Response {
    let path = s.index_path.clone();
    let wanted = PathBuf::from(b.path.trim());
    let res = tokio::task::spawn_blocking(move || {
        let idx = Index::open(&path)?;
        idx.set_busy_timeout(std::time::Duration::from_secs(120))?;
        folders::exclude(&idx, &wanted)
    })
    .await;
    let excluded = match res {
        Ok(Ok(e)) => e,
        Ok(Err(e)) => return folder_error(e),
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    if let Some(a) = &s.autoscan {
        a.reload();
    }
    let shown = excluded.path.display().to_string();
    if excluded.entry.is_some() {
        s.removing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(shown.clone());
        let state = s.clone();
        std::thread::spawn(move || {
            SYNCING.fetch_add(1, Ordering::SeqCst);
            {
                // Not while a scan or an analysis writes.
                let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
                match Index::open(&state.index_path)
                    .and_then(|i| folders::forget_excluded(&i, &excluded))
                {
                    Ok(n) => tracing::info!("{n} entries of {} removed", excluded.path.display()),
                    Err(e) => tracing::warn!("{}: {e}", excluded.path.display()),
                }
            }
            SYNCING.fetch_sub(1, Ordering::SeqCst);
            state
                .removing
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|p| *p != shown);
            if let Some(a) = &state.autoscan {
                a.changed();
            }
        });
    }
    StatusCode::CREATED.into_response()
}

/// `DELETE /api/exclusions {path}`: follows the folder again (indexed by
/// the next full scan, started now).
pub async fn include(State(s): State<AppState>, Json(b): Json<PathBody>) -> Response {
    let path = s.index_path.clone();
    let res = tokio::task::spawn_blocking(move || {
        let idx = Index::open(&path)?;
        idx.set_busy_timeout(std::time::Duration::from_secs(120))?;
        folders::include(&idx, Path::new(b.path.trim()))
    })
    .await;
    match res {
        Ok(Ok(true)) => {
            if let Some(a) = &s.autoscan {
                a.reload();
            }
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(Ok(false)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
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
    let scanning = s.autoscan.as_ref().is_some_and(
        |a| matches!(a.status().activity, Some(Activity::Scanning { key, .. }) if key == id),
    );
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

/// How a folder relates to the folders kept up to date.
#[derive(Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Coverage {
    /// It is one of them.
    Folder,
    /// Inside one of them (same disk).
    Inside,
    /// Some of them are below it.
    Contains,
    /// Inside one of them, but left out.
    Excluded,
}

#[derive(Serialize)]
struct Dir {
    name: String,
    path: String,
    /// Another disk is mounted here.
    mount: bool,
    coverage: Option<Coverage>,
    /// The folder's id when `coverage` is `folder`.
    folder: Option<i64>,
    /// It is itself excluded (not merely inside an excluded folder).
    exclusion: bool,
    /// Followed, with excluded folders below.
    partial: bool,
}

#[derive(Serialize)]
struct BrowseView {
    path: String,
    parent: Option<String>,
    coverage: Option<Coverage>,
    folder: Option<i64>,
    dirs: Vec<Dir>,
}

/// Indexed folders with their device, to tell what covers a path.
struct Covered {
    folders: Vec<(i64, PathBuf)>,
    exclusions: Vec<PathBuf>,
    mounts: Vec<PathBuf>,
}

/// What a path is to the folders kept up to date.
struct Cov {
    coverage: Option<Coverage>,
    folder: Option<i64>,
    exclusion: bool,
    partial: bool,
}

impl Covered {
    fn load(index_path: &Path) -> Self {
        let idx = Index::open(index_path);
        let list = idx
            .as_ref()
            .ok()
            .and_then(|i| folders::list(i).ok())
            .unwrap_or_default();
        Self {
            folders: list.into_iter().map(|f| (f.id, f.path)).collect(),
            exclusions: idx
                .ok()
                .and_then(|i| folders::exclusions(&i).ok())
                .unwrap_or_default(),
            mounts: volume::mount_points(),
        }
    }

    fn of(&self, p: &Path) -> Cov {
        let (coverage, folder) = self.coverage(p);
        let followed = matches!(coverage, Some(Coverage::Folder | Coverage::Inside));
        let excluded_by = self.exclusions.iter().find(|e| p.starts_with(e));
        if followed && let Some(e) = excluded_by {
            return Cov {
                coverage: Some(Coverage::Excluded),
                folder: None,
                exclusion: e == p,
                partial: false,
            };
        }
        Cov {
            coverage,
            folder,
            exclusion: false,
            partial: followed
                && self
                    .exclusions
                    .iter()
                    .any(|e| e.starts_with(p) && e != p && self.coverage(e).0.is_some()),
        }
    }

    fn coverage(&self, p: &Path) -> (Option<Coverage>, Option<i64>) {
        if let Some((id, _)) = self.folders.iter().find(|(_, f)| f == p) {
            return (Some(Coverage::Folder), Some(*id));
        }
        let covers = |a: &Path, b: &Path| folders::covers(a, b, &self.mounts);
        if self.folders.iter().any(|(_, f)| covers(f, p)) {
            return (Some(Coverage::Inside), None);
        }
        // Partly: a folder below, reached without crossing into another disk.
        if self.folders.iter().any(|(_, f)| covers(p, f)) {
            return (Some(Coverage::Contains), None);
        }
        (None, None)
    }
}

#[cfg(unix)]
fn device(p: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).ok().map(|m| m.dev())
}

#[cfg(not(unix))]
fn device(_: &Path) -> Option<u64> {
    None
}

/// `GET /api/fs?path=`: sub-folders of `path` (default: the file system
/// root), each with what it is to the folders kept up to date.
pub async fn browse(State(s): State<AppState>, Query(q): Query<BrowseQuery>) -> Response {
    let index_path = s.index_path.clone();
    let res = tokio::task::spawn_blocking(move || {
        let p = std::fs::canonicalize(q.path.as_deref().unwrap_or("/"))?;
        let covered = Covered::load(&index_path);
        let dev = device(&p);
        let mut dirs: Vec<Dir> = std::fs::read_dir(&p)?
            .filter_map(|e| e.ok())
            // Not following symbolic links.
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_string();
                let path = e.path();
                let c = covered.of(&path);
                Some(Dir {
                    mount: dev.is_some() && device(&path) != dev,
                    path: path.display().to_string(),
                    name,
                    coverage: c.coverage,
                    folder: c.folder,
                    exclusion: c.exclusion,
                    partial: c.partial,
                })
            })
            .collect();
        // Hidden ones too, last: they are indexed like the others.
        dirs.sort_by_key(|d| (d.name.starts_with('.'), d.name.to_lowercase()));
        let Cov {
            coverage, folder, ..
        } = covered.of(&p);
        Ok::<_, std::io::Error>(BrowseView {
            parent: p.parent().map(|d| d.display().to_string()),
            path: p.display().to_string(),
            coverage,
            folder,
            dirs,
        })
    })
    .await;
    match res {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Serialize)]
struct DiskView {
    #[serde(flatten)]
    disk: volume::Disk,
    /// What of this disk is kept up to date.
    coverage: Option<Coverage>,
    folder: Option<i64>,
}

/// `GET /api/disks`: mounted disks and shares, and what of each is indexed.
pub async fn disks(State(s): State<AppState>) -> Response {
    let index_path = s.index_path.clone();
    let res = tokio::task::spawn_blocking(move || {
        let list = Index::open(&index_path)
            .and_then(|i| folders::list(&i))
            .unwrap_or_default();
        let covered = Covered::load(&index_path);
        volume::disks()
            .into_iter()
            .map(|disk| {
                let (mut coverage, folder) = covered.coverage(&disk.mount_point);
                // "Contains" from a parent path means nothing for a disk:
                // only folders on this very disk count.
                if coverage == Some(Coverage::Contains)
                    || (coverage.is_none() && list.iter().any(|f| f.fs_uuid == disk.fs_uuid))
                {
                    coverage = list
                        .iter()
                        .any(|f| f.fs_uuid == disk.fs_uuid)
                        .then_some(Coverage::Contains);
                }
                DiskView {
                    disk,
                    coverage,
                    folder,
                }
            })
            .collect::<Vec<_>>()
    })
    .await;
    match res {
        Ok(v) => Json(v).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Disks being forgotten (their files leave the index in the background).
pub(crate) static FORGETTING: std::sync::Mutex<Vec<i64>> = std::sync::Mutex::new(Vec::new());

/// `DELETE /api/volumes/{id}`: forgets a disk of this machine that is not
/// connected (retired or lost), then analyses again. 409 when it is
/// connected or belongs to another machine.
pub async fn forget_volume(
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Response {
    let path = s.index_path.clone();
    let ok = tokio::task::spawn_blocking(move || {
        let idx = Index::open(&path)?;
        folders::forgettable(&idx, id)
    })
    .await;
    match ok {
        Ok(Ok(true)) => {}
        Ok(Ok(false)) => return StatusCode::CONFLICT.into_response(),
        Ok(Err(e)) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
    FORGETTING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(id);
    std::thread::spawn(move || {
        SYNCING.fetch_add(1, Ordering::SeqCst);
        let r = {
            let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
            Index::open(&s.index_path).and_then(|mut idx| {
                let n = folders::forget_volume(&idx, id)?;
                tracing::info!("disk #{id} forgotten: {} entries removed", n.unwrap_or(0));
                gemello_core::twins::analyze(&mut idx).map(|_| ())
            })
        };
        SYNCING.fetch_sub(1, Ordering::SeqCst);
        if let Err(e) = r.and_then(|()| crate::results::Results::up_to_date(|| crate::warm(&s))) {
            tracing::warn!("forgetting disk #{id}: {e}");
        }
        FORGETTING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|v| *v != id);
    });
    StatusCode::ACCEPTED.into_response()
}
