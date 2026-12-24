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
fn twins(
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
                cart::Addition::Files { hash } => {
                    if let Some(h) = gemello_core::util::from_hex(hash) {
                        refused.hashes.insert(h);
                    }
                }
                cart::Addition::Folders { entries } => refused.entries.extend(entries),
                cart::Addition::Included { dir, .. } => {
                    refused.entries.insert(*dir);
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
