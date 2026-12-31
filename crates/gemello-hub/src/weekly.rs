//! What a week changed: on the home page, and as a notification on the
//! desktop of this machine (in the system log of a NAS) for who asked for it.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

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
    /// Where this machine can show notifications, if it can.
    place: Option<Place>,
    on: bool,
}

pub async fn get(State(s): State<AppState>) -> Response {
    query(s, |idx| {
        Ok(View {
            week: usage::week(idx, usage::today())?,
            place: place(),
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
            anyhow::ensure!(place().is_some(), "no notifications on this machine");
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
        if last.is_some_and(|d| usage::today() < d + 7) || place().is_none() {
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

/// Where a notification of this machine goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Place {
    /// The desktop of a user.
    Desktop,
    /// The system log of a QNAP NAS.
    Qts,
}

/// The tool of QTS that writes to its system log.
const LOG_TOOL: &str = "/sbin/log_tool";

fn place() -> Option<Place> {
    if cfg!(any(target_os = "macos", windows)) {
        return Some(Place::Desktop);
    }
    static TOOL: OnceLock<bool> = OnceLock::new();
    if Path::new(LOG_TOOL).exists() {
        return Some(Place::Qts);
    }
    // Not a service running as root.
    (std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
        && *TOOL.get_or_init(|| run(Command::new("notify-send").arg("--version")).is_ok()))
    .then_some(Place::Desktop)
}

fn notify(title: &str, text: &str) -> anyhow::Result<()> {
    if cfg!(windows) {
        return toast(title, text);
    }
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
    if place() == Some(Place::Qts) {
        return run(Command::new(LOG_TOOL).args(log_args(text)));
    }
    run(Command::new("notify-send").args(["-a", "Gemello", "-i", "gemello", "--", title, text]))
}

/// An information (`-t 0`) of Gemello, as in `gemello.sh`.
fn log_args(text: &str) -> [&str; 8] {
    ["-t", "0", "-N", "Gemello", "-G", "Weekly", "-a", text]
}

/// Through the PowerShell that comes with Windows (5.1: the later ones cannot
/// use these types). The words are in the environment, not in the script. The
/// key in the registry gives the notification its name.
fn toast(title: &str, text: &str) -> anyhow::Result<()> {
    const SCRIPT: &str = r"
$ErrorActionPreference = 'Stop'
$id = 'Gemello'
$key = 'HKCU:\Software\Classes\AppUserModelId\' + $id
if (-not (Test-Path $key)) { New-Item -Path $key -Force | Out-Null }
Set-ItemProperty -Path $key -Name DisplayName -Value 'Gemello'
$null = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
$null = [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom, ContentType = WindowsRuntime]
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml('<toast><visual><binding template=''ToastGeneric''><text/><text/></binding></visual></toast>')
$t = $xml.GetElementsByTagName('text')
$null = $t.Item(0).AppendChild($xml.CreateTextNode($env:GEMELLO_TITLE))
$null = $t.Item(1).AppendChild($xml.CreateTextNode($env:GEMELLO_TEXT))
$n = New-Object Windows.UI.Notifications.ToastNotification $xml
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($id).Show($n)
";
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let shell = Path::new(&root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut cmd = Command::new(shell);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no window
    run(cmd
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("GEMELLO_TITLE", title)
        .env("GEMELLO_TEXT", text))
}

fn run(cmd: &mut Command) -> anyhow::Result<()> {
    let ok = gemello_core::similar::run_for(cmd.stdin(Stdio::null()), 30);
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

    #[test]
    fn in_the_log_of_a_nas() {
        let args = super::log_args("-1.5 GiB");
        assert_eq!(args[6..], ["-a", "-1.5 GiB"]);
    }

    #[cfg(windows)]
    #[test]
    fn on_a_windows_desktop() {
        super::notify("Gemello: <a> & 'b'", "é \"$env:PATH\" $(exit 3)").unwrap();
    }
}
