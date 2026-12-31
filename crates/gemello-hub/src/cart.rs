//! The cart and the settings it depends on.

use std::collections::BTreeMap;
use std::sync::Mutex;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use gemello_core::cart::{self, Addition};
use gemello_core::{settings, util::now_secs};
use serde::{Deserialize, Serialize};

use crate::{AppState, BUSY, plans, query};

pub async fn show(State(s): State<AppState>) -> Response {
    query(s, cart::view).await
}

pub async fn add(State(s): State<AppState>, Json(a): Json<Addition>) -> Response {
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get().map_err(gemello_core::plan::EditError::from)?;
        cart::add(&idx, &a)
    })
    .await;
    match res {
        Ok(Ok(added)) => Json(added).into_response(),
        Ok(Err(e)) => plans::edit_error(e),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(serde::Deserialize)]
pub struct Clean {
    dir: i64,
}

/// The copies inside a folder that exist elsewhere.
pub async fn clean(State(s): State<AppState>, Json(v): Json<Clean>) -> Response {
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get().map_err(gemello_core::plan::EditError::from)?;
        cart::clean_folder(&idx, v.dir)
    })
    .await;
    match res {
        Ok(Ok(added)) => Json(added).into_response(),
        Ok(Err(e)) => plans::edit_error(e),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

pub async fn remove(State(s): State<AppState>, Path(grp): Path<i64>) -> Response {
    plans::edit(s, move |idx| cart::remove(idx, grp)).await
}

#[derive(serde::Deserialize)]
pub struct Become {
    action: gemello_core::plan::Action,
}

/// What becomes of the copies: removed, or replaced by links.
pub async fn set_action(State(s): State<AppState>, Json(v): Json<Become>) -> Response {
    plans::edit(s, move |idx| cart::set_action(idx, v.action)).await
}

pub async fn clear(State(s): State<AppState>) -> Response {
    plans::edit(s, cart::clear).await
}

/// Executes the cart: it becomes a plan of the history.
pub async fn execute(State(s): State<AppState>) -> Response {
    let id = s.index.get().and_then(|idx| cart::current(&idx));
    match id {
        Ok(Some(id)) => plans::launch(&s, id, "execute".into()),
        Ok(None) => (StatusCode::NOT_FOUND, "the cart is empty").into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Serialize, Deserialize)]
pub struct Settings {
    /// Days before a quarantine is purged (0: never automatically).
    quarantine_days: u32,
    /// Copies go to the trash of the desktop instead.
    #[serde(default)]
    trash: bool,
    /// This machine has one.
    #[serde(default, skip_deserializing)]
    trash_available: bool,
    keep_rules: gemello_core::plan::Rules,
}

pub async fn get_settings(State(s): State<AppState>) -> Response {
    query(s, |idx| {
        Ok(Settings {
            quarantine_days: settings::quarantine_days(idx)?,
            trash: settings::use_trash(idx)?,
            trash_available: gemello_core::trash::available(),
            keep_rules: settings::keep_rules(idx)?,
        })
    })
    .await
}

pub async fn put_settings(State(s): State<AppState>, Json(v): Json<Settings>) -> Response {
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get()?;
        settings::set(
            &idx,
            settings::QUARANTINE_DAYS,
            &v.quarantine_days.min(3650),
        )?;
        settings::set(&idx, settings::TRASH, &v.trash)?;
        settings::set(&idx, settings::KEEP_RULES, &v.keep_rules)
    })
    .await;
    match res {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Purges the quarantine of plans executed longer ago than the setting
/// allows, one plan at a time (called regularly; a no-op most of the time).
/// What could not be purged (its kept copy is gone or out of reach) is tried
/// again the next day.
pub(crate) fn purge_expired(s: &AppState) -> Result<(), gemello_core::index::IndexError> {
    if !s.actions() || BUSY.load(std::sync::atomic::Ordering::SeqCst) {
        return Ok(());
    }
    let idx = s.index.get()?;
    let days = settings::quarantine_days(&idx)?;
    if days == 0 {
        return Ok(());
    }
    let before = now_secs() - i64::from(days) * 86_400;
    let due = gemello_core::plan::quarantine_expired(&idx, before)?;
    drop(idx);
    static TRIED: Mutex<BTreeMap<i64, i64>> = Mutex::new(BTreeMap::new());
    let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
    let now = now_secs();
    tried.retain(|_, at| now - *at < 86_400);
    if let Some(id) = due.into_iter().find(|id| !tried.contains_key(id)) {
        tried.insert(id, now);
        tracing::info!("quarantine of plan {id} kept {days} days: purging it");
        let _ = plans::launch(s, id, "purge".into());
    }
    Ok(())
}
