//! The agent's own page (`--web`): state, hubs asking to pair, settings.
//!
//! Everything is for signed-in QTS administrators; anybody else only learns
//! that an agent runs here. Plain forms, no script. QTS's cookies are not
//! `SameSite`: each form carries a secret another site cannot know.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, bail, ensure};
use axum::{
    Form, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use gemello_core::autoscan::Mode;
use gemello_core::util::now_secs;
use serde::Deserialize;

use crate::qts::Qts;
use crate::server::Options;

pub struct Root {
    pub path: PathBuf,
    pub mode: Mode,
    pub scanned: Option<i64>,
    pub error: Option<String>,
}

pub struct Hub {
    pub id: String,
    pub name: String,
}

pub struct Asker {
    pub id: String,
    pub name: String,
    pub from: String,
}

pub struct Status {
    pub options: Options,
    pub hubs: Vec<Hub>,
    pub asking: Vec<Asker>,
    pub busy: bool,
    pub roots: Vec<Root>,
}

/// The agent, as seen from its page.
pub trait Agent: Send + Sync + 'static {
    fn state(&self) -> Status;
    fn answer(&self, hub: &str, accept: bool) -> Result<()>;
    fn unpair(&self, hub: &str) -> Result<()>;
    /// Changes the options: `f` edits them or says why not.
    fn change(&self, f: &mut dyn FnMut(&mut Options) -> Result<()>) -> Result<()>;
}

#[derive(Clone)]
pub struct Page {
    qts: Option<Arc<Qts>>,
    agent: Arc<dyn Agent>,
    /// Carried by every form.
    secret: Arc<String>,
}

impl Page {
    pub fn new(qts: Option<&str>, agent: Arc<dyn Agent>) -> Result<Self> {
        Ok(Self {
            qts: qts.map(|u| Arc::new(Qts::new(u))),
            agent,
            secret: Arc::new(crate::server::new_token()?),
        })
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
        tracing::warn!("page stopped: {e}");
    }
}

fn router(page: Page) -> Router {
    Router::new()
        .route("/", get(home))
        .route("/settings", get(settings))
        .route("/change", post(change))
        .with_state(page)
}

/// Texts in French or English, as the browser prefers.
#[derive(Clone, Copy)]
struct Lang(bool);

impl Lang {
    fn of(headers: &HeaderMap) -> Self {
        Self(
            headers
                .get(header::ACCEPT_LANGUAGE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.trim_start().to_ascii_lowercase().starts_with("fr")),
        )
    }
    fn t(self, fr: &'static str, en: &'static str) -> &'static str {
        if self.0 { fr } else { en }
    }
}

async fn home(State(p): State<Page>, headers: HeaderMap) -> Response {
    let l = Lang::of(&headers);
    if !p.is_admin(&headers).await {
        return signed_out(p.qts.is_some(), l);
    }
    let (agent, secret) = (p.agent.clone(), p.secret.clone());
    blocking(l, true, move || Ok(home_body(&agent.state(), &secret, l))).await
}

#[derive(Deserialize)]
struct At {
    at: Option<String>,
}

async fn settings(State(p): State<Page>, Query(q): Query<At>, headers: HeaderMap) -> Response {
    let l = Lang::of(&headers);
    if !p.is_admin(&headers).await {
        return signed_out(p.qts.is_some(), l);
    }
    let (agent, secret) = (p.agent.clone(), p.secret.clone());
    blocking(l, false, move || {
        settings_body(&agent.state(), q.at.map(PathBuf::from), &secret, l)
    })
    .await
}

#[derive(Deserialize)]
struct Change {
    secret: String,
    what: String,
    /// Device ID of a hub.
    #[serde(default)]
    hub: String,
    /// A folder.
    #[serde(default)]
    path: String,
    /// The folder shown when it was chosen.
    #[serde(default)]
    at: String,
    #[serde(default)]
    name: String,
    /// Checkboxes: absent when not checked.
    actions: Option<String>,
    watch: Option<String>,
}

async fn change(State(p): State<Page>, headers: HeaderMap, Form(c): Form<Change>) -> Response {
    let l = Lang::of(&headers);
    if !p.is_admin(&headers).await {
        return signed_out(p.qts.is_some(), l);
    }
    if !crate::server::same_secret(&c.secret, &p.secret) {
        // Also after a restart of the agent, with an older page.
        return page(
            StatusCode::FORBIDDEN,
            &problem(
                l.t(
                    "Cette page a expiré : revenez en arrière et rechargez-la.",
                    "This page has expired: go back and reload it.",
                ),
                l,
            ),
            l,
            false,
        );
    }
    let back = if matches!(c.what.as_str(), "accept" | "refuse" | "unpair") {
        "/".to_string()
    } else if c.at.is_empty() {
        "/settings".to_string()
    } else {
        format!("/settings?at={}", encode(&c.at))
    };
    let agent = p.agent.clone();
    match tokio::task::spawn_blocking(move || apply(&*agent, &c)).await {
        Ok(Ok(())) => Redirect::to(&back).into_response(),
        Ok(Err(e)) => page(
            StatusCode::BAD_REQUEST,
            &problem(&format!("{e:#}"), l),
            l,
            false,
        ),
        Err(e) => page(
            StatusCode::INTERNAL_SERVER_ERROR,
            &problem(&e.to_string(), l),
            l,
            false,
        ),
    }
}

fn apply(agent: &dyn Agent, c: &Change) -> Result<()> {
    match c.what.as_str() {
        "accept" => agent.answer(&c.hub, true),
        "refuse" => agent.answer(&c.hub, false),
        "unpair" => agent.unpair(&c.hub),
        "add" => {
            let dir = std::fs::canonicalize(&c.path)?;
            ensure!(dir.is_dir(), "{} is not a folder", dir.display());
            ensure!(
                dir.parent().is_some(),
                "the whole system cannot be indexed: choose folders"
            );
            agent.change(&mut |o| {
                ensure!(
                    !o.roots.iter().any(|r| dir.starts_with(r)),
                    "{} is already indexed",
                    dir.display()
                );
                // It replaces the folders it contains.
                o.roots.retain(|r| !r.starts_with(&dir));
                o.roots.push(dir.clone());
                Ok(())
            })
        }
        "remove" => agent.change(&mut |o| {
            o.roots.retain(|r| r != Path::new(&c.path));
            Ok(())
        }),
        "options" => agent.change(&mut |o| {
            let name: String = c.name.trim().chars().filter(|c| !c.is_control()).collect();
            ensure!(
                (1..=40).contains(&name.chars().count()),
                "the name must have 1 to 40 characters"
            );
            o.name = name;
            o.allow_actions = c.actions.is_some();
            o.watch = c.watch.is_some();
            Ok(())
        }),
        other => bail!("unknown change {other:?}"),
    }
}

// --- pages ----------------------------------------------------------------

async fn blocking(
    l: Lang,
    refresh: bool,
    f: impl FnOnce() -> Result<String> + Send + 'static,
) -> Response {
    match tokio::task::spawn_blocking(f).await {
        Ok(Ok(body)) => page(StatusCode::OK, &body, l, refresh),
        Ok(Err(e)) => page(
            StatusCode::BAD_REQUEST,
            &problem(&format!("{e:#}"), l),
            l,
            false,
        ),
        Err(e) => page(
            StatusCode::INTERNAL_SERVER_ERROR,
            &problem(&e.to_string(), l),
            l,
            false,
        ),
    }
}

fn page(code: StatusCode, body: &str, l: Lang, refresh: bool) -> Response {
    let refresh = if refresh {
        r#"<meta http-equiv="refresh" content="5">"#
    } else {
        ""
    };
    let html = format!(
        r#"<!doctype html>
<html lang="{}"><head><meta charset="utf-8">{refresh}
<meta name="viewport" content="width=device-width, initial-scale=1"><title>Gemello</title>
<style>:root{{color-scheme:light dark;--a:light-dark(#2459d3,#8fb0ff);--bad:light-dark(#b3261e,#ff9d94)}}
body{{font:15px/1.5 Inter,system-ui,sans-serif;max-width:680px;margin:40px auto;padding:0 16px}}
h1{{font-size:22px;margin:0}}h2{{font-size:15px;margin:28px 0 6px}}p{{margin:6px 0}}a{{color:var(--a)}}
ul{{list-style:none;margin:0;padding:0}}li{{display:flex;align-items:center;gap:12px;padding:8px 0;border-top:1px solid #8884}}
li>:first-child{{flex:1;min-width:0;overflow-wrap:anywhere}}form{{margin:0}}
small{{opacity:.7;display:block}}code{{font:12.5px ui-monospace,monospace}}
button{{font:inherit;font-size:13px;padding:4px 12px;border:1px solid #8886;border-radius:6px;background:none;cursor:pointer}}
button.go{{background:#2459d3;border-color:#2459d3;color:#fff}}
.ask{{border:1px solid var(--a);border-radius:8px;padding:12px 16px;margin:16px 0}}.ask form{{display:inline-block;margin:8px 8px 0 0}}
.field{{display:block;margin:10px 0}}input[type=text]{{font:inherit;padding:4px 8px;width:240px}}.bad{{color:var(--bad);opacity:1}}</style></head>
<body>{body}</body></html>
"#,
        l.t("fr", "en")
    );
    (
        code,
        [
            (header::CACHE_CONTROL, "no-store"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
            ),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        Html(html),
    )
        .into_response()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// One button changing one thing.
fn button(secret: &str, what: &str, fields: &[(&str, &str)], label: &str, class: &str) -> String {
    let mut h = format!(
        r#"<form method="post" action="/change"><input type="hidden" name="secret" value="{secret}"><input type="hidden" name="what" value="{what}">"#
    );
    for (k, v) in fields {
        h += &format!(r#"<input type="hidden" name="{k}" value="{}">"#, escape(v));
    }
    h + &format!(r#"<button class="{class}">{label}</button></form>"#)
}

fn problem(msg: &str, l: Lang) -> String {
    format!(
        r#"<h1>Gemello</h1><p class="bad">{}</p><p><a href="/">{}</a></p>"#,
        escape(msg),
        l.t("Retour", "Back")
    )
}

fn signed_out(qts: bool, l: Lang) -> Response {
    let how = if qts {
        l.t(
            "Connectez-vous à QTS en administrateur dans ce navigateur, puis rechargez cette page.",
            "Sign in to QTS as an administrator in this browser, then reload this page.",
        )
    } else {
        l.t(
            "Le code d’appairage figure dans le journal de l’agent.",
            "The pairing code is in the agent’s log.",
        )
    };
    page(
        StatusCode::UNAUTHORIZED,
        &format!(
            "<h1>{}</h1><p>{how}</p>",
            l.t(
                "L’agent Gemello est en marche",
                "The Gemello agent is running"
            )
        ),
        l,
        false,
    )
}

/// The start of a device ID, compared by eye on both screens (80 bits).
fn fingerprint(id: &str) -> String {
    id.split('-').take(4).collect::<Vec<_>>().join("-")
}

fn home_body(s: &Status, secret: &str, l: Lang) -> String {
    let mut h = format!(
        r#"<h1>{}</h1><p>Gemello {} · {} · {}</p>"#,
        escape(&s.options.name),
        gemello_core::VERSION,
        if s.busy {
            l.t("analyse en cours", "working")
        } else {
            l.t("en marche", "running")
        },
        if s.options.allow_actions {
            l.t(
                "les hubs associés peuvent modifier les fichiers",
                "paired hubs may change files",
            )
        } else {
            l.t(
                "les fichiers ne peuvent pas être modifiés",
                "files cannot be changed",
            )
        },
    );
    for a in &s.asking {
        let f = [("hub", a.id.as_str())];
        h += &format!(
            r#"<div class="ask"><strong>{} {}</strong><small>{} · {}</small><p><code>{}</code></p><p>{}</p>{}{}</div>"#,
            escape(&a.name),
            l.t("demande à s’associer", "asks to pair"),
            l.t("depuis", "from"),
            escape(&a.from),
            escape(&fingerprint(&a.id)),
            l.t(
                "N’acceptez que si vous venez de le demander et si le même identifiant s’affiche sur l’autre écran. Ce hub pourra lire l’index et le contenu des fichiers.",
                "Accept only if you have just asked for it and the other screen shows the same ID. This hub will be able to read the index and the content of files.",
            ),
            button(secret, "accept", &f, l.t("Accepter", "Accept"), "go"),
            button(secret, "refuse", &f, l.t("Refuser", "Refuse"), ""),
        );
    }
    h += &format!("<h2>{}</h2>", l.t("Hubs associés", "Paired hubs"));
    if s.hubs.is_empty() {
        h += &format!(
            "<p>{}</p>",
            l.t(
                "Aucun. Sur votre ordinateur, ouvrez Gemello › Réglages › Nœuds et cliquez sur Associer : la demande apparaîtra ici.",
                "None. On your computer, open Gemello › Settings › Nodes and click Pair: the request will show up here.",
            )
        );
    } else {
        h += "<ul>";
        for hub in &s.hubs {
            h += &format!(
                "<li><span>{}<small><code>{}</code></small></span>{}</li>",
                escape(&hub.name),
                escape(&fingerprint(&hub.id)),
                button(
                    secret,
                    "unpair",
                    &[("hub", &hub.id)],
                    l.t("Dissocier", "Unpair"),
                    ""
                ),
            );
        }
        h += "</ul>";
    }
    h += &format!("<h2>{}</h2>", l.t("Dossiers indexés", "Indexed folders"));
    if s.roots.is_empty() {
        h += &format!(
            r#"<p class="bad">{}</p>"#,
            l.t("Aucun dossier.", "No folder.")
        );
    } else {
        h += "<ul>";
        for r in &s.roots {
            h += &format!("<li><span>{}</span></li>", folder_line(r, l));
        }
        h += "</ul>";
    }
    h + &format!(
        r#"<p><a href="/settings">{}</a></p>"#,
        l.t(
            "Choisir les dossiers et régler l’agent",
            "Choose folders and set up the agent"
        )
    )
}

fn folder_line(r: &Root, l: Lang) -> String {
    let mode = match r.mode {
        Mode::Pending => l.t("premier scan à venir", "first scan pending"),
        Mode::Watching => l.t("suivi en direct", "watched live"),
        Mode::Polling => l.t("rescanné régulièrement", "rescanned regularly"),
        Mode::Offline => l.t("hors ligne", "offline"),
    };
    let mut h = format!("{}<small>{mode}", escape(&r.path.to_string_lossy()));
    if let Some(at) = r.scanned {
        let min = (now_secs() - at).max(0) / 60;
        h += &if l.0 {
            format!(" · dernier scan il y a {min} min")
        } else {
            format!(" · last scan {min} min ago")
        };
    }
    h += "</small>";
    if let Some(e) = &r.error {
        h += &format!(r#"<small class="bad">{}</small>"#, escape(e));
    }
    h
}

/// Where choosing starts: the shares on QTS.
fn first_folder() -> PathBuf {
    let shares = Path::new("/share");
    if shares.is_dir() {
        shares
    } else {
        Path::new("/")
    }
    .to_path_buf()
}

fn settings_body(s: &Status, at: Option<PathBuf>, secret: &str, l: Lang) -> Result<String> {
    let at = at.unwrap_or_else(first_folder);
    let shown = at.to_string_lossy().into_owned();
    ensure!(at.is_absolute(), "{shown} is not an absolute path");
    let mut h = format!(
        r#"<p><a href="/">← {}</a></p><h1>{}</h1><h2>{}</h2>"#,
        escape(&s.options.name),
        l.t("Réglages", "Settings"),
        l.t("Dossiers indexés", "Indexed folders"),
    );
    if s.roots.is_empty() {
        h += &format!("<p>{}</p>", l.t("Aucun dossier.", "No folder."));
    }
    h += "<ul>";
    for r in &s.roots {
        // A name that is not UTF-8 cannot travel in a form.
        let b = r.path.to_str().map_or(String::new(), |p| {
            button(
                secret,
                "remove",
                &[("path", p), ("at", &shown)],
                l.t("Retirer", "Remove"),
                "",
            )
        });
        h += &format!("<li><span>{}</span>{b}</li>", folder_line(r, l));
    }
    h += &format!(
        "</ul><p><small>{}</small></p><h2>{}</h2><p><code>{}</code>",
        l.t(
            "Retirer un dossier l’enlève de l’index ; ses fichiers ne sont pas touchés.",
            "Removing a folder takes it out of the index; its files are not touched.",
        ),
        l.t("Ajouter un dossier", "Add a folder"),
        escape(&shown),
    );
    if let Some(up) = at.parent().and_then(|p| p.to_str()) {
        h += &format!(
            r#" · <a href="/settings?at={}">{}</a>"#,
            encode(up),
            l.t("dossier parent", "parent folder")
        );
    }
    h += "</p><ul>";
    let mut dirs: Vec<String> = std::fs::read_dir(&at)?
        .flatten()
        // Shares are links on QTS: followed.
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.'))
        .collect();
    dirs.sort_by_key(|n| n.to_lowercase());
    for n in &dirs {
        let path = at.join(n);
        let (text, real) = (
            path.to_string_lossy().into_owned(),
            std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone()),
        );
        let b = if s.options.roots.iter().any(|r| real.starts_with(r)) {
            format!("<small>{}</small>", l.t("indexé", "indexed"))
        } else {
            button(
                secret,
                "add",
                &[("path", &text), ("at", &shown)],
                l.t("Ajouter", "Add"),
                "",
            )
        };
        h += &format!(
            r#"<li><a href="/settings?at={}">{}</a>{b}</li>"#,
            encode(&text),
            escape(n)
        );
    }
    h += "</ul>";
    if dirs.is_empty() {
        h += &format!("<p>{}</p>", l.t("Aucun sous-dossier.", "No sub-folder."));
    }
    let checked = |b: bool| if b { " checked" } else { "" };
    h += &format!(
        r#"<h2>{}</h2><form method="post" action="/change"><input type="hidden" name="secret" value="{secret}"><input type="hidden" name="what" value="options"><input type="hidden" name="at" value="{}">
<label class="field">{} <input type="text" name="name" maxlength="40" required value="{}"></label>
<label class="field"><input type="checkbox" name="actions"{}> {}<small>{}</small></label>
<label class="field"><input type="checkbox" name="watch"{}> {}<small>{}</small></label>
<button class="go">{}</button></form>"#,
        l.t("Agent", "Agent"),
        escape(&shown),
        l.t("Nom", "Name"),
        escape(&s.options.name),
        checked(s.options.allow_actions),
        l.t(
            "Autoriser les hubs associés à modifier les fichiers",
            "Let paired hubs change files"
        ),
        l.t(
            "Quarantaine, liens physiques, renommage, déplacement et copie, dans les dossiers indexés seulement.",
            "Quarantine, hard links, renaming, moving and copying, in the indexed folders only.",
        ),
        checked(s.options.watch),
        l.t(
            "Suivre les changements en direct",
            "Watch for changes as they happen"
        ),
        l.t(
            "Sinon, les dossiers sont rescannés régulièrement.",
            "Otherwise the folders are rescanned regularly.",
        ),
        l.t("Enregistrer", "Save"),
    );
    Ok(h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct Fake(Mutex<Options>, Mutex<Vec<String>>);

    impl Agent for Fake {
        fn state(&self) -> Status {
            let options = self.0.lock().unwrap().clone();
            Status {
                hubs: vec![Hub {
                    id: "AAAA-BBBB".into(),
                    name: "desk".into(),
                }],
                asking: vec![Asker {
                    id: "CCCC-DDDD-EEEE-FFFF-GGGG".into(),
                    name: "<laptop>".into(),
                    from: "192.0.2.7".into(),
                }],
                busy: false,
                roots: options
                    .roots
                    .iter()
                    .map(|p| Root {
                        path: p.clone(),
                        mode: Mode::Watching,
                        scanned: Some(now_secs()),
                        error: None,
                    })
                    .collect(),
                options,
            }
        }
        fn answer(&self, hub: &str, accept: bool) -> Result<()> {
            self.1.lock().unwrap().push(format!("{hub}={accept}"));
            Ok(())
        }
        fn unpair(&self, hub: &str) -> Result<()> {
            self.1.lock().unwrap().push(format!("{hub} gone"));
            Ok(())
        }
        fn change(&self, f: &mut dyn FnMut(&mut Options) -> Result<()>) -> Result<()> {
            f(&mut self.0.lock().unwrap())
        }
    }

    async fn call(addr: std::net::SocketAddr, line: &str, headers: &str, body: &str) -> String {
        let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
        s.write_all(
            format!(
                "{line} HTTP/1.1\r\nhost: nas\r\nconnection: close\r\ncontent-type: application/x-www-form-urlencoded\r\ncontent-length: {}\r\n{headers}\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        out
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn for_administrators_only() {
        // A QTS where only the session "good" is an administrator's.
        let qts = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let qts_url = format!("http://{}", qts.local_addr().unwrap());
        let login = |axum::extract::RawQuery(q): axum::extract::RawQuery| async move {
            let admin = u8::from(q.as_deref() == Some("sid=good"));
            format!(
                "<QDocRoot><authPassed><![CDATA[1]]></authPassed><isAdmin><![CDATA[{admin}]]></isAdmin></QDocRoot>"
            )
        };
        let app: Router = Router::new().route("/cgi-bin/authLogin.cgi", get(login));
        tokio::spawn(async move { axum::serve(qts, app).await });

        let dir = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(dir.path()).unwrap();
        let photos = base.join("Photos & co");
        std::fs::create_dir_all(photos.join("2024")).unwrap();
        let agent = Arc::new(Fake(
            Mutex::new(Options {
                name: "<nas>".into(),
                roots: vec![photos.join("2024")],
                allow_actions: false,
                watch: true,
                rescan_hours: 6,
            }),
            Mutex::default(),
        ));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let page = Page::new(Some(&qts_url), agent.clone()).unwrap();
        let secret = page.secret.clone();
        tokio::spawn(serve(l, page));
        let good = "cookie: NAS_SID=good\r\n";

        let home = call(addr, "GET /", good, "").await;
        assert!(home.starts_with("HTTP/1.1 200"), "{home}");
        for want in [
            "&lt;nas&gt;",
            "&lt;laptop&gt;",
            "CCCC-DDDD-EEEE-FFFF<",
            "192.0.2.7",
            "desk",
        ] {
            assert!(home.contains(want), "missing {want}: {home}");
        }
        let at = format!("GET /settings?at={}", encode(base.to_str().unwrap()));
        let set = call(addr, &at, good, "").await;
        assert!(set.contains("Photos &amp; co</a><form"), "{set}");

        // Nobody else sees or changes anything.
        let accept = format!("secret={secret}&what=accept&hub=CCCC");
        for cookies in ["", "cookie: NAS_SID=user\r\n"] {
            for line in ["GET /", "GET /settings", at.as_str(), "POST /change"] {
                let no = call(addr, line, cookies, &accept).await;
                assert!(no.starts_with("HTTP/1.1 401"), "{line}: {no}");
                for leak in ["nas&gt;", "laptop", "CCCC", "desk", "Photos", &secret] {
                    assert!(!no.contains(leak), "{line} leaks {leak}: {no}");
                }
            }
        }
        // Nor does another site, with the administrator's cookies.
        let forged = call(addr, "POST /change", good, "secret=x&what=accept&hub=CCCC").await;
        assert!(forged.starts_with("HTTP/1.1 403"), "{forged}");
        assert!(agent.1.lock().unwrap().is_empty());

        let ok = call(addr, "POST /change", good, &accept).await;
        assert!(ok.starts_with("HTTP/1.1 303"), "{ok}");
        assert_eq!(*agent.1.lock().unwrap(), ["CCCC=true"]);

        // A folder replaces those it contains; unchecked boxes turn off.
        let add = format!(
            "secret={secret}&what=add&path={}",
            encode(photos.to_str().unwrap())
        );
        assert!(
            call(addr, "POST /change", good, &add)
                .await
                .starts_with("HTTP/1.1 303")
        );
        assert!(
            call(addr, "POST /change", good, &add)
                .await
                .starts_with("HTTP/1.1 400")
        );
        let opts = format!("secret={secret}&what=options&name=home&actions=on");
        call(addr, "POST /change", good, &opts).await;
        assert_eq!(
            *agent.0.lock().unwrap(),
            Options {
                name: "home".into(),
                roots: vec![photos],
                allow_actions: true,
                watch: false,
                rescan_hours: 6,
            }
        );
    }
}
