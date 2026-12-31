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

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::dupes::{self, HashOptions, HashProgress, is_junk};
use crate::index::{Index, IndexError};
use crate::links;
use crate::paths::VolumeLocator;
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
    /// Paths changed on other machines (volume id, path on the agent): the
    /// caller asks their agents to rescan, then syncs.
    pub remote_touched: Vec<(i64, PathBuf)>,
}

/// Result of one elementary operation (also sent back by agents).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    Done {
        dst: Option<PathBuf>,
        undo: Option<String>,
    },
    Skipped {
        reason: String,
    },
    Failed {
        reason: String,
    },
    /// Answer to [`ActRequest::Digests`].
    Digests {
        digests: Vec<[u8; 32]>,
    },
    /// Answer to [`ActRequest::Stat`].
    Stat {
        exists: bool,
        is_dir: bool,
        size: u64,
        mtime: i64,
    },
    /// Answer to [`ActRequest::List`]: paths relative to the folder.
    Listing {
        items: Vec<crate::ops::Listed>,
    },
    /// Answer to [`ActRequest::Read`] (hex).
    Data {
        data: String,
    },
}

#[allow(non_snake_case)]
fn Skipped(reason: impl Into<String>) -> Outcome {
    Outcome::Skipped {
        reason: reason.into(),
    }
}

#[allow(non_snake_case)]
fn Failed(reason: impl Into<String>) -> Outcome {
    Outcome::Failed {
        reason: reason.into(),
    }
}

/// How the kept copy is checked: a path on the same machine (byte-by-byte
/// comparison), or the fresh BLAKE3 digests of its content when it lives on
/// another machine.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keeper {
    Path(PathBuf),
    Digests(Vec<[u8; 32]>),
    /// A similar picture is kept, not an identical one (the user compared
    /// them): it must still exist, at this path on the same machine, or as
    /// checked by the hub (`None`). Nothing is compared.
    Present(Option<PathBuf>),
    /// Nothing is kept: a whole folder goes, if it still holds exactly the
    /// files that were indexed. Agents older than 0.1.37 refuse it.
    Unchanged(Seal),
}

/// The files of a folder: how many, and a digest of their places, sizes and
/// dates, whatever their order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seal {
    pub files: u64,
    pub digest: [u64; 4],
}

impl Seal {
    /// `rel`: the path below the folder, with `/`.
    pub fn add(&mut self, rel: &[u8], size: u64, mtime: i64) {
        let mut h = blake3::Hasher::new();
        h.update(&(rel.len() as u64).to_le_bytes());
        h.update(rel);
        h.update(&size.to_le_bytes());
        h.update(&mtime.to_le_bytes());
        twins::add_lanes(&mut self.digest, &twins::lanes(h.finalize().as_bytes()));
        self.files += 1;
    }

    /// As indexed.
    fn indexed(index: &Index, dir: i64) -> Result<Seal, IndexError> {
        let mut seal = Seal::default();
        let mut stmt = index.conn.prepare_cached(
            "SELECT id, name, kind, size, mtime FROM entries WHERE parent_id = ?1",
        )?;
        let mut todo = vec![(dir, Vec::new())];
        while let Some((id, prefix)) = todo.pop() {
            let mut rows = stmt.query([id])?;
            while let Some(r) = rows.next()? {
                let mut rel: Vec<u8> = prefix.clone();
                rel.extend_from_slice(r.get_ref(1)?.as_blob().unwrap_or_default());
                match r.get::<_, i64>(2)? {
                    0 => seal.add(&rel, r.get::<_, i64>(3)?.max(0) as u64, r.get(4)?),
                    1 => {
                        rel.push(b'/');
                        todo.push((r.get(0)?, rel));
                    }
                    _ => {}
                }
            }
        }
        Ok(seal)
    }

    /// As it is on the disk now.
    fn on_disk(dir: &Path) -> io::Result<Seal> {
        let mut seal = Seal::default();
        let mut todo = vec![(dir.to_path_buf(), Vec::new())];
        while let Some((path, prefix)) = todo.pop() {
            for e in fs::read_dir(&path)? {
                let e = e?;
                let mut rel: Vec<u8> = prefix.clone();
                rel.extend_from_slice(&os_to_bytes(&e.file_name()));
                let ft = e.file_type()?;
                if ft.is_dir() {
                    rel.push(b'/');
                    todo.push((e.path(), rel));
                } else if ft.is_file() {
                    let m = fs::symlink_metadata(e.path())?;
                    seal.add(&rel, m.len(), to_nanos(m.modified()));
                }
            }
        }
        Ok(seal)
    }
}

impl Keeper {
    /// The check for an item of a plan: similar pictures only need their
    /// kept picture to exist (fetching its digests proved it does).
    pub fn for_kind(self, kind: &str) -> Keeper {
        if kind != "similar" {
            return self;
        }
        match self {
            Keeper::Path(p) => Keeper::Present(Some(p)),
            Keeper::Digests(_) | Keeper::Present(None) => Keeper::Present(None),
            k @ (Keeper::Present(Some(_)) | Keeper::Unchanged(_)) => k,
        }
    }
}

/// A file or folder to act on, as indexed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Target {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: i64,
}

/// One elementary operation, run locally or by the agent owning the files.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ActRequest {
    Quarantine {
        qname: String,
        target: Target,
        keeper: Keeper,
    },
    Hardlink {
        target: Target,
        keeper: PathBuf,
    },
    /// The file shares the data of its kept copy (Btrfs, XFS, APFS…).
    /// Agents older than 0.1.51 refuse it, as [`Self::Symlink`].
    Reflink {
        target: Target,
        keeper: PathBuf,
    },
    Symlink {
        target: Target,
        keeper: PathBuf,
    },
    Restore {
        path: PathBuf,
        dst: PathBuf,
    },
    /// A clone gets data of its own again.
    Unshare {
        path: PathBuf,
    },
    /// A link (hard or symbolic) becomes a copy again.
    Unlink {
        path: PathBuf,
        keeper: PathBuf,
        undo: Option<String>,
    },
    Purge {
        qname: String,
        dst: PathBuf,
        is_dir: bool,
        keeper: Keeper,
    },
    /// Fresh digests of a kept copy (file or every file of a folder).
    Digests {
        path: PathBuf,
        is_dir: bool,
    },
    // File operations (SPEC F7, lot D); agents older than 0.1.25 refuse them.
    /// Renames or moves within one file system; never replaces anything.
    Rename {
        path: PathBuf,
        to: PathBuf,
    },
    /// Creates a folder and its missing parents.
    Mkdir {
        path: PathBuf,
    },
    /// What a path is.
    Stat {
        path: PathBuf,
    },
    /// Every file and folder under a folder.
    List {
        path: PathBuf,
    },
    /// Up to `len` bytes from `offset` (hex in the answer).
    Read {
        path: PathBuf,
        offset: u64,
        len: u64,
    },
    /// Writes hex `data` at `offset` (0 creates or empties the file).
    Write {
        path: PathBuf,
        offset: u64,
        data: String,
    },
    /// Puts a fully written file in place (never replacing one) with its date.
    Finish {
        tmp: PathBuf,
        to: PathBuf,
        mtime: i64,
    },
    /// Removes a file, or an empty folder.
    Remove {
        path: PathBuf,
        is_dir: bool,
    },
}

impl ActRequest {
    /// Every path the operation touches (agents check them against their roots).
    pub fn paths(&self) -> Vec<&Path> {
        match self {
            Self::Quarantine { target, keeper, .. } => {
                let mut v = vec![target.path.as_path()];
                if let Keeper::Path(k) | Keeper::Present(Some(k)) = keeper {
                    v.push(k);
                }
                v
            }
            Self::Hardlink { target, keeper }
            | Self::Reflink { target, keeper }
            | Self::Symlink { target, keeper } => vec![&target.path, keeper],
            Self::Restore { path, dst } => vec![path, dst],
            Self::Unlink { path, keeper, .. } => vec![path, keeper],
            Self::Purge { dst, keeper, .. } => {
                let mut v = vec![dst.as_path()];
                if let Keeper::Path(k) | Keeper::Present(Some(k)) = keeper {
                    v.push(k);
                }
                v
            }
            Self::Digests { path, .. } => vec![path],
            Self::Rename { path, to } => vec![path, to],
            Self::Finish { tmp, to, .. } => vec![tmp, to],
            Self::Unshare { path }
            | Self::Mkdir { path }
            | Self::Stat { path }
            | Self::List { path }
            | Self::Read { path, .. }
            | Self::Write { path, .. }
            | Self::Remove { path, .. } => vec![path],
        }
    }
}

/// Runs one operation on this machine. `limit` keeps the quarantine inside
/// a folder (agents: their root).
pub fn perform(req: &ActRequest, limit: Option<&Path>) -> Outcome {
    match req {
        ActRequest::Quarantine {
            qname,
            target,
            keeper,
        } => quarantine(qname, target, keeper, limit),
        ActRequest::Hardlink { target, keeper } => link(target, keeper, |k, tmp| {
            fs::hard_link(k, tmp).map_err(|e| format!("creating hard link: {e}"))
        }),
        ActRequest::Symlink { target, keeper } => link(target, keeper, |k, tmp| {
            links::symlink(k, tmp).map_err(|e| format!("creating symbolic link: {e}"))
        }),
        ActRequest::Reflink { target, keeper } => reflink(target, keeper),
        ActRequest::Unshare { path } => match links::unshare(path) {
            Ok(()) => Outcome::Done {
                dst: None,
                undo: None,
            },
            Err(e) => Failed(format!("copying: {e}")),
        },
        ActRequest::Restore { path, dst } => restore_path(path, dst),
        ActRequest::Unlink { path, keeper, undo } => unlink_path(path, keeper, undo.as_deref()),
        ActRequest::Purge {
            qname,
            dst,
            is_dir,
            keeper,
        } => purge_one(qname, dst, *is_dir, keeper),
        ActRequest::Digests { path, is_dir } => match digests_of(path, *is_dir) {
            Ok(digests) => Outcome::Digests { digests },
            Err(e) => Failed(format!("{}: {e}", path.display())),
        },
        other => crate::ops::perform_file_op(other),
    }
}

/// Runs [`ActRequest`]s on the node holding a remote volume.
pub trait RemoteActor {
    fn act(&self, volume_id: i64, req: &ActRequest) -> Result<Outcome, String>;
}

#[derive(Serialize, Deserialize)]
struct LinkUndo {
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

/// Where an item lives right now.
enum Place {
    Local(PathBuf),
    Remote {
        volume: i64,
        node: i64,
        path: PathBuf,
    },
    Unknown(String),
}

/// Stored in `plan_items.undo_json` for every executed item.
#[derive(Serialize, Deserialize)]
struct Done {
    /// `local` or `remote`.
    at: String,
    path: PathBuf,
    volume: i64,
    #[serde(default)]
    undo: Option<String>,
}

/// Routes items to this machine or to the agent holding them.
struct Router<'a> {
    locator: VolumeLocator,
    node_of: HashMap<i64, i64>,
    remote: Option<&'a dyn RemoteActor>,
}

impl<'a> Router<'a> {
    fn new(index: &Index, remote: Option<&'a dyn RemoteActor>) -> Result<Self, IndexError> {
        Ok(Self {
            locator: VolumeLocator::new(index)?,
            node_of: index
                .volumes()?
                .into_iter()
                .map(|v| (v.id, v.node_id))
                .collect(),
            remote,
        })
    }

    /// Recomputed from the index (never parsed from a displayed path).
    fn place(&self, index: &Index, entry_id: i64, volume: i64) -> Result<Place, IndexError> {
        let row: Option<(Option<i64>, Vec<u8>)> = index
            .conn
            .query_row(
                "SELECT parent_id, name FROM entries WHERE id = ?1",
                [entry_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((parent, name)) = row else {
            return Ok(Place::Unknown("no longer indexed".into()));
        };
        let mut resolver = crate::paths::PathResolver::new(index);
        let rel = match parent {
            Some(p) => resolver.child(p, &name)?,
            None => PathBuf::new(),
        };
        if let Some(abs) = self.locator.resolve(volume, &rel) {
            return Ok(Place::Local(abs));
        }
        if let Some(path) = self.locator.remote_path(volume, &rel) {
            return Ok(Place::Remote {
                volume,
                node: self.node_of.get(&volume).copied().unwrap_or(-1),
                path,
            });
        }
        Ok(Place::Unknown("volume not reachable from here".into()))
    }

    fn run(&self, place: &Place, req: &ActRequest) -> Outcome {
        match place {
            Place::Local(_) => perform(req, None),
            Place::Remote { volume, .. } => match self.remote {
                Some(r) => r.act(*volume, req).unwrap_or_else(Failed),
                None => Skipped("on another machine: sync its node first"),
            },
            Place::Unknown(why) => Skipped(why.clone()),
        }
    }

    /// The kept copy can still be read (its first file, for a folder).
    fn readable(&self, index: &Index, keeper: &PlanItem) -> Result<bool, IndexError> {
        let place = self.place(index, keeper.entry_id, keeper.volume_id)?;
        let Some(path) = path_of(&place) else {
            return Ok(false);
        };
        if crate::roles::source_volumes(index)?.contains(&keeper.volume_id) {
            // It answers no such request; the digests are read whole.
            let req = ActRequest::Digests {
                path: path.to_path_buf(),
                is_dir: keeper.is_dir,
            };
            return Ok(matches!(self.run(&place, &req), Outcome::Digests { .. }));
        }
        let mut path = path.to_path_buf();
        if keeper.is_dir {
            let list = ActRequest::List { path: path.clone() };
            let Outcome::Listing { items } = self.run(&place, &list) else {
                return Ok(false);
            };
            match items.iter().find(|i| !i.is_dir) {
                Some(i) => path.push(&i.rel),
                None => return Ok(false),
            }
        }
        // Opened, not only looked at: a network disk remembers for a while
        // what it saw.
        let read = ActRequest::Read {
            path,
            offset: 0,
            len: 1,
        };
        Ok(matches!(self.run(&place, &read), Outcome::Data { .. }))
    }

    /// How `target` checks its kept copy: a path on the same machine, or
    /// fresh digests computed where the kept copy lives.
    fn keeper_for(
        &self,
        index: &Index,
        keeper: &PlanItem,
        target: &Place,
    ) -> Result<Keeper, Outcome> {
        let kp = self
            .place(index, keeper.entry_id, keeper.volume_id)
            .map_err(|e| Failed(e.to_string()))?;
        match (target, &kp) {
            (Place::Local(_), Place::Local(p)) => Ok(Keeper::Path(p.clone())),
            (Place::Remote { node: a, .. }, Place::Remote { node: b, path, .. }) if a == b => {
                Ok(Keeper::Path(path.clone()))
            }
            (_, Place::Unknown(why)) => Err(Skipped(format!("kept copy: {why}"))),
            (_, Place::Local(p)) => digests_of(p, keeper.is_dir)
                .map(Keeper::Digests)
                .map_err(|e| Skipped(format!("kept copy unreadable: {e}"))),
            (_, Place::Remote { .. }) => {
                let path = match &kp {
                    Place::Remote { path, .. } => path.clone(),
                    _ => unreachable!(),
                };
                match self.run(
                    &kp,
                    &ActRequest::Digests {
                        path,
                        is_dir: keeper.is_dir,
                    },
                ) {
                    Outcome::Digests { digests } => Ok(Keeper::Digests(digests)),
                    Outcome::Skipped { reason } | Outcome::Failed { reason } => {
                        Err(Skipped(format!("kept copy: {reason}")))
                    }
                    _ => Err(Failed("unexpected answer")),
                }
            }
        }
    }
}

fn path_of(place: &Place) -> Option<&Path> {
    match place {
        Place::Local(p) => Some(p),
        Place::Remote { path, .. } => Some(path),
        Place::Unknown(_) => None,
    }
}

fn done_record(place: &Place, volume: i64, undo: Option<String>) -> Option<String> {
    let (at, path) = match place {
        Place::Local(p) => ("local", p.clone()),
        Place::Remote { path, .. } => ("remote", path.clone()),
        Place::Unknown(_) => return None,
    };
    serde_json::to_string(&Done {
        at: at.into(),
        path,
        volume,
        undo,
    })
    .ok()
}

/// Where an executed item was, from its record (older records: local path).
fn done_place(
    item: &PlanItem,
    undo_json: Option<&str>,
    router: &Router,
) -> (Place, Option<String>) {
    match undo_json.and_then(|j| serde_json::from_str::<Done>(j).ok()) {
        Some(d) if d.at == "remote" => (
            Place::Remote {
                volume: d.volume,
                node: router.node_of.get(&d.volume).copied().unwrap_or(-1),
                path: d.path,
            },
            d.undo,
        ),
        Some(d) => (Place::Local(d.path), d.undo),
        None => (
            Place::Local(PathBuf::from(&item.path)),
            undo_json.map(str::to_string),
        ),
    }
}

/// The full digest of a file about to be deleted with all its copies: from
/// the index, or read now when it never had one (a file of unique size).
fn purged_content(
    index: &Index,
    item: &PlanItem,
    place: &Place,
) -> Result<Option<Vec<u8>>, IndexError> {
    let h: Option<Vec<u8>> = index
        .conn
        .query_row(
            "SELECT full_h FROM entries WHERE id = ?1",
            [item.entry_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok(h.or_else(|| match place {
        Place::Local(p) => crate::hash::full(p).ok().map(|h| h.to_vec()),
        _ => None,
    }))
}

/// Both entries hold the same content (same full digest).
fn same_content(index: &Index, a: i64, b: i64) -> Result<bool, IndexError> {
    Ok(index.conn.query_row(
        "SELECT x.full_h IS NOT NULL AND x.full_h = y.full_h
         FROM entries x, entries y WHERE x.id = ?1 AND y.id = ?2",
        [a, b],
        |r| r.get(0),
    )?)
}

fn undo_json_of(index: &Index, id: i64) -> Result<Option<String>, IndexError> {
    Ok(index.conn.query_row(
        "SELECT undo_json FROM plan_items WHERE id = ?1",
        [id],
        |r| r.get(0),
    )?)
}

/// Runs every pending removal of a plan (local files only).
pub fn execute(
    index: &mut Index,
    plan_id: i64,
    progress: &JobProgress,
) -> Result<JobReport, ActionError> {
    execute_with(index, plan_id, progress, None)
}

/// Runs every pending removal of a plan; files on other machines go through
/// `remote` (their agent), which re-verifies them the same way.
pub fn execute_with(
    index: &mut Index,
    plan_id: i64,
    progress: &JobProgress,
    remote: Option<&dyn RemoteActor>,
) -> Result<JobReport, ActionError> {
    require(index, plan_id, &["draft", "partial"])?;
    plan::set_status(index, plan_id, "executing")?;
    // A cart being executed becomes a plan of the history; the next
    // additions start a new cart.
    plan::close_cart(index, plan_id)?;
    let qname = plan::quarantine_name(index, plan_id)?;
    let items = plan::items(index, plan_id)?;
    let keepers = plan::keepers(&items);
    let router = Router::new(index, remote)?;
    // Checked again now: tags may have changed since the plan was made.
    let protection = crate::tags::Protection::load(index)?;
    let trash = crate::settings::use_trash(index)?;
    let sources = crate::roles::source_volumes(index)?;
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
        let place = router.place(index, item.entry_id, item.volume_id)?;
        // Every copy deleted: its content is remembered (read now, while
        // the index still knows it).
        let memo = if item.kind == "purge" && !item.is_dir {
            purged_content(index, item, &place)?
        } else {
            None
        };
        let whole = item.kind == "purge" && item.is_dir;
        let holds_protected = whole && crate::bigdirs::holds_protected(index, item.entry_id)?;
        let lost = !item.is_dir
            && protection.content(index, item.entry_id)?
            && match keepers.get(&item.grp) {
                Some(k) => !same_content(index, k.entry_id, item.entry_id)?,
                None => true,
            };
        let outcome = match (keepers.get(&item.grp), path_of(&place)) {
            _ if protection.shields(item.volume_id, &item.path) => {
                Skipped("in a folder tagged protected")
            }
            _ if holds_protected => Skipped("it holds a content tagged protected"),
            _ if lost => Skipped("its content is tagged protected and no copy would stay"),
            (None, _) if item.kind != "purge" => Skipped("group has no kept copy"),
            (_, None) => match &place {
                Place::Unknown(why) => Skipped(why.clone()),
                _ => Failed("no path for this item"),
            },
            (k, Some(path)) => {
                let target = Target {
                    path: path.to_path_buf(),
                    is_dir: item.is_dir,
                    size: item.size,
                    mtime: item.mtime,
                };
                // Every copy goes (purge): only checked unchanged.
                let keeper = match k {
                    Some(k) => router
                        .keeper_for(index, k, &place)
                        .map(|k| k.for_kind(&item.kind)),
                    None if whole => Ok(Keeper::Unchanged(Seal::indexed(index, item.entry_id)?)),
                    None => Ok(Keeper::Present(None)),
                };
                match (item.op.as_str(), keeper) {
                    (_, Err(o)) => o,
                    ("quarantine", Ok(keeper)) if trash && matches!(place, Place::Local(_)) => {
                        trash_or_quarantine(&qname, &target, &keeper)
                    }
                    ("quarantine", Ok(keeper)) => router.run(
                        &place,
                        &ActRequest::Quarantine {
                            qname: qname.clone(),
                            target,
                            keeper,
                        },
                    ),
                    ("hardlink", Ok(Keeper::Path(keeper))) => {
                        router.run(&place, &ActRequest::Hardlink { target, keeper })
                    }
                    ("symlink", Ok(Keeper::Path(keeper))) => {
                        router.run(&place, &ActRequest::Symlink { target, keeper })
                    }
                    ("reflink", Ok(Keeper::Path(keeper))) => {
                        let o = router.run(
                            &place,
                            &ActRequest::Reflink {
                                target,
                                keeper: keeper.clone(),
                            },
                        );
                        if let (Place::Local(p), Outcome::Done { .. }) = (&place, &o) {
                            links::forget_places(index, &[p, &keeper])?;
                        }
                        o
                    }
                    ("hardlink" | "symlink" | "reflink", Ok(_)) => {
                        Skipped("a link needs the kept copy on the same machine")
                    }
                    (op, _) => Skipped(format!("unsupported operation {op}")),
                }
            }
        };
        // A source may be another way to the very files that are kept (a
        // server also seen as a shared folder, or by its own agent).
        let outcome = match (outcome, keepers.get(&item.grp)) {
            (Outcome::Done { dst: Some(dst), .. }, Some(k))
                if sources.contains(&item.volume_id)
                    // Else already checked there.
                    && k.volume_id != item.volume_id
                    && !router.readable(index, k)? =>
            {
                match router.run(
                    &place,
                    &ActRequest::Restore {
                        path: path_of(&place).unwrap_or(Path::new("")).to_path_buf(),
                        dst: dst.clone(),
                    },
                ) {
                    Outcome::Done { .. } => {
                        Skipped("the kept copy went with it: it is the same file, seen another way")
                    }
                    // Not back: written down as done, to be undone.
                    _ => Outcome::Done {
                        dst: Some(dst),
                        undo: None,
                    },
                }
            }
            (o, _) => o,
        };
        match outcome {
            Outcome::Done { dst, undo } => {
                if let Some(h) = &memo {
                    let name = item.path.rsplit(['/', '\\']).next().unwrap_or(&item.path);
                    crate::deleted::remember(index, h, item.size, name, plan_id)?;
                }
                let rec = done_record(&place, item.volume_id, undo);
                record(index, item, "done", None, dst.as_deref(), rec.as_deref())?;
                report.done += 1;
                report.bytes += item.bytes;
                match &place {
                    Place::Local(p) => touched.push(p.clone()),
                    Place::Remote { volume, path, .. } => {
                        report.remote_touched.push((*volume, path.clone()))
                    }
                    Place::Unknown(_) => {}
                }
            }
            Outcome::Skipped { reason } => {
                record(index, item, "skipped", Some(&reason), None, None)?;
                report.skipped += 1;
            }
            Outcome::Failed { reason } => {
                record(index, item, "failed", Some(&reason), None, None)?;
                report.failed += 1;
            }
            Outcome::Digests { .. }
            | Outcome::Stat { .. }
            | Outcome::Listing { .. }
            | Outcome::Data { .. } => {
                record(index, item, "failed", Some("unexpected answer"), None, None)?;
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
    index.conn.execute(
        "UPDATE plans SET executed = ?2 WHERE id = ?1",
        rusqlite::params![plan_id, crate::util::now_secs()],
    )?;
    refresh(index, &touched, progress, &mut report);
    Ok(report)
}

/// Puts back everything a plan moved or linked (local files only).
pub fn undo(
    index: &mut Index,
    plan_id: i64,
    progress: &JobProgress,
) -> Result<JobReport, ActionError> {
    undo_with(index, plan_id, progress, None)
}

pub fn undo_with(
    index: &mut Index,
    plan_id: i64,
    progress: &JobProgress,
    remote: Option<&dyn RemoteActor>,
) -> Result<JobReport, ActionError> {
    require(index, plan_id, &["done", "partial", "undo-partial"])?;
    plan::set_status(index, plan_id, "undoing")?;
    let items = plan::items(index, plan_id)?;
    let keepers = plan::keepers(&items);
    let router = Router::new(index, remote)?;
    let qname = plan::quarantine_name(index, plan_id)?;
    let todo: Vec<&PlanItem> = items.iter().rev().filter(|i| i.status == "done").collect();
    progress.total.store(todo.len() as u64, Relaxed);
    progress.done.store(0, Relaxed);

    let mut report = JobReport::default();
    let mut touched = Vec::new();
    for item in todo {
        progress.set(&item.path);
        let (place, inner) = done_place(item, undo_json_of(index, item.id)?.as_deref(), &router);
        let path = path_of(&place).map(Path::to_path_buf).unwrap_or_default();
        let outcome = match (item.op.as_str(), &item.dst) {
            ("quarantine", Some(dst)) => router.run(
                &place,
                &ActRequest::Restore {
                    path: path.clone(),
                    dst: PathBuf::from(dst),
                },
            ),
            ("quarantine", None) => Failed("quarantine location unknown"),
            ("reflink", _) => {
                let o = router.run(&place, &ActRequest::Unshare { path: path.clone() });
                if let (Place::Local(p), Outcome::Done { .. }) = (&place, &o) {
                    let mut paths = vec![p.clone()];
                    if let Some(k) = keepers.get(&item.grp)
                        && let Place::Local(k) = router.place(index, k.entry_id, k.volume_id)?
                    {
                        paths.push(k);
                    }
                    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
                    links::forget_places(index, &paths)?;
                }
                o
            }
            ("hardlink" | "symlink", _) => match keepers.get(&item.grp) {
                Some(k) => match router.keeper_for(index, k, &place) {
                    Ok(Keeper::Path(keeper)) => router.run(
                        &place,
                        &ActRequest::Unlink {
                            path: path.clone(),
                            keeper,
                            undo: inner,
                        },
                    ),
                    Ok(_) => Skipped("kept copy not on the same volume"),
                    Err(o) => o,
                },
                None => Skipped("group has no kept copy"),
            },
            (op, _) => Skipped(format!("unsupported operation {op}")),
        };
        match outcome {
            Outcome::Done { .. } => {
                record(index, item, "undone", None, None, None)?;
                report.done += 1;
                report.bytes += item.bytes;
                match &place {
                    Place::Local(p) => touched.push(p.clone()),
                    Place::Remote { volume, path, .. } => {
                        report.remote_touched.push((*volume, path.clone()))
                    }
                    Place::Unknown(_) => {}
                }
            }
            Outcome::Skipped { reason } | Outcome::Failed { reason } => {
                index.conn.execute(
                    "UPDATE plan_items SET message = ?2 WHERE id = ?1",
                    params![item.id, reason],
                )?;
                report.skipped += 1;
            }
            Outcome::Digests { .. }
            | Outcome::Stat { .. }
            | Outcome::Listing { .. }
            | Outcome::Data { .. } => report.failed += 1,
        }
        progress.done.fetch_add(1, Relaxed);
    }
    let status = if report.failed + report.skipped == 0 {
        "undone"
    } else {
        "undo-partial"
    };
    plan::set_status(index, plan_id, status)?;
    // What it deleted is back: no longer remembered as deleted.
    crate::deleted::undone(index, plan_id)?;
    for item in items.iter().filter(|i| i.op == "quarantine") {
        if let Some(dst) = &item.dst {
            prune_empty(Path::new(dst), &qname);
        }
    }
    refresh(index, &touched, progress, &mut report);
    Ok(report)
}

/// Deletes a plan's quarantine for good (irreversible; local files only).
pub fn purge(
    index: &mut Index,
    plan_id: i64,
    progress: &JobProgress,
) -> Result<JobReport, ActionError> {
    purge_with(index, plan_id, progress, None)
}

/// Deletes a plan's quarantine for good. Each item is first checked again
/// against its kept copy: if the kept copy vanished or changed, the
/// quarantined copy may be the last one — it is kept.
pub fn purge_with(
    index: &mut Index,
    plan_id: i64,
    progress: &JobProgress,
    remote: Option<&dyn RemoteActor>,
) -> Result<JobReport, ActionError> {
    require(index, plan_id, &["done", "partial"])?;
    let qname = plan::quarantine_name(index, plan_id)?;
    let items = plan::items(index, plan_id)?;
    let keepers = plan::keepers(&items);
    let router = Router::new(index, remote)?;
    let todo: Vec<&PlanItem> = items
        .iter()
        .filter(|i| i.op == "quarantine" && i.status == "done" && !plan::trashed(i))
        .collect();
    // What went to the trash of the desktop is emptied there.
    let in_trash = items.iter().any(plan::trashed);
    if todo.is_empty() && in_trash {
        return Ok(JobReport::default());
    }
    progress.total.store(todo.len() as u64, Relaxed);
    progress.done.store(0, Relaxed);

    let mut report = JobReport::default();
    for item in todo {
        progress.set(&item.path);
        let (place, _) = done_place(item, undo_json_of(index, item.id)?.as_deref(), &router);
        let outcome = match (&item.dst, keepers.get(&item.grp)) {
            (None, _) => Failed("quarantine location unknown"),
            (Some(dst), None) if item.kind == "purge" => router.run(
                &place,
                &ActRequest::Purge {
                    qname: qname.clone(),
                    dst: PathBuf::from(dst),
                    is_dir: item.is_dir,
                    keeper: Keeper::Present(None),
                },
            ),
            (_, None) => Skipped("group has no kept copy"),
            (Some(dst), Some(k)) => match router.keeper_for(index, k, &place) {
                Err(o) => o,
                Ok(keeper) => router.run(
                    &place,
                    &ActRequest::Purge {
                        qname: qname.clone(),
                        dst: PathBuf::from(dst),
                        is_dir: item.is_dir,
                        keeper: keeper.for_kind(&item.kind),
                    },
                ),
            },
        };
        match outcome {
            Outcome::Done { undo, .. } => {
                record(index, item, "purged", undo.as_deref(), None, None)?;
                report.done += 1;
                report.bytes += item.bytes;
            }
            Outcome::Skipped { reason } => {
                index.conn.execute(
                    "UPDATE plan_items SET message = ?2 WHERE id = ?1",
                    params![item.id, format!("not purged: {reason}")],
                )?;
                report.skipped += 1;
                report
                    .warnings
                    .push(format!("{} kept in quarantine: {reason}", item.path));
            }
            Outcome::Failed { reason } => {
                report.failed += 1;
                report.warnings.push(format!("{}: {reason}", item.path));
            }
            Outcome::Digests { .. }
            | Outcome::Stat { .. }
            | Outcome::Listing { .. }
            | Outcome::Data { .. } => report.failed += 1,
        }
        progress.done.fetch_add(1, Relaxed);
    }
    if report.failed + report.skipped == 0 {
        // Links stay done; the plan can no longer be undone.
        plan::set_status(index, plan_id, "purged")?;
    }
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

/// The file at `t.path` is still what was indexed.
fn check_unchanged(t: &Target) -> Result<fs::Metadata, Outcome> {
    let m = fs::symlink_metadata(&t.path).map_err(|_| Skipped("no longer exists"))?;
    if !m.is_file() {
        return Err(Skipped("no longer a regular file"));
    }
    if m.len() != t.size || to_nanos(m.modified()) != t.mtime {
        return Err(Skipped("changed since the scan"));
    }
    Ok(m)
}

/// Both paths lead to one file (links are followed).
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!((fs::metadata(a), fs::metadata(b)),
            (Ok(a), Ok(b)) if a.dev() == b.dev() && a.ino() == b.ino())
    }
    #[cfg(windows)]
    {
        crate::winid::of(a).is_some_and(|a| Some(a) == crate::winid::of(b))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (a, b);
        false
    }
}

/// Verifies a file against its kept copy: byte by byte on the same machine,
/// by fresh digest otherwise.
fn check_file(t: &Target, keeper: &Keeper) -> Result<fs::Metadata, Outcome> {
    let m = check_unchanged(t)?;
    match keeper {
        Keeper::Path(k) => {
            let km = fs::metadata(k).map_err(|_| Skipped("kept copy is missing"))?;
            if !km.is_file() || km.len() != m.len() {
                return Err(Skipped("kept copy has changed"));
            }
            if same_file(&t.path, k) {
                return Err(Skipped("already the same file as the kept copy"));
            }
            match files_equal(&t.path, k) {
                Ok(true) => Ok(m),
                Ok(false) => Err(Skipped("content differs from the kept copy")),
                Err(e) => Err(Failed(format!("comparing: {e}"))),
            }
        }
        Keeper::Digests(d) => match crate::hash::full(&t.path) {
            Ok(h) if d.contains(&h) => Ok(m),
            Ok(_) => Err(Skipped("content differs from the kept copy")),
            Err(e) => Err(Failed(format!("reading: {e}"))),
        },
        Keeper::Unchanged(_) => Err(Failed("a file, not a folder")),
        Keeper::Present(k) => {
            if let Some(k) = k {
                let km = fs::metadata(k).map_err(|_| Skipped("kept picture is missing"))?;
                if !km.is_file() {
                    return Err(Skipped("kept picture is missing"));
                }
                if same_file(&t.path, k) {
                    return Err(Skipped("already the same file as the kept picture"));
                }
            }
            Ok(m)
        }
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

fn counts(p: &Path, size: u64) -> bool {
    let name = p.file_name().map(os_to_bytes).unwrap_or_default();
    size > 0 && !is_junk(&name)
}

/// Fresh digests of a file, or of every non-empty, non-junk file of a folder.
pub fn digests_of(path: &Path, is_dir: bool) -> io::Result<Vec<[u8; 32]>> {
    if !is_dir {
        return Ok(vec![crate::hash::full(path)?]);
    }
    let mut files = Vec::new();
    walk_files(path, &mut files)?;
    files
        .iter()
        .filter(|(p, s)| counts(p, *s))
        .map(|(p, _)| crate::hash::full(p))
        .collect()
}

/// Every non-empty, non-junk file of `dir` has an identical file in the kept
/// copy (a folder on this machine, or a set of digests).
fn check_dir(dir: &Path, keeper: &Keeper) -> Result<(), Outcome> {
    match fs::symlink_metadata(dir) {
        Ok(m) if m.is_dir() => {}
        _ => return Err(Skipped("folder no longer exists")),
    }
    if let Keeper::Unchanged(seal) = keeper {
        let now = Seal::on_disk(dir).map_err(|e| Failed(format!("reading folder: {e}")))?;
        return if now == *seal {
            Ok(())
        } else if now.files != seal.files {
            Err(Skipped(format!(
                "changed since the scan: it holds {} files, {} were indexed",
                now.files, seal.files
            )))
        } else {
            Err(Skipped("changed since the scan"))
        };
    }
    let mut src = Vec::new();
    walk_files(dir, &mut src).map_err(|e| Failed(format!("reading folder: {e}")))?;
    let fail = |p: &Path| {
        let rel = p.strip_prefix(dir).unwrap_or(p);
        Skipped(format!(
            "{} has no identical copy in the kept folder",
            rel.display()
        ))
    };
    match keeper {
        Keeper::Present(_) | Keeper::Unchanged(_) => {
            Err(Failed("similar pictures are files, not folders"))
        }
        Keeper::Digests(d) => {
            let set: HashSet<&[u8; 32]> = d.iter().collect();
            for (p, size) in src.iter().filter(|(p, s)| counts(p, *s)) {
                let _ = size;
                let h =
                    crate::hash::full(p).map_err(|e| Failed(format!("{}: {e}", p.display())))?;
                if !set.contains(&h) {
                    return Err(fail(p));
                }
            }
            Ok(())
        }
        Keeper::Path(kept) => {
            if !kept.is_dir() {
                return Err(Skipped("kept folder is missing"));
            }
            let mut keep = Vec::new();
            walk_files(kept, &mut keep).map_err(|e| Failed(format!("reading kept folder: {e}")))?;
            let mut by_size: HashMap<u64, Vec<&PathBuf>> = HashMap::new();
            for (p, s) in &keep {
                by_size.entry(*s).or_default().push(p);
            }
            let mut digests: HashMap<u64, HashSet<[u8; 32]>> = HashMap::new();
            for (p, size) in src.iter().filter(|(p, s)| counts(p, *s)) {
                if !digests.contains_key(size) {
                    let mut set = HashSet::new();
                    for k in by_size.get(size).map(Vec::as_slice).unwrap_or_default() {
                        let h = crate::hash::full(k)
                            .map_err(|e| Failed(format!("{}: {e}", k.display())))?;
                        set.insert(h);
                    }
                    digests.insert(*size, set);
                }
                let h =
                    crate::hash::full(p).map_err(|e| Failed(format!("{}: {e}", p.display())))?;
                if !digests[size].contains(&h) {
                    return Err(fail(p));
                }
            }
            Ok(())
        }
    }
}

/// Where `src` goes: under the highest folder of its file system (between
/// the mount point and `src`, and inside `limit` if given) where a
/// quarantine can be created, so the move is a `rename`.
fn quarantine_target(qname: &str, src: &Path, limit: Option<&Path>) -> Result<PathBuf, Outcome> {
    let loc = volume::locate(src).map_err(|e| Failed(format!("locating volume: {e}")))?;
    let canon = fs::canonicalize(src).map_err(|e| Failed(e.to_string()))?;
    let mount = &loc.mount.mount_point;
    let parent = canon.parent().unwrap_or(&canon);
    let mut bases: Vec<&Path> = parent
        .ancestors()
        .take_while(|a| a.starts_with(mount))
        .filter(|a| limit.is_none_or(|l| a.starts_with(l)))
        .collect();
    bases.reverse(); // top-down
    for base in bases.into_iter().filter(|b| !is_shared_temp(b)) {
        let root = plan::quarantine_root(base, qname);
        if fs::create_dir_all(&root).is_ok() {
            let rel = canon.strip_prefix(base).expect("ancestor");
            return Ok(root.join(rel));
        }
    }
    Err(Failed(
        "no writable folder for the quarantine on this volume",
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
        return Failed(format!("{} already exists", dst.display()));
    }
    if let Some(parent) = dst.parent()
        && let Err(e) = fs::create_dir_all(parent)
    {
        return Failed(format!("creating {}: {e}", parent.display()));
    }
    match fs::rename(src, dst) {
        Ok(()) => Outcome::Done {
            dst: Some(dst.to_path_buf()),
            undo: None,
        },
        Err(e) => Failed(format!("moving to quarantine: {e}")),
    }
}

/// Still what was indexed, and its kept copy is there.
fn check(t: &Target, keeper: &Keeper) -> Result<(), Outcome> {
    if t.is_dir {
        check_dir(&t.path, keeper)
    } else {
        check_file(t, keeper).map(|_| ())
    }
}

/// To the trash of the desktop; to the quarantine where there is none.
fn trash_or_quarantine(qname: &str, t: &Target, keeper: &Keeper) -> Outcome {
    if let Err(o) = check(t, keeper) {
        return o;
    }
    if let Ok(dst) = crate::trash::put(&t.path) {
        return Outcome::Done {
            dst: Some(dst),
            undo: None,
        };
    }
    match quarantine_target(qname, &t.path, None) {
        Ok(dst) => move_to(&t.path, &dst),
        Err(o) => o,
    }
}

fn quarantine(qname: &str, t: &Target, keeper: &Keeper, limit: Option<&Path>) -> Outcome {
    if let Err(o) = check(t, keeper) {
        return o;
    }
    match quarantine_target(qname, &t.path, limit) {
        Ok(dst) => move_to(&t.path, &dst),
        Err(o) => o,
    }
}

/// The file shares the data of its kept copy, and stays the same otherwise.
fn reflink(t: &Target, keeper: &Path) -> Outcome {
    if let Err(o) = check_file(t, &Keeper::Path(keeper.to_path_buf())) {
        return o;
    }
    match links::clone_onto(keeper, &t.path) {
        Ok(()) => Outcome::Done {
            dst: None,
            undo: None,
        },
        Err(e) => Failed(format!("cloning: {e}")),
    }
}

/// Replaces a file by a link to its kept copy, made aside by `make`.
fn link(t: &Target, keeper: &Path, make: impl Fn(&Path, &Path) -> Result<(), String>) -> Outcome {
    let meta = match check_file(t, &Keeper::Path(keeper.to_path_buf())) {
        Ok(m) => m,
        Err(o) => return o,
    };
    let undo = LinkUndo {
        mtime_ns: t.mtime,
        mode: mode_of(&meta),
        readonly: meta.permissions().readonly(),
    };
    let tmp = sibling(&t.path, "link");
    if let Err(e) = make(keeper, &tmp) {
        return Failed(e);
    }
    if let Err(e) = fs::rename(&tmp, &t.path) {
        let _ = fs::remove_file(&tmp);
        return Failed(format!("replacing file: {e}"));
    }
    Outcome::Done {
        dst: None,
        undo: serde_json::to_string(&undo).ok(),
    }
}

fn restore_path(src: &Path, dst: &Path) -> Outcome {
    if src.exists() {
        return Skipped("original location is occupied");
    }
    if let Some(parent) = src.parent()
        && let Err(e) = fs::create_dir_all(parent)
    {
        return Failed(format!("creating {}: {e}", parent.display()));
    }
    match fs::rename(dst, src) {
        Ok(()) => {
            crate::trash::taken_out(dst);
            Outcome::Done {
                dst: None,
                undo: None,
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Failed(format!("{} is no longer there", dst.display()))
        }
        Err(e) => Failed(format!("restoring: {e}")),
    }
}

/// Turns a link back into an independent copy with its old metadata.
fn unlink_path(src: &Path, keeper: &Path, undo: Option<&str>) -> Outcome {
    if fs::symlink_metadata(src).is_err() || !keeper.is_file() {
        return Skipped("file or kept copy is missing");
    }
    if !same_file(src, keeper) {
        return Skipped("no longer linked to the kept copy");
    }
    let tmp = sibling(src, "copy");
    if let Err(e) = fs::copy(keeper, &tmp) {
        let _ = fs::remove_file(&tmp);
        return Failed(format!("copying: {e}"));
    }
    if let Some(u) = undo.and_then(|u| serde_json::from_str::<LinkUndo>(u).ok()) {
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
            Failed(format!("replacing link: {e}"))
        }
    }
}

/// Deletes a quarantined item for good, after checking its kept copy again.
fn purge_one(qname: &str, dst: &Path, is_dir: bool, keeper: &Keeper) -> Outcome {
    let verified = if is_dir && matches!(keeper, Keeper::Present(None)) {
        // Deleted on purpose, with no kept copy: only from its quarantine.
        match plan_root(dst, qname) {
            Some(_) => Ok(()),
            None => Err(Failed("not in the quarantine of this plan")),
        }
    } else if is_dir {
        check_dir(dst, keeper)
    } else {
        match keeper {
            Keeper::Path(k) => match files_equal(dst, k) {
                Ok(true) => Ok(()),
                Ok(false) => Err(Skipped("kept copy differs now")),
                Err(e) => Err(Skipped(format!("kept copy unreadable: {e}"))),
            },
            Keeper::Digests(d) => match crate::hash::full(dst) {
                Ok(h) if d.contains(&h) => Ok(()),
                Ok(_) => Err(Skipped("kept copy differs now")),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    return Outcome::Done {
                        dst: None,
                        undo: Some("already gone".into()),
                    };
                }
                Err(e) => Err(Failed(format!("reading: {e}"))),
            },
            Keeper::Present(Some(k)) if !k.is_file() => Err(Skipped("kept picture is missing")),
            Keeper::Present(_) => Ok(()),
            Keeper::Unchanged(_) => Err(Failed("a file, not a folder")),
        }
    };
    if let Err(o) = verified {
        return o;
    }
    let r = if is_dir {
        fs::remove_dir_all(dst)
    } else {
        fs::remove_file(dst)
    };
    match r {
        Ok(()) => {
            prune_empty(dst, qname);
            Outcome::Done {
                dst: None,
                undo: None,
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Outcome::Done {
            dst: None,
            undo: Some("already gone".into()),
        },
        Err(e) => Failed(format!("{}: {e}", dst.display())),
    }
}

pub(crate) fn sibling(p: &Path, what: &str) -> PathBuf {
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
/// Entry of a local absolute path: `(id, mtime)`.
pub(crate) fn entry_of(index: &Index, path: &Path) -> Option<(i64, i64)> {
    let loc = volume::locate(path).ok()?;
    let vol: i64 = index
        .conn
        .query_row(
            "SELECT v.id FROM volumes v JOIN nodes n ON n.id = v.node_id
             WHERE n.device_id = 'local' AND v.fs_uuid = ?1",
            [&loc.volume.fs_uuid],
            |r| r.get(0),
        )
        .ok()?;
    let (mut id, mut mtime): (i64, i64) = index
        .conn
        .query_row(
            "SELECT id, mtime FROM entries WHERE +volume_id = ?1 AND parent_id IS NULL",
            [vol],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()?;
    for c in loc.rel.components() {
        (id, mtime) = index
            .conn
            .query_row(
                "SELECT id, mtime FROM entries WHERE parent_id = ?1 AND name = ?2",
                params![id, os_to_bytes(c.as_os_str())],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok()?;
    }
    Some((id, mtime))
}

fn refresh(index: &mut Index, paths: &[PathBuf], progress: &JobProgress, report: &mut JobReport) {
    // A parent that was never scanned itself (a placeholder above a scan
    // root, mtime 0) must not be rescanned: that would index folders the
    // user never asked for. Drop the moved item from the index instead.
    let mut dirs: Vec<PathBuf> = Vec::new();
    for p in paths {
        let Some(parent) = p.parent() else { continue };
        match entry_of(index, parent) {
            // Restored folder under a placeholder: scan the folder itself.
            Some((_, 0)) if p.is_dir() => dirs.push(p.to_path_buf()),
            Some((_, 0)) => {
                if let Some((id, _)) = entry_of(index, p).or_else(|| {
                    // Already gone from disk: find it by name under the parent.
                    let (pid, _) = entry_of(index, parent)?;
                    let name = os_to_bytes(p.file_name()?);
                    index
                        .conn
                        .query_row(
                            "SELECT id, mtime FROM entries WHERE parent_id = ?1 AND name = ?2",
                            params![pid, name],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .ok()
                }) {
                    let _ = scan::delete_subtree(&index.conn, id);
                }
            }
            _ => dirs.push(parent.to_path_buf()),
        }
    }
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
    if paths.is_empty() {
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
