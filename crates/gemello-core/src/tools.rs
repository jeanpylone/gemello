//! ffmpeg and ffprobe: where they are and what they can read.
//!
//! Some systems (QNAP's QTS) ship an ffmpeg without the usual video formats,
//! and keep the complete one of an installed application out of the `PATH`.
//! The first complete one is used; else the one at hand, for what it reads.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// What the ffmpeg found can do, the least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Missing,
    /// Without the usual video formats.
    Limited,
    Full,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Missing => "missing",
            Level::Limited => "limited",
            Level::Full => "full",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Tools {
    pub level: Level,
    ffmpeg: PathBuf,
    ffprobe: Option<PathBuf>,
}

/// Looked for again after a while, until a complete one is found: it may be
/// installed in the meantime.
const AGAIN: Duration = Duration::from_secs(600);

pub fn tools() -> Arc<Tools> {
    static FOUND: Mutex<Option<(Instant, Arc<Tools>)>> = Mutex::new(None);
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, t)) = &*found
        && (t.level == Level::Full || at.elapsed() < AGAIN)
    {
        return t.clone();
    }
    let t = Arc::new(look(&places()));
    *found = Some((Instant::now(), t.clone()));
    t
}

pub fn level() -> Level {
    tools().level
}

/// An ffmpeg command, `None` without any.
pub fn ffmpeg() -> Option<Command> {
    let t = tools();
    (t.level > Level::Missing).then(|| Command::new(&t.ffmpeg))
}

pub fn ffprobe() -> Option<Command> {
    tools().ffprobe.as_ref().map(Command::new)
}

/// Folders holding ffmpeg, besides those of the `PATH`.
fn places() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = [
        // Homebrew: not in the PATH of a service.
        "/opt/homebrew/bin",
        "/usr/local/bin",
        // Entware, packages for NAS.
        "/opt/bin",
        "/opt/ffmpeg",
        "/opt/ffmpeg/bin",
        "/usr/lib/jellyfin-ffmpeg",
        // QTS itself: limited, but better than none.
        "/usr/local/medialibrary/bin",
        "/mnt/ext/opt/medialibrary/bin",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    // Applications of a QNAP NAS (Emby, Jellyfin, an ffmpeg package...).
    let sub = |p: &Path| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        v.sort();
        v
    };
    if Path::new("/etc/config/qpkg.conf").exists() {
        for app in sub(Path::new("/share"))
            .iter()
            .flat_map(|v| sub(&v.join(".qpkg")))
        {
            out.push(app.join("bin"));
            out.push(app);
        }
    }
    out
}

/// A program outside the `PATH` is only run when nobody but the system's
/// administrator (or this user) can change it: Gemello runs as root on a NAS.
#[cfg(unix)]
fn safe(p: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let me = unsafe { libc::geteuid() };
    // Homebrew lets the group of administrators write in its folders.
    let others = if me == 0 { 0o022 } else { 0o002 };
    let own = |m: std::fs::Metadata| (m.uid() == 0 || m.uid() == me) && m.mode() & others == 0;
    let Ok(real) = p.canonicalize() else {
        return false;
    };
    real.is_file()
        && [p, &real].iter().all(|p| {
            p.parent()
                .and_then(|d| std::fs::metadata(d).ok())
                .is_some_and(own)
        })
        && std::fs::metadata(&real).is_ok_and(own)
}
#[cfg(not(unix))]
fn safe(p: &Path) -> bool {
    p.is_file()
}

fn look(places: &[PathBuf]) -> Tools {
    let mut limited = None;
    let all = std::iter::once(PathBuf::from("ffmpeg"))
        .chain(places.iter().map(|d| d.join("ffmpeg")).filter(|p| safe(p)));
    for p in all {
        match check(&p) {
            Level::Full => return with_probe(Level::Full, p),
            Level::Limited if limited.is_none() => limited = Some(p),
            _ => {}
        }
    }
    match limited {
        Some(p) => with_probe(Level::Limited, p),
        None => Tools {
            level: Level::Missing,
            ffmpeg: PathBuf::new(),
            ffprobe: runs(Path::new("ffprobe")).then(|| "ffprobe".into()),
        },
    }
}

/// The ffprobe beside it, else the one of the `PATH`.
fn with_probe(level: Level, ffmpeg: PathBuf) -> Tools {
    let beside = ffmpeg.with_file_name("ffprobe");
    let ffprobe = [beside, PathBuf::from("ffprobe")]
        .into_iter()
        .find(|p| (p.parent() == Some(Path::new("")) || safe(p)) && runs(p));
    Tools {
        level,
        ffmpeg,
        ffprobe,
    }
}

fn runs(p: &Path) -> bool {
    Command::new(p)
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn check(p: &Path) -> Level {
    let list = |what: &str| {
        Command::new(p)
            .args(["-hide_banner", "-v", "error", what])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    match (list("-decoders"), list("-encoders")) {
        (Some(d), Some(e)) if has(&d, &["h264", "mpeg4", "aac"]) && has(&e, &["mjpeg"]) => {
            Level::Full
        }
        (Some(_), _) => Level::Limited,
        _ => Level::Missing,
    }
}

/// Lines ` V....D h264    H.264 / AVC...`.
fn has(list: &str, names: &[&str]) -> bool {
    names.iter().all(|n| {
        list.lines()
            .any(|l| l.split_whitespace().nth(1) == Some(*n))
    })
}

/// Seconds, then width and height.
type Facts = (Option<f64>, Option<(u32, u32)>);

/// Duration and size of a video as ffmpeg tells them, without ffprobe: it
/// knows them even when it cannot read the pictures.
pub fn describe(path: &Path) -> Option<Facts> {
    let out = ffmpeg()?
        .args(["-hide_banner", "-i"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()
        .ok()?;
    Some(parse(&String::from_utf8_lossy(&out.stderr)))
}

fn parse(said: &str) -> Facts {
    let duration = said.lines().find_map(|l| {
        let t = l.trim().strip_prefix("Duration: ")?.split(',').next()?;
        let mut n = t.split(':').map(|x| x.parse::<f64>().ok());
        let (h, m, s) = (n.next()??, n.next()??, n.next()??);
        Some(h * 3600.0 + m * 60.0 + s).filter(|d| *d > 0.0)
    });
    let size = said
        .lines()
        .filter(|l| l.trim().starts_with("Stream #") && !l.contains("(attached pic)"))
        .find_map(|l| {
            l.split_once("Video: ")?.1.split([' ', ',']).find_map(|w| {
                let (a, b) = w.split_once('x')?;
                // Not the tag of a codec: `0x31637661`.
                (!a.starts_with('0')).then_some(())?;
                Some((a.parse().ok()?, b.parse().ok()?))
            })
        });
    (duration, size)
}

/// Memory of this process, now and at most, in bytes (Linux).
pub fn memory() -> Option<(u64, u64)> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let of = |k: &str| {
        let l = s.lines().find(|l| l.starts_with(k))?;
        l.split_whitespace().nth(1)?.parse::<u64>().ok()
    };
    Some((of("VmRSS:")? * 1024, of("VmHWM:")? * 1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_ffmpeg_says() {
        let said = "Input #0, mov,mp4, from 'a.mp4':
  Duration: 00:01:02.50, start: 0.000000, bitrate: 1205 kb/s
    Stream #0:0(und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo
    Stream #0:1(und): Video: h264 (avc1 / 0x31637661), none, 1920x1080, 29 fps
At least one output file must be specified";
        assert_eq!(parse(said), (Some(62.5), Some((1920, 1080))));
        assert_eq!(parse("  Duration: N/A, bitrate: N/A"), (None, None));
        assert!(has(
            " V....D h264   H.264\n A....D aac  AAC",
            &["h264", "aac"]
        ));
        assert!(!has(" V....D h264_cuvid   H.264 h264", &["h264"]));
    }

    #[cfg(unix)]
    #[test]
    fn a_complete_one_goes_before_a_limited_one() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let make = |name: &str, codecs: &str, mode: u32| {
            let d = dir.path().join(name);
            std::fs::create_dir(&d).unwrap();
            std::fs::set_permissions(&d, PermissionsExt::from_mode(0o755)).unwrap();
            for tool in ["ffmpeg", "ffprobe"] {
                let p = d.join(tool);
                let lines: String = codecs
                    .split(' ')
                    .map(|c| format!("echo ' V....D {c} x'\n"))
                    .collect();
                std::fs::write(&p, format!("#!/bin/sh\n{lines}")).unwrap();
                std::fs::set_permissions(&p, PermissionsExt::from_mode(mode)).unwrap();
            }
            d
        };
        let small = make("small", "mp3 flac", 0o755);
        let open = make("open", "h264 mpeg4 aac mjpeg", 0o777);
        let full = make("full", "h264 mpeg4 aac mjpeg", 0o755);
        assert_eq!(check(&small.join("ffmpeg")), Level::Limited);
        assert_eq!(check(&full.join("ffmpeg")), Level::Full);
        assert_eq!(check(&dir.path().join("none")), Level::Missing);
        // Anybody may change it: not run.
        assert!(!safe(&open.join("ffmpeg")) && safe(&full.join("ffmpeg")));
        let t = look(&[small, open, full.clone()]);
        assert_eq!(t.level, Level::Full);
        // (The one of the PATH when this machine has a complete one.)
        if t.ffmpeg != Path::new("ffmpeg") {
            assert_eq!(t.ffmpeg, full.join("ffmpeg"));
            assert_eq!(t.ffprobe, Some(full.join("ffprobe")));
        }
    }
}
