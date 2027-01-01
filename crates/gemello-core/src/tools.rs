//! ffmpeg and ffprobe: where they are and what they can read.
//!
//! Some systems (QNAP's QTS) ship an ffmpeg without the usual video formats,
//! and keep the complete one of an installed application out of the `PATH`.
//! The first complete one is used; else the small one Gemello carries on
//! Linux (`carried.rs`); else the one at hand, for what it reads.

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
    ffmpeg: Program,
    ffprobe: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
enum Program {
    None,
    At(PathBuf),
    /// See `carried.rs`.
    #[cfg(carried_ffmpeg)]
    Carried,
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

/// An ffmpeg command reading `path`, `before` and `after` being the options
/// around the input; `None` without any ffmpeg. Its output is a pipe (`-`).
pub fn ffmpeg(path: &Path, before: &[&str], after: &[&str]) -> Option<Command> {
    command(&tools().ffmpeg, path, before, after)
}

fn command(p: &Program, path: &Path, before: &[&str], after: &[&str]) -> Option<Command> {
    match p {
        Program::None => None,
        Program::At(p) => {
            let mut cmd = Command::new(p);
            cmd.args(before)
                .arg("-i")
                .arg(path)
                .args(after)
                .stdin(Stdio::null());
            Some(cmd)
        }
        #[cfg(carried_ffmpeg)]
        Program::Carried => {
            let file = std::fs::File::open(path).ok()?;
            let all = [before, &["-fd", "0", "-i", "fd:"], after].concat();
            let mut cmd = crate::carried::command(&all)?;
            cmd.stdin(file);
            Some(cmd)
        }
    }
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
    // Runs here? (An old system, or a strict one, may refuse.)
    #[cfg(carried_ffmpeg)]
    {
        let why = match crate::carried::command(&["-version"]).map(|mut c| {
            c.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
        }) {
            Some(Ok(s)) if s.success() => {
                return Tools {
                    level: Level::Full,
                    ffmpeg: Program::Carried,
                    ffprobe: runs(Path::new("ffprobe")).then(|| "ffprobe".into()),
                };
            }
            Some(Ok(s)) => s.to_string(),
            Some(Err(e)) => e.to_string(),
            None => "not kept in memory".into(),
        };
        eprintln!("[gemello] the ffmpeg carried does not run here: {why}");
    }
    match limited {
        Some(p) => with_probe(Level::Limited, p),
        None => Tools {
            level: Level::Missing,
            ffmpeg: Program::None,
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
        ffmpeg: Program::At(ffmpeg),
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

/// What ffmpeg tells of a video.
#[derive(Debug, Default, PartialEq)]
pub struct Facts {
    pub seconds: Option<f64>,
    /// Width and height.
    pub size: Option<(u32, u32)>,
    /// Date, place, camera... of the whole file.
    pub tags: Vec<(String, String)>,
    /// In a few words: "video · h264 · 1920×1080".
    pub streams: Vec<String>,
}

/// What ffprobe would tell, without it. Known even when the pictures cannot
/// be read.
pub fn describe(path: &Path) -> Option<Facts> {
    let out = ffmpeg(path, &["-hide_banner"], &[])?
        .stdout(Stdio::null())
        .output()
        .ok()?;
    Some(parse(&String::from_utf8_lossy(&out.stderr)))
}

fn parse(said: &str) -> Facts {
    let seconds = said.lines().find_map(|l| {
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
    // Those of the file come before its duration, then those of each stream.
    let tags = said
        .lines()
        .skip_while(|l| l.trim() != "Metadata:")
        .skip(1)
        .take_while(|l| l.starts_with("    "))
        .filter_map(|l| {
            let (k, v) = l.split_once(": ")?;
            Some((k.trim().to_string(), v.trim().to_string()))
        })
        .collect();
    let streams = said
        .lines()
        .filter(|l| l.trim().starts_with("Stream #") && !l.contains("(attached pic)"))
        .filter_map(|l| {
            let (kind, rest) = ["Video", "Audio"]
                .iter()
                .find_map(|k| Some((*k, l.split_once(&format!("{k}: "))?.1)))?;
            let mut out = vec![kind.to_lowercase()];
            out.extend(rest.split([' ', ',']).next().map(str::to_string));
            match (kind, size) {
                ("Video", Some((w, h))) => out.push(format!("{w}×{h}")),
                ("Audio", _) => out.extend(
                    rest.split(", ")
                        .find(|w| w.ends_with(" Hz"))
                        .map(str::to_string),
                ),
                _ => {}
            }
            Some(out.join(" · "))
        })
        .collect();
    Facts {
        seconds,
        size,
        tags,
        streams,
    }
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
  Metadata:
    major_brand     : qt
    creation_time   : 2023-06-01T10:20:30.000000Z
    com.apple.quicktime.make: Apple
  Duration: 00:01:02.50, start: 0.000000, bitrate: 1205 kb/s
  Stream #0:0(und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo
    Metadata:
      creation_time   : 1970-01-01T00:00:00Z
  Stream #0:1(und): Video: h264 (avc1 / 0x31637661), none, 1920x1080, 29 fps
At least one output file must be specified";
        let f = parse(said);
        assert_eq!((f.seconds, f.size), (Some(62.5), Some((1920, 1080))));
        assert_eq!(f.tags.len(), 3);
        assert_eq!(
            f.streams,
            ["audio · aac · 48000 Hz", "video · h264 · 1920×1080"]
        );
        assert_eq!(f.tags[1].1, "2023-06-01T10:20:30.000000Z");
        assert_eq!(
            f.tags[2],
            ("com.apple.quicktime.make".into(), "Apple".into())
        );
        let none = parse("  Duration: N/A, bitrate: N/A\n    Metadata:\n");
        assert_eq!(none, Facts::default());
        assert!(has(
            " V....D h264   H.264\n A....D aac  AAC",
            &["h264", "aac"]
        ));
        assert!(!has(" V....D h264_cuvid   H.264 h264", &["h264"]));
    }

    /// Also run as root by the CI: it reads what only root can, without
    /// keeping its rights.
    #[cfg(carried_ffmpeg)]
    #[test]
    fn the_one_carried_reads_a_video() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join("a.mp4");
        let from = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/clip.mp4");
        std::fs::copy(from, &clip).unwrap();
        std::fs::set_permissions(&clip, PermissionsExt::from_mode(0o600)).unwrap();
        let run = |before: &[&str], after: &[&str]| {
            command(&Program::Carried, &clip, before, after)
                .unwrap()
                .output()
                .unwrap()
        };
        let out = run(
            &["-v", "error", "-ss", "2"],
            &[
                "-frames:v",
                "1",
                "-vf",
                "scale=160:-2:out_range=pc,format=yuvj420p",
            ]
            .into_iter()
            .chain(["-c:v", "mjpeg", "-f", "image2pipe", "-"])
            .collect::<Vec<_>>(),
        );
        let said = String::from_utf8_lossy(&out.stderr);
        let img = image::load_from_memory(&out.stdout).unwrap_or_else(|e| panic!("{e}: {said}"));
        assert_eq!((img.width(), img.height()), (160, 120));
        let out = run(
            &["-v", "error"],
            &["-vn", "-ac", "1", "-ar", "5512", "-f", "s16le", "-"],
        );
        assert!(out.stdout.len() > 40_000, "{}", out.stdout.len());
        let f = parse(&String::from_utf8_lossy(
            &run(&["-hide_banner"], &[]).stderr,
        ));
        assert_eq!(f.size, Some((320, 240)));
        assert!(f.seconds.is_some_and(|s| (3.9..4.2).contains(&s)));
        assert!(
            f.tags
                .iter()
                .any(|(k, v)| k == "creation_time" && v.starts_with("2023-06-01"))
        );
        // Its rights.
        let mut child = command(&Program::Carried, &clip, &["-re"], &["-f", "s16le", "-"])
            .unwrap()
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let status = std::fs::read_to_string(format!("/proc/{}/status", child.id())).unwrap();
        let _ = child.kill();
        let _ = child.wait();
        let line = |k: &str| {
            let l = status
                .lines()
                .find(|l| l.starts_with(k))
                .unwrap_or_default();
            l.split_whitespace()
                .skip(1)
                .map(String::from)
                .collect::<Vec<_>>()
        };
        assert_eq!(line("NoNewPrivs:"), ["1"]);
        assert_eq!(line("CapEff:"), ["0000000000000000"]);
        assert!(!line("Uid:").contains(&"0".to_string()), "{status}");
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
        if t.ffmpeg != Program::At("ffmpeg".into()) {
            assert_eq!(t.ffmpeg, Program::At(full.join("ffmpeg")));
            assert_eq!(t.ffprobe, Some(full.join("ffprobe")));
        }
    }
}
