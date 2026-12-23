//! Access key for hubs reachable from the network.
//!
//! On loopback the hub is open (only local users reach it). Bound to any
//! other address it requires the access key, generated once and stored in
//! `<data>/hub/access.key`; a login exchanges it for a session cookie
//! (HttpOnly, SameSite=Strict). `/api/health` stays public for the daemon.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::{
    Json,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde::Deserialize;

use crate::AppState;

const COOKIE: &str = "gemello_session";

#[derive(Clone, Default)]
pub struct Auth {
    /// `None`: open hub (loopback).
    key: Option<Arc<String>>,
    sessions: Arc<Mutex<HashSet<String>>>,
}

fn random_token(bytes: usize) -> anyhow::Result<String> {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("randomness: {e}"))?;
    Ok(data_encoding::BASE32_NOPAD.encode(&b).to_lowercase())
}

impl Auth {
    pub fn open() -> Self {
        Self::default()
    }

    /// Loads or creates the access key in `<data>/hub/access.key`.
    pub fn with_key_file(data: &Path) -> anyhow::Result<(Self, String)> {
        let path = data.join("hub").join("access.key");
        let key = match std::fs::read_to_string(&path) {
            Ok(k) if k.trim().len() >= 16 => k.trim().to_string(),
            _ => {
                std::fs::create_dir_all(path.parent().expect("parent"))?;
                let k = random_token(15)?;
                std::fs::write(&path, format!("{k}\n"))?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
                }
                k
            }
        };
        Ok((
            Self {
                key: Some(Arc::new(key.clone())),
                sessions: Default::default(),
            },
            key,
        ))
    }

    pub fn required(&self) -> bool {
        self.key.is_some()
    }

    pub fn is_authenticated(&self, headers: &HeaderMap) -> bool {
        if self.key.is_none() {
            return true;
        }
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        session_of(headers).is_some_and(|s| sessions.contains(&s))
    }
}

fn session_of(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE)
        .map(|(_, v)| v.to_string())
}

fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// Guards `/api/*` except health, config and login.
pub async fn guard(State(s): State<AppState>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let public =
        !path.starts_with("/api/") || matches!(path, "/api/health" | "/api/config" | "/api/login");
    if public || s.auth.is_authenticated(req.headers()) {
        next.run(req).await
    } else {
        (StatusCode::UNAUTHORIZED, "access key required").into_response()
    }
}

#[derive(Deserialize)]
pub struct Login {
    key: String,
}

pub async fn login(State(s): State<AppState>, Json(l): Json<Login>) -> Response {
    let Some(key) = &s.auth.key else {
        return StatusCode::NO_CONTENT.into_response();
    };
    // Slow down guessing.
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    if !same_secret(l.key.trim(), key) {
        return (StatusCode::UNAUTHORIZED, "wrong access key").into_response();
    }
    let Ok(token) = random_token(20) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    s.auth
        .sessions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(token.clone());
    (
        StatusCode::NO_CONTENT,
        [(
            header::SET_COOKIE,
            format!("{COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age=2592000"),
        )],
    )
        .into_response()
}

pub async fn logout(State(s): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(t) = session_of(&headers) {
        s.auth
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&t);
    }
    (
        StatusCode::NO_CONTENT,
        [(
            header::SET_COOKIE,
            format!("{COOKIE}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0"),
        )],
    )
        .into_response()
}
