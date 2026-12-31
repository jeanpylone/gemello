//! Folder roles: what a folder is for, so that wanted duplicates are not
//! counted as waste, and so that Gemello can warn when they stop being
//! duplicates.
//!
//! | role      | in plans and the cart              | counted as reclaimable |
//! |-----------|------------------------------------|------------------------|
//! | sync      | never removed (mirror of `peer`)   | no                     |
//! | backup    | never removed (copy of `peer`)     | no                     |
//! | archive   | never removed (safety copy)        | no                     |
//! | reference | never removed, kept first          | yes (the others are)   |
//! | important | normal; alert when single copy     | yes                    |
//! | transit   | removed first                      | yes                    |
//!
//! A role applies to the folder and everything below it; the deepest role
//! wins.

use std::collections::HashSet;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::plan::within;
use crate::settings;
use crate::util::now_secs;

/// Device IDs, and volumes, of places without Gemello (SFTP, WebDAV, S3)
/// start with this. They are only read, unless the user allows more (see
/// [`allow_source`]).
pub const SOURCE: &str = "source-";

/// Those volumes, and their device IDs.
fn sources(index: &Index) -> Result<Vec<(i64, String)>, IndexError> {
    Ok(index
        .conn
        .prepare("SELECT id, fs_uuid FROM volumes WHERE fs_uuid LIKE ?1")?
        .query_map([format!("{SOURCE}%")], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

/// Volumes nothing is removed from.
pub(crate) fn read_only(index: &Index) -> Result<HashSet<i64>, IndexError> {
    let writable = writable_sources(index)?;
    Ok(sources(index)?
        .into_iter()
        .filter(|(_, d)| !writable.contains(d))
        .map(|(v, _)| v)
        .collect())
}

/// The sources copies may be removed from.
pub fn writable_sources(index: &Index) -> Result<Vec<String>, IndexError> {
    Ok(settings::get(index, settings::WRITABLE_SOURCES)?.unwrap_or_default())
}

/// Lets copies be removed from a source, or no longer. Its folder was said to
/// hold safety copies when it was added: no longer once allowed.
pub fn allow_source(index: &Index, device_id: &str, yes: bool) -> Result<(), IndexError> {
    let mut all = writable_sources(index)?;
    all.retain(|d| d != device_id);
    if yes {
        all.push(device_id.into());
        index.conn.execute(
            "DELETE FROM roles WHERE role = 'archive' AND entry_id IN (
               SELECT e.id FROM entries e JOIN volumes v ON v.id = e.volume_id
               WHERE v.fs_uuid = ?1 AND e.parent_id IS NULL)",
            [device_id],
        )?;
    }
    settings::set(index, settings::WRITABLE_SOURCES, &all)?;
    index.rules_changed()?;
    Ok(())
}

/// The volumes of places without Gemello.
pub(crate) fn source_volumes(index: &Index) -> Result<HashSet<i64>, IndexError> {
    Ok(sources(index)?.into_iter().map(|(v, _)| v).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Kept identical to `peer` by a sync tool (Syncthing, Qsync, Nextcloud…).
    Sync,
    /// One-way copy of `peer`.
    Backup,
    /// Source of truth: never removed; copies elsewhere go first.
    Reference,
    /// Must exist in at least two places, one on another machine.
    Important,
    /// Downloads, Desktop, card imports: copies here go first.
    Transit,
    /// Removable disk or archive folder: a safety copy, not the everyday one.
    Archive,
}

impl Role {
    pub const ALL: [Role; 6] = [
        Role::Sync,
        Role::Backup,
        Role::Reference,
        Role::Important,
        Role::Transit,
        Role::Archive,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Sync => "sync",
            Role::Backup => "backup",
            Role::Reference => "reference",
            Role::Important => "important",
            Role::Transit => "transit",
            Role::Archive => "archive",
        }
    }

    pub fn parse(s: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|r| r.as_str() == s)
    }

    /// Copies here are wanted: not waste, not candidates in plans.
    pub fn expected(self) -> bool {
        matches!(self, Role::Sync | Role::Backup | Role::Archive)
    }

    /// Never removed by a plan or the cart.
    pub fn protected(self) -> bool {
        self.expected() || self == Role::Reference
    }

    /// Needs another folder (the original, or the other side).
    pub fn has_peer(self) -> bool {
        matches!(self, Role::Sync | Role::Backup)
    }
}

/// A folder with a role, as the pages show it.
#[derive(Debug, Clone, Serialize)]
pub struct RoleView {
    pub entry_id: i64,
    pub role: Role,
    pub path: String,
    pub volume_id: i64,
    pub online: bool,
    pub peer: Option<PeerView>,
    pub added: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PeerView {
    pub entry_id: i64,
    pub path: String,
    pub volume_id: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum RoleError {
    #[error(transparent)]
    Index(#[from] IndexError),
    #[error("{0}")]
    Invalid(String),
}

impl From<rusqlite::Error> for RoleError {
    fn from(e: rusqlite::Error) -> Self {
        RoleError::Index(e.into())
    }
}

fn is_dir(index: &Index, id: i64) -> Result<bool, IndexError> {
    Ok(index
        .conn
        .query_row("SELECT kind = 1 FROM entries WHERE id = ?1", [id], |r| {
            r.get::<_, bool>(0)
        })
        .optional()?
        .unwrap_or(false))
}

/// Gives a folder a role (replacing the one it had).
pub fn set(index: &Index, entry_id: i64, role: Role, peer: Option<i64>) -> Result<(), RoleError> {
    if !is_dir(index, entry_id)? {
        return Err(RoleError::Invalid(format!("no folder {entry_id}")));
    }
    let peer = if role.has_peer() { peer } else { None };
    if let Some(p) = peer
        && (p == entry_id || !is_dir(index, p)?)
    {
        return Err(RoleError::Invalid("the other folder is not valid".into()));
    }
    index.conn.execute(
        "INSERT INTO roles (entry_id, role, peer, added) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (entry_id) DO UPDATE SET role = excluded.role, peer = excluded.peer",
        params![entry_id, role.as_str(), peer, now_secs()],
    )?;
    index.rules_changed()?;
    Ok(())
}

pub fn clear(index: &Index, entry_id: i64) -> Result<(), IndexError> {
    index
        .conn
        .execute("DELETE FROM roles WHERE entry_id = ?1", [entry_id])?;
    index.rules_changed()?;
    Ok(())
}

/// (folder, role, peer, added, volume, peer's volume)
type RoleRow = (i64, String, Option<i64>, i64, i64, Option<i64>);

/// Every folder with a role, with paths as plans and pages show them.
pub fn list(index: &Index) -> Result<Vec<RoleView>, IndexError> {
    let rows: Vec<RoleRow> = index
        .conn
        .prepare(
            "SELECT r.entry_id, r.role, r.peer, r.added, e.volume_id, p.volume_id
             FROM roles r JOIN entries e ON e.id = r.entry_id
             LEFT JOIN entries p ON p.id = r.peer
             ORDER BY r.added",
        )?
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut out = Vec::with_capacity(rows.len());
    for (id, role, peer, added, volume_id, peer_volume) in rows {
        let Some(role) = Role::parse(&role) else {
            continue;
        };
        let loc = locator.locate(volume_id, &resolver.dir(id)?);
        let peer = match (peer, peer_volume) {
            (Some(p), Some(v)) => Some(PeerView {
                entry_id: p,
                path: locator.locate(v, &resolver.dir(p)?).path,
                volume_id: v,
            }),
            _ => None,
        };
        out.push(RoleView {
            entry_id: id,
            role,
            path: loc.path,
            volume_id,
            online: loc.online || loc.remote,
            peer,
            added,
        });
    }
    Ok(out)
}

/// Roles by path, to apply them to the copies of a group.
#[derive(Debug, Clone, Default)]
pub struct Roles {
    /// (volume, folder path, role), deepest folders first.
    folders: Vec<(i64, String, Role)>,
    /// See [`SOURCE`].
    read_only: HashSet<i64>,
}

impl Roles {
    pub fn load(index: &Index) -> Result<Self, IndexError> {
        let mut folders: Vec<(i64, String, Role)> = list(index)?
            .into_iter()
            .map(|r| (r.volume_id, r.path, r.role))
            .collect();
        // Folders tagged protected: never removed and kept first, as
        // reference folders are (their own role, if deeper, still applies).
        for (v, p) in crate::tags::tagged_folders(index, crate::tags::PROTECTED)? {
            folders.push((v, p, Role::Reference));
        }
        folders.sort_by_key(|(_, p, _)| std::cmp::Reverse(p.len()));
        Ok(Self {
            folders,
            read_only: read_only(index)?,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.folders.is_empty() && self.read_only.is_empty()
    }

    /// The role that applies at `path` (its own or its deepest ancestor's).
    pub fn of(&self, volume_id: i64, path: &str) -> Option<Role> {
        self.folders
            .iter()
            .find(|(v, p, _)| *v == volume_id && within(path, p))
            .map(|(_, _, r)| *r)
            .filter(|r| r.protected() || !self.read_only.contains(&volume_id))
            .or_else(|| self.read_only.contains(&volume_id).then_some(Role::Archive))
    }

    /// Removing `path` would take a protected folder (or part of one).
    pub fn shields(&self, volume_id: i64, path: &str) -> bool {
        self.read_only.contains(&volume_id)
            || self.folders.iter().any(|(v, p, r)| {
                *v == volume_id && r.protected() && (within(p, path) || within(path, p))
            })
    }

    /// Folders whose copies are wanted (see [`Role::expected`]).
    pub fn expected_folders(&self) -> impl Iterator<Item = (i64, &str)> {
        self.folders
            .iter()
            .filter(|(_, _, r)| r.expected())
            .map(|(v, p, _)| (*v, p.as_str()))
    }
}

/// Entries (files and folders) below folders whose copies are wanted, as a
/// temporary table `expected(id)`, for the reclaimable figure.
pub(crate) fn fill_expected(index: &Index) -> Result<usize, IndexError> {
    fill_below(index, "expected", Role::expected)?;
    // Groups the user said are not duplicates: every copy is wanted.
    let conn = &index.conn;
    let keys: Vec<String> = conn
        .prepare("SELECT key FROM dismissed")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for key in keys {
        let Some((kind, h)) = key.split_once(':') else {
            continue;
        };
        let Some(h) = crate::util::from_hex(h) else {
            continue;
        };
        match kind {
            "files" => {
                conn.execute(
                    "INSERT OR IGNORE INTO expected SELECT id FROM entries WHERE full_h = ?1",
                    [&h],
                )?;
            }
            "folders" => {
                conn.execute(
                    "WITH RECURSIVE t(id) AS (
                       SELECT entry_id FROM dir_digests WHERE content_h = ?1
                       UNION ALL SELECT e.id FROM entries e JOIN t ON e.parent_id = t.id)
                     INSERT OR IGNORE INTO expected SELECT id FROM t",
                    [&h],
                )?;
            }
            _ => {}
        }
    }
    Ok(conn.query_row("SELECT count(*) FROM expected", [], |r| r.get::<_, i64>(0))? as usize)
}

/// Entries below transit folders, as a temporary table `transit(id)`.
pub(crate) fn fill_transit(index: &Index) -> Result<usize, IndexError> {
    fill_below(index, "transit", |r| r == Role::Transit)
}

fn fill_below(index: &Index, table: &str, pick: fn(Role) -> bool) -> Result<usize, IndexError> {
    let conn = &index.conn;
    conn.execute_batch(&format!(
        "CREATE TEMP TABLE IF NOT EXISTS {table} (id INTEGER PRIMARY KEY);
         DELETE FROM {table};"
    ))?;
    let roots: Vec<i64> = conn
        .prepare("SELECT entry_id, role FROM roles")?
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .filter_map(|r| r.ok())
        .filter(|(_, role)| Role::parse(role).is_some_and(pick))
        .map(|(id, _)| id)
        .collect();
    let mut seen = HashSet::new();
    for root in roots.into_iter().filter(|r| seen.insert(*r)) {
        conn.execute(
            &format!(
                "WITH RECURSIVE t(id) AS (
                   SELECT ?1 UNION ALL SELECT e.id FROM entries e JOIN t ON e.parent_id = t.id)
                 INSERT OR IGNORE INTO {table} SELECT id FROM t"
            ),
            [root],
        )?;
    }
    Ok(
        conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
            r.get::<_, i64>(0)
        })? as usize,
    )
}
