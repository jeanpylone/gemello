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
    /// Only what is inside a followed folder can be left out of it.
    #[error("{0} is not inside a followed folder")]
    NotFollowed(PathBuf),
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
    if forget && let Some(entry) = entry_at(index, &f.fs_uuid, &f.path)? {
        crate::scan::delete_subtree(&index.conn, entry)?;
    }
    index
        .conn
        .execute("DELETE FROM folders WHERE id = ?1", [id])?;
    // Its exclusions go with it.
    for e in exclusions(index)?.iter().filter(|e| e.starts_with(&f.path)) {
        include(index, e)?;
    }
    Ok(true)
}

/// Folders left out of the followed ones.
pub fn exclusions(index: &Index) -> Result<Vec<PathBuf>, IndexError> {
    let mut stmt = index
        .conn
        .prepare("SELECT path FROM exclusions ORDER BY path")?;
    let rows = stmt.query_map([], |r| {
        Ok(PathBuf::from(bytes_to_os(&r.get::<_, Vec<u8>>(0)?)))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Exclusions below `folder` (what its scans and watches skip).
pub fn exclusions_in(all: &[PathBuf], folder: &Path) -> Vec<PathBuf> {
    all.iter()
        .filter(|e| e.starts_with(folder) && e.as_path() != folder)
        .cloned()
        .collect()
}

/// An exclusion just recorded: what the index still holds of it.
#[derive(Debug, Clone)]
pub struct Excluded {
    pub path: PathBuf,
    /// Its index entry, to remove with [`forget_excluded`].
    pub entry: Option<i64>,
}

/// Leaves `path` out of the followed folder it is in: scans and watches skip
/// it from now on. Its files are still in the index until
/// [`forget_excluded`] (slow for millions of files: run it in the background).
pub fn exclude(index: &Index, path: &Path) -> Result<Excluded, FolderError> {
    let canon = fs::canonicalize(path).map_err(|e| FolderError::Io(path.to_path_buf(), e))?;
    if !canon.is_dir() {
        return Err(FolderError::NotADirectory(canon));
    }
    let mounts = volume::mount_points();
    let Some(folder) = list(index)?
        .into_iter()
        .find(|f| f.path != canon && covers(&f.path, &canon, &mounts))
    else {
        return Err(FolderError::NotFollowed(canon));
    };
    let existing = exclusions(index)?;
    // Already left out with a folder above it: nothing to do.
    if let Some(e) = existing.iter().find(|e| canon.starts_with(e)) {
        return Ok(Excluded {
            path: e.clone(),
            entry: None,
        });
    }
    // Exclusions inside it are now redundant.
    for e in existing.iter().filter(|e| e.starts_with(&canon)) {
        include(index, e)?;
    }
    index.conn.execute(
        "INSERT OR IGNORE INTO exclusions (path, added) VALUES (?1, ?2)",
        params![os_to_bytes(canon.as_os_str()), now_secs()],
    )?;
    let entry = entry_at(index, &folder.fs_uuid, &canon)?;
    Ok(Excluded { path: canon, entry })
}

/// Removes an excluded folder's files from the index (run the analysis
/// afterwards); returns the number of entries removed.
pub fn forget_excluded(index: &Index, e: &Excluded) -> Result<usize, IndexError> {
    match e.entry {
        Some(id) => Ok(crate::scan::delete_subtree_batched(&index.conn, id)?),
        None => Ok(0),
    }
}

/// Removes the files of a mounted local folder from the index, whether or not
/// it is in the followed ones (an agent keeps its own list). Returns the
/// number of entries removed.
pub fn forget_path(index: &Index, path: &Path) -> Result<usize, IndexError> {
    let Ok(loc) = volume::locate(path) else {
        return Ok(0);
    };
    match entry_at(index, &loc.volume.fs_uuid, path)? {
        Some(id) => Ok(crate::scan::delete_subtree_batched(&index.conn, id)?),
        None => Ok(0),
    }
}

/// A disk of this machine, not connected now: it can be forgotten.
pub fn forgettable(index: &Index, volume: i64) -> Result<bool, IndexError> {
    let local: Option<bool> = index
        .conn
        .query_row(
            "SELECT n.device_id = ?2 FROM volumes v JOIN nodes n ON n.id = v.node_id WHERE v.id = ?1",
            params![volume, LOCAL_DEVICE_ID],
            |r| r.get(0),
        )
        .optional()?;
    Ok(local == Some(true)
        && !crate::paths::VolumeLocator::new(index)?
            .locate(volume, Path::new(""))
            .online)
}

/// Forgets a disk of this machine that is not connected (retired, lost):
/// its files leave the index (run the analysis afterwards). `None` when
/// the disk is connected, or belongs to another machine (forget that
/// machine instead). Returns the number of entries removed.
pub fn forget_volume(index: &Index, volume: i64) -> Result<Option<usize>, IndexError> {
    if !forgettable(index, volume)? {
        return Ok(None);
    }
    let roots: Vec<i64> = index
        .conn
        .prepare("SELECT id FROM entries WHERE +volume_id = ?1 AND parent_id IS NULL")?
        .query_map([volume], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut n = 0;
    for r in roots {
        n += crate::scan::delete_subtree_batched(&index.conn, r)?;
    }
    index
        .conn
        .execute("DELETE FROM entries WHERE volume_id = ?1", [volume])?;
    index
        .conn
        .execute("DELETE FROM scans WHERE volume_id = ?1", [volume])?;
    index.conn.execute(
        "DELETE FROM settings WHERE scope = ?1",
        [format!("volume:{volume}")],
    )?;
    index
        .conn
        .execute("DELETE FROM volumes WHERE id = ?1", [volume])?;
    Ok(Some(n))
}

/// Follows an excluded folder again (it is indexed by the next full scan of
/// the folder it is in). Returns whether it was excluded.
pub fn include(index: &Index, path: &Path) -> Result<bool, IndexError> {
    Ok(index.conn.execute(
        "DELETE FROM exclusions WHERE path = ?1",
        [os_to_bytes(path.as_os_str())],
    )? > 0)
}

/// Records the outcome of a scan of the folder.
pub fn scanned(index: &Index, id: i64, error: Option<&str>) -> Result<(), IndexError> {
    index.conn.execute(
        "UPDATE folders SET last_scan = ?2, last_error = ?3 WHERE id = ?1",
        params![id, now_secs(), error],
    )?;
    Ok(())
}

/// Folders that are often worth leaving out, by name, with why.
const NOISE: &[(&str, &str)] = &[
    ("timeshift", "snapshots"),
    (".snapshots", "snapshots"),
    (".cache", "cache"),
    (".npm", "cache"),
    (".pnpm-store", "cache"),
    (".gradle", "cache"),
    (".m2", "cache"),
    ("__pycache__", "cache"),
    ("Trash", "trash"),
    (".Trash", "trash"),
    ("node_modules", "dev"),
    (".cargo", "dev"),
    (".rustup", "dev"),
    (".venv", "dev"),
    ("venv", "dev"),
];

/// A folder suggested for exclusion.
#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    pub path: String,
    /// `snapshots`, `cache`, `trash` or `dev`.
    pub kind: &'static str,
    pub bytes: u64,
    pub files: u64,
    pub dup_bytes: u64,
}

/// Backups, caches, trash and development dependencies found in the
/// followed folders (from the last analysis), largest duplicated first.
/// Only the highest such folder of a branch is listed.
pub fn suggestions(index: &Index, min_bytes: u64) -> Result<Vec<Suggestion>, IndexError> {
    let placeholders = vec!["?"; NOISE.len()].join(",");
    let mut stmt = index.conn.prepare(&format!(
        "SELECT e.id, e.volume_id, e.name, d.total_bytes, d.file_count, d.dup_bytes
         FROM entries e JOIN dir_digests d ON d.entry_id = e.id
         WHERE e.kind = 1 AND d.total_bytes >= ? AND e.name IN ({placeholders})"
    ))?;
    let mut args: Vec<rusqlite::types::Value> = vec![(min_bytes as i64).into()];
    args.extend(NOISE.iter().map(|(n, _)| n.as_bytes().to_vec().into()));
    let rows: Vec<(i64, i64, Vec<u8>, u64, u64, u64)> = stmt
        .query_map(rusqlite::params_from_iter(args), |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get::<_, i64>(3)? as u64,
                r.get::<_, i64>(4)? as u64,
                r.get::<_, i64>(5)? as u64,
            ))
        })?
        .collect::<Result<_, _>>()?;

    let followed = list(index)?;
    let excluded = exclusions(index)?;
    let mounts = volume::mount_points();
    let locator = crate::paths::VolumeLocator::new(index)?;
    let mut resolver = crate::paths::PathResolver::new(index);
    let mut found: Vec<(PathBuf, Suggestion)> = Vec::new();
    for (id, volume_id, name, bytes, files, dup_bytes) in rows {
        let loc = locator.locate(volume_id, &resolver.dir(id)?);
        if loc.remote {
            continue;
        }
        let path = PathBuf::from(&loc.path);
        let excludable = followed
            .iter()
            .any(|f| f.path != path && covers(&f.path, &path, &mounts));
        if !excludable || excluded.iter().any(|e| path.starts_with(e)) {
            continue;
        }
        let kind = NOISE
            .iter()
            .find(|(n, _)| n.as_bytes() == name.as_slice())
            .map_or("cache", |(_, k)| k);
        found.push((
            path,
            Suggestion {
                path: loc.path,
                kind,
                bytes,
                files,
                dup_bytes,
            },
        ));
    }
    // The highest of a branch (node_modules inside node_modules…).
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out: Vec<(PathBuf, Suggestion)> = Vec::new();
    for (p, s) in found {
        if !out.iter().any(|(q, _)| p.starts_with(q)) {
            out.push((p, s));
        }
    }
    let mut out: Vec<Suggestion> = out.into_iter().map(|(_, s)| s).collect();
    out.sort_by_key(|s| std::cmp::Reverse((s.dup_bytes, s.bytes)));
    Ok(out)
}

/// Index entry of the local folder `path` on volume `fs_uuid`, found by
/// walking down from the volume root.
fn entry_at(index: &Index, fs_uuid: &str, path: &Path) -> Result<Option<i64>, IndexError> {
    let volume: Option<i64> = index
        .conn
        .query_row(
            "SELECT v.id FROM volumes v JOIN nodes n ON n.id = v.node_id
             WHERE n.device_id = ?1 AND v.fs_uuid = ?2",
            params![LOCAL_DEVICE_ID, fs_uuid],
            |r| r.get(0),
        )
        .optional()?;
    let Some(volume) = volume else {
        return Ok(None);
    };
    // The folder must be mounted to know its path inside the volume.
    let Ok(loc) = volume::locate(path) else {
        return Ok(None);
    };
    if loc.volume.fs_uuid != fs_uuid {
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
    fn forget_an_unplugged_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("r");
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(root.join("a/f"), b"hello").unwrap();
        let mut idx = Index::open_in_memory().unwrap();
        scan::scan(
            &mut idx,
            &root,
            &ScanOptions::default(),
            &ScanProgress::default(),
        )
        .unwrap();
        let vol: i64 = idx
            .conn
            .query_row("SELECT id FROM volumes", [], |r| r.get(0))
            .unwrap();
        // Connected: kept.
        assert!(!forgettable(&idx, vol).unwrap());
        assert_eq!(forget_volume(&idx, vol).unwrap(), None);
        // Unplugged (no such disk mounted): forgotten with its files.
        idx.conn
            .execute(
                "UPDATE volumes SET fs_uuid = 'unplugged', mount_hint = '/nowhere/unplugged' WHERE id = ?1",
                [vol],
            )
            .unwrap();
        assert!(forgettable(&idx, vol).unwrap());
        assert!(forget_volume(&idx, vol).unwrap().unwrap() >= 2);
        let left: (i64, i64) = idx
            .conn
            .query_row(
                "SELECT (SELECT count(*) FROM entries), (SELECT count(*) FROM volumes)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(left, (0, 0));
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

    #[test]
    fn exclude_forget_and_include() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap().join("r");
        fs::create_dir_all(root.join("a/keep")).unwrap();
        fs::create_dir_all(root.join("a/skip/deep")).unwrap();
        fs::create_dir_all(root.join("b")).unwrap();
        fs::write(root.join("a/keep/f1"), b"one").unwrap();
        fs::write(root.join("a/skip/f2"), b"two").unwrap();
        fs::write(root.join("a/skip/deep/f3"), b"three").unwrap();
        let mut idx = Index::open_in_memory().unwrap();
        let folder = add(&idx, &root.join("a")).unwrap();
        let files = |idx: &Index| -> i64 {
            idx.conn
                .query_row("SELECT count(*) FROM entries WHERE kind = 0", [], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        let scan_with = |idx: &mut Index, skip: Vec<PathBuf>| {
            let opts = ScanOptions {
                skip,
                ..ScanOptions::default()
            };
            scan::scan(idx, &folder.path, &opts, &ScanProgress::default()).unwrap();
        };
        scan_with(&mut idx, Vec::new());
        assert_eq!(files(&idx), 3);

        // Only inside a followed folder, not the folder itself.
        assert!(matches!(
            exclude(&idx, &root.join("b")),
            Err(FolderError::NotFollowed(_))
        ));
        assert!(matches!(
            exclude(&idx, &root.join("a")),
            Err(FolderError::NotFollowed(_))
        ));

        let e = exclude(&idx, &root.join("a/skip")).unwrap();
        assert_eq!(e.path, root.join("a/skip"));
        assert!(e.entry.is_some());
        assert_eq!(forget_excluded(&idx, &e).unwrap(), 4); // skip, deep, f2, f3
        assert_eq!(files(&idx), 1);
        let all = exclusions(&idx).unwrap();
        assert_eq!(exclusions_in(&all, &folder.path), vec![root.join("a/skip")]);
        assert!(exclusions_in(&all, &root.join("b")).is_empty());

        // Scans skip it from now on.
        scan_with(&mut idx, exclusions_in(&all, &folder.path));
        assert_eq!(files(&idx), 1);
        // Inside an exclusion: already left out.
        assert_eq!(
            exclude(&idx, &root.join("a/skip/deep")).unwrap().path,
            root.join("a/skip")
        );
        assert_eq!(exclusions(&idx).unwrap(), vec![root.join("a/skip")]);
        // A higher exclusion replaces the ones inside it.
        fs::create_dir_all(root.join("a/keep/sub")).unwrap();
        exclude(&idx, &root.join("a/keep/sub")).unwrap();
        exclude(&idx, &root.join("a/keep")).unwrap();
        assert_eq!(
            exclusions(&idx).unwrap(),
            vec![root.join("a/keep"), root.join("a/skip")]
        );
        assert!(include(&idx, &root.join("a/keep")).unwrap());

        assert!(include(&idx, &root.join("a/skip")).unwrap());
        assert!(!include(&idx, &root.join("a/skip")).unwrap());
        scan_with(&mut idx, Vec::new());
        assert_eq!(files(&idx), 3);

        // Removing the folder drops its exclusions.
        exclude(&idx, &root.join("a/keep")).unwrap();
        assert!(remove(&idx, folder.id, false).unwrap());
        assert!(exclusions(&idx).unwrap().is_empty());
    }
}
