//! Gemello hub: aggregates indexes, runs the analysis, serves the HTTP API and
//! the embedded web UI (see SPEC §4 and §7).

use std::net::SocketAddr;

use axum::{
    Json, Router,
    http::{StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::get,
};
use rust_embed::RustEmbed;
use serde::Serialize;

/// Default address of the hub: loopback only until authentication exists.
pub const DEFAULT_BIND: &str = "127.0.0.1:7460";

/// Compiled web UI (`web/build`). Missing in a fresh checkout until
/// `npm run build` has been run in `web/`; the API still works without it.
#[derive(RustEmbed)]
#[folder = "../../web/build"]
#[allow_missing = true]
struct WebAssets;

#[derive(Serialize)]
struct Health {
    status: &'static str,
    version: &'static str,
}

async fn health() -> Json<Health> {
    Json(Health {
        status: "ok",
        version: gemello_core::VERSION,
    })
}

async fn static_handler(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    if let Some(file) = WebAssets::get(path) {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        return ([(header::CONTENT_TYPE, mime.as_ref())], file.data).into_response();
    }
    // SPA fallback: unknown routes are handled client-side.
    match WebAssets::get("index.html") {
        Some(index) => ([(header::CONTENT_TYPE, "text/html")], index.data).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            "Web UI not built: run `npm install && npm run build` in web/",
        )
            .into_response(),
    }
}

pub fn router() -> Router {
    Router::new()
        .route("/api/health", get(health))
        .fallback(static_handler)
}

/// Runs the hub until Ctrl-C.
pub async fn serve(addr: SocketAddr) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("Gemello hub listening on http://{}", listener.local_addr()?);
    axum::serve(listener, router())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
