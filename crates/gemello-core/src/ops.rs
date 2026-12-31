//! File operations (SPEC F7, lot D): rename, new folder, move and copy, on
//! one disk, between disks or between machines. Queued, run one at a time,
//! verified (BLAKE3 of what was read against what was written) and
//! undoable; and rules that queue them by themselves.
//!
//! Nothing is ever replaced: an operation whose destination exists fails.
//! Copies are written to a temporary name and put in place only once
//! verified. A move between disks is a verified copy, then the removal of
//! the source.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, SystemTime};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::actions::{ActRequest, Outcome, RemoteActor};
use crate::hash::Full;
use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::scan::{self, ScanOptions, ScanProgress};
use crate::util::{from_hex, hex, now_secs, os_to_bytes, to_nanos};

// ---------------------------------------------------------------------------
// Elementary operations on this machine (also run by agents for the hub)

/// One item of a folder listing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Listed {
    pub rel: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: i64,
}

const MAX_READ: u64 = 4 << 20;

fn failed(e: impl std::fmt::Display) -> Outcome {
    Outcome::Failed {
        reason: e.to_string(),
    }
}

fn done() -> Outcome {
    Outcome::Done {
        dst: None,
        undo: None,
    }
}

pub(crate) fn perform_file_op(req: &ActRequest) -> Outcome {
    match req {
        ActRequest::Rename { path, to } => {
            if fs::symlink_metadata(to).is_ok() && !only_case(path, to) {
                return failed(format!("{} exists already", to.display()));
            }
            fs::rename(path, to).map_or_else(failed, |_| done())
        }
        ActRequest::Mkdir { path } => fs::create_dir_all(path).map_or_else(failed, |_| done()),
        ActRequest::Stat { path } => match fs::symlink_metadata(path) {
            Ok(m) => Outcome::Stat {
                exists: true,
                is_dir: m.is_dir(),
                size: if m.is_dir() { 0 } else { m.len() },
                mtime: to_nanos(m.modified()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Outcome::Stat {
                exists: false,
                is_dir: false,
                size: 0,
                mtime: 0,
            },
            Err(e) => failed(e),
        },
        ActRequest::List { path } => {
            let mut items = Vec::new();
            match list_into(path, Path::new(""), &mut items) {
                Ok(()) => Outcome::Listing { items },
                Err(e) => failed(e),
            }
        }
        ActRequest::Read { path, offset, len } => {
            match read_at(path, *offset, (*len).min(MAX_READ)) {
                Ok(b) => Outcome::Data { data: hex(&b) },
                Err(e) => failed(e),
            }
        }
        ActRequest::Write { path, offset, data } => match from_hex(data) {
            Some(b) => write_at(path, *offset, &b).map_or_else(failed, |_| done()),
            None => failed("bad data"),
        },
        ActRequest::Finish { tmp, to, mtime } => {
            finish(tmp, to, *mtime).map_or_else(failed, |_| done())
        }
        ActRequest::Remove { path, is_dir } => {
            let r = if *is_dir {
                fs::remove_dir(path)
            } else {
                fs::remove_file(path)
            };
            r.map_or_else(failed, |_| done())
        }
        _ => failed("not a file operation"),
    }
}

/// `a` and `b` are one file on a disk that ignores case: only the case of
/// its name changes.
fn only_case(a: &Path, b: &Path) -> bool {
    a != b
        && a.parent() == b.parent()
        && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        // Two files on a disk that tells them apart: both are listed.
        && a.parent().and_then(|d| fs::read_dir(d).ok()).is_some_and(|l| {
            !l.flatten().any(|e| Some(&*e.file_name()) == b.file_name())
        })
}

fn list_into(dir: &Path, rel: &Path, out: &mut Vec<Listed>) -> std::io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir.join(rel))?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let m = e.metadata()?;
        let r = rel.join(e.file_name());
        if m.is_dir() {
            out.push(Listed {
                rel: r.clone(),
                is_dir: true,
                size: 0,
                mtime: to_nanos(m.modified()),
            });
            list_into(dir, &r, out)?;
        } else if m.is_file() {
            out.push(Listed {
                rel: r,
                is_dir: false,
                size: m.len(),
                mtime: to_nanos(m.modified()),
            });
        }
        // Links and special files are not copied.
    }
    Ok(())
}

fn read_at(path: &Path, offset: u64, len: u64) -> std::io::Result<Vec<u8>> {
    let mut f = File::open(path)?;
    f.seek(SeekFrom::Start(offset))?;
    let mut buf = Vec::with_capacity(len as usize);
    f.take(len).read_to_end(&mut buf)?;
    Ok(buf)
}

fn write_at(path: &Path, offset: u64, data: &[u8]) -> std::io::Result<()> {
    let mut f = if offset == 0 {
        File::create(path)?
    } else {
        fs::OpenOptions::new().write(true).open(path)?
    };
    f.seek(SeekFrom::Start(offset))?;
    f.write_all(data)
}

fn finish(tmp: &Path, to: &Path, mtime: i64) -> std::io::Result<()> {
    if fs::symlink_metadata(to).is_ok() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} exists already", to.display()),
        ));
    }
    let f = fs::OpenOptions::new().write(true).open(tmp)?;
    f.sync_all()?;
    if mtime > 0 {
        let t = SystemTime::UNIX_EPOCH + Duration::from_nanos(mtime as u64);
        f.set_modified(t)?;
    }
    drop(f);
    fs::rename(tmp, to)
}

// ---------------------------------------------------------------------------
// Ends: this machine, or an agent

#[derive(Clone, Copy)]
enum End<'a> {
    Local,
    Remote(&'a dyn RemoteActor, i64),
}

impl End<'_> {
    fn call(&self, req: ActRequest) -> Result<Outcome, String> {
        match self {
            End::Local => Ok(crate::actions::perform(&req, None)),
            End::Remote(a, v) => a.act(*v, &req).map_err(|e| {
                if e.contains("unknown variant") || e.contains("bad request") {
                    "the agent of this disk is too old for file operations (0.1.25 or later)".into()
                } else {
                    e
                }
            }),
        }
    }
    fn ok(&self, req: ActRequest) -> Result<(), String> {
        match self.call(req)? {
            Outcome::Done { .. } => Ok(()),
            Outcome::Failed { reason } | Outcome::Skipped { reason } => Err(reason),
            _ => Err("unexpected answer".into()),
        }
    }
    fn stat(&self, path: &Path) -> Result<Option<(bool, u64, i64)>, String> {
        match self.call(ActRequest::Stat { path: path.into() })? {
            Outcome::Stat {
                exists,
                is_dir,
                size,
                mtime,
            } => Ok(exists.then_some((is_dir, size, mtime))),
            Outcome::Failed { reason } | Outcome::Skipped { reason } => Err(reason),
            _ => Err("unexpected answer".into()),
        }
    }
    fn list(&self, path: &Path) -> Result<Vec<Listed>, String> {
        match self.call(ActRequest::List { path: path.into() })? {
            Outcome::Listing { items } => Ok(items),
            Outcome::Failed { reason } | Outcome::Skipped { reason } => Err(reason),
            _ => Err("unexpected answer".into()),
        }
    }
    fn chunk(&self) -> u64 {
        match self {
            End::Local => 8 << 20,
            End::Remote(..) => 1 << 20,
        }
    }
    fn read(&self, path: &Path, offset: u64, len: u64) -> Result<Vec<u8>, String> {
        match self {
            End::Local => read_at(path, offset, len).map_err(|e| e.to_string()),
            End::Remote(..) => match self.call(ActRequest::Read {
                path: path.into(),
                offset,
                len,
            })? {
                Outcome::Data { data } => from_hex(&data).ok_or_else(|| "bad data".into()),
                Outcome::Failed { reason } | Outcome::Skipped { reason } => Err(reason),
                _ => Err("unexpected answer".into()),
            },
        }
    }
    fn write(&self, path: &Path, offset: u64, data: &[u8]) -> Result<(), String> {
        match self {
            End::Local => write_at(path, offset, data).map_err(|e| e.to_string()),
            End::Remote(..) => self.ok(ActRequest::Write {
                path: path.into(),
                offset,
                data: hex(data),
            }),
        }
    }
    fn digest(&self, path: &Path) -> Result<Full, String> {
        match self.call(ActRequest::Digests {
            path: path.into(),
            is_dir: false,
        })? {
            Outcome::Digests { digests } => {
                digests.first().copied().ok_or_else(|| "no digest".into())
            }
            Outcome::Failed { reason } | Outcome::Skipped { reason } => Err(reason),
            _ => Err("unexpected answer".into()),
        }
    }
    fn remove(&self, path: &Path, is_dir: bool) -> Result<(), String> {
        self.ok(ActRequest::Remove {
            path: path.into(),
            is_dir,
        })
    }
    fn same_machine(&self, other: &End, node_of: &dyn Fn(i64) -> Option<i64>) -> bool {
        match (self, other) {
            (End::Local, End::Local) => true,
            (End::Remote(_, a), End::Remote(_, b)) => {
                node_of(*a).is_some() && node_of(*a) == node_of(*b)
            }
            _ => false,
        }
    }
}

/// Live progress of the running operation.
#[derive(Debug, Default)]
pub struct Progress {
    pub op: AtomicU64,
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
}

fn tmp_of(to: &Path) -> PathBuf {
    let name = to
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    to.with_file_name(format!(".{name}.gemello-part"))
}

/// Copies one file, verified; returns its digest.
fn copy_file(src: End, from: &Path, dst: End, to: &Path, p: &Progress) -> Result<Full, String> {
    let Some((false, size, mtime)) = src.stat(from)? else {
        return Err(format!("{} is gone or is not a file", from.display()));
    };
    if dst.stat(to)?.is_some() {
        return Err(format!("{} exists already", to.display()));
    }
    let tmp = tmp_of(to);
    let step = src.chunk().min(dst.chunk());
    let mut h = blake3::Hasher::new();
    let mut offset = 0u64;
    let result = (|| -> Result<(), String> {
        loop {
            if p.cancel.load(Relaxed) {
                return Err("cancelled".into());
            }
            let data = src.read(from, offset, step)?;
            if data.is_empty() {
                break;
            }
            h.update(&data);
            dst.write(&tmp, offset, &data)?;
            offset += data.len() as u64;
            p.bytes.fetch_add(data.len() as u64, Relaxed);
        }
        if offset == 0 {
            dst.write(&tmp, 0, &[])?;
        }
        Ok(())
    })();
    let fail = |e: String| {
        let _ = dst.remove(&tmp, false);
        Err(e)
    };
    if let Err(e) = result {
        return fail(e);
    }
    let read: Full = *h.finalize().as_bytes();
    match dst.digest(&tmp) {
        Ok(w) if w == read => {}
        Ok(_) => {
            return fail(format!(
                "{}: the copy differs from what was read",
                to.display()
            ));
        }
        Err(e) => return fail(e),
    }
    match src.stat(from)? {
        Some((false, s, m)) if s == size && m == mtime && offset == size => {}
        _ => return fail(format!("{} changed while being copied", from.display())),
    }
    if let Err(e) = dst.ok(ActRequest::Finish {
        tmp: tmp.clone(),
        to: to.into(),
        mtime,
    }) {
        return fail(e);
    }
    Ok(read)
}

/// What a copy wrote: relative paths and digests of its files (the root
/// file itself has an empty path), and its folders.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Copied {
    pub files: Vec<(PathBuf, String)>,
    pub dirs: Vec<PathBuf>,
}

fn copy_any(src: End, from: &Path, dst: End, to: &Path, p: &Progress) -> Result<Copied, String> {
    let Some((is_dir, ..)) = src.stat(from)? else {
        return Err(format!("{} is gone", from.display()));
    };
    let mut out = Copied::default();
    if !is_dir {
        let d = copy_file(src, from, dst, to, p)?;
        out.files.push((PathBuf::new(), hex(&d)));
        return Ok(out);
    }
    if dst.stat(to)?.is_some() {
        return Err(format!("{} exists already", to.display()));
    }
    let items = src.list(from)?;
    dst.ok(ActRequest::Mkdir { path: to.into() })?;
    out.dirs.push(PathBuf::new());
    for it in items {
        if it.is_dir {
            dst.ok(ActRequest::Mkdir {
                path: to.join(&it.rel),
            })?;
            out.dirs.push(it.rel);
        } else {
            let d = copy_file(src, &from.join(&it.rel), dst, &to.join(&it.rel), p)?;
            out.files.push((it.rel, hex(&d)));
        }
    }
    Ok(out)
}

/// Removes what a copy wrote (files only if still the same), deepest first.
fn remove_copied(end: End, root: &Path, c: &Copied, check: bool) -> Result<(), String> {
    for (rel, digest) in &c.files {
        let path = if rel.as_os_str().is_empty() {
            root.to_path_buf()
        } else {
            root.join(rel)
        };
        if check && hex(&end.digest(&path)?) != *digest {
            return Err(format!("{} changed since: left as is", path.display()));
        }
        end.remove(&path, false)?;
    }
    let mut dirs = c.dirs.clone();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        end.remove(&root.join(d), true)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The queue

#[derive(Debug, thiserror::Error)]
pub enum OpError {
    #[error(transparent)]
    Index(#[from] IndexError),
    #[error("{0}")]
    Invalid(String),
}

impl From<rusqlite::Error> for OpError {
    fn from(e: rusqlite::Error) -> Self {
        OpError::Index(e.into())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Rename,
    /// Many files renamed at once (see [`crate::rename`]).
    Renames,
    Mkdir,
    Move,
    Copy,
    /// What a folder lacks of another copied into it (see [`crate::near`]).
    Merge,
    Undo,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Rename => "rename",
            Kind::Renames => "renames",
            Kind::Mkdir => "mkdir",
            Kind::Move => "move",
            Kind::Copy => "copy",
            Kind::Merge => "merge",
            Kind::Undo => "undo",
        }
    }
    fn parse(s: &str) -> Kind {
        match s {
            "rename" => Kind::Rename,
            "renames" => Kind::Renames,
            "mkdir" => Kind::Mkdir,
            "move" => Kind::Move,
            "copy" => Kind::Copy,
            "merge" => Kind::Merge,
            _ => Kind::Undo,
        }
    }
}

/// An operation asked for.
#[derive(Debug, Clone, Deserialize)]
pub struct NewOp {
    pub kind: Kind,
    /// The file or folder (rename, move, copy).
    #[serde(default)]
    pub entry: Option<i64>,
    /// The folder it goes into (move, copy, mkdir).
    #[serde(default)]
    pub dest: Option<i64>,
    /// New name (rename, mkdir); for move and copy, the name stays.
    #[serde(default)]
    pub name: Option<String>,
    /// Sub-folders created under `dest` (rules sorting by date).
    #[serde(default)]
    pub subdir: Option<String>,
}

pub(crate) fn valid_name(n: &str) -> bool {
    !n.is_empty() && n != "." && n != ".." && !n.contains(['/', '\\', '\0']) && n.len() <= 255
}

fn is_dir(index: &Index, id: i64) -> Result<Option<bool>, IndexError> {
    Ok(index
        .conn
        .query_row("SELECT kind FROM entries WHERE id = ?1", [id], |r| {
            r.get::<_, i64>(0)
        })
        .optional()?
        .map(|k| k == 1))
}

/// Whether folder `dir` is `id` or lies inside it.
pub(crate) fn inside(index: &Index, dir: i64, id: i64) -> Result<bool, IndexError> {
    let mut cur = Some(dir);
    while let Some(c) = cur {
        if c == id {
            return Ok(true);
        }
        cur = index
            .conn
            .query_row("SELECT parent_id FROM entries WHERE id = ?1", [c], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
    }
    Ok(false)
}

/// Adds an operation to the queue (`proposed`: waiting for approval).
pub fn queue(index: &Index, op: &NewOp, rule: Option<i64>, proposed: bool) -> Result<i64, OpError> {
    let bad = |m: &str| Err(OpError::Invalid(m.into()));
    if let Some(n) = &op.name
        && !valid_name(n)
    {
        return bad("invalid name");
    }
    if let Some(sd) = &op.subdir
        && !sd.split('/').all(valid_name)
    {
        return bad("invalid sub-folder");
    }
    match op.kind {
        Kind::Rename if op.entry.is_none() || op.name.is_none() => {
            return bad("rename needs an item and a name");
        }
        Kind::Mkdir if op.dest.is_none() || op.name.is_none() => {
            return bad("a new folder needs a place and a name");
        }
        Kind::Move | Kind::Copy if op.entry.is_none() || op.dest.is_none() => {
            return bad("move and copy need an item and a folder");
        }
        Kind::Undo | Kind::Renames | Kind::Merge => return bad("not queued this way"),
        _ => {}
    }
    if let Some(e) = op.entry {
        let Some(_) = is_dir(index, e)? else {
            return bad("no such item");
        };
        let root: bool = index.conn.query_row(
            "SELECT parent_id IS NULL FROM entries WHERE id = ?1",
            [e],
            |r| r.get(0),
        )?;
        if root {
            return bad("a whole disk cannot be renamed, moved or copied");
        }
    }
    if let Some(d) = op.dest {
        if is_dir(index, d)? != Some(true) {
            return bad("the destination is not a folder");
        }
        if let Some(e) = op.entry
            && inside(index, d, e)?
        {
            return bad("a folder cannot go inside itself");
        }
    }
    let (src, bytes): (Option<String>, i64) = match op.entry {
        Some(e) => {
            let d =
                crate::browse::details(index, e)?.ok_or(OpError::Invalid("no such item".into()))?;
            (Some(d.path), d.size as i64)
        }
        None => (None, 0),
    };
    let dest = match op.dest {
        Some(d) => crate::browse::details(index, d)?.map(|x| x.path),
        None => None,
    };
    index.conn.execute(
        "INSERT INTO ops (kind, entry_id, dest_id, name, subdir, src, dest, bytes, status, rule_id, created)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            op.kind.as_str(),
            op.entry,
            op.dest,
            op.name,
            op.subdir,
            src,
            dest,
            bytes,
            if proposed { "proposed" } else { "queued" },
            rule,
            now_secs()
        ],
    )?;
    Ok(index.conn.last_insert_rowid())
}

/// An operation, for display.
#[derive(Debug, Clone, Serialize)]
pub struct Op {
    pub id: i64,
    pub kind: Kind,
    /// proposed, queued, running, done, failed, cancelled, undone
    pub status: String,
    pub src: Option<String>,
    pub dest: Option<String>,
    pub name: Option<String>,
    pub subdir: Option<String>,
    /// Where it ended up.
    pub result: Option<String>,
    pub bytes: u64,
    /// Files renamed at once.
    pub count: Option<u64>,
    pub message: Option<String>,
    pub created: i64,
    pub finished: Option<i64>,
    pub rule: Option<String>,
    /// The operation an undo undoes.
    pub undo_of: Option<i64>,
    pub can_undo: bool,
}

pub fn list(index: &Index, limit: usize) -> Result<Vec<Op>, IndexError> {
    let mut q = index.conn.prepare(
        "SELECT o.id, o.kind, o.status, o.src, o.dest, o.name, o.subdir, o.result, o.bytes,
                o.message, o.created, o.finished, json_extract(r.json, '$.name'), o.undo_of,
                o.undo_json IS NOT NULL AND o.status = 'done' AND o.kind <> 'undo',
                json_array_length(o.items)
         FROM ops o LEFT JOIN rules r ON r.id = o.rule_id
         ORDER BY CASE o.status WHEN 'running' THEN 0 WHEN 'queued' THEN 1 WHEN 'proposed' THEN 2 ELSE 3 END,
                  CASE WHEN o.status IN ('queued', 'proposed') THEN o.id ELSE -coalesce(o.finished, o.created) END,
                  o.id DESC
         LIMIT ?1",
    )?;
    let rows = q.query_map([limit as i64], |r| {
        Ok(Op {
            id: r.get(0)?,
            kind: Kind::parse(&r.get::<_, String>(1)?),
            status: r.get(2)?,
            src: r.get(3)?,
            dest: r.get(4)?,
            name: r.get(5)?,
            subdir: r.get(6)?,
            result: r.get(7)?,
            bytes: r.get::<_, i64>(8)?.max(0) as u64,
            message: r.get(9)?,
            created: r.get(10)?,
            finished: r.get(11)?,
            rule: r.get(12)?,
            undo_of: r.get(13)?,
            can_undo: r.get(14)?,
            count: r.get::<_, Option<i64>>(15)?.map(|n| n as u64),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Waiting for approval, queued, running.
pub fn pending(index: &Index) -> Result<(u64, u64), IndexError> {
    Ok(index.conn.query_row(
        "SELECT coalesce(sum(status = 'proposed'), 0), coalesce(sum(status IN ('queued', 'running')), 0) FROM ops",
        [],
        |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)),
    )?)
}

/// Proposed operations approved (queued) or refused.
pub fn decide(index: &Index, ids: &[i64], approve: bool) -> Result<usize, IndexError> {
    let mut n = 0;
    for id in ids {
        n += index.conn.execute(
            "UPDATE ops SET status = ?2, finished = CASE WHEN ?2 = 'cancelled' THEN ?3 END
             WHERE id = ?1 AND status = 'proposed'",
            params![id, if approve { "queued" } else { "cancelled" }, now_secs()],
        )?;
    }
    Ok(n)
}

/// A queued operation dropped.
pub fn cancel(index: &Index, id: i64) -> Result<bool, IndexError> {
    Ok(index.conn.execute(
        "UPDATE ops SET status = 'cancelled', finished = ?2 WHERE id = ?1 AND status IN ('queued', 'proposed')",
        params![id, now_secs()],
    )? > 0)
}

/// Queues the undoing of a finished operation.
pub fn undo(index: &Index, id: i64) -> Result<i64, OpError> {
    let ok: bool = index
        .conn
        .query_row(
            "SELECT undo_json IS NOT NULL AND status = 'done' AND kind <> 'undo' FROM ops WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(false);
    if !ok {
        return Err(OpError::Invalid("this operation cannot be undone".into()));
    }
    let busy: bool = index.conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM ops WHERE undo_of = ?1 AND status IN ('queued', 'running'))",
        [id],
        |r| r.get(0),
    )?;
    if busy {
        return Err(OpError::Invalid("already being undone".into()));
    }
    index.conn.execute(
        "INSERT INTO ops (kind, src, dest, bytes, status, undo_of, created)
         SELECT 'undo', result, src, bytes, 'queued', id, ?2 FROM ops WHERE id = ?1",
        params![id, now_secs()],
    )?;
    Ok(index.conn.last_insert_rowid())
}

/// Recorded for every finished operation: enough to undo it.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Undo {
    kind: Kind,
    /// Where things were and where they are (volume, path on its machine).
    from: (i64, PathBuf),
    to: (i64, PathBuf),
    /// A move done as a copy and a removal, or a copy.
    #[serde(default)]
    copied: Option<Copied>,
    /// Files renamed at once: volume, path before, path after.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    renames: Vec<(i64, PathBuf, PathBuf)>,
}

struct Row {
    id: i64,
    kind: Kind,
    entry: Option<i64>,
    dest: Option<i64>,
    name: Option<String>,
    subdir: Option<String>,
    undo_of: Option<i64>,
    /// JSON of [`crate::rename::Item`]s, or of [`crate::near::Missing`].
    items: Option<String>,
}

/// Where an entry lives: its volume, its path on its machine, and the end
/// that reaches it.
struct Place<'a> {
    volume: i64,
    path: PathBuf,
    end: End<'a>,
}

struct Places<'a> {
    locator: VolumeLocator,
    remote: Option<&'a dyn RemoteActor>,
    nodes: std::collections::HashMap<i64, i64>,
}

impl<'a> Places<'a> {
    fn new(index: &Index, remote: Option<&'a dyn RemoteActor>) -> Result<Self, IndexError> {
        Ok(Self {
            locator: VolumeLocator::new(index)?,
            remote,
            nodes: index
                .volumes()?
                .into_iter()
                .map(|v| (v.id, v.node_id))
                .collect(),
        })
    }
    fn at(&self, volume: i64, rel: &Path) -> Result<Place<'a>, String> {
        if let Some(p) = self.locator.resolve(volume, rel) {
            return Ok(Place {
                volume,
                path: p,
                end: End::Local,
            });
        }
        if self.locator.is_remote(volume) {
            let Some(r) = self.remote else {
                return Err("the machine holding this disk cannot be reached".into());
            };
            let path = self
                .locator
                .remote_path(volume, rel)
                .ok_or("unknown disk")?;
            return Ok(Place {
                volume,
                path,
                end: End::Remote(r, volume),
            });
        }
        Err("this disk is not connected".into())
    }
    fn entry(&self, index: &Index, id: i64) -> Result<Place<'a>, String> {
        let (vol, parent, name): (i64, Option<i64>, Vec<u8>) = index
            .conn
            .query_row(
                "SELECT volume_id, parent_id, name FROM entries WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|_| "the item is no longer in the index".to_string())?;
        let mut res = PathResolver::new(index);
        let rel = match parent {
            Some(p) => res.child(p, &name).map_err(|e| e.to_string())?,
            None => PathBuf::new(),
        };
        self.at(vol, &rel)
    }
    /// A path stored in an undo record, on its volume.
    fn stored(&self, volume: i64, path: &Path) -> Result<End<'a>, String> {
        if self.locator.is_online(volume) {
            return Ok(End::Local);
        }
        match (self.locator.is_remote(volume), self.remote) {
            (true, Some(r)) => Ok(End::Remote(r, volume)),
            _ => Err(format!("{}: disk not reachable", path.display())),
        }
    }
    fn node(&self, volume: i64) -> Option<i64> {
        self.nodes.get(&volume).copied()
    }
}

/// Runs the next queued operation, if any; `exclusive` serialises the
/// index updates with scans. Returns the operation run.
pub fn run_next(
    index: &mut Index,
    remote: Option<&dyn RemoteActor>,
    progress: &Progress,
    exclusive: &dyn Fn(&mut dyn FnMut()),
) -> Result<Option<i64>, IndexError> {
    let row: Option<Row> = index
        .conn
        .query_row(
            "SELECT id, kind, entry_id, dest_id, name, subdir, undo_of, items FROM ops
             WHERE status = 'queued' ORDER BY id LIMIT 1",
            [],
            |r| {
                Ok(Row {
                    id: r.get(0)?,
                    kind: Kind::parse(&r.get::<_, String>(1)?),
                    entry: r.get(2)?,
                    dest: r.get(3)?,
                    name: r.get(4)?,
                    subdir: r.get(5)?,
                    undo_of: r.get(6)?,
                    items: r.get(7)?,
                })
            },
        )
        .optional()?;
    let Some(row) = row else { return Ok(None) };
    index
        .conn
        .execute("UPDATE ops SET status = 'running' WHERE id = ?1", [row.id])?;
    progress.op.store(row.id as u64, Relaxed);
    progress.bytes.store(0, Relaxed);
    progress.cancel.store(false, Relaxed);
    let places = Places::new(index, remote)?;
    let result = if row.kind == Kind::Undo {
        run_undo(index, &places, &row, progress)
    } else {
        run_op(index, &places, &row, progress)
    };
    let mut refresh: Vec<Refresh> = Vec::new();
    match result {
        Ok((undo, target, r, note)) => {
            refresh = r;
            index.conn.execute(
                "UPDATE ops SET status = 'done', result = ?2, undo_json = ?3, finished = ?4, message = ?5
                 WHERE id = ?1",
                params![
                    row.id,
                    target,
                    undo.map(|u| serde_json::to_string(&u).unwrap_or_default()),
                    now_secs(),
                    note
                ],
            )?;
            if let Some(of) = row.undo_of {
                index
                    .conn
                    .execute("UPDATE ops SET status = 'undone' WHERE id = ?1", [of])?;
            }
        }
        Err(e) => {
            index.conn.execute(
                "UPDATE ops SET status = ?2, message = ?3, finished = ?4 WHERE id = ?1",
                params![
                    row.id,
                    if progress.cancel.load(Relaxed) {
                        "cancelled"
                    } else {
                        "failed"
                    },
                    e,
                    now_secs()
                ],
            )?;
        }
    }
    progress.op.store(0, Relaxed);
    if !refresh.is_empty() {
        exclusive(&mut || apply_refresh(index, &refresh));
    }
    Ok(Some(row.id))
}

/// Index updates after an operation (this machine's disks; agents rescan
/// theirs and the hub gets the changes with the next sync).
enum Refresh {
    /// Same disk: the entry follows (fingerprints, tags kept).
    Moved {
        entry: i64,
        parent: i64,
        name: Vec<u8>,
    },
    Renamed {
        entry: i64,
        name: Vec<u8>,
    },
    /// Many files of these folders: their new names.
    RenamedMany {
        entries: Vec<(i64, Vec<u8>)>,
        dirs: Vec<PathBuf>,
    },
    /// Re-list a folder; then set the digests of the files written there.
    Rescan {
        dir: PathBuf,
        digests: Vec<(PathBuf, Full)>,
    },
    Forget {
        entry: i64,
    },
}

fn apply_refresh(index: &mut Index, todo: &[Refresh]) {
    for r in todo {
        let res: Result<(), String> = (|| match r {
            Refresh::Moved {
                entry,
                parent,
                name,
            } => {
                if let Some(old) = index
                    .conn
                    .query_row(
                        "SELECT id FROM entries WHERE parent_id = ?1 AND name = ?2",
                        params![parent, name],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?
                {
                    scan::delete_subtree(&index.conn, old).map_err(|e| e.to_string())?;
                }
                index
                    .conn
                    .execute(
                        "UPDATE entries SET parent_id = ?2, name = ?3 WHERE id = ?1",
                        params![entry, parent, name],
                    )
                    .map_err(|e| e.to_string())?;
                Ok(())
            }
            Refresh::Renamed { entry, name } => {
                index
                    .conn
                    .execute(
                        "UPDATE entries SET name = ?2 WHERE id = ?1",
                        params![entry, name],
                    )
                    .map_err(|e| e.to_string())?;
                Ok(())
            }
            Refresh::RenamedMany { entries, dirs } => {
                if let Err(e) = rename_entries(index, entries) {
                    // Seen by a scan in the meantime: listed again.
                    eprintln!("[gemello] renamed files listed again: {e}");
                    let opts = ScanOptions {
                        shallow: true,
                        ..ScanOptions::default()
                    };
                    for d in dirs {
                        scan::scan(index, d, &opts, &ScanProgress::default())
                            .map_err(|e| e.to_string())?;
                    }
                }
                Ok(())
            }
            Refresh::Rescan { dir, digests } => {
                let opts = ScanOptions {
                    shallow: true,
                    ..ScanOptions::default()
                };
                scan::scan(index, dir, &opts, &ScanProgress::default())
                    .map_err(|e| e.to_string())?;
                for (path, d) in digests {
                    if let Some((id, _)) = crate::actions::entry_of(index, path) {
                        index
                            .conn
                            .execute(
                                "UPDATE entries SET full_h = ?2, checked = ?3 WHERE id = ?1 AND full_h IS NULL",
                                params![id, &d[..], now_secs()],
                            )
                            .map_err(|e| e.to_string())?;
                    }
                }
                Ok(())
            }
            Refresh::Forget { entry } => {
                scan::delete_subtree(&index.conn, *entry).map_err(|e| e.to_string())?;
                Ok(())
            }
        })();
        if let Err(e) = res {
            eprintln!("[gemello] index update after an operation: {e}");
        }
    }
}

/// New names for entries, whatever they swap between them.
fn rename_entries(index: &Index, entries: &[(i64, Vec<u8>)]) -> Result<(), IndexError> {
    let tx = index.conn.unchecked_transaction()?;
    {
        // Names no file can have first: a name may pass from one to another.
        let mut away =
            tx.prepare("UPDATE entries SET name = CAST('/' || id AS BLOB) WHERE id = ?1")?;
        for (id, _) in entries {
            away.execute([id])?;
        }
        let mut set = tx.prepare("UPDATE entries SET name = ?2 WHERE id = ?1")?;
        for (id, name) in entries {
            set.execute(params![id, name])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// How to undo it, where it ended up, what to update, what went wrong.
type Ran = (Option<Undo>, Option<String>, Vec<Refresh>, Option<String>);

fn name_bytes(p: &Path) -> Vec<u8> {
    p.file_name().map(os_to_bytes).unwrap_or_default()
}

fn run_op(index: &Index, places: &Places, row: &Row, p: &Progress) -> Result<Ran, String> {
    let disp = |p: &Path| p.display().to_string();
    match row.kind {
        Kind::Rename => {
            let id = row.entry.ok_or("no item")?;
            let src = places.entry(index, id)?;
            let name = row.name.as_deref().ok_or("no name")?;
            let to = src.path.with_file_name(name);
            src.end.ok(ActRequest::Rename {
                path: src.path.clone(),
                to: to.clone(),
            })?;
            let refresh = vec![Refresh::Renamed {
                entry: id,
                name: name.as_bytes().to_vec(),
            }];
            Ok((
                Some(Undo {
                    kind: Kind::Rename,
                    from: (src.volume, src.path),
                    to: (src.volume, to.clone()),
                    copied: None,
                    renames: Vec::new(),
                }),
                Some(disp(&to)),
                refresh,
                None,
            ))
        }
        Kind::Mkdir => {
            let dest = places.entry(index, row.dest.ok_or("no folder")?)?;
            let to = dest.path.join(row.name.as_deref().ok_or("no name")?);
            if dest.end.stat(&to)?.is_some() {
                return Err(format!("{} exists already", disp(&to)));
            }
            dest.end.ok(ActRequest::Mkdir { path: to.clone() })?;
            let refresh = match dest.end {
                End::Local => vec![Refresh::Rescan {
                    dir: dest.path.clone(),
                    digests: Vec::new(),
                }],
                End::Remote(..) => Vec::new(),
            };
            Ok((
                Some(Undo {
                    kind: Kind::Mkdir,
                    from: (dest.volume, to.clone()),
                    to: (dest.volume, to.clone()),
                    copied: None,
                    renames: Vec::new(),
                }),
                Some(disp(&to)),
                refresh,
                None,
            ))
        }
        Kind::Move | Kind::Copy => {
            let id = row.entry.ok_or("no item")?;
            let src = places.entry(index, id)?;
            let dest = places.entry(index, row.dest.ok_or("no folder")?)?;
            let mut dir = dest.path.clone();
            if let Some(sd) = &row.subdir {
                for part in sd.split('/') {
                    dir.push(part);
                }
                dest.end.ok(ActRequest::Mkdir { path: dir.clone() })?;
            }
            let name = src.path.file_name().ok_or("no name")?.to_owned();
            let to = dir.join(&name);
            if dest.end.stat(&to)?.is_some() {
                return Err(format!("{} exists already", disp(&to)));
            }
            let node = |v: i64| places.node(v);
            // A move on one disk is a rename: instant, nothing copied.
            if row.kind == Kind::Move
                && src.volume == dest.volume
                && src.end.same_machine(&dest.end, &node)
                && src
                    .end
                    .ok(ActRequest::Rename {
                        path: src.path.clone(),
                        to: to.clone(),
                    })
                    .is_ok()
            {
                let refresh = match (src.end, row.subdir.is_some()) {
                    (End::Local, false) => vec![Refresh::Moved {
                        entry: id,
                        parent: row.dest.unwrap_or_default(),
                        name: name_bytes(&to),
                    }],
                    (End::Local, true) => vec![
                        Refresh::Forget { entry: id },
                        Refresh::Rescan {
                            dir: dest.path.clone(),
                            digests: Vec::new(),
                        },
                    ],
                    _ => Vec::new(),
                };
                return Ok((
                    Some(Undo {
                        kind: Kind::Move,
                        from: (src.volume, src.path),
                        to: (dest.volume, to.clone()),
                        copied: None,
                        renames: Vec::new(),
                    }),
                    Some(disp(&to)),
                    refresh,
                    None,
                ));
            }
            let copied = copy_any(src.end, &src.path, dest.end, &to, p)?;
            if row.kind == Kind::Move {
                // The source goes only once every file was copied and verified.
                remove_copied(src.end, &src.path, &copied, false)?;
            }
            let mut refresh = Vec::new();
            if matches!(dest.end, End::Local) {
                refresh.push(Refresh::Rescan {
                    dir: dest.path.clone(),
                    digests: copied
                        .files
                        .iter()
                        .filter_map(|(rel, d)| {
                            let path = if rel.as_os_str().is_empty() {
                                to.clone()
                            } else {
                                to.join(rel)
                            };
                            Some((path, from_hex(d)?.try_into().ok()?))
                        })
                        .collect(),
                });
            }
            if row.kind == Kind::Move && matches!(src.end, End::Local) {
                refresh.push(Refresh::Forget { entry: id });
            }
            Ok((
                Some(Undo {
                    kind: row.kind,
                    from: (src.volume, src.path),
                    to: (dest.volume, to.clone()),
                    copied: Some(copied),
                    renames: Vec::new(),
                }),
                Some(disp(&to)),
                refresh,
                None,
            ))
        }
        Kind::Renames => {
            let items: Vec<crate::rename::Item> =
                serde_json::from_str(row.items.as_deref().unwrap_or("[]"))
                    .map_err(|e| e.to_string())?;
            run_renames(index, places, &items, p)
        }
        Kind::Merge => run_merge(index, places, row, p),
        Kind::Undo => Err("not here".into()),
    }
}

/// The folders where files were written, to be listed again.
fn received(root: &Path, c: &Copied, digests: bool) -> Vec<Refresh> {
    let mut dirs: BTreeMap<PathBuf, Vec<(PathBuf, Full)>> = BTreeMap::new();
    for (rel, d) in &c.files {
        // New folders are walked with the one they are in.
        let mut dir = rel.parent();
        while let Some(d) = dir.filter(|d| c.dirs.iter().any(|n| n == d)) {
            dir = d.parent();
        }
        let list = dirs
            .entry(dir.map(|d| root.join(d)).unwrap_or_else(|| root.into()))
            .or_default();
        if digests && let Some(d) = from_hex(d).and_then(|d| d.try_into().ok()) {
            list.push((root.join(rel), d));
        }
    }
    dirs.into_iter()
        .map(|(dir, digests)| Refresh::Rescan { dir, digests })
        .collect()
}

fn run_merge(index: &Index, places: &Places, row: &Row, p: &Progress) -> Result<Ran, String> {
    let items: Vec<crate::near::Missing> =
        serde_json::from_str(row.items.as_deref().unwrap_or("[]")).map_err(|e| e.to_string())?;
    let src = places.entry(index, row.entry.ok_or("no item")?)?;
    let dest = places.entry(index, row.dest.ok_or("no folder")?)?;
    if !matches!(dest.end.stat(&dest.path)?, Some((true, ..))) {
        return Err(format!("{} is gone", dest.path.display()));
    }
    let mut copied = Copied::default();
    let mut errors = Vec::new();
    for it in &items {
        if p.cancel.load(Relaxed) {
            errors.push("cancelled".to_string());
            break;
        }
        let rel = PathBuf::from(&it.to);
        let one = (|| -> Result<Full, String> {
            // The folders it needs, from the top.
            let above: Vec<&Path> = rel.ancestors().skip(1).collect();
            for d in above
                .into_iter()
                .rev()
                .filter(|d| !d.as_os_str().is_empty())
            {
                if copied.dirs.iter().any(|x| x == d)
                    || dest.end.stat(&dest.path.join(d))?.is_some()
                {
                    continue;
                }
                dest.end.ok(ActRequest::Mkdir {
                    path: dest.path.join(d),
                })?;
                copied.dirs.push(d.to_path_buf());
            }
            copy_file(
                src.end,
                &src.path.join(&it.from),
                dest.end,
                &dest.path.join(&rel),
                p,
            )
        })();
        match one {
            Ok(d) => copied.files.push((rel, hex(&d))),
            Err(e) => errors.push(e),
        }
    }
    if copied.files.is_empty() {
        let _ = remove_copied(dest.end, &dest.path, &copied, false);
        return Err(errors.pop().unwrap_or_else(|| "nothing to copy".into()));
    }
    let refresh = match dest.end {
        End::Local => received(&dest.path, &copied, true),
        End::Remote(..) => Vec::new(),
    };
    let left = items.len() - copied.files.len();
    let note = errors
        .first()
        .map(|e| format!("{left} of {} not copied: {e}", items.len()));
    Ok((
        Some(Undo {
            kind: Kind::Merge,
            from: (src.volume, src.path),
            to: (dest.volume, dest.path.clone()),
            copied: Some(copied),
            renames: Vec::new(),
        }),
        Some(dest.path.display().to_string()),
        refresh,
        note,
    ))
}

/// Files of one folder given their new names, in an order (and through
/// temporary names) such that none is ever in the way of another. Returns
/// for each whether it got its name, or why not.
fn rename_in_order(
    end: End,
    dir: &Path,
    names: &[(OsString, OsString)],
    p: &Progress,
) -> Vec<Result<(), String>> {
    let mut out: Vec<Result<(), String>> = vec![Err("not done".into()); names.len()];
    let mut now: Vec<OsString> = names.iter().map(|n| n.0.clone()).collect();
    let mv = |from: &OsString, to: &OsString| {
        end.ok(ActRequest::Rename {
            path: dir.join(from),
            to: dir.join(to),
        })
    };
    for s in crate::rename::steps(names) {
        if p.cancel.load(Relaxed) {
            out[s.item] = Err("cancelled".into());
            continue;
        }
        match mv(&now[s.item], &s.to) {
            Ok(()) => {
                if s.last {
                    out[s.item] = Ok(());
                }
                now[s.item] = s.to;
            }
            Err(e) => out[s.item] = Err(e),
        }
    }
    // Never left under a temporary name.
    for (i, (old, new)) in names.iter().enumerate() {
        if now[i] != *old
            && now[i] != *new
            && let Err(e) = mv(&now[i], old)
        {
            out[i] = Err(format!("left as {}: {e}", dir.join(&now[i]).display()));
        }
    }
    out
}

/// "3 of 40 not renamed: …" (the first reason).
fn missed(errors: &[String], total: usize) -> Option<String> {
    errors
        .first()
        .map(|e| format!("{} of {total} not renamed: {e}", errors.len()))
}

fn run_renames(
    index: &Index,
    places: &Places,
    items: &[crate::rename::Item],
    p: &Progress,
) -> Result<Ran, String> {
    // By folder: a name only matters there.
    let mut dirs: BTreeMap<(i64, PathBuf), Vec<&crate::rename::Item>> = BTreeMap::new();
    let mut errors = Vec::new();
    for it in items {
        match places.entry(index, it.entry) {
            Ok(pl) if pl.path.file_name().is_some_and(|n| *n == *it.from) => {
                let dir = pl.path.parent().map(Path::to_path_buf).unwrap_or_default();
                dirs.entry((pl.volume, dir)).or_default().push(it);
            }
            Ok(_) => errors.push(format!("{} has another name now", it.from)),
            Err(e) => errors.push(format!("{}: {e}", it.from)),
        }
    }
    let first = dirs.keys().next().cloned();
    let mut renames = Vec::new();
    let mut local = Vec::new();
    let mut listed = Vec::new();
    for ((volume, dir), its) in dirs {
        let end = places.stored(volume, &dir)?;
        let names: Vec<(OsString, OsString)> = its
            .iter()
            .map(|i| (OsString::from(&i.from), OsString::from(&i.to)))
            .collect();
        for (it, r) in its.iter().zip(rename_in_order(end, &dir, &names, p)) {
            match r {
                Ok(()) => {
                    renames.push((volume, dir.join(&it.from), dir.join(&it.to)));
                    if matches!(end, End::Local) {
                        local.push((it.entry, it.to.as_bytes().to_vec()));
                    }
                }
                Err(e) => errors.push(format!("{}: {e}", it.from)),
            }
        }
        if matches!(end, End::Local) {
            listed.push(dir);
        }
    }
    let note = missed(&errors, items.len());
    let Some((volume, dir)) = first.filter(|_| !renames.is_empty()) else {
        return Err(note.unwrap_or_else(|| "nothing to rename".into()));
    };
    let one_dir = renames.iter().all(|r| r.1.parent() == Some(&dir));
    Ok((
        Some(Undo {
            kind: Kind::Renames,
            from: (volume, dir.clone()),
            to: (volume, dir.clone()),
            copied: None,
            renames,
        }),
        one_dir.then(|| dir.display().to_string()),
        vec![Refresh::RenamedMany {
            entries: local,
            dirs: listed,
        }],
        note,
    ))
}

fn undo_renames(
    places: &Places,
    renames: &[(i64, PathBuf, PathBuf)],
    p: &Progress,
) -> Result<Ran, String> {
    let mut dirs: BTreeMap<(i64, PathBuf), Vec<(OsString, OsString)>> = BTreeMap::new();
    for (volume, before, after) in renames {
        let (Some(dir), Some(b), Some(a)) = (after.parent(), before.file_name(), after.file_name())
        else {
            continue;
        };
        dirs.entry((*volume, dir.to_path_buf()))
            .or_default()
            .push((a.to_owned(), b.to_owned()));
    }
    let mut errors = Vec::new();
    let mut refresh = Vec::new();
    let one = (dirs.len() == 1)
        .then(|| dirs.keys().next().map(|k| k.1.display().to_string()))
        .flatten();
    for ((volume, dir), names) in dirs {
        let end = places.stored(volume, &dir)?;
        for r in rename_in_order(end, &dir, &names, p) {
            errors.extend(r.err());
        }
        if matches!(end, End::Local) {
            refresh.push(Refresh::Rescan {
                dir,
                digests: Vec::new(),
            });
        }
    }
    let note = missed(&errors, renames.len());
    if errors.len() == renames.len() {
        return Err(note.unwrap_or_else(|| "nothing to undo".into()));
    }
    Ok((None, one, refresh, note))
}

fn run_undo(index: &Index, places: &Places, row: &Row, p: &Progress) -> Result<Ran, String> {
    let of = row.undo_of.ok_or("nothing to undo")?;
    let json: String = index
        .conn
        .query_row("SELECT undo_json FROM ops WHERE id = ?1", [of], |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?;
    let u: Undo = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    if u.kind == Kind::Renames {
        return undo_renames(places, &u.renames, p);
    }
    let from = places.stored(u.from.0, &u.from.1)?;
    let to = places.stored(u.to.0, &u.to.1)?;
    let mut refresh = Vec::new();
    let parent_rescan = |end: End, path: &Path, refresh: &mut Vec<Refresh>| {
        if let (End::Local, Some(dir)) = (end, path.parent()) {
            refresh.push(Refresh::Rescan {
                dir: dir.to_path_buf(),
                digests: Vec::new(),
            });
        }
    };
    match (u.kind, &u.copied) {
        (Kind::Mkdir, _) => {
            to.remove(&u.to.1, true)?;
            parent_rescan(to, &u.to.1, &mut refresh);
        }
        // Renamed or moved on one disk: back where it was.
        (Kind::Rename, _) | (Kind::Move, None) => {
            if from.stat(&u.from.1)?.is_some() {
                return Err(format!("{} exists again: left as is", u.from.1.display()));
            }
            to.ok(ActRequest::Rename {
                path: u.to.1.clone(),
                to: u.from.1.clone(),
            })?;
            parent_rescan(to, &u.to.1, &mut refresh);
            parent_rescan(from, &u.from.1, &mut refresh);
        }
        // A copy: the copy goes (if unchanged).
        (Kind::Copy | Kind::Merge, Some(c)) => {
            remove_copied(to, &u.to.1, c, true)?;
            if u.kind == Kind::Merge && matches!(to, End::Local) {
                refresh = received(&u.to.1, c, false);
            }
            parent_rescan(to, &u.to.1, &mut refresh);
        }
        // Moved between disks: copied back, then removed from there.
        (Kind::Move, Some(_)) => {
            let back = copy_any(to, &u.to.1, from, &u.from.1, p)?;
            remove_copied(to, &u.to.1, &back, false)?;
            parent_rescan(to, &u.to.1, &mut refresh);
            parent_rescan(from, &u.from.1, &mut refresh);
        }
        _ => return Err("this operation cannot be undone".into()),
    }
    Ok((None, Some(u.from.1.display().to_string()), refresh, None))
}

// ---------------------------------------------------------------------------
// Rules

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    #[default]
    None,
    Year,
    Month,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Action {
    Move {
        to: i64,
        #[serde(default)]
        sort: SortBy,
    },
    Copy {
        to: i64,
        #[serde(default)]
        sort: SortBy,
    },
    Tag {
        tag: i64,
    },
}

/// When files matching a search appear (in a folder), do something.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Only inside this folder.
    #[serde(default)]
    pub under: Option<i64>,
    /// Criteria, as in the search box.
    #[serde(default)]
    pub query: String,
    pub action: Action,
    /// Run without asking (else: proposed in Operations).
    #[serde(default)]
    pub auto: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleView {
    #[serde(flatten)]
    pub rule: Rule,
    pub last_run: Option<i64>,
    /// Items it has handled.
    pub handled: u64,
    /// Display paths of its folders.
    pub under_path: Option<String>,
    pub to_path: Option<String>,
}

pub fn rules(index: &Index) -> Result<Vec<RuleView>, IndexError> {
    let rows: Vec<(i64, String, Option<i64>, i64)> = index
        .conn
        .prepare(
            "SELECT r.id, r.json, r.last_run, (SELECT count(*) FROM rule_seen s WHERE s.rule_id = r.id)
             FROM rules r ORDER BY r.id",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let path = |id: Option<i64>| -> Result<Option<String>, IndexError> {
        Ok(match id {
            Some(i) => crate::browse::details(index, i)?.map(|d| d.path),
            None => None,
        })
    };
    let mut out = Vec::new();
    for (id, json, last_run, handled) in rows {
        let Ok(mut rule) = serde_json::from_str::<Rule>(&json) else {
            continue;
        };
        rule.id = id;
        let to = match rule.action {
            Action::Move { to, .. } | Action::Copy { to, .. } => Some(to),
            Action::Tag { .. } => None,
        };
        out.push(RuleView {
            under_path: path(rule.under)?,
            to_path: path(to)?,
            rule,
            last_run,
            handled: handled as u64,
        });
    }
    Ok(out)
}

pub fn save_rule(index: &Index, rule: &Rule) -> Result<i64, OpError> {
    if rule.name.trim().is_empty() {
        return Err(OpError::Invalid("a rule needs a name".into()));
    }
    if rule.query.trim().is_empty() && rule.under.is_none() {
        return Err(OpError::Invalid("a rule needs a folder or criteria".into()));
    }
    if let Some(u) = rule.under
        && is_dir(index, u)? != Some(true)
    {
        return Err(OpError::Invalid(
            "the watched folder is not a folder".into(),
        ));
    }
    if let Action::Move { to, .. } | Action::Copy { to, .. } = rule.action
        && is_dir(index, to)? != Some(true)
    {
        return Err(OpError::Invalid("the destination is not a folder".into()));
    }
    let json = serde_json::to_string(&Rule {
        id: 0,
        ..rule.clone()
    })
    .unwrap_or_default();
    if rule.id > 0 {
        let n = index.conn.execute(
            "UPDATE rules SET json = ?2 WHERE id = ?1",
            params![rule.id, json],
        )?;
        if n == 0 {
            return Err(OpError::Invalid("no such rule".into()));
        }
        Ok(rule.id)
    } else {
        index
            .conn
            .execute("INSERT INTO rules (json) VALUES (?1)", [json])?;
        Ok(index.conn.last_insert_rowid())
    }
}

pub fn delete_rule(index: &Index, id: i64) -> Result<(), IndexError> {
    index
        .conn
        .execute("DELETE FROM rule_seen WHERE rule_id = ?1", [id])?;
    index
        .conn
        .execute("UPDATE ops SET rule_id = NULL WHERE rule_id = ?1", [id])?;
    index
        .conn
        .execute("DELETE FROM rules WHERE id = ?1", [id])?;
    Ok(())
}

fn subdir(sort: SortBy, mtime_ns: i64) -> Option<String> {
    if sort == SortBy::None {
        return None;
    }
    let (y, m, _) = crate::util::civil(mtime_ns.div_euclid(1_000_000_000));
    Some(match sort {
        SortBy::Year => format!("{y}"),
        _ => format!("{y}/{m:02}"),
    })
}

/// Runs every enabled rule (or only `only`): new matching items get their
/// operation queued (or proposed) or their tag. Returns how many.
pub fn run_rules(index: &Index, only: Option<i64>) -> Result<usize, IndexError> {
    let mut total = 0;
    for v in rules(index)? {
        let rule = v.rule;
        if only.is_some_and(|o| o != rule.id) || (only.is_none() && !rule.enabled) {
            continue;
        }
        let q = if rule.query.trim().is_empty() {
            "est:fichier".to_string()
        } else {
            rule.query.clone()
        };
        let found = crate::query::find(index, &q, rule.under, crate::query::Order::Date, 1000)?;
        let dest = match rule.action {
            Action::Move { to, .. } | Action::Copy { to, .. } => Some(to),
            Action::Tag { .. } => None,
        };
        let mut tag_ids = Vec::new();
        for hit in found.hits {
            let seen: bool = index.conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM rule_seen WHERE rule_id = ?1 AND entry_id = ?2)",
                params![rule.id, hit.entry_id],
                |r| r.get(0),
            )?;
            if seen {
                continue;
            }
            // What is already in the destination stays there.
            if let Some(d) = dest
                && inside(index, hit.entry_id, d)?
            {
                continue;
            }
            let queued = match rule.action {
                Action::Move { to, sort } | Action::Copy { to, sort } => {
                    let kind = if matches!(rule.action, Action::Move { .. }) {
                        Kind::Move
                    } else {
                        Kind::Copy
                    };
                    queue(
                        index,
                        &NewOp {
                            kind,
                            entry: Some(hit.entry_id),
                            dest: Some(to),
                            name: None,
                            subdir: subdir(sort, hit.mtime),
                        },
                        Some(rule.id),
                        !rule.auto,
                    )
                    .is_ok()
                }
                Action::Tag { .. } => {
                    tag_ids.push(hit.entry_id);
                    true
                }
            };
            if queued {
                index.conn.execute(
                    "INSERT OR IGNORE INTO rule_seen (rule_id, entry_id) VALUES (?1, ?2)",
                    params![rule.id, hit.entry_id],
                )?;
                total += 1;
            }
        }
        if let Action::Tag { tag } = rule.action
            && !tag_ids.is_empty()
            && let Err(e) = crate::tags::apply(index, &tag_ids, tag, true, None)
        {
            eprintln!("[gemello] rule {}: {e}", rule.name);
        }
        index.conn.execute(
            "UPDATE rules SET last_run = ?2 WHERE id = ?1",
            params![rule.id, now_secs()],
        )?;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_to_folders() {
        // 2024-06-15 12:00 UTC
        let ns = 1_718_452_800i64 * 1_000_000_000;
        assert_eq!(subdir(SortBy::Year, ns).as_deref(), Some("2024"));
        assert_eq!(subdir(SortBy::Month, ns).as_deref(), Some("2024/06"));
        assert_eq!(subdir(SortBy::None, ns), None);
        // 2000-02-29
        assert_eq!(
            subdir(SortBy::Month, 951_782_400 * 1_000_000_000).as_deref(),
            Some("2000/02")
        );
    }

    #[test]
    fn names() {
        assert!(valid_name("a b.txt"));
        assert!(!valid_name("a/b"));
        assert!(!valid_name(".."));
        assert!(!valid_name(""));
    }

    #[test]
    fn local_copy_is_verified_and_never_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bin");
        fs::write(&a, vec![7u8; 3 << 20]).unwrap();
        let p = Progress::default();
        let b = dir.path().join("b.bin");
        let d = copy_file(End::Local, &a, End::Local, &b, &p).unwrap();
        assert_eq!(d, *blake3::hash(&fs::read(&a).unwrap()).as_bytes());
        assert_eq!(fs::read(&b).unwrap(), fs::read(&a).unwrap());
        assert_eq!(
            fs::metadata(&a).unwrap().modified().unwrap(),
            fs::metadata(&b).unwrap().modified().unwrap()
        );
        assert!(copy_file(End::Local, &a, End::Local, &b, &p).is_err());
        assert!(!tmp_of(&b).exists());
    }
}
