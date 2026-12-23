//! Volume identification (SPEC F1.2).
//!
//! A volume is a file system identified independently of where it is mounted,
//! so a USB drive is recognised whatever its mount point, and a NAS share
//! bind-mounted into a container maps to the right file system.
//!
//! Paths inside a volume are stored relative to the **file system root**: on
//! Linux the `root` field of `/proc/self/mountinfo` tells which subtree of the
//! file system a mount (bind mounts, Btrfs subvolumes) exposes.

use std::collections::HashMap;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Stable identity and properties of a file system.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct VolumeId {
    /// `uuid:<UUID>` when the block device has one; otherwise a weaker
    /// `src:<fstype>:<source>` (network shares, ZFS, containers) or
    /// `path:<mount point>` on platforms without mount information.
    pub fs_uuid: String,
    pub label: Option<String>,
    pub fs_type: String,
    pub total_bytes: Option<u64>,
    pub removable: bool,
}

/// One mount of a file system.
#[derive(Debug, Clone)]
pub struct Mount {
    pub mount_point: PathBuf,
    /// Subtree of the file system exposed at `mount_point`, relative (no leading `/`).
    pub fs_root: PathBuf,
    pub fs_type: String,
    pub source: String,
}

/// Where a path lives: its volume, the mount it was reached through, and its
/// path relative to the file system root.
#[derive(Debug, Clone)]
pub struct Location {
    pub volume: VolumeId,
    pub mount: Mount,
    pub rel: PathBuf,
}

impl Mount {
    /// Absolute path of `rel` (relative to the fs root) through this mount,
    /// if this mount exposes it.
    pub fn resolve(&self, rel: &Path) -> Option<PathBuf> {
        rel.strip_prefix(&self.fs_root)
            .ok()
            .map(|r| self.mount_point.join(r))
    }
}

/// Locates `path` on its volume. `path` must exist.
pub fn locate(path: &Path) -> io::Result<Location> {
    let canon = std::fs::canonicalize(path)?;
    let mounts = mounts()?;
    let devs = DeviceNames::load();

    // The longest matching mount point wins; for equal ones, the latest mount
    // shadows the earlier ones.
    let mount = mounts
        .iter()
        .filter(|m| canon.starts_with(&m.mount_point))
        .max_by_key(|m| m.mount_point.components().count())
        .cloned()
        .unwrap_or_else(|| fallback_mount(&canon));

    let below = canon
        .strip_prefix(&mount.mount_point)
        .expect("mount point is a prefix");
    let rel = mount.fs_root.join(below);
    let volume = identify(&mount, &devs);
    Ok(Location { volume, mount, rel })
}

/// Every currently mounted file system with its identity.
pub fn mounted() -> io::Result<Vec<(VolumeId, Mount)>> {
    let devs = DeviceNames::load();
    Ok(mounts()?
        .into_iter()
        .map(|m| (identify(&m, &devs), m))
        .collect())
}

/// A mounted file system worth indexing (not a pseudo or system one).
#[derive(Debug, Clone, serde::Serialize)]
pub struct Disk {
    pub mount_point: PathBuf,
    pub fs_uuid: String,
    pub label: Option<String>,
    pub fs_type: String,
    /// Device or share, e.g. `/dev/sda1`, `//nas/photos`.
    pub source: String,
    pub total_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
    pub removable: bool,
    pub network: bool,
}

/// File systems with nothing to index.
const PSEUDO_FS: &[&str] = &[
    "proc",
    "sysfs",
    "devtmpfs",
    "devpts",
    "tmpfs",
    "ramfs",
    "cgroup",
    "cgroup2",
    "pstore",
    "bpf",
    "debugfs",
    "tracefs",
    "securityfs",
    "configfs",
    "fusectl",
    "hugetlbfs",
    "mqueue",
    "autofs",
    "binfmt_misc",
    "efivarfs",
    "nsfs",
    "rpc_pipefs",
    "squashfs",
    "overlay",
    "fuse.portal",
    "fuse.gvfsd-fuse",
    "fuse.snapfuse",
    "fuse.lxcfs",
    "nfsd",
    "selinuxfs",
    "iso9660",
    "udf",
];

pub(crate) const NETWORK_FS: &[&str] = &[
    "nfs", "nfs4", "cifs", "smb3", "smbfs", "9p", "afpfs", "davfs", "sshfs", "rclone", "ncpfs",
];

pub fn is_network_fs(fs_type: &str) -> bool {
    NETWORK_FS
        .iter()
        .any(|n| fs_type == *n || fs_type.ends_with(&format!(".{n}")))
}

/// Mounted disks and shares, each file system once (bind mounts and
/// subvolumes mounted twice show under their shortest mount point).
pub fn disks() -> Vec<Disk> {
    let system = [
        "/proc",
        "/sys",
        "/dev",
        "/run",
        "/snap",
        "/boot",
        "/var/lib/docker",
        "/var/snap",
    ];
    let mut out: Vec<Disk> = Vec::new();
    for (v, m) in mounted().unwrap_or_default() {
        let p = &m.mount_point;
        // Removable drives are mounted below /run/media on some systems.
        let user_run = p.starts_with("/run/media");
        if PSEUDO_FS.contains(&m.fs_type.as_str())
            || (system.iter().any(|s| p.starts_with(s)) && !user_run)
        {
            continue;
        }
        let disk = Disk {
            network: is_network_fs(&m.fs_type),
            free_bytes: free_bytes(p),
            mount_point: p.clone(),
            fs_uuid: v.fs_uuid,
            label: v.label,
            fs_type: m.fs_type,
            source: m.source,
            total_bytes: v.total_bytes,
            removable: v.removable,
        };
        match out.iter_mut().find(|d| d.fs_uuid == disk.fs_uuid) {
            Some(d) if d.mount_point.components().count() > p.components().count() => *d = disk,
            Some(_) => {}
            None => out.push(disk),
        }
    }
    if out.is_empty() {
        // No mount table (macOS, Windows for now): the root of this system.
        let root = fallback_mount(Path::new(if cfg!(windows) { "C:\\" } else { "/" }));
        out.push(Disk {
            free_bytes: free_bytes(&root.mount_point),
            total_bytes: total_bytes(&root.mount_point),
            mount_point: root.mount_point,
            fs_uuid: String::new(),
            label: None,
            fs_type: root.fs_type,
            source: root.source,
            removable: false,
            network: false,
        });
    }
    out.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    out
}

/// Mount points strictly below `root`, which a scan must not cross into.
/// Every current mount point (empty where they cannot be listed).
pub fn mount_points() -> Vec<PathBuf> {
    mounts()
        .unwrap_or_default()
        .into_iter()
        .map(|m| m.mount_point)
        .collect()
}

pub fn nested_mount_points(root: &Path) -> Vec<PathBuf> {
    mounts()
        .unwrap_or_default()
        .into_iter()
        .map(|m| m.mount_point)
        .filter(|p| p != root && p.starts_with(root))
        .collect()
}

fn identify(m: &Mount, devs: &DeviceNames) -> VolumeId {
    let mut uuid = None;
    let mut label = None;
    let mut removable = false;
    if m.source.starts_with("/dev/")
        && let Ok(dev) = std::fs::canonicalize(&m.source)
    {
        uuid = devs.uuid.get(&dev).cloned();
        label = devs.label.get(&dev).cloned();
        removable = dev
            .file_name()
            .is_some_and(|n| is_removable(&n.to_string_lossy()));
    }
    let fs_uuid = match uuid {
        Some(u) => format!("uuid:{u}"),
        None if m.source.is_empty() || m.source == "none" => {
            format!("path:{}", m.mount_point.display())
        }
        None => format!("src:{}:{}", m.fs_type, m.source),
    };
    VolumeId {
        fs_uuid,
        label,
        fs_type: m.fs_type.clone(),
        total_bytes: total_bytes(&m.mount_point),
        removable,
    }
}

fn fallback_mount(canon: &Path) -> Mount {
    // No mount table (macOS, Windows for now): the path's root is the volume.
    let mount_point: PathBuf = canon
        .components()
        .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
        .collect();
    Mount {
        mount_point,
        fs_root: PathBuf::new(),
        fs_type: "unknown".into(),
        source: String::new(),
    }
}

#[cfg(unix)]
fn total_bytes(p: &Path) -> Option<u64> {
    let s = rustix::fs::statvfs(p).ok()?;
    Some(s.f_blocks.saturating_mul(s.f_frsize))
}

#[cfg(not(unix))]
fn total_bytes(_: &Path) -> Option<u64> {
    None
}

#[cfg(unix)]
fn free_bytes(p: &Path) -> Option<u64> {
    let s = rustix::fs::statvfs(p).ok()?;
    Some(s.f_bavail.saturating_mul(s.f_frsize))
}

#[cfg(not(unix))]
fn free_bytes(_: &Path) -> Option<u64> {
    None
}

// ---------------------------------------------------------------------------
// Linux specifics

#[cfg(target_os = "linux")]
fn mounts() -> io::Result<Vec<Mount>> {
    let text = std::fs::read_to_string("/proc/self/mountinfo")?;
    Ok(text.lines().filter_map(parse_mountinfo_line).collect())
}

#[cfg(not(target_os = "linux"))]
fn mounts() -> io::Result<Vec<Mount>> {
    Ok(Vec::new())
}

/// `36 35 98:0 /mnt1 /mnt/parent rw,noatime master:1 - ext3 /dev/root rw`
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_mountinfo_line(line: &str) -> Option<Mount> {
    let (left, right) = line.split_once(" - ")?;
    let l: Vec<&str> = left.split(' ').collect();
    let r: Vec<&str> = right.split(' ').collect();
    let root = unescape_octal(l.get(3)?);
    let mount_point = unescape_octal(l.get(4)?);
    Some(Mount {
        mount_point: PathBuf::from(mount_point),
        fs_root: PathBuf::from(root.trim_start_matches('/')),
        fs_type: r.first()?.to_string(),
        source: unescape_octal(r.get(1).copied().unwrap_or("")),
    })
}

/// mountinfo escapes space, tab, newline and backslash as `\ooo`.
fn unescape_octal(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 4 <= b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            out.push((b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `/dev/disk/by-uuid` and `/dev/disk/by-label`, keyed by canonical device.
#[derive(Default)]
struct DeviceNames {
    uuid: HashMap<PathBuf, String>,
    label: HashMap<PathBuf, String>,
}

impl DeviceNames {
    fn load() -> Self {
        fn read(dir: &str) -> HashMap<PathBuf, String> {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return HashMap::new();
            };
            rd.flatten()
                .filter_map(|e| {
                    let dev = std::fs::canonicalize(e.path()).ok()?;
                    Some((dev, unescape_hex(&e.file_name().to_string_lossy())))
                })
                .collect()
        }
        Self {
            uuid: read("/dev/disk/by-uuid"),
            label: read("/dev/disk/by-label"),
        }
    }
}

/// udev escapes characters in labels as `\xHH`.
fn unescape_hex(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && b.get(i + 1) == Some(&b'x')
            && let Some(h) = s.get(i + 2..i + 4)
            && let Ok(v) = u8::from_str_radix(h, 16)
        {
            out.push(v);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// USB drives often report `removable=0`, so the sysfs path is checked too.
fn is_removable(dev_name: &str) -> bool {
    let sys = Path::new("/sys/class/block").join(dev_name);
    let Ok(real) = std::fs::canonicalize(&sys) else {
        return false;
    };
    if real.to_string_lossy().contains("/usb") {
        return true;
    }
    let flag =
        |p: &Path| std::fs::read_to_string(p.join("removable")).is_ok_and(|s| s.trim() == "1");
    flag(&real) || (real.join("partition").exists() && real.parent().is_some_and(flag))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mountinfo() {
        let m = parse_mountinfo_line(
            "36 35 98:0 /Multimedia /shares/My\\040Media rw,noatime master:1 - ext4 /dev/mapper/cachedev1 rw",
        )
        .unwrap();
        assert_eq!(m.mount_point, Path::new("/shares/My Media"));
        assert_eq!(m.fs_root, Path::new("Multimedia"));
        assert_eq!(m.fs_type, "ext4");
        assert_eq!(m.source, "/dev/mapper/cachedev1");
        assert_eq!(
            m.resolve(Path::new("Multimedia/Photos")).unwrap(),
            Path::new("/shares/My Media/Photos")
        );
        assert!(m.resolve(Path::new("Public/x")).is_none());
    }

    #[test]
    fn unescapes_labels() {
        assert_eq!(unescape_hex("My\\x20Disk"), "My Disk");
    }

    #[test]
    fn locates_temp_dir() {
        let dir = tempfile::tempdir().unwrap();
        let loc = locate(dir.path()).unwrap();
        assert!(!loc.volume.fs_uuid.is_empty());
        assert_eq!(
            loc.mount.resolve(&loc.rel).unwrap(),
            std::fs::canonicalize(dir.path()).unwrap()
        );
    }
}
