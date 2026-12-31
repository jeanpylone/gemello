//! Turning entry ids back into paths.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::index::{Index, IndexError};
use crate::util::bytes_to_os;
use crate::volume::{self, Mount};

/// Rebuilds volume-relative paths from the `parent_id` chain, caching
/// directories (there are far fewer directories than files).
pub struct PathResolver<'a> {
    conn: &'a Connection,
    dirs: HashMap<i64, PathBuf>,
}

impl<'a> PathResolver<'a> {
    pub fn new(index: &'a Index) -> Self {
        Self {
            conn: &index.conn,
            dirs: HashMap::new(),
        }
    }

    /// Path of a directory relative to its file system root.
    pub fn dir(&mut self, id: i64) -> Result<PathBuf, IndexError> {
        if let Some(p) = self.dirs.get(&id) {
            return Ok(p.clone());
        }
        let (parent, name) = self.parent_and_name(id)?;
        let path = match parent {
            None => PathBuf::new(),
            Some(p) => self.dir(p)?.join(bytes_to_os(&name)),
        };
        // Bounded cache: on huge indexes, start over rather than grow forever.
        if self.dirs.len() >= 200_000 {
            self.dirs.clear();
        }
        self.dirs.insert(id, path.clone());
        Ok(path)
    }

    /// Path of an entry given its parent and name (avoids one query).
    pub fn child(&mut self, parent: i64, name: &[u8]) -> Result<PathBuf, IndexError> {
        Ok(self.dir(parent)?.join(bytes_to_os(name)))
    }

    fn parent_and_name(&self, id: i64) -> Result<(Option<i64>, Vec<u8>), IndexError> {
        Ok(self
            .conn
            .prepare_cached("SELECT parent_id, name FROM entries WHERE id = ?1")?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?)
    }
}

/// How to show and reach an indexed path.
#[derive(Debug, Clone)]
pub struct Located {
    /// Absolute local path, `node:/path` for remote volumes, or
    /// `[volume] relative/path` for offline ones.
    pub path: String,
    /// Reachable from this machine right now.
    pub online: bool,
    /// On another node (synchronised from an agent).
    pub remote: bool,
}

/// Where each indexed volume is currently mounted on this machine, if at all.
///
/// Only volumes of the local node are matched against local mounts: weak
/// identities (`src:…`) can coincide between machines, and a remote volume
/// must never be mistaken for a local one.
pub struct VolumeLocator {
    mounts: HashMap<i64, Vec<Mount>>,
    remote: HashMap<i64, (String, PathBuf, PathBuf)>,
    names: HashMap<i64, String>,
}

impl VolumeLocator {
    pub fn new(index: &Index) -> Result<Self, IndexError> {
        let mut by_uuid: HashMap<String, Vec<Mount>> = HashMap::new();
        for (id, m) in volume::mounted().unwrap_or_default() {
            by_uuid.entry(id.fs_uuid).or_default().push(m);
        }
        // Without a mount table (or a Windows share, not in it), a volume is
        // reachable through its last mount point.
        let has_table = !by_uuid.is_empty();
        let mut mounts = HashMap::new();
        let mut remote = HashMap::new();
        let mut names = HashMap::new();
        for v in index.volumes()? {
            names.insert(v.id, v.display_name());
            if v.remote {
                remote.insert(
                    v.id,
                    (
                        v.node.clone(),
                        PathBuf::from(v.mount_hint.clone().unwrap_or_default()),
                        PathBuf::from(v.fs_root.clone().unwrap_or_default()),
                    ),
                );
            } else if let Some(ms) = by_uuid.get(&v.fs_uuid) {
                mounts.insert(v.id, ms.clone());
            } else if (!has_table || (cfg!(windows) && v.fs_uuid.starts_with("path:")))
                && let Some(hint) = v.mount_hint.filter(|h| Path::new(h).exists())
            {
                mounts.insert(
                    v.id,
                    vec![Mount {
                        mount_point: hint.into(),
                        fs_root: PathBuf::new(),
                        fs_type: String::new(),
                        source: String::new(),
                    }],
                );
            }
        }
        Ok(Self {
            mounts,
            remote,
            names,
        })
    }

    pub fn is_online(&self, volume_id: i64) -> bool {
        self.mounts.contains_key(&volume_id)
    }

    pub fn is_remote(&self, volume_id: i64) -> bool {
        self.remote.contains_key(&volume_id)
    }

    /// Absolute local path of `rel` on `volume_id`, if reachable from here.
    pub fn resolve(&self, volume_id: i64, rel: &Path) -> Option<PathBuf> {
        self.mounts
            .get(&volume_id)?
            .iter()
            .find_map(|m| m.resolve(rel))
    }

    /// Path of `rel` on its node (remote volumes only).
    pub fn remote_path(&self, volume_id: i64, rel: &Path) -> Option<PathBuf> {
        let (_, mount, root) = self.remote.get(&volume_id)?;
        let below = rel.strip_prefix(root).unwrap_or(rel);
        Some(mount.join(below))
    }

    pub fn locate(&self, volume_id: i64, rel: &Path) -> Located {
        if let Some(abs) = self.resolve(volume_id, rel) {
            return Located {
                path: abs.display().to_string(),
                online: true,
                remote: false,
            };
        }
        if let (Some((node, _, _)), Some(p)) = (
            self.remote.get(&volume_id),
            self.remote_path(volume_id, rel),
        ) {
            return Located {
                path: format!("{node}:{}", p.display()),
                online: false,
                remote: true,
            };
        }
        let name = self.names.get(&volume_id).cloned().unwrap_or_default();
        Located {
            path: format!("[{name}] {}", rel.display()),
            online: false,
            remote: false,
        }
    }
}
