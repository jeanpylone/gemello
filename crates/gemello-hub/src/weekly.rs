//! What a week changed: on the home page, and as a notification on the
//! desktop of this machine for who asked for it.

use std::process::{Command, Stdio};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use gemello_core::index::IndexError;
use gemello_core::settings::{self, Weekly};
use gemello_core::usage::{self, Week};
use gemello_core::util::human_bytes;
use serde::Serialize;

use crate::{AppState, query, reclaim};

/// Less than that is not worth a notification.
const WORTH: u64 = 100 << 20;

#[derive(Serialize)]
struct View {
    /// `null`: Gemello has not followed the disks for a week yet.
    week: Option<Week>,
    /// This machine can show notifications.
    available: bool,
    on: bool,
}

pub async fn get(State(s): State<AppState>) -> Response {
    query(s, |idx| {
        Ok(View {
            week: usage::week(idx, usage::today())?,
            available: available(),
            on: settings::get::<Weekly>(idx, settings::WEEKLY)?.is_some(),
        })
    })
    .await
}

/// The words of the notification, or `null` for none. The first one is shown
/// at once: who asked sees that it works.
pub async fn put(State(s): State<AppState>, Json(w): Json<Option<Weekly>>) -> Response {
    let res = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        if let Some(w) = &w {
            anyhow::ensure!(available(), "no notifications on this machine");
            show(&s, w)?;
        }
        let idx = s.index.get()?;
        settings::set(&idx, settings::WEEKLY, &w)?;
        settings::set(&idx, settings::WEEKLY_LAST, &usage::today())?;
        Ok(())
    })
    .await;
    match res {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Shows it when a week has passed (called every hour).
pub(crate) fn tell(s: &AppState) -> anyhow::Result<()> {
    let w = {
        let idx = s.index.get()?;
        let Some(w) = settings::get::<Weekly>(&idx, settings::WEEKLY)? else {
            return Ok(());
        };
        let last = settings::get::<i64>(&idx, settings::WEEKLY_LAST)?;
        if last.is_some_and(|d| usage::today() < d + 7) || !available() {
            return Ok(());
        }
        if reclaim(&s.results, &idx)?.reclaimable < WORTH {
            return Ok(());
        }
        // Before showing it: never twice.
        settings::set(&idx, settings::WEEKLY_LAST, &usage::today())?;
        w
    };
    show(s, &w)
}

fn show(s: &AppState, w: &Weekly) -> anyhow::Result<()> {
    let (size, change) = {
        let idx = s.index.get()?;
        numbers(s, &idx)?
    };
    notify(&w.title, &fill(&w.text, &size, &change))
}

fn numbers(s: &AppState, idx: &gemello_core::Index) -> Result<(String, String), IndexError> {
    let size = human_bytes(reclaim(&s.results, idx)?.reclaimable);
    let change = usage::week(idx, usage::today())?.map_or(0, |w| w.dup_bytes);
    let sign = match change {
        0 => "",
        1.. => "+",
        _ => "−",
    };
    Ok((
        size,
        format!("{sign}{}", human_bytes(change.unsigned_abs())),
    ))
}

fn fill(text: &str, size: &str, change: &str) -> String {
    text.replace("{size}", size).replace("{change}", change)
}

/// The desktop of a user, not a service running as root (a NAS).
fn available() -> bool {
    if cfg!(target_os = "macos") {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        static TOOL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
            && *TOOL.get_or_init(|| run(Command::new("notify-send").arg("--version")).is_ok())
    }
    #[cfg(not(target_os = "linux"))]
    false
}

fn notify(title: &str, text: &str) -> anyhow::Result<()> {
    if cfg!(target_os = "macos") {
        // The words are arguments, not part of the script.
        return run(Command::new("osascript").args([
            "-e",
            "on run {a, b}",
            "-e",
            "display notification b with title a",
            "-e",
            "end run",
            "--",
            title,
            text,
        ]));
    }
    run(Command::new("notify-send").args(["-a", "Gemello", "-i", "gemello", "--", title, text]))
}

fn run(cmd: &mut Command) -> anyhow::Result<()> {
    let ok = gemello_core::similar::run_for(cmd.stdin(Stdio::null()), 10);
    anyhow::ensure!(ok, "the notification could not be shown");
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn words() {
        assert_eq!(
            super::fill("{size} à libérer ({change})", "1.5 GiB", "+2.0 MiB"),
            "1.5 GiB à libérer (+2.0 MiB)"
        );
    }
}
