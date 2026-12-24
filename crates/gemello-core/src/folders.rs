//! Folders kept up to date automatically (SPEC §19): the hub's list of what
//! to index, watched for changes or rescanned periodically by [`crate::autoscan`].

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::index::{Index, IndexError, LOCAL_DEVICE_ID};
use crate::util::{bytes_to_os, now_secs, os_to_bytes};
use crate::volume;

#[derive(Debug, Clone, Serialize)]
pub struct Folder {
    pub id: i64,
    pub path: PathBuf,
    pub fs_uuid: String,
    pub added: i64,
    pub last_scan: Option<i64>,
    pub last_error: Option<String>,
}

impl Folder {
    /// The folder is reachable on the volume it was added from (a removable
    /// drive may be unplugged, or another one mounted at the same place).
    pub fn online(&self) -> bool {
        self.path.is_dir()
            && volume::locate(&self.path).is_ok_and(|l| l.volume.fs_uuid == self.fs_uuid)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FolderError {
    #[error("{0}: not a folder")]
    NotADirectory(PathBuf),
    #[error("{path} is already inside {parent}")]
    Inside { path: PathBuf, parent: PathBuf },
    #[error("{0}: {1}")]
    Io(PathBuf, std::io::Error),
    #[error(transparent)]
    Index(#[from] IndexError),
}

impl From<rusqlite::Error> for FolderError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Index(e.into())
    }
}

pub fn list(index: &Index) -> Result<Vec<Folder>, IndexError> {
    let mut stmt = index.conn.prepare(
        "SELECT id, path, fs_uuid, added, last_scan, last_error FROM folders ORDER BY path",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Folder {
            id: r.get(0)?,
            path: PathBuf::from(bytes_to_os(&r.get::<_, Vec<u8>>(1)?)),
            fs_uuid: r.get(2)?,
            added: r.get(3)?,
            last_scan: r.get(4)?,
            last_error: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Adds a folder. Folders already inside it are replaced by it; a folder
/// inside an existing one is refused (it is already kept up to date).
pub fn add(index: &Index, path: &Path) -> Result<Folder, FolderError> {
    let canon = fs::canonicalize(path).map_err(|e| FolderError::Io(path.to_path_buf(), e))?;
    if !canon.is_dir() {
        return Err(FolderError::NotADirectory(canon));
    }
    let loc = volume::locate(&canon).map_err(|e| FolderError::Io(canon.clone(), e))?;
    let existing = list(index)?;
    let mounts = volume::mount_points();
    if let Some(p) = existing.iter().find(|f| covers(&f.path, &canon, &mounts)) {
        return Err(FolderError::Inside {
            path: canon,
            parent: p.path.clone(),
        });
    }
    for f in existing.iter().filter(|f| covers(&canon, &f.path, &mounts)) {
        index
            .conn
            .execute("DELETE FROM folders WHERE id = ?1", [f.id])?;
    }
    index.conn.execute(
        "INSERT INTO folders (path, fs_uuid, added) VALUES (?1, ?2, ?3)",
        params![
            os_to_bytes(canon.as_os_str()),
            loc.volume.fs_uuid,
            now_secs()
        ],
    )?;
    let id = index.conn.last_insert_rowid();
    Ok(list(index)?
        .into_iter()
        .find(|f| f.id == id)
        .expect("just inserted"))
}

/// Is `path` kept up to date through `folder`? It must lie below it on the
/// same file system: scans stop at other file systems mounted inside
/// (`mounts`: every mount point), so `/data/disk` is not inside `/` when a
/// disk is mounted there.
pub fn covers(folder: &Path, path: &Path, mounts: &[PathBuf]) -> bool {
    path.starts_with(folder)
        && !mounts
            .iter()
            .any(|m| m != folder && m.starts_with(folder) && path.starts_with(m))
}

/// Stops keeping a folder up to date. With `forget`, its files also leave
/// the index (run the analysis afterwards).
pub fn remove(index: &Index, id: i64, forget: bool) -> Result<bool, IndexError> {
    let Some(f) = list(index)?.into_iter().find(|f| f.id == id) else {
        return Ok(false);
    };
    if forget && let Some(entry) = entry_of(index, &f)? {
        crate::scan::delete_subtree(&index.conn, entry)?;
    }
    index
        .conn
        .execute("DELETE FROM folders WHERE id = ?1", [id])?;
    Ok(true)
}

/// Records the outcome of a scan of the folder.
pub fn scanned(index: &Index, id: i64, error: Option<&str>) -> Result<(), IndexError> {
    index.conn.execute(
        "UPDATE folders SET last_scan = ?2, last_error = ?3 WHERE id = ?1",
        params![id, now_secs(), error],
    )?;
    Ok(())
}

/// Index entry of the folder, found by walking down from its volume root.
fn entry_of(index: &Index, f: &Folder) -> Result<Option<i64>, IndexError> {
    let volume: Option<i64> = index
        .conn
        .query_row(
            "SELECT v.id FROM volumes v JOIN nodes n ON n.id = v.node_id
             WHERE n.device_id = ?1 AND v.fs_uuid = ?2",
            params![LOCAL_DEVICE_ID, f.fs_uuid],
            |r| r.get(0),
        )
        .optional()?;
    let Some(volume) = volume else {
        return Ok(None);
    };
    // The folder must be mounted to know its path inside the volume.
    let Ok(loc) = volume::locate(&f.path) else {
        return Ok(None);
    };
    if loc.volume.fs_uuid != f.fs_uuid {
        return Ok(None);
    }
    let mut id: Option<i64> = index
        .conn
        .query_row(
            "SELECT id FROM entries WHERE +volume_id = ?1 AND parent_id IS NULL",
            [volume],
            |r| r.get(0),
        )
        .optional()?;
    for c in loc.rel.components() {
        let Some(parent) = id else { break };
        id = index
            .conn
            .query_row(
                "SELECT id FROM entries WHERE parent_id = ?1 AND name = ?2",
                params![parent, os_to_bytes(c.as_os_str())],
                |r| r.get(0),
            )
            .optional()?;
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{self, ScanOptions, ScanProgress};

    #[test]
    fn covers_stops_at_mount_points() {
        let mounts: Vec<PathBuf> = ["/", "/data/datax", "/run/media/usb"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let c = |f: &str, p: &str| covers(Path::new(f), Path::new(p), &mounts);
        assert!(c("/", "/"));
        assert!(c("/", "/home/jp"));
        assert!(c("/", "/data"));
        assert!(!c("/", "/data/datax"));
        assert!(!c("/", "/data/datax/photos"));
        assert!(c("/data/datax", "/data/datax/photos"));
        assert!(c("/data/datax/photos", "/data/datax/photos/2024"));
        assert!(!c("/home", "/data"));
        assert!(!c("/home", "/homes"));
    }

    #[test]
    fn add_nest_and_forget() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("r");
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/b/f"), b"hello").unwrap();
        let mut idx = Index::open_in_memory().unwrap();

        let inner = add(&idx, &root.join("a/b")).unwrap();
        assert!(inner.online());
        // The parent replaces the folder inside it.
        let outer = add(&idx, &root.join("a")).unwrap();
        assert_eq!(list(&idx).unwrap().len(), 1);
        assert!(matches!(
            add(&idx, &root.join("a/b")),
            Err(FolderError::Inside { .. })
        ));
        assert!(matches!(
            add(&idx, &root.join("a/b/f")),
            Err(FolderError::Inside { .. }) | Err(FolderError::NotADirectory(_))
        ));

        scan::scan(
            &mut idx,
            &outer.path,
            &ScanOptions::default(),
            &ScanProgress::default(),
        )
        .unwrap();
        let files = |idx: &Index| -> i64 {
            idx.conn
                .query_row("SELECT count(*) FROM entries WHERE kind = 0", [], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        assert_eq!(files(&idx), 1);
        assert!(remove(&idx, outer.id, true).unwrap());
        assert_eq!(files(&idx), 0);
        assert!(list(&idx).unwrap().is_empty());
    }
}
