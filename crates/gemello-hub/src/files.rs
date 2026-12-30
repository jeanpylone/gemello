//! A file's contents, for its preview: pictures, video and sound players,
//! PDF, the start of a text. Served in parts (HTTP ranges) so that players can
//! seek in large files. Files of other machines are read there, when opened.

use std::time::Duration;

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use gemello_agent::client;
use gemello_core::report;
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::{AppState, query};

/// What the browser is told a file is. Anything that could run in the page
/// (HTML, scripts) is served as plain text.
fn served_type(path: &std::path::Path) -> String {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    match (mime.type_().as_str(), mime.subtype().as_str()) {
        ("image" | "video" | "audio", _) | ("application", "pdf") => mime.to_string(),
        ("text", _)
        | ("application", "json" | "xml" | "javascript" | "x-sh" | "toml" | "x-yaml") => {
            "text/plain; charset=utf-8".into()
        }
        _ => "application/octet-stream".into(),
    }
}

/// The one range of a `Range` header (`bytes=a-b`, `bytes=a-`, `bytes=-n`):
/// `None` when there is none or it cannot be read (the whole file is then
/// served), `Some(Err)` when it lies outside the file.
fn range(header: &str, len: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = header.strip_prefix("bytes=")?.trim();
    if spec.contains(',') {
        return None;
    }
    let (a, b) = spec.split_once('-')?;
    let (a, b) = (a.trim(), b.trim());
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        if n == 0 {
            return Some(Err(()));
        }
        (len.saturating_sub(n), len.checked_sub(1)?)
    } else {
        let start: u64 = a.parse().ok()?;
        let end = if b.is_empty() {
            len.saturating_sub(1)
        } else {
            b.parse::<u64>().ok()?.min(len.saturating_sub(1))
        };
        (start, end)
    };
    if start >= len || end < start {
        return Some(Err(()));
    }
    Some(Ok((start, end)))
}

/// What to send of a file of `len` bytes: status, first byte, how many.
fn part(headers: &HeaderMap, len: u64) -> Result<(StatusCode, u64, u64), Box<Response>> {
    let wanted = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| range(v, len));
    match wanted {
        Some(Ok((a, b))) => Ok((StatusCode::PARTIAL_CONTENT, a, b - a + 1)),
        Some(Err(())) => Err(Box::new(
            (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{len}"))],
            )
                .into_response(),
        )),
        None => Ok((StatusCode::OK, 0, len)),
    }
}

/// Where a file is read from.
enum Source {
    Here(std::path::PathBuf),
    There(report::RemoteFile),
}

/// On this machine if it can be reached here (or a copy of it), else on the
/// machine that holds it.
async fn source(s: &AppState, id: i64) -> Option<Source> {
    let index = s.index.clone();
    tokio::task::spawn_blocking(move || {
        let idx = index.get().ok()?;
        if let Some(p) = report::file_path(&idx, id).ok()? {
            return Some(Source::Here(p));
        }
        report::remote_file(&idx, id).ok()?.map(Source::There)
    })
    .await
    .ok()?
}

pub(crate) async fn peek(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    match source(&s, id).await {
        Some(Source::Here(path)) => {
            match tokio::task::spawn_blocking(move || gemello_core::peek::look(&path)).await {
                Ok(p) => Json(p).into_response(),
                Err(_) => StatusCode::NOT_FOUND.into_response(),
            }
        }
        Some(Source::There(f)) => {
            match client::peek(&s.index_path, f.volume_id, f.remote_id).await {
                Ok(p) => Json(p).into_response(),
                Err(e) => (StatusCode::BAD_GATEWAY, format!("{e:#}")).into_response(),
            }
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub(crate) async fn file(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    match source(&s, id).await {
        Some(Source::Here(path)) => here(&path, &headers).await,
        Some(Source::There(f)) => there(&s, f, &headers).await,
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn here(path: &std::path::Path, headers: &HeaderMap) -> Response {
    let Ok(mut f) = tokio::fs::File::open(path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let len = match f.metadata().await {
        Ok(m) if m.is_file() => m.len(),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let (status, start, count) = match part(headers, len) {
        Ok(p) => p,
        Err(r) => return *r,
    };
    if start > 0 && f.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(f.take(count)));
    served(path, status, start, count, len, body)
}

/// The same, passed on from the machine that holds the file.
async fn there(s: &AppState, f: report::RemoteFile, headers: &HeaderMap) -> Response {
    let mut len = f.size;
    // Twice when its size changed since it was indexed.
    for _ in 0..2 {
        let (status, start, count) = match part(headers, len) {
            Ok(p) => p,
            Err(r) => return *r,
        };
        let r = client::read_file(&s.index_path, f.volume_id, f.remote_id, len, start, count);
        let reading = match tokio::time::timeout(Duration::from_secs(30), r).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => return (StatusCode::BAD_GATEWAY, format!("{e:#}")).into_response(),
            Err(_) => return StatusCode::GATEWAY_TIMEOUT.into_response(),
        };
        if reading.size != len {
            len = reading.size;
            continue;
        }
        let (tx, rx) = tokio::sync::mpsc::channel::<Result<Vec<u8>, std::io::Error>>(2);
        tokio::spawn(async move {
            let mut reading = reading;
            loop {
                let next = tokio::select! {
                    n = reading.next() => n,
                    () = tx.closed() => return,
                };
                let part = match next {
                    Ok(Some(data)) => Ok(data),
                    Ok(None) => return,
                    Err(e) => Err(std::io::Error::other(e.to_string())),
                };
                let failed = part.is_err();
                if tx.send(part).await.is_err() || failed {
                    return;
                }
            }
        });
        let body = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
        return served(
            std::path::Path::new(&f.name),
            status,
            start,
            count,
            len,
            body,
        );
    }
    StatusCode::CONFLICT.into_response()
}

fn served(
    name: &std::path::Path,
    status: StatusCode,
    start: u64,
    count: u64,
    len: u64,
    body: Body,
) -> Response {
    let kind = served_type(name);
    let mut out = (status, body).into_response();
    let h = out.headers_mut();
    let mut set = |k: header::HeaderName, v: String| {
        if let Ok(v) = HeaderValue::from_str(&v) {
            h.insert(k, v);
        }
    };
    set(header::CONTENT_LENGTH, count.to_string());
    set(header::ACCEPT_RANGES, "bytes".into());
    set(header::CACHE_CONTROL, "private, max-age=3600".into());
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff".into());
    set(header::CONTENT_DISPOSITION, "inline".into());
    // Opened on its own, nothing it holds may run (the PDF viewer of some
    // browsers will not start in a sandbox: PDF runs no page script anyway).
    if kind != "application/pdf" {
        set(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; sandbox"
                .into(),
        );
    }
    set(header::CONTENT_TYPE, kind);
    if status == StatusCode::PARTIAL_CONTENT {
        set(
            header::CONTENT_RANGE,
            format!("bytes {start}-{}/{len}", start + count - 1),
        );
    }
    out
}

#[derive(Deserialize)]
pub(crate) struct ElsewhereQuery {
    limit: Option<usize>,
}

/// Where the copies of a folder's files are.
pub(crate) async fn elsewhere(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Query(q): Query<ElsewhereQuery>,
) -> Response {
    query(s, move |idx| {
        report::elsewhere(idx, id, q.limit.unwrap_or(30).min(200))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::range;

    #[test]
    fn ranges() {
        assert_eq!(range("bytes=0-", 100), Some(Ok((0, 99))));
        assert_eq!(range("bytes=10-19", 100), Some(Ok((10, 19))));
        assert_eq!(range("bytes=90-200", 100), Some(Ok((90, 99))));
        assert_eq!(range("bytes=-10", 100), Some(Ok((90, 99))));
        assert_eq!(range("bytes=-500", 100), Some(Ok((0, 99))));
        assert_eq!(range("bytes=100-", 100), Some(Err(())));
        assert_eq!(range("bytes=0-1,5-6", 100), None);
        assert_eq!(range("items=0-1", 100), None);
        assert_eq!(range("bytes=0-", 0), Some(Err(())));
    }
}
