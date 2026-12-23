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

/// Where each indexed volume is currently mounted on this machine, if at all.
pub struct VolumeLocator {
    mounts: HashMap<i64, Vec<Mount>>,
}

impl VolumeLocator {
    pub fn new(index: &Index) -> Result<Self, IndexError> {
        let mut by_uuid: HashMap<String, Vec<Mount>> = HashMap::new();
        for (id, m) in volume::mounted().unwrap_or_default() {
            by_uuid.entry(id.fs_uuid).or_default().push(m);
        }
        // Without a mount table, a volume is reachable through its last mount point.
        let has_table = !by_uuid.is_empty();
        let mut mounts = HashMap::new();
        for v in index.volumes()? {
            if let Some(ms) = by_uuid.remove(&v.fs_uuid) {
                mounts.insert(v.id, ms);
            } else if !has_table && let Some(hint) = v.mount_hint.filter(|h| Path::new(h).exists())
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
        Ok(Self { mounts })
    }

    pub fn is_online(&self, volume_id: i64) -> bool {
        self.mounts.contains_key(&volume_id)
    }

    /// Absolute path of `rel` on `volume_id`, if currently reachable.
    pub fn resolve(&self, volume_id: i64, rel: &Path) -> Option<PathBuf> {
        self.mounts
            .get(&volume_id)?
            .iter()
            .find_map(|m| m.resolve(rel))
    }
}
