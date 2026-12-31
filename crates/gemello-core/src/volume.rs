//! Volume identification (SPEC F1.2).
//!
//! A volume is a file system identified independently of where it is mounted,
//! so a USB drive is recognised whatever its mount point, and a NAS share
//! bind-mounted into a container maps to the right file system.
//!
//! Paths inside a volume are stored relative to the **file system root**: on
//! Linux the `root` field of `/proc/self/mountinfo` tells which subtree of the
//! file system a mount (bind mounts, Btrfs subvolumes) exposes.

#[cfg(target_os = "linux")]
use std::collections::HashMap;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Stable identity and properties of a file system.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct VolumeId {
    /// `uuid:<UUID>` when the file system has one (Windows: its serial
    /// number); otherwise a weaker `src:<fstype>:<source>` (network shares,
    /// ZFS, containers) or `path:<mount point>` (the system disk of a Mac,
    /// shares on Windows).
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

/// What the disk of `path` was called on macOS and Windows until 0.1.46,
/// when mounted disks were not told from each other there.
pub(crate) fn former_id(path: &Path) -> String {
    format!("path:{}", fallback_mount(path).mount_point.display())
}

/// Is `path` on the volume called `fs_uuid`, maybe by its former name?
pub(crate) fn holds(fs_uuid: &str, path: &Path) -> bool {
    locate(path)
        .is_ok_and(|l| l.volume.fs_uuid == fs_uuid || fs_uuid == former_id(&l.mount.mount_point))
}

/// Every currently mounted file system with its identity.
pub fn mounted() -> io::Result<Vec<(VolumeId, Mount)>> {
    let devs = DeviceNames::load();
    Ok(mounts()?
        .into_iter()
        .map(|m| (identify(&m, &devs), m))
        .collect())
}

/// `C:\` rather than `\\?\C:\`.
fn plain<S: serde::Serializer>(p: &Path, s: S) -> Result<S::Ok, S::Error> {
    let p = p.to_string_lossy();
    s.serialize_str(
        p.strip_prefix(r"\\?\")
            .filter(|r| r.get(1..2) == Some(":"))
            .unwrap_or(&p),
    )
}

/// A mounted file system worth indexing (not a pseudo or system one).
#[derive(Debug, Clone, serde::Serialize)]
pub struct Disk {
    #[serde(serialize_with = "plain")]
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
    "devfs",
    "cd9660",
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
        // macOS: its other mounts are parts of the system, seen from `/`.
        if cfg!(target_os = "macos") && p != Path::new("/") && !in_volumes(p) {
            continue;
        }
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
        // No mount table: the root of this system.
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

/// `/Volumes/Name`, where macOS mounts disks and shares.
fn in_volumes(p: &Path) -> bool {
    p.strip_prefix("/Volumes")
        .is_ok_and(|r| !r.as_os_str().is_empty() && !r.to_string_lossy().starts_with('.'))
}

#[cfg(target_os = "linux")]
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
    // Not in the mount table: the path's root is the volume.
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

#[cfg(windows)]
fn total_bytes(p: &Path) -> Option<u64> {
    room(p).map(|r| r.0)
}

#[cfg(not(any(unix, windows)))]
fn total_bytes(_: &Path) -> Option<u64> {
    None
}

#[cfg(unix)]
fn free_bytes(p: &Path) -> Option<u64> {
    let s = rustix::fs::statvfs(p).ok()?;
    Some(s.f_bavail.saturating_mul(s.f_frsize))
}

#[cfg(windows)]
fn free_bytes(p: &Path) -> Option<u64> {
    room(p).map(|r| r.1)
}

#[cfg(not(any(unix, windows)))]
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

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn mounts() -> io::Result<Vec<Mount>> {
    Ok(Vec::new())
}

/// Its names are read with each mount.
#[cfg(not(target_os = "linux"))]
struct DeviceNames;

#[cfg(not(target_os = "linux"))]
impl DeviceNames {
    fn load() -> Self {
        Self
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn identify(m: &Mount, _: &DeviceNames) -> VolumeId {
    named(m, None, None, false)
}

#[cfg(not(target_os = "linux"))]
fn named(m: &Mount, uuid: Option<String>, label: Option<String>, removable: bool) -> VolumeId {
    VolumeId {
        fs_uuid: match uuid {
            Some(u) => format!("uuid:{u}"),
            None if is_network_fs(&m.fs_type) => format!("src:{}:{}", m.fs_type, m.source),
            None => format!("path:{}", m.mount_point.display()),
        },
        label,
        fs_type: m.fs_type.clone(),
        total_bytes: total_bytes(&m.mount_point),
        removable,
    }
}

// ---------------------------------------------------------------------------
// macOS specifics

#[cfg(target_os = "macos")]
fn mounts() -> io::Result<Vec<Mount>> {
    use std::ffi::{CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;

    // SAFETY: without a buffer, only counts.
    let n = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    // Some may come meanwhile.
    // SAFETY: plain data, for which zero is valid.
    let mut all: Vec<libc::statfs> = vec![unsafe { std::mem::zeroed() }; n as usize + 8];
    let len =
        libc::c_int::try_from(all.len() * size_of::<libc::statfs>()).map_err(io::Error::other)?;
    // SAFETY: the buffer is as long as said.
    let n = unsafe { libc::getfsstat(all.as_mut_ptr(), len, libc::MNT_NOWAIT) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    all.truncate(n as usize);
    let text = |c: &[libc::c_char]| {
        // SAFETY: the system ends these with a zero, inside their array.
        let s = unsafe { CStr::from_ptr(c.as_ptr()) };
        OsStr::from_bytes(s.to_bytes()).to_os_string()
    };
    Ok(all
        .iter()
        .map(|m| Mount {
            mount_point: text(&m.f_mntonname).into(),
            fs_root: PathBuf::new(),
            fs_type: text(&m.f_fstypename).to_string_lossy().into_owned(),
            source: text(&m.f_mntfromname).to_string_lossy().into_owned(),
        })
        .collect())
}

/// The system disk keeps the name it always had: it cannot be another one.
#[cfg(target_os = "macos")]
fn identify(m: &Mount, _: &DeviceNames) -> VolumeId {
    let external = in_volumes(&m.mount_point);
    let network = is_network_fs(&m.fs_type);
    let uuid = (m.mount_point != Path::new("/") && !network)
        .then(|| volume_uuid(&m.mount_point))
        .flatten();
    let label = m
        .mount_point
        .file_name()
        .filter(|_| external)
        .map(|n| n.to_string_lossy().into_owned());
    named(m, uuid, label, external && !network)
}

#[cfg(target_os = "macos")]
fn volume_uuid(mount_point: &Path) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;

    let path = std::ffi::CString::new(mount_point.as_os_str().as_bytes()).ok()?;
    // SAFETY: plain data, filled below.
    let mut list: libc::attrlist = unsafe { std::mem::zeroed() };
    list.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
    list.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID;
    // Its length on 4 bytes, then the UUID.
    let mut out = [0u8; 20];
    // SAFETY: `path` ends with a zero; the call writes at most `out.len()`.
    let r = unsafe {
        libc::getattrlist(
            path.as_ptr(),
            (&raw mut list).cast(),
            out.as_mut_ptr().cast(),
            out.len(),
            0,
        )
    };
    if r != 0 || out[..4] != 20u32.to_ne_bytes() || out[4..] == [0; 16] {
        return None;
    }
    let hex = crate::util::hex(&out[4..]);
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

// ---------------------------------------------------------------------------
// Windows specifics

/// The lettered disks of this machine. Shares are left out (asking an absent
/// server takes long): each is a volume called by its path.
#[cfg(windows)]
fn mounts() -> io::Result<Vec<Mount>> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;

    // SAFETY: no argument.
    let letters = unsafe { GetLogicalDrives() };
    let mut out: Vec<Mount> = Vec::new();
    for l in (0..26u8).filter(|l| letters & (1 << l) != 0) {
        let root = format!("{}:\\", char::from(b'A' + l));
        // SAFETY: the path ends with a zero.
        let kind = unsafe { GetDriveTypeW(wide(Path::new(&root)).as_ptr()) };
        if !matches!(kind, REMOVABLE | FIXED) {
            continue;
        }
        // No medium, locked, or another name of a folder (`subst`).
        let Some(info) = drive(Path::new(&root)) else {
            continue;
        };
        let Some(mount_point) = std::fs::canonicalize(&root)
            .ok()
            .filter(|c| c.as_os_str() == format!(r"\\?\{root}").as_str())
        else {
            continue;
        };
        out.push(Mount {
            mount_point,
            fs_root: PathBuf::new(),
            fs_type: info.fs_type,
            source: info.serial,
        });
    }
    // Copied disks may have the same number: only their letters differ.
    let all: Vec<String> = out.iter().map(|m| m.source.clone()).collect();
    for m in &mut out {
        if all.iter().filter(|s| **s == m.source).count() > 1 {
            m.source.clear();
        }
    }
    Ok(out)
}

#[cfg(windows)]
fn identify(m: &Mount, _: &DeviceNames) -> VolumeId {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

    let letter = m.fs_type != "unknown";
    let label = letter
        .then(|| drive(&m.mount_point))
        .flatten()
        .map(|d| d.label)
        .filter(|l| !l.is_empty());
    // SAFETY: the path ends with a zero.
    let removable = letter && unsafe { GetDriveTypeW(wide(&m.mount_point).as_ptr()) } == 2;
    let uuid = Some(m.source.clone()).filter(|s| !s.is_empty());
    named(m, uuid, label, removable)
}

#[cfg(windows)]
struct Drive {
    serial: String,
    label: String,
    fs_type: String,
}

#[cfg(windows)]
fn wide(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain([0]).collect()
}

#[cfg(windows)]
fn drive(root: &Path) -> Option<Drive> {
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW;
    use windows_sys::Win32::System::Diagnostics::Debug::{
        SEM_FAILCRITICALERRORS, SetThreadErrorMode,
    };

    let (mut label, mut fs_type, mut serial) = ([0u16; 261], [0u16; 261], 0u32);
    let mut before = 0;
    // SAFETY: the path ends with a zero, the buffers are as long as said.
    // An empty card reader must not open a window asking for a card.
    let ok = unsafe {
        SetThreadErrorMode(SEM_FAILCRITICALERRORS, &mut before);
        let ok = GetVolumeInformationW(
            wide(root).as_ptr(),
            label.as_mut_ptr(),
            label.len() as u32,
            &mut serial,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            fs_type.as_mut_ptr(),
            fs_type.len() as u32,
        );
        SetThreadErrorMode(before, std::ptr::null_mut());
        ok
    };
    let text = |b: &[u16]| {
        String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
    };
    (ok != 0).then(|| Drive {
        // As Linux writes it for exFAT.
        serial: if serial == 0 {
            String::new()
        } else {
            format!("{:04X}-{:04X}", serial >> 16, serial & 0xFFFF)
        },
        label: text(&label),
        fs_type: text(&fs_type).to_lowercase(),
    })
}

/// Total, then free bytes.
#[cfg(windows)]
fn room(p: &Path) -> Option<(u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let (mut free, mut total) = (0, 0);
    // SAFETY: the path ends with a zero.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide(p).as_ptr(),
            &mut free,
            &mut total,
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some((total, free))
}

// ---------------------------------------------------------------------------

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
#[cfg(target_os = "linux")]
#[derive(Default)]
struct DeviceNames {
    uuid: HashMap<PathBuf, String>,
    label: HashMap<PathBuf, String>,
}

#[cfg(target_os = "linux")]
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
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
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
#[cfg(target_os = "linux")]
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
    fn lists_this_machines_disks() {
        let dir = tempfile::tempdir().unwrap();
        let here = locate(dir.path()).unwrap();
        assert!(mount_points().contains(&here.mount.mount_point));
        assert!(holds(&here.volume.fs_uuid, dir.path()));
        assert!(holds(&former_id(&here.mount.mount_point), dir.path()));
        assert!(!holds("uuid:another", dir.path()));
        if !cfg!(target_os = "linux") {
            // Not in a container there.
            let d = disks();
            assert!(d.iter().all(|d| d.total_bytes > Some(0)), "{d:?}");
            assert!(
                d.iter().any(|d| d.fs_uuid == here.volume.fs_uuid),
                "{here:?} {d:?}"
            );
        }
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
