//! Copies replaced by a link to the kept one (SPEC F6.2): where each kind of
//! link is possible, and how clones and symbolic links are made and undone.
//! Hard links are made in [`crate::actions`].

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::params;

use crate::index::{Index, IndexError};
use crate::plan::Action;

/// Smaller files are often stored with the records of the file system: they
/// have nothing to share.
const MIN_CLONE: u64 = 4096;

/// File systems without any link, whatever the machine calls them.
fn linkless(fs_type: &str) -> bool {
    let t = fs_type.to_ascii_lowercase();
    t.contains("fat") || t == "msdos"
}

/// File systems where files can share data, on any machine.
fn clones(fs_type: &str) -> bool {
    matches!(fs_type, "apfs" | "btrfs" | "xfs" | "bcachefs" | "ocfs2")
}

struct Vol {
    node: i64,
    fs_type: String,
    /// Read by the hub itself (SFTP, WebDAV, S3): no links there.
    source: bool,
}

/// A copy as far as links are concerned: its volume and file system.
#[derive(Clone, Copy)]
pub(crate) struct At {
    pub volume_id: i64,
    pub dev: Option<i64>,
}

/// What the volumes allow.
pub(crate) struct Links(HashMap<i64, Vol>);

impl Links {
    pub(crate) fn load(index: &Index) -> Result<Self, IndexError> {
        let sources = crate::roles::source_volumes(index)?;
        let vols = index
            .conn
            .prepare_cached("SELECT id, node_id, fs_type FROM volumes")?
            .query_map([], |r| {
                let id = r.get(0)?;
                Ok((
                    id,
                    Vol {
                        node: r.get(1)?,
                        fs_type: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                        source: sources.contains(&id),
                    },
                ))
            })?
            .collect::<Result<_, _>>()?;
        Ok(Self(vols))
    }

    /// `copy` (of `size` bytes) can become this kind of link to `kept`.
    pub(crate) fn possible(&self, action: Action, copy: At, kept: At, size: u64) -> bool {
        let (Some(c), Some(k)) = (self.0.get(&copy.volume_id), self.0.get(&kept.volume_id)) else {
            return false;
        };
        let same = copy.volume_id == kept.volume_id;
        match action {
            Action::Quarantine => true,
            _ if c.source || k.source => false,
            // Two subvolumes of Btrfs share data, but no hard links.
            Action::Hardlink => same && copy.dev == kept.dev && !linkless(&c.fs_type),
            Action::Reflink => same && size >= MIN_CLONE && clones(&c.fs_type),
            // Windows only lets administrators and developers make them.
            Action::Symlink => {
                c.node == k.node
                    && !linkless(&c.fs_type)
                    && !matches!(c.fs_type.as_str(), "ntfs" | "refs")
            }
        }
    }
}

/// The places of these files are to be read again: what they share changed,
/// though neither their dates nor their sizes did.
pub fn forget_places(index: &Index, paths: &[&Path]) -> Result<(), IndexError> {
    for p in paths {
        if let Some((id, _)) = crate::actions::entry_of(index, p) {
            index
                .conn
                .execute("UPDATE entries SET place = NULL WHERE id = ?1", params![id])?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Symbolic links

/// Makes `tmp` a symbolic link to `kept`, as seen from its folder.
pub(crate) fn symlink(kept: &Path, tmp: &Path) -> io::Result<()> {
    let to = link_target(kept, tmp)?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(&to, tmp)?;
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(&to, tmp)?;
    // Followed now, before anything is replaced.
    if crate::actions::same_file(tmp, kept) {
        return Ok(());
    }
    let _ = fs::remove_file(tmp);
    Err(io::Error::other("the link does not lead to the kept copy"))
}

/// Relative on one file system (it follows the disk when mounted elsewhere),
/// absolute otherwise.
#[cfg(unix)]
fn link_target(kept: &Path, tmp: &Path) -> io::Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;

    let kept = fs::canonicalize(kept)?;
    let dir = fs::canonicalize(tmp.parent().unwrap_or(Path::new("/")))?;
    if fs::metadata(&kept)?.dev() != fs::metadata(&dir)?.dev() {
        return Ok(kept);
    }
    let common = kept
        .components()
        .zip(dir.components())
        .take_while(|(a, b)| a == b)
        .count();
    let mut to = PathBuf::new();
    for _ in dir.components().skip(common) {
        to.push("..");
    }
    to.extend(kept.components().skip(common));
    Ok(to)
}

#[cfg(not(unix))]
fn link_target(kept: &Path, _: &Path) -> io::Result<PathBuf> {
    Ok(kept.to_path_buf())
}

// ---------------------------------------------------------------------------
// Clones

/// `path` shares the data of `kept` from now on. The kernel compares both
/// again itself, and the file stays the same one: its dates, rights and
/// attributes do not change.
#[cfg(target_os = "linux")]
pub(crate) fn clone_onto(kept: &Path, path: &Path) -> io::Result<()> {
    use std::os::fd::AsRawFd;

    /// `struct file_dedupe_range` of linux/fs.h, with one destination.
    #[repr(C)]
    struct Range {
        src_offset: u64,
        src_length: u64,
        dest_count: u16,
        reserved1: u16,
        reserved2: u32,
        dest_fd: i64,
        dest_offset: u64,
        bytes_deduped: u64,
        status: i32,
        reserved: u32,
    }
    const FIDEDUPERANGE: u32 = 0xC018_9436;
    /// Btrfs takes no more at once.
    const STEP: u64 = 16 << 20;
    const DIFFERS: i32 = 1;

    let src = fs::File::open(kept)?;
    // Its owner may do it even when it is read only, or a running program.
    let dst = fs::File::options()
        .read(true)
        .write(true)
        .open(path)
        .or_else(|_| fs::File::open(path))?;
    let len = src.metadata()?.len();
    let mut at = 0;
    while at < len {
        let mut r = Range {
            src_offset: at,
            src_length: STEP.min(len - at),
            dest_count: 1,
            reserved1: 0,
            reserved2: 0,
            dest_fd: i64::from(dst.as_raw_fd()),
            dest_offset: at,
            bytes_deduped: 0,
            status: 0,
            reserved: 0,
        };
        // SAFETY: `r` is laid out as the kernel expects, with the single
        // destination it announces, and outlives the call.
        if unsafe { libc::ioctl(src.as_raw_fd(), FIDEDUPERANGE as _, &raw mut r) } != 0 {
            return Err(io::Error::last_os_error());
        }
        match r.status {
            0 if r.bytes_deduped > 0 => at += r.bytes_deduped,
            0 => return Err(io::Error::other("nothing could be shared")),
            DIFFERS => return Err(io::Error::other("the contents differ")),
            e => return Err(io::Error::from_raw_os_error(-e)),
        }
    }
    Ok(())
}

/// A clone of the kept copy, with the dates, rights and attributes of the
/// file it replaces.
#[cfg(target_os = "macos")]
pub(crate) fn clone_onto(kept: &Path, path: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c = |p: &Path| CString::new(p.as_os_str().as_bytes());
    let tmp = crate::actions::sibling(path, "clone");
    let (from, old, new) = (c(kept)?, c(path)?, c(&tmp)?);
    // SAFETY: three paths ending with a zero, that outlive the calls.
    let r = unsafe {
        if libc::clonefile(from.as_ptr(), new.as_ptr(), 0) != 0 {
            -1
        } else {
            libc::copyfile(
                old.as_ptr(),
                new.as_ptr(),
                std::ptr::null_mut(),
                libc::COPYFILE_METADATA,
            )
        }
    };
    let done = if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        fs::rename(&tmp, path)
    };
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn clone_onto(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::other("no clones on this system"))
}

/// Gives a clone data of its own again: every block is written over with
/// what it already holds, so that the content is right at any moment, and
/// only the date has to be put back.
#[cfg(unix)]
pub(crate) fn unshare(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::{FileExt, PermissionsExt};

    let before = fs::metadata(path)?;
    let open = || fs::File::options().read(true).write(true).open(path);
    let f = match open() {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            // Read only: opened, then as it was.
            let mode = before.permissions().mode();
            fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o600))?;
            let f = open();
            fs::set_permissions(path, before.permissions())?;
            f?
        }
        f => f?,
    };
    let mut buf = vec![0; 1 << 20];
    let (mut at, len) = (0, before.len());
    while at < len {
        let n = f.read_at(&mut buf, at)?;
        if n == 0 {
            break;
        }
        f.write_all_at(&buf[..n], at)?;
        at += n as u64;
    }
    f.set_modified(before.modified()?)?;
    f.sync_all()
}

#[cfg(not(unix))]
pub(crate) fn unshare(_: &Path) -> io::Result<()> {
    Err(io::Error::other("no clones on this system"))
}
