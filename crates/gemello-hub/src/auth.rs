//! Access key for hubs reachable from the network.
//!
//! On loopback the hub is open (only local users reach it). Bound to any
//! other address it requires the access key, generated once and stored in
//! `<data>/hub/access.key`; a login exchanges it for a session cookie
//! (HttpOnly, SameSite=Strict). `/api/health` stays public for the daemon.
//!
//! On a QNAP, the hub can also accept the administrator's QTS session
//! (`--qts-auth`): browsers send QTS's cookies (`NAS_SID`, or `qtoken` with
//! `NAS_USER`) to every port of the NAS, and QTS's `authLogin.cgi` tells
//! whether they belong to a signed-in administrator.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
    qts: Option<Arc<Qts>>,
}

/// QTS single sign-on: validates QTS session cookies against the NAS.
pub struct Qts {
    /// e.g. `http://127.0.0.1:8080` (QTS's own web server, on loopback).
    base: String,
    agent: ureq::Agent,
    /// Verdicts by credential, so QTS is asked at most once a minute.
    cache: Mutex<HashMap<String, (bool, Instant)>>,
}

impl Qts {
    fn new(base: &str) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(5)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            base: base.trim_end_matches('/').to_string(),
            agent,
            cache: Mutex::default(),
        }
    }

    /// The QTS credential carried by the request's cookies, as a query.
    fn credential(headers: &HeaderMap) -> Option<String> {
        let enc = |s: &str| -> String {
            s.bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        (b as char).to_string()
                    }
                    _ => format!("%{b:02X}"),
                })
                .collect()
        };
        if let (Some(t), Some(u)) = (cookie(headers, "qtoken"), cookie(headers, "NAS_USER")) {
            return Some(format!("qtoken={}&user={}", enc(&t), enc(&u)));
        }
        cookie(headers, "NAS_SID").map(|sid| format!("sid={}", enc(&sid)))
    }

    /// A signed-in QTS administrator? (blocking: QTS is asked over HTTP)
    fn is_admin(&self, credential: &str) -> bool {
        const TTL: Duration = Duration::from_secs(60);
        if let Some((ok, at)) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(credential)
            && at.elapsed() < TTL
        {
            return *ok;
        }
        let url = format!("{}/cgi-bin/authLogin.cgi?{credential}", self.base);
        let ok = match self.agent.get(&url).call() {
            Ok(mut r) => r
                .body_mut()
                .with_config()
                .limit(64 << 10)
                .read_to_string()
                .is_ok_and(|body| {
                    xml_value(&body, "authPassed") == Some("1")
                        && xml_value(&body, "isAdmin") == Some("1")
                }),
            Err(e) => {
                tracing::warn!("QTS sign-in check failed: {e}");
                false
            }
        };
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|_, (_, at)| at.elapsed() < TTL);
        cache.insert(credential.to_string(), (ok, Instant::now()));
        ok
    }
}

/// Text of `<tag>…</tag>` in a QTS answer (CDATA unwrapped).
fn xml_value<'a>(body: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let start = body.find(&open)? + open.len();
    let end = start + body[start..].find(&format!("</{tag}>"))?;
    let v = body[start..end].trim();
    Some(
        v.strip_prefix("<![CDATA[")
            .and_then(|v| v.strip_suffix("]]>"))
            .unwrap_or(v)
            .trim(),
    )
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
                qts: None,
            },
            key,
        ))
    }

    /// Also accept QTS administrators signed in on this NAS.
    pub fn with_qts(mut self, base: &str) -> Self {
        self.qts = Some(Arc::new(Qts::new(base)));
        self
    }

    pub fn qts_enabled(&self) -> bool {
        self.qts.is_some()
    }

    pub fn qts_port(&self) -> Option<u16> {
        let base = &self.qts.as_ref()?.base;
        let authority = base.split("://").nth(1)?.split('/').next()?;
        match authority.rsplit_once(':') {
            Some((_, p)) => p.parse().ok(),
            None if base.starts_with("https") => Some(443),
            None => Some(80),
        }
    }

    /// Key session, or QTS administrator session (may ask QTS: async).
    pub async fn authorize(&self, headers: &HeaderMap) -> Access {
        if self.is_authenticated(headers) {
            return Access::Session;
        }
        let (Some(qts), Some(cred)) = (self.qts.clone(), Qts::credential(headers)) else {
            return Access::Denied;
        };
        let ok = tokio::task::spawn_blocking(move || qts.is_admin(&cred))
            .await
            .unwrap_or(false);
        if ok { Access::Qts } else { Access::Denied }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Session,
    Qts,
    Denied,
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
        .filter(|v| !v.is_empty())
}

fn session_of(headers: &HeaderMap) -> Option<String> {
    cookie(headers, COOKIE)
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
    if public {
        return next.run(req).await;
    }
    match s.auth.authorize(req.headers()).await {
        Access::Session => next.run(req).await,
        // QTS cookies are not SameSite: changes must come from Gemello's
        // own pages, which add a header a cross-site form cannot send.
        Access::Qts
            if req.method() == axum::http::Method::GET
                || req.headers().contains_key("x-gemello") =>
        {
            next.run(req).await
        }
        Access::Qts => (StatusCode::FORBIDDEN, "missing x-gemello header").into_response(),
        Access::Denied => (StatusCode::UNAUTHORIZED, "access key required").into_response(),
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
