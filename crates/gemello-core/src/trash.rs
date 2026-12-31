//! The trash of the desktop (Linux: the freedesktop.org specification;
//! macOS: `~/.Trash`), instead of Gemello's own quarantine. A file only ever
//! goes to a trash of its own disk: a `rename`, nothing is copied.

use std::path::{Path, PathBuf};

/// This machine has a trash Gemello can use: the desktop of a user, not a
/// service running as root (a NAS).
pub fn available() -> bool {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        !rustix::process::geteuid().is_root() && home().is_some()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    false
}

/// The trash of the user's own folder: never indexed.
pub fn home() -> Option<PathBuf> {
    let user = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|h| h.is_absolute())?;
    if cfg!(target_os = "macos") {
        return Some(user.join(".Trash"));
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|d| d.is_absolute())
        .unwrap_or_else(|| user.join(".local/share"));
    Some(data.join("Trash"))
}

/// Moves `path` to the trash of its disk; returns where it is now.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn put(path: &Path) -> std::io::Result<PathBuf> {
    let canon = std::fs::canonicalize(path)?;
    let home = home().ok_or(std::io::ErrorKind::NotFound)?;
    if dev(existing(&home)) == dev(canon.parent().unwrap_or(&canon)) {
        return put_in(&canon, &home, None);
    }
    let uid = rustix::process::geteuid().as_raw();
    if cfg!(target_os = "macos") {
        return put_in(
            &canon,
            &top_of(&canon).join(format!(".Trashes/{uid}")),
            None,
        );
    }
    let top = crate::volume::locate(&canon)?.mount.mount_point;
    put_in(&canon, &top.join(format!(".Trash-{uid}")), Some(&top))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn put(_: &Path) -> std::io::Result<PathBuf> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// The closest folder that exists.
#[cfg(unix)]
fn existing(p: &Path) -> &Path {
    p.ancestors().find(|a| a.is_dir()).unwrap_or(p)
}

/// The highest folder on the same disk (mounts are not listed on macOS).
#[cfg(unix)]
fn top_of(p: &Path) -> &Path {
    let parent = p.parent().unwrap_or(p);
    let disk = dev(parent);
    parent
        .ancestors()
        .take_while(|a| dev(a) == disk)
        .last()
        .unwrap_or(parent)
}

#[cfg(unix)]
fn dev(p: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).ok().map(|m| m.dev())
}

/// `top`: the trash of another disk than the user's, where paths are kept
/// relative to the top of that disk.
#[cfg(unix)]
fn put_in(path: &Path, trash: &Path, top: Option<&Path>) -> std::io::Result<PathBuf> {
    use std::fs;
    use std::io::{Error, ErrorKind, Write};
    use std::os::unix::fs::DirBuilderExt;
    let private = |d: &Path| fs::DirBuilder::new().recursive(true).mode(0o700).create(d);
    if path.starts_with(trash) {
        return Err(Error::new(ErrorKind::InvalidInput, "already in the trash"));
    }
    if fs::symlink_metadata(trash).is_ok_and(|m| m.is_symlink()) && top.is_some() {
        return Err(Error::new(ErrorKind::InvalidInput, "the trash is a link"));
    }
    let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
    let numbered = |n: u32| {
        let mut s = name.to_owned();
        if n > 1 {
            s.push(format!(".{n}"));
        }
        s
    };
    if cfg!(target_os = "macos") {
        private(trash)?;
        let dst = (1..)
            .map(|n| trash.join(numbered(n)))
            .find(|d| fs::symlink_metadata(d).is_err())
            .ok_or(ErrorKind::AlreadyExists)?;
        fs::rename(path, &dst)?;
        return Ok(dst);
    }
    let (files, infos) = (trash.join("files"), trash.join("info"));
    private(&files)?;
    private(&infos)?;
    let origin = top.and_then(|t| path.strip_prefix(t).ok()).unwrap_or(path);
    let now = crate::util::local_time(crate::util::now_secs());
    let (y, m, d) = crate::util::civil(now);
    let s = now.rem_euclid(86_400);
    let text = format!(
        "[Trash Info]\nPath={}\nDeletionDate={y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}\n",
        encode(origin),
        s / 3600,
        s / 60 % 60,
        s % 60
    );
    for n in 1..100_000 {
        let name = numbered(n);
        let dst = files.join(&name);
        // Its description is what reserves the name.
        let info = info_of(&infos, &name);
        let mut f = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info)
        {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        if fs::symlink_metadata(&dst).is_ok() {
            drop(f);
            fs::remove_file(&info)?;
            continue;
        }
        let r = f
            .write_all(text.as_bytes())
            .and_then(|()| fs::rename(path, &dst));
        if let Err(e) = r {
            let _ = fs::remove_file(&info);
            return Err(e);
        }
        return Ok(dst);
    }
    Err(ErrorKind::AlreadyExists.into())
}

#[cfg(unix)]
fn info_of(infos: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let mut n = name.to_owned();
    n.push(".trashinfo");
    infos.join(n)
}

/// Forgets the description of a file taken out of a trash.
pub(crate) fn taken_out(was: &Path) {
    #[cfg(unix)]
    if let (Some(files), Some(name)) = (was.parent(), was.file_name())
        && files.file_name().is_some_and(|n| n == "files")
        && let Some(trash) = files.parent()
        && std::fs::symlink_metadata(was).is_err()
    {
        let _ = std::fs::remove_file(info_of(&trash.join("info"), name));
    }
    #[cfg(not(unix))]
    let _ = was;
}

/// As in a URL.
#[cfg(unix)]
fn encode(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::new();
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn top_of_a_disk() {
        assert_eq!(top_of(Path::new("/proc/self/status")), Path::new("/proc"));
    }

    #[test]
    fn put_and_take_out() {
        let dir = tempfile::tempdir().unwrap();
        let top = fs::canonicalize(dir.path()).unwrap();
        let trash = top.join(".Trash-1000");
        let a = top.join("été 1.txt");
        for text in ["one", "two"] {
            fs::write(&a, text).unwrap();
            put_in(&a, &trash, Some(&top)).unwrap();
        }
        assert!(!a.exists());
        let dst = trash.join("files/été 1.txt.2");
        assert_eq!(fs::read_to_string(&dst).unwrap(), "two");
        let info = trash.join("info/été 1.txt.2.trashinfo");
        let text = fs::read_to_string(&info).unwrap();
        assert!(
            text.starts_with("[Trash Info]\nPath=%C3%A9t%C3%A9%201.txt\nDeletionDate=20"),
            "{text}"
        );
        fs::rename(&dst, &a).unwrap();
        taken_out(&dst);
        assert!(!info.exists() && trash.join("info/été 1.txt.trashinfo").exists());
        assert!(put_in(&trash.join("files/été 1.txt"), &trash, Some(&top)).is_err());
    }
}
