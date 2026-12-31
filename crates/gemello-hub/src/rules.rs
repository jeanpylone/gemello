//! Folder roles, alerts and suggestions.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use gemello_core::roles::{self, Role, RoleError};
use serde::Deserialize;

use crate::{AppState, query};

pub async fn list(State(s): State<AppState>) -> Response {
    query(s, roles::list).await
}

#[derive(Deserialize)]
pub struct SetRole {
    role: Role,
    peer: Option<i64>,
}

pub async fn set(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Json(v): Json<SetRole>,
) -> Response {
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get().map_err(RoleError::from)?;
        roles::set(&idx, id, v.role, v.peer)
    })
    .await;
    match res {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(RoleError::Invalid(m))) => (StatusCode::BAD_REQUEST, m).into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub async fn clear(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get()?;
        roles::clear(&idx, id)
    })
    .await;
    match res {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub(crate) fn alerts(
    results: &crate::results::Results,
    idx: &gemello_core::Index,
) -> Result<std::sync::Arc<Vec<gemello_core::alerts::Alert>>, gemello_core::index::IndexError> {
    results.get(idx, "alerts".into(), gemello_core::alerts::alerts)
}

pub(crate) fn suggestions(
    results: &crate::results::Results,
    idx: &gemello_core::Index,
) -> Result<std::sync::Arc<Vec<gemello_core::alerts::Suggestion>>, gemello_core::index::IndexError>
{
    results.get(idx, "suggestions".into(), gemello_core::alerts::suggestions)
}

/// Alerts and suggested roles, for the home page.
#[derive(serde::Serialize)]
pub struct Watch {
    alerts: Vec<gemello_core::alerts::Alert>,
    suggestions: Vec<gemello_core::alerts::Suggestion>,
}

pub async fn watch(State(s): State<AppState>) -> Response {
    let results = s.results.clone();
    query(s, move |idx| {
        Ok(Watch {
            alerts: (*alerts(&results, idx)?).clone(),
            suggestions: (*suggestions(&results, idx)?).clone(),
        })
    })
    .await
}

pub async fn dismiss(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get()?;
        gemello_core::alerts::dismiss(&idx, id)
    })
    .await;
    match res {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

fn candidates(
    results: &crate::results::Results,
    idx: &gemello_core::Index,
) -> Result<std::sync::Arc<gemello_core::recommend::Candidates>, gemello_core::index::IndexError> {
    results.get(idx, "recommend".into(), gemello_core::recommend::candidates)
}

/// Twin folders proposed on the home page (the default filter of the
/// twins page: shared cache).
pub(crate) fn twins(
    results: &crate::results::Results,
    idx: &gemello_core::Index,
) -> Result<std::sync::Arc<Vec<gemello_core::twins::TwinGroup>>, gemello_core::index::IndexError> {
    crate::all_twins(
        results,
        idx,
        gemello_core::twins::TwinOptions {
            min_bytes: 1 << 20,
            min_files: 1,
        },
    )
}

pub(crate) fn warm(
    results: &crate::results::Results,
    idx: &gemello_core::Index,
) -> Result<(), gemello_core::index::IndexError> {
    alerts(results, idx)?;
    suggestions(results, idx)?;
    candidates(results, idx)?;
    Ok(())
}

/// Groups a recommendation could not add (copies only inside applications,
/// offline…), left out of recommendations until the hub restarts.
static REFUSED: std::sync::LazyLock<std::sync::Mutex<gemello_core::recommend::InCart>> =
    std::sync::LazyLock::new(|| {
        std::sync::Mutex::new(gemello_core::recommend::InCart {
            entries: Default::default(),
            hashes: Default::default(),
        })
    });

fn with_refused(mut cart: gemello_core::recommend::InCart) -> gemello_core::recommend::InCart {
    let refused = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
    cart.entries.extend(&refused.entries);
    cart.hashes.extend(refused.hashes.iter().cloned());
    cart
}

pub async fn recommendations(State(s): State<AppState>) -> Response {
    use gemello_core::recommend;
    let results = s.results.clone();
    query(s, move |idx| {
        let twins = twins(&results, idx)?;
        let files = candidates(&results, idx)?;
        let roles = gemello_core::roles::Roles::load(idx)?;
        let cart = with_refused(recommend::in_cart(idx)?);
        Ok(recommend::recommend(&twins, &files, &roles, &cart))
    })
    .await
}

#[derive(Deserialize)]
pub struct AddRecommendation {
    id: String,
}

/// Puts every group of a recommendation in the cart.
pub async fn add_recommendation(
    State(s): State<AppState>,
    Json(v): Json<AddRecommendation>,
) -> Response {
    use gemello_core::{cart, plan::EditError, recommend};
    let results = s.results.clone();
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get().map_err(EditError::from)?;
        let twins = twins(&results, &idx)?;
        let files = candidates(&results, &idx)?;
        let roles = gemello_core::roles::Roles::load(&idx)?;
        let cart_now = with_refused(recommend::in_cart(&idx)?);
        let all = recommend::additions(&v.id, &twins, &files, &roles, &cart_now);
        let r = cart::add_all(&idx, &all)?;
        // Not proposed again: a new click would not add them either.
        let mut refused = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
        for &i in &r.refused {
            match &all[i] {
                cart::Addition::Files { hash, .. } => {
                    if let Some(h) = gemello_core::util::from_hex(hash) {
                        refused.hashes.insert(h);
                    }
                }
                cart::Addition::Folders { entries, .. } => refused.entries.extend(entries),
                cart::Addition::Included { dir, .. } => {
                    refused.entries.insert(*dir);
                }
                cart::Addition::Photos { remove, .. } | cart::Addition::Versions { remove, .. } => {
                    refused.entries.extend(remove)
                }
                cart::Addition::Purge { entry } => {
                    refused.entries.insert(*entry);
                }
            }
        }
        Ok(r)
    })
    .await;
    match res {
        Ok(Ok(r)) => Json(r).into_response(),
        Ok(Err(e)) => crate::plans::edit_error(e),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Local settings of one scope, with a readable name for it.
#[derive(serde::Serialize)]
pub struct LocalView {
    scope: gemello_core::settings::Scope,
    label: String,
    local: gemello_core::settings::Local,
}

/// Every scope with local settings (the global one first), and the
/// machines and disks one can pick.
#[derive(serde::Serialize)]
pub struct LocalsView {
    scopes: Vec<LocalView>,
    nodes: Vec<(i64, String)>,
    volumes: Vec<(i64, String)>,
    /// The machine of each disk.
    volume_nodes: Vec<(i64, i64)>,
    /// Files left out, as counted by the last analysis.
    ignored: gemello_core::settings::IgnoredStats,
    /// An analysis is applying the last change.
    applying: bool,
}

static APPLYING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub async fn locals(State(s): State<AppState>) -> Response {
    use gemello_core::settings::{self, Scope};
    query(s, |idx| {
        let vols = idx.volumes()?;
        let mut nodes: Vec<(i64, String)> = Vec::new();
        for v in &vols {
            if !nodes.iter().any(|(id, _)| *id == v.node_id) {
                nodes.push((v.node_id, v.node.clone()));
            }
        }
        let volumes: Vec<(i64, String)> = vols
            .iter()
            .map(|v| (v.id, format!("{} · {}", v.display_name(), v.node)))
            .collect();
        let locator = gemello_core::paths::VolumeLocator::new(idx)?;
        let mut resolver = gemello_core::paths::PathResolver::new(idx);
        let mut scopes = Vec::new();
        let all = settings::locals(idx)?;
        let mut keys: Vec<&Scope> = all.keys().collect();
        let rank = |s: &Scope| match s {
            Scope::Global => 0,
            Scope::Node(_) => 1,
            Scope::Volume(_) => 2,
            Scope::Dir(_) => 3,
        };
        keys.sort_by_key(|s| (rank(s), s.key()));
        for scope in keys {
            let label = match *scope {
                Scope::Global => String::new(),
                Scope::Node(id) => nodes
                    .iter()
                    .find(|(n, _)| *n == id)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_else(|| format!("#{id}")),
                Scope::Volume(id) => volumes
                    .iter()
                    .find(|(v, _)| *v == id)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_else(|| format!("#{id}")),
                Scope::Dir(id) => {
                    let volume: Option<i64> = idx.volume_of(id)?;
                    match volume {
                        Some(v) => locator.locate(v, &resolver.dir(id)?).path,
                        None => format!("#{id}"),
                    }
                }
            };
            scopes.push(LocalView {
                scope: *scope,
                label,
                local: all[scope].clone(),
            });
        }
        Ok(LocalsView {
            scopes,
            nodes,
            volumes,
            volume_nodes: vols.iter().map(|v| (v.id, v.node_id)).collect(),
            ignored: settings::ignored_stats(idx)?,
            applying: APPLYING.load(std::sync::atomic::Ordering::Relaxed),
        })
    })
    .await
}

#[derive(Deserialize)]
pub struct SetLocal {
    scope: gemello_core::settings::Scope,
    local: gemello_core::settings::Local,
}

/// Saves the local settings of a scope, then analyses again in the
/// background so that duplicates and folders follow them.
pub async fn set_local(State(s): State<AppState>, Json(v): Json<SetLocal>) -> Response {
    let saved = {
        let s = s.clone();
        tokio::task::spawn_blocking(move || {
            let idx = s.index.get()?;
            gemello_core::settings::set_local(&idx, v.scope, &v.local)
        })
        .await
    };
    match saved {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
    let path = s.index_path.clone();
    APPLYING.store(true, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(move || {
        let r = {
            let _g = crate::HEAVY.lock().unwrap_or_else(|e| e.into_inner());
            gemello_core::Index::open(&path)
                .and_then(|mut idx| gemello_core::twins::analyze(&mut idx).map(|_| ()))
        };
        // Results computed now: pages show the new figures at once.
        if let Err(e) = r.and_then(|()| crate::results::Results::up_to_date(|| crate::warm(&s))) {
            tracing::warn!("applying settings: {e}");
        }
        APPLYING.store(false, std::sync::atomic::Ordering::Relaxed);
    });
    StatusCode::ACCEPTED.into_response()
}
