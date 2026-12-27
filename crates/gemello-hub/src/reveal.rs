//! Shows a file or a folder in the file manager of the machine the hub runs
//! on (Files, Finder, Explorer), the file selected in its folder.
//!
//! Only when the hub listens on loopback: the browser is then on this machine
//! and the window opens in front of its user. A file is never opened itself,
//! only the folder it is in.

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use std::path::{Path, PathBuf};

use crate::AppState;

#[derive(Deserialize)]
pub(crate) struct Reveal {
    path: String,
}

pub(crate) async fn reveal(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(r): Json<Reveal>,
) -> Response {
    // Only from Gemello's own pages.
    if !s.reveal || !headers.contains_key("x-gemello") {
        return StatusCode::FORBIDDEN.into_response();
    }
    let path = PathBuf::from(r.path);
    if !path.is_absolute() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let res = tokio::task::spawn_blocking(move || {
        let meta = std::fs::metadata(&path).ok()?;
        Some(show(&path, meta.is_dir()))
    })
    .await;
    match res {
        Ok(Some(Ok(()))) => StatusCode::NO_CONTENT.into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Ok(Some(Err(e))) => {
            tracing::warn!("file manager not opened: {e:#}");
            (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// `file://` URI of an absolute path, everything but unreserved characters
/// and `/` percent-encoded (commas too: dbus-send splits arrays on them).
#[cfg(all(unix, any(test, not(target_os = "macos"))))]
fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            uri.push(b as char);
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

#[cfg(all(unix, not(target_os = "macos")))]
fn show(path: &Path, dir: bool) -> anyhow::Result<()> {
    use std::process::{Command, Stdio};
    // The desktop's file manager (Nautilus, Dolphin, Nemo, Caja, Thunar…)
    // through the freedesktop interface: opens the folder, selects the file.
    let method = if dir { "ShowFolders" } else { "ShowItems" };
    let shown = Command::new("dbus-send")
        .args([
            "--session",
            "--print-reply",
            "--reply-timeout=5000",
            "--dest=org.freedesktop.FileManager1",
            "/org/freedesktop/FileManager1",
            &format!("org.freedesktop.FileManager1.{method}"),
            &format!("array:string:{}", file_uri(path)),
            "string:",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if shown {
        return Ok(());
    }
    // Otherwise the folder, with whatever opens folders.
    let folder = if dir {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    let status = Command::new("xdg-open")
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    anyhow::ensure!(status.success(), "xdg-open failed ({status})");
    Ok(())
}

#[cfg(target_os = "macos")]
fn show(path: &Path, dir: bool) -> anyhow::Result<()> {
    let mut cmd = std::process::Command::new("open");
    if !dir {
        // Reveal in Finder.
        cmd.arg("-R");
    }
    let status = cmd.arg(path).status()?;
    anyhow::ensure!(status.success(), "open failed ({status})");
    Ok(())
}

#[cfg(windows)]
fn show(path: &Path, dir: bool) -> anyhow::Result<()> {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("explorer.exe");
    if dir {
        cmd.arg(path);
    } else {
        // Explorer wants the quotes after the comma, which the usual
        // argument quoting would not give.
        cmd.raw_arg(format!("/select,\"{}\"", path.display()));
    }
    // Explorer's exit code says nothing (1 when all went well).
    cmd.spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(unix)]
    fn uri_is_escaped() {
        assert_eq!(
            super::file_uri(std::path::Path::new("/home/a b/x,y é.txt")),
            "file:///home/a%20b/x%2Cy%20%C3%A9.txt"
        );
    }
}
