//! A file's contents, for its preview: pictures, video and sound players,
//! PDF, the start of a text. Served in parts (HTTP ranges) so that players can
//! seek in large files.

use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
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

pub(crate) async fn file(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let res = tokio::task::spawn_blocking(move || {
        let idx = s.index.get()?;
        report::file_path(&idx, id)
    })
    .await;
    let Ok(Ok(Some(path))) = res else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(mut f) = tokio::fs::File::open(&path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let len = match f.metadata().await {
        Ok(m) if m.is_file() => m.len(),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let wanted = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| range(v, len));
    let (status, start, end) = match wanted {
        Some(Ok((a, b))) => (StatusCode::PARTIAL_CONTENT, a, b),
        Some(Err(())) => {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{len}"))],
            )
                .into_response();
        }
        None => (StatusCode::OK, 0, len.saturating_sub(1)),
    };
    let count = if len == 0 { 0 } else { end - start + 1 };
    if start > 0 && f.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(f.take(count)));
    let kind = served_type(&path);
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
        set(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"));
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
