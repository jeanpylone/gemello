//! Executing, undoing and purging plans (SPEC F6).
//!
//! Every removal is re-verified right before it happens:
//! - the item still has the size and mtime it had when indexed;
//! - its kept copy exists and is identical: byte-by-byte for files; for
//!   folders, every non-empty file must have a copy with the same freshly
//!   computed BLAKE3 digest in the kept folder (so a file added since the
//!   scan blocks the move);
//! - quarantine is a `rename` on the same file system: no data is copied or
//!   destroyed until the quarantine is purged.
//!
//! Afterwards the touched folders are rescanned so the index stays exact.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::dupes::{self, HashOptions, HashProgress, is_junk};
use crate::index::{Index, IndexError};
use crate::plan::{self, PlanItem};
use crate::scan::{self, ScanOptions, ScanProgress};
use crate::twins;
use crate::util::{now_secs, os_to_bytes, to_nanos};
use crate::volume;

#[derive(Debug, thiserror::Error)]
pub enum ActionError {
    #[error("plan not found")]
    NotFound,
    #[error("plan is {0}: not possible now")]
    BadState(String),
    #[error(transparent)]
    Index(#[from] IndexError),
}

impl From<rusqlite::Error> for ActionError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Index(e.into())
    }
}

/// Live progress of a running job.
#[derive(Debug, Default)]
pub struct JobProgress {
    pub total: AtomicU64,
    pub done: AtomicU64,
    pub current: Mutex<String>,
}

impl JobProgress {
    fn set(&self, what: &str) {
        if let Ok(mut c) = self.current.lock() {
            *c = what.to_string();
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct JobReport {
    pub done: u64,
    pub skipped: u64,
    pub failed: u64,
    /// Bytes removed from their original place (freed by hard links at
    /// once, by quarantined items when the quarantine is purged).
    pub bytes: u64,
    /// Problems while refreshing the index afterwards.
    pub warnings: Vec<String>,
}

enum Outcome {
    Done {
        dst: Option<PathBuf>,
        undo: Option<String>,
    },
    Skipped(String),
    Failed(String),
}

#[derive(Serialize, Deserialize)]
struct HardlinkUndo {
    mtime_ns: i64,
    #[serde(default)]
    mode: Option<u32>,
    readonly: bool,
}

fn record(
    index: &Index,
    item: &PlanItem,
    status: &str,
    msg: Option<&str>,
    dst: Option<&Path>,
    undo: Option<&str>,
) -> Result<(), IndexError> {
    index.conn.execute(
        "UPDATE plan_items SET status = ?2, message = ?3, dst = coalesce(?4, dst),
           undo_json = coalesce(?5, undo_json), ts = ?6
         WHERE id = ?1",
        params![
            item.id,
            status,
            msg,
            dst.map(|p| p.to_string_lossy().into_owned()),
            undo,
            now_secs()
        ],
    )?;
    Ok(())
}

fn require(index: &Index, plan_id: i64, allowed: &[&str]) -> Result<String, ActionError> {
    match plan::status(index, plan_id)? {
        None => Err(ActionError::NotFound),
        Some(s) if allowed.contains(&s.as_str()) => Ok(s),
        Some(s) => Err(ActionError::BadState(s)),
    }
}

/// Runs every pending removal of a plan.
pub fn execute(
    index: &mut Index,
    plan_id: i64,
    progress: &JobProgress,
) -> Result<JobReport, ActionError> {
    require(index, plan_id, &["draft", "partial"])?;
    plan::set_status(index, plan_id, "executing")?;
    let qname = plan::quarantine_name(index, plan_id)?;
    let items = plan::items(index, plan_id)?;
    let keepers = plan::keepers(&items);
    let todo: Vec<&PlanItem> = items
        .iter()
        .filter(|i| {
            i.op != "keep"
                && !i.excluded
                && matches!(i.status.as_str(), "planned" | "failed" | "skipped")
        })
        .collect();
    progress.total.store(todo.len() as u64, Relaxed);
    progress.done.store(0, Relaxed);

    let mut report = JobReport::default();
    let mut touched = Vec::new();
    for item in todo {
        progress.set(&item.path);
        let outcome = match keepers.get(&item.grp) {
            None => Outcome::Skipped("group has no kept copy".into()),
            Some(k) => match (item.op.as_str(), item.is_dir) {
                ("quarantine", false) => quarantine_file(&qname, item, k),
                ("quarantine", true) => quarantine_dir(&qname, item, k),
                ("hardlink", false) => hardlink_file(item, k),
                (op, _) => Outcome::Skipped(format!("unsupported operation {op}")),
            },
        };
        match outcome {
            Outcome::Done { dst, undo } => {
                record(index, item, "done", None, dst.as_deref(), undo.as_deref())?;
                report.done += 1;
                report.bytes += item.bytes;
                touched.push(PathBuf::from(&item.path));
            }
            Outcome::Skipped(m) => {
                record(index, item, "skipped", Some(&m), None, None)?;
                report.skipped += 1;
            }
            Outcome::Failed(m) => {
                record(index, item, "failed", Some(&m), None, None)?;
                report.failed += 1;
            }
        }
        progress.done.fetch_add(1, Relaxed);
    }
    let status = if report.failed + report.skipped == 0 {
        "done"
    } else {
        "partial"
    };
    plan::set_status(index, plan_id, status)?;
    refresh(index, &touched, progress, &mut report);
    Ok(report)
}

/// Puts back everything a plan moved or linked.
pub fn undo(
    index: &mut Index,
    plan_id: i64,
    progress: &JobProgress,
) -> Result<JobReport, ActionError> {
    require(index, plan_id, &["done", "partial", "undo-partial"])?;
    plan::set_status(index, plan_id, "undoing")?;
    let items = plan::items(index, plan_id)?;
    let keepers = plan::keepers(&items);
    let todo: Vec<&PlanItem> = items.iter().rev().filter(|i| i.status == "done").collect();
    progress.total.store(todo.len() as u64, Relaxed);
    progress.done.store(0, Relaxed);

    let mut report = JobReport::default();
    let mut touched = Vec::new();
    for item in todo {
        progress.set(&item.path);
        let undo_json: Option<String> = index.conn.query_row(
            "SELECT undo_json FROM plan_items WHERE id = ?1",
            [item.id],
            |r| r.get(0),
        )?;
        let outcome = match item.op.as_str() {
            "quarantine" => restore(item),
            "hardlink" => match keepers.get(&item.grp) {
                Some(k) => unlink(item, k, undo_json.as_deref()),
                None => Outcome::Skipped("group has no kept copy".into()),
            },
            op => Outcome::Skipped(format!("unsupported operation {op}")),
        };
        match outcome {
            Outcome::Done { .. } => {
                record(index, item, "undone", None, None, None)?;
                report.done += 1;
                report.bytes += item.bytes;
                touched.push(PathBuf::from(&item.path));
            }
            Outcome::Skipped(m) => {
                index.conn.execute(
                    "UPDATE plan_items SET message = ?2 WHERE id = ?1",
                    params![item.id, m],
                )?;
                report.skipped += 1;
            }
            Outcome::Failed(m) => {
                index.conn.execute(
                    "UPDATE plan_items SET message = ?2 WHERE id = ?1",
                    params![item.id, m],
                )?;
                report.failed += 1;
            }
        }
        progress.done.fetch_add(1, Relaxed);
    }
    let status = if report.failed + report.skipped == 0 {
        "undone"
    } else {
        "undo-partial"
    };
    plan::set_status(index, plan_id, status)?;
    let qname = plan::quarantine_name(index, plan_id)?;
    for item in items.iter().filter(|i| i.op == "quarantine") {
        if let Some(dst) = &item.dst {
            prune_empty(Path::new(dst), &qname);
        }
    }
    refresh(index, &touched, progress, &mut report);
    Ok(report)
}

/// Deletes a plan's quarantine for good (irreversible).
pub fn purge(
    index: &mut Index,
    plan_id: i64,
    progress: &JobProgress,
) -> Result<JobReport, ActionError> {
    require(index, plan_id, &["done", "partial"])?;
    let qname = plan::quarantine_name(index, plan_id)?;
    let items = plan::items(index, plan_id)?;
    let keepers = plan::keepers(&items);
    let todo: Vec<&PlanItem> = items
        .iter()
        .filter(|i| i.op == "quarantine" && i.status == "done")
        .collect();
    progress.total.store(todo.len() as u64, Relaxed);
    progress.done.store(0, Relaxed);

    // Deleting is irreversible: re-check, item by item, that the kept copy
    // is still there and identical to what sits in quarantine. Otherwise the
    // quarantined copy may be the last one — keep it.
    let mut report = JobReport::default();
    for item in todo {
        progress.set(&item.path);
        let Some(dst) = item.dst.as_deref().map(Path::new) else {
            report.failed += 1;
            continue;
        };
        let verified = match keepers.get(&item.grp) {
            None => Err("group has no kept copy".to_string()),
            Some(k) if item.is_dir => match check_dir(dst, Path::new(&k.path)) {
                Ok(()) => Ok(()),
                Err(Outcome::Skipped(m) | Outcome::Failed(m)) => Err(m),
                Err(Outcome::Done { .. }) => Ok(()),
            },
            Some(k) => match files_equal(dst, Path::new(&k.path)) {
                Ok(true) => Ok(()),
                Ok(false) => Err("kept copy differs now".into()),
                Err(e) => Err(format!("kept copy unreadable: {e}")),
            },
        };
        match verified {
            Ok(()) => {
                let r = if item.is_dir {
                    fs::remove_dir_all(dst)
                } else {
                    fs::remove_file(dst)
                };
                match r {
                    Ok(()) => {
                        record(index, item, "purged", None, None, None)?;
                        report.done += 1;
                        report.bytes += item.bytes;
                        prune_empty(dst, &qname);
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        record(index, item, "purged", Some("already gone"), None, None)?;
                        report.done += 1;
                    }
                    Err(e) => {
                        report.failed += 1;
                        report.warnings.push(format!("{}: {e}", dst.display()));
                    }
                }
            }
            Err(why) => {
                index.conn.execute(
                    "UPDATE plan_items SET message = ?2 WHERE id = ?1",
                    params![item.id, format!("not purged: {why}")],
                )?;
                report.skipped += 1;
                report
                    .warnings
                    .push(format!("{} kept in quarantine: {why}", item.path));
            }
        }
        progress.done.fetch_add(1, Relaxed);
    }
    if report.failed + report.skipped == 0 {
        // Hard links stay done; the plan can no longer be undone.
        plan::set_status(index, plan_id, "purged")?;
    }
    // Otherwise the plan stays `done`/`partial`: what is left can still be
    // undone or purged again.
    Ok(report)
}

/// Removes the empty folders left above `dst` once it was restored, up to
/// and including `.gemello-quarantine` itself.
fn prune_empty(dst: &Path, qname: &str) {
    let Some(root) = plan_root(dst, qname) else {
        return;
    };
    let top = root.parent().map(Path::to_path_buf);
    for dir in dst.ancestors().skip(1) {
        if fs::remove_dir(dir).is_err() {
            break; // not empty (or gone)
        }
        if dir == root {
            if let Some(t) = &top {
                let _ = fs::remove_dir(t);
            }
            break;
        }
    }
}

/// Plan statuses from which a job may start.
pub fn job_allowed(kind: &str, status: &str) -> bool {
    match kind {
        "execute" => matches!(status, "draft" | "partial"),
        "undo" => matches!(status, "done" | "partial" | "undo-partial"),
        "purge" => matches!(status, "done" | "partial"),
        _ => false,
    }
}

/// `<base>/.gemello-quarantine/<qname>` above a quarantined path.
fn plan_root(dst: &Path, name: &str) -> Option<PathBuf> {
    dst.ancestors()
        .find(|a| {
            a.file_name().is_some_and(|n| n == name)
                && a.parent()
                    .and_then(|p| p.file_name())
                    .is_some_and(|n| n == ".gemello-quarantine")
        })
        .map(Path::to_path_buf)
}

// ---------------------------------------------------------------------------
// Checks

/// The file at `item.path` is still what was indexed.
fn check_unchanged(item: &PlanItem) -> Result<fs::Metadata, Outcome> {
    let m = fs::symlink_metadata(&item.path)
        .map_err(|_| Outcome::Skipped("no longer exists".into()))?;
    if !m.is_file() {
        return Err(Outcome::Skipped("no longer a regular file".into()));
    }
    if m.len() != item.bytes || to_nanos(m.modified()) != item.mtime {
        return Err(Outcome::Skipped("changed since the scan".into()));
    }
    Ok(m)
}

fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev() && a.ino() == b.ino()
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        false
    }
}

/// Verifies a file against its kept copy, byte by byte.
fn check_file(item: &PlanItem, keeper: &PlanItem) -> Result<fs::Metadata, Outcome> {
    let m = check_unchanged(item)?;
    let k =
        fs::metadata(&keeper.path).map_err(|_| Outcome::Skipped("kept copy is missing".into()))?;
    if !k.is_file() || k.len() != m.len() {
        return Err(Outcome::Skipped("kept copy has changed".into()));
    }
    if same_file(&m, &k) {
        return Err(Outcome::Skipped(
            "already the same file as the kept copy".into(),
        ));
    }
    match files_equal(Path::new(&item.path), Path::new(&keeper.path)) {
        Ok(true) => Ok(m),
        Ok(false) => Err(Outcome::Skipped(
            "content differs from the kept copy".into(),
        )),
        Err(e) => Err(Outcome::Failed(format!("comparing: {e}"))),
    }
}

pub fn files_equal(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut fa, mut fb) = (File::open(a)?, File::open(b)?);
    if fa.metadata()?.len() != fb.metadata()?.len() {
        return Ok(false);
    }
    let mut ba = vec![0u8; 1 << 20];
    let mut bb = vec![0u8; 1 << 20];
    loop {
        let n = read_full(&mut fa, &mut ba)?;
        let m = read_full(&mut fb, &mut bb)?;
        if n != m || ba[..n] != bb[..m] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
    }
}

fn read_full(f: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// Regular files below `dir` (symlinks are not followed).
fn walk_files(dir: &Path, out: &mut Vec<(PathBuf, u64)>) -> io::Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let ft = e.file_type()?;
        if ft.is_dir() {
            walk_files(&e.path(), out)?;
        } else if ft.is_file() {
            out.push((e.path(), e.metadata()?.len()));
        }
    }
    Ok(())
}

/// Every non-empty, non-junk file of `dir` has an identical file in `kept`.
fn check_dir(dir: &Path, kept: &Path) -> Result<(), Outcome> {
    if !kept.is_dir() {
        return Err(Outcome::Skipped("kept folder is missing".into()));
    }
    let mut src = Vec::new();
    walk_files(dir, &mut src).map_err(|e| Outcome::Failed(format!("reading folder: {e}")))?;
    let mut keep = Vec::new();
    walk_files(kept, &mut keep)
        .map_err(|e| Outcome::Failed(format!("reading kept folder: {e}")))?;

    let mut by_size: HashMap<u64, Vec<&PathBuf>> = HashMap::new();
    for (p, s) in &keep {
        by_size.entry(*s).or_default().push(p);
    }
    let mut digests: HashMap<u64, HashSet<[u8; 32]>> = HashMap::new();
    for (p, size) in &src {
        let name = p.file_name().map(os_to_bytes).unwrap_or_default();
        if *size == 0 || is_junk(&name) {
            continue;
        }
        if !digests.contains_key(size) {
            let mut set = HashSet::new();
            for k in by_size.get(size).map(Vec::as_slice).unwrap_or_default() {
                let h = crate::hash::full(k)
                    .map_err(|e| Outcome::Failed(format!("{}: {e}", k.display())))?;
                set.insert(h);
            }
            digests.insert(*size, set);
        }
        let h =
            crate::hash::full(p).map_err(|e| Outcome::Failed(format!("{}: {e}", p.display())))?;
        if !digests[size].contains(&h) {
            let rel = p.strip_prefix(dir).unwrap_or(p);
            return Err(Outcome::Skipped(format!(
                "{} has no identical copy in the kept folder",
                rel.display()
            )));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Operations

/// Where `src` goes: under the highest folder of its file system (between
/// the mount point and `src`) where a quarantine can be created, so the move
/// is a `rename` and a regular user does not need write access to `/`.
fn quarantine_target(qname: &str, src: &Path) -> Result<PathBuf, Outcome> {
    let loc = volume::locate(src).map_err(|e| Outcome::Failed(format!("locating volume: {e}")))?;
    let canon = fs::canonicalize(src).map_err(|e| Outcome::Failed(e.to_string()))?;
    let mount = &loc.mount.mount_point;
    let parent = canon.parent().unwrap_or(&canon);
    let mut bases: Vec<&Path> = parent
        .ancestors()
        .take_while(|a| a.starts_with(mount))
        .collect();
    bases.reverse(); // top-down
    for base in bases.into_iter().filter(|b| !is_shared_temp(b)) {
        let root = plan::quarantine_root(base, qname);
        if fs::create_dir_all(&root).is_ok() {
            let rel = canon.strip_prefix(base).expect("ancestor");
            return Ok(root.join(rel));
        }
    }
    Err(Outcome::Failed(
        "no writable folder for the quarantine on this volume".into(),
    ))
}

/// World-writable sticky folders (`/tmp`, `/var/tmp`) get cleaned by the
/// system: never keep a quarantine there.
fn is_shared_temp(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o1000 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = p;
        false
    }
}

fn move_to(src: &Path, dst: &Path) -> Outcome {
    if dst.exists() {
        return Outcome::Failed(format!("{} already exists", dst.display()));
    }
    if let Some(parent) = dst.parent()
        && let Err(e) = fs::create_dir_all(parent)
    {
        return Outcome::Failed(format!("creating {}: {e}", parent.display()));
    }
    match fs::rename(src, dst) {
        Ok(()) => Outcome::Done {
            dst: Some(dst.to_path_buf()),
            undo: None,
        },
        Err(e) => Outcome::Failed(format!("moving to quarantine: {e}")),
    }
}

fn quarantine_file(qname: &str, item: &PlanItem, keeper: &PlanItem) -> Outcome {
    if let Err(o) = check_file(item, keeper) {
        return o;
    }
    let src = Path::new(&item.path);
    match quarantine_target(qname, src) {
        Ok(dst) => move_to(src, &dst),
        Err(o) => o,
    }
}

fn quarantine_dir(qname: &str, item: &PlanItem, keeper: &PlanItem) -> Outcome {
    let src = Path::new(&item.path);
    match fs::symlink_metadata(src) {
        Ok(m) if m.is_dir() => {}
        _ => return Outcome::Skipped("folder no longer exists".into()),
    }
    if let Err(o) = check_dir(src, Path::new(&keeper.path)) {
        return o;
    }
    match quarantine_target(qname, src) {
        Ok(dst) => move_to(src, &dst),
        Err(o) => o,
    }
}

fn hardlink_file(item: &PlanItem, keeper: &PlanItem) -> Outcome {
    let meta = match check_file(item, keeper) {
        Ok(m) => m,
        Err(o) => return o,
    };
    let src = Path::new(&item.path);
    let undo = HardlinkUndo {
        mtime_ns: item.mtime,
        mode: mode_of(&meta),
        readonly: meta.permissions().readonly(),
    };
    let tmp = sibling(src, "link");
    if let Err(e) = fs::hard_link(&keeper.path, &tmp) {
        return Outcome::Failed(format!("creating hard link: {e}"));
    }
    if let Err(e) = fs::rename(&tmp, src) {
        let _ = fs::remove_file(&tmp);
        return Outcome::Failed(format!("replacing file: {e}"));
    }
    Outcome::Done {
        dst: None,
        undo: serde_json::to_string(&undo).ok(),
    }
}

fn restore(item: &PlanItem) -> Outcome {
    let Some(dst) = &item.dst else {
        return Outcome::Failed("quarantine location unknown".into());
    };
    let src = Path::new(&item.path);
    if src.exists() {
        return Outcome::Skipped("original location is occupied".into());
    }
    if let Some(parent) = src.parent()
        && let Err(e) = fs::create_dir_all(parent)
    {
        return Outcome::Failed(format!("creating {}: {e}", parent.display()));
    }
    match fs::rename(dst, src) {
        Ok(()) => Outcome::Done {
            dst: None,
            undo: None,
        },
        Err(e) => Outcome::Failed(format!("restoring: {e}")),
    }
}

/// Turns a hard link back into an independent copy with its old metadata.
fn unlink(item: &PlanItem, keeper: &PlanItem, undo: Option<&str>) -> Outcome {
    let src = Path::new(&item.path);
    let (Ok(m), Ok(k)) = (fs::symlink_metadata(src), fs::metadata(&keeper.path)) else {
        return Outcome::Skipped("file or kept copy is missing".into());
    };
    if !same_file(&m, &k) {
        return Outcome::Skipped("no longer linked to the kept copy".into());
    }
    let tmp = sibling(src, "copy");
    if let Err(e) = fs::copy(&keeper.path, &tmp) {
        let _ = fs::remove_file(&tmp);
        return Outcome::Failed(format!("copying: {e}"));
    }
    if let Some(u) = undo.and_then(|u| serde_json::from_str::<HardlinkUndo>(u).ok()) {
        set_mode(&tmp, u.mode, u.readonly);
        if let Ok(f) = File::options().write(true).open(&tmp) {
            let t =
                std::time::UNIX_EPOCH + std::time::Duration::from_nanos(u.mtime_ns.max(0) as u64);
            let _ = f.set_modified(t);
        }
    }
    match fs::rename(&tmp, src) {
        Ok(()) => Outcome::Done {
            dst: None,
            undo: None,
        },
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Outcome::Failed(format!("replacing link: {e}"))
        }
    }
}

fn sibling(p: &Path, what: &str) -> PathBuf {
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    p.with_file_name(format!(".{name}.gemello-{what}"))
}

fn mode_of(m: &fs::Metadata) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(m.permissions().mode())
    }
    #[cfg(not(unix))]
    {
        let _ = m;
        None
    }
}

fn set_mode(p: &Path, mode: Option<u32>, readonly: bool) {
    #[cfg(unix)]
    if let Some(mode) = mode {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(p, fs::Permissions::from_mode(mode));
        return;
    }
    let _ = mode;
    if let Ok(m) = fs::metadata(p) {
        let mut perms = m.permissions();
        perms.set_readonly(readonly);
        let _ = fs::set_permissions(p, perms);
    }
}

// ---------------------------------------------------------------------------

/// Rescans the folders holding `paths`, then rehashes and reanalyses.
fn refresh(index: &mut Index, paths: &[PathBuf], progress: &JobProgress, report: &mut JobReport) {
    let mut dirs: Vec<PathBuf> = paths
        .iter()
        .filter_map(|p| p.parent().map(Path::to_path_buf))
        .collect();
    dirs.sort();
    dirs.dedup();
    let mut roots: Vec<PathBuf> = Vec::new();
    for d in dirs {
        if !roots.iter().any(|r| d.starts_with(r)) {
            roots.push(d);
        }
    }
    for r in roots.iter().filter(|r| r.is_dir()) {
        progress.set(&format!("rescanning {}", r.display()));
        if let Err(e) = scan::scan(index, r, &ScanOptions::default(), &ScanProgress::default()) {
            report.warnings.push(format!("rescan {}: {e}", r.display()));
        }
    }
    if roots.is_empty() {
        return;
    }
    progress.set("updating digests");
    if let Err(e) = dupes::hash_candidates(index, &HashOptions::default(), &HashProgress::default())
    {
        report.warnings.push(format!("hashing: {e}"));
    }
    if let Err(e) = twins::analyze(index) {
        report.warnings.push(format!("analysis: {e}"));
    }
    progress.set("");
}
