//! The agent's own page (`--web`): is it running, which folders, and the code
//! to pair it. Read-only. Details and the pairing code are for signed-in QTS
//! administrators; anybody else only learns that an agent runs here.

use std::sync::Arc;

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use gemello_core::autoscan::Mode;
use gemello_core::util::now_secs;

use crate::qts::Qts;

pub struct Root {
    pub path: String,
    pub mode: Mode,
    pub scanned: Option<i64>,
    pub error: Option<String>,
}

pub struct Status {
    pub name: String,
    pub allow_actions: bool,
    pub code: String,
    pub line: String,
    pub hubs: Vec<String>,
    pub busy: bool,
    pub roots: Vec<Root>,
}

type Source = Box<dyn Fn() -> Status + Send + Sync>;

#[derive(Clone)]
pub struct Page {
    qts: Option<Arc<Qts>>,
    status: Arc<Source>,
}

impl Page {
    pub fn new(qts: Option<&str>, status: Source) -> Self {
        Self {
            qts: qts.map(|u| Arc::new(Qts::new(u))),
            status: Arc::new(status),
        }
    }

    async fn is_admin(&self, headers: &HeaderMap) -> bool {
        let (Some(qts), Some(cred)) = (self.qts.clone(), Qts::credential(headers)) else {
            return false;
        };
        tokio::task::spawn_blocking(move || qts.is_admin(&cred))
            .await
            .unwrap_or(false)
    }
}

pub async fn serve(listener: tokio::net::TcpListener, page: Page) {
    if let Err(e) = axum::serve(listener, router(page)).await {
        tracing::warn!("status page stopped: {e}");
    }
}

fn router(page: Page) -> Router {
    Router::new().route("/", get(index)).with_state(page)
}

async fn index(State(p): State<Page>, headers: HeaderMap) -> Response {
    let fr = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim_start().to_ascii_lowercase().starts_with("fr"));
    let (code, body) = if p.is_admin(&headers).await {
        (StatusCode::OK, details(&(p.status)(), fr))
    } else {
        (StatusCode::UNAUTHORIZED, signed_out(p.qts.is_some(), fr))
    };
    (
        code,
        [
            (header::CACHE_CONTROL, "no-store"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'",
            ),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        Html(document(&body, fr)),
    )
        .into_response()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn document(body: &str, fr: bool) -> String {
    let lang = if fr { "fr" } else { "en" };
    format!(
        r#"<!doctype html>
<html lang="{lang}"><head><meta charset="utf-8"><meta http-equiv="refresh" content="15">
<meta name="viewport" content="width=device-width, initial-scale=1"><title>Gemello</title>
<style>:root{{color-scheme:light dark}}
body{{font:15px/1.5 Inter,system-ui,sans-serif;max-width:640px;margin:48px auto;padding:0 16px}}
h1{{font-size:22px;margin:0}}h2{{font-size:15px;margin:28px 0 6px}}p{{margin:6px 0}}
ul{{list-style:none;margin:0;padding:0}}li{{padding:8px 0;border-top:1px solid #8884}}
small{{opacity:.7;display:block}}.code{{font:600 26px ui-monospace,monospace;color:light-dark(#2459d3,#8fb0ff)}}
code{{overflow-wrap:anywhere;font-size:12px}}.bad{{color:light-dark(#b3261e,#ff9d94);opacity:1}}</style></head>
<body>{body}</body></html>
"#
    )
}

fn signed_out(qts: bool, fr: bool) -> String {
    let (title, how) = match (fr, qts) {
        (true, true) => (
            "L’agent Gemello est en marche",
            "Connectez-vous à QTS en administrateur dans ce navigateur, puis rechargez cette page pour voir le code d’appairage et les dossiers indexés. Le code figure aussi dans les journaux système de QTS.",
        ),
        (true, false) => (
            "L’agent Gemello est en marche",
            "Le code d’appairage figure dans le journal de l’agent.",
        ),
        (false, true) => (
            "The Gemello agent is running",
            "Sign in to QTS as an administrator in this browser, then reload this page to see the pairing code and the indexed folders. The code is also in QTS › System Logs.",
        ),
        (false, false) => (
            "The Gemello agent is running",
            "The pairing code is in the agent’s log.",
        ),
    };
    format!("<h1>{title}</h1><p>{how}</p>")
}

fn details(s: &Status, fr: bool) -> String {
    let t = |f: &'static str, e: &'static str| if fr { f } else { e };
    let mut h = format!(
        "<h1>{}</h1><p>Gemello {} · {} · {}</p>",
        escape(&s.name),
        gemello_core::VERSION,
        if s.busy {
            t("analyse en cours", "working")
        } else {
            t("en marche", "running")
        },
        if s.allow_actions {
            t(
                "les hubs associés peuvent modifier les fichiers",
                "paired hubs may change files",
            )
        } else {
            t("lecture seule", "read-only")
        },
    );
    h += &format!(
        "<h2>{}</h2><p class=\"code\">{}</p><p>{}</p><p><code>{}</code></p>",
        t("Code d’appairage", "Pairing code"),
        escape(&s.code),
        t(
            "Sur votre ordinateur, ouvrez Gemello › Réglages › Machines, choisissez ce NAS et saisissez ce code. S’il n’y apparaît pas, collez cette ligne :",
            "On your computer, open Gemello › Settings › Machines, choose this NAS and type this code. If it is not listed, paste this line:",
        ),
        escape(&s.line),
    );
    h += &format!("<h2>{}</h2>", t("Hubs associés", "Paired hubs"));
    if s.hubs.is_empty() {
        h += &format!("<p>{}</p>", t("Aucun pour l’instant.", "None yet."));
    } else {
        h += "<ul>";
        for n in &s.hubs {
            h += &format!("<li>{}</li>", escape(n));
        }
        h += "</ul>";
    }
    h += &format!("<h2>{}</h2>", t("Dossiers indexés", "Indexed folders"));
    if s.roots.is_empty() {
        h += &format!("<p class=\"bad\">{}</p>", t("Aucun dossier.", "No folder."));
    } else {
        h += "<ul>";
        for r in &s.roots {
            let mode = match r.mode {
                Mode::Pending => t("premier scan à venir", "first scan pending"),
                Mode::Watching => t("suivi en direct", "watched live"),
                Mode::Polling => t("rescanné régulièrement", "rescanned regularly"),
                Mode::Offline => t("hors ligne", "offline"),
            };
            h += &format!("<li>{}<small>{mode}", escape(&r.path));
            if let Some(at) = r.scanned {
                let min = (now_secs() - at).max(0) / 60;
                h += &if fr {
                    format!(" · dernier scan il y a {min} min")
                } else {
                    format!(" · last scan {min} min ago")
                };
            }
            h += "</small>";
            if let Some(e) = &r.error {
                h += &format!("<small class=\"bad\">{}</small>", escape(e));
            }
            h += "</li>";
        }
        h += "</ul>";
    }
    h += &format!(
        "<p><small>{}</small></p>",
        t(
            "Pour changer les dossiers : ROOTS dans gemello.conf (dossier de l’application), puis redémarrez Gemello dans App Center.",
            "To change the folders: ROOTS in gemello.conf (application folder), then restart Gemello in App Center.",
        )
    );
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn get(addr: std::net::SocketAddr, headers: &str) -> String {
        let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
        s.write_all(
            format!("GET / HTTP/1.1\r\nhost: nas\r\nconnection: close\r\n{headers}\r\n").as_bytes(),
        )
        .await
        .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        out
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn secrets_for_administrators_only() {
        // A QTS where only the session "good" is an administrator's.
        let qts = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let qts_url = format!("http://{}", qts.local_addr().unwrap());
        let login = |axum::extract::RawQuery(q): axum::extract::RawQuery| async move {
            let admin = u8::from(q.as_deref() == Some("sid=good"));
            format!(
                "<QDocRoot><authPassed><![CDATA[1]]></authPassed><isAdmin><![CDATA[{admin}]]></isAdmin></QDocRoot>"
            )
        };
        let app: Router = Router::new().route("/cgi-bin/authLogin.cgi", axum::routing::get(login));
        tokio::spawn(async move { axum::serve(qts, app).await });

        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let page = Page::new(
            Some(&qts_url),
            Box::new(|| Status {
                name: "<nas>".into(),
                allow_actions: false,
                code: "ABCD-EFGH".into(),
                line: "gemello://x?id=1&token=abcdefgh".into(),
                hubs: vec!["desk".into()],
                busy: false,
                roots: vec![Root {
                    path: "/share/Photos".into(),
                    mode: Mode::Watching,
                    scanned: Some(now_secs()),
                    error: None,
                }],
            }),
        );
        tokio::spawn(serve(l, page));

        let ok = get(
            addr,
            "cookie: NAS_SID=good\r\naccept-language: fr-FR,en\r\n",
        )
        .await;
        assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
        for want in [
            "ABCD-EFGH",
            "/share/Photos",
            "desk",
            "&lt;nas&gt;",
            "Dossiers indexés",
        ] {
            assert!(ok.contains(want), "missing {want}: {ok}");
        }
        for cookies in ["", "cookie: NAS_SID=user\r\n"] {
            let no = get(addr, cookies).await;
            assert!(no.starts_with("HTTP/1.1 401"), "{no}");
            for secret in ["ABCD", "abcdefgh", "/share", "desk", "nas&gt;"] {
                assert!(!no.contains(secret), "leaks {secret}: {no}");
            }
        }
    }
}
