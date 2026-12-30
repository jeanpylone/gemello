//! QTS single sign-on, for the hub and for the agent's own page.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::http::{HeaderMap, header};

/// QTS single sign-on: validates QTS session cookies against the NAS.
pub struct Qts {
    /// e.g. `http://127.0.0.1:8080` (QTS's own web server, on loopback).
    base: String,
    agent: ureq::Agent,
    /// Verdicts by credential, so QTS is asked at most once a minute.
    cache: Mutex<HashMap<String, (bool, Instant)>>,
}

impl Qts {
    pub fn new(base: &str) -> Self {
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
    pub fn credential(headers: &HeaderMap) -> Option<String> {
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
    pub fn is_admin(&self, credential: &str) -> bool {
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

    /// Port of QTS's web server.
    pub fn port(&self) -> Option<u16> {
        let authority = self.base.split("://").nth(1)?.split('/').next()?;
        match authority.rsplit_once(':') {
            Some((_, p)) => p.parse().ok(),
            None if self.base.starts_with("https") => Some(443),
            None => Some(80),
        }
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

/// Value of a request cookie.
pub fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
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
