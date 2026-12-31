//! Mounted disks are told from each other, and what was known of a disk
//! before that (macOS, Windows until 0.1.46) goes to it. `GEMELLO_DISK`: a
//! folder of another disk than the user's (the CI mounts some).

use std::fs;
use std::path::{Component, Path, PathBuf};

use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::paths::VolumeLocator;
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::{Index, folders, roles, volume};

fn disk() -> Option<PathBuf> {
    let d = std::env::var_os("GEMELLO_DISK")?;
    Some(fs::canonicalize(d).unwrap())
}

fn scan(idx: &mut Index, root: &Path) {
    scan::scan(idx, root, &ScanOptions::default(), &ScanProgress::default()).unwrap();
}

/// Volume, contents and folder of the file `name`.
fn known(idx: &Index, name: &str) -> (i64, Option<Vec<u8>>, i64) {
    idx.connection()
        .query_row(
            "SELECT volume_id, full_h, parent_id FROM entries WHERE CAST(name AS TEXT) = ?1",
            [name],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
}

/// Renames the disk to what it was called before, its files inside `/`.
fn as_before(idx: &Index, root: &Path) -> String {
    let loc = volume::locate(root).unwrap();
    let top: PathBuf = root
        .components()
        .take_while(|c| !matches!(c, Component::Normal(_)))
        .collect();
    let former = format!("path:{}", top.display());
    let c = idx.connection();
    let volume: i64 = c
        .query_row("SELECT id FROM volumes", [], |r| r.get(0))
        .unwrap();
    c.execute("UPDATE volumes SET fs_uuid = ?1", [&former])
        .unwrap();
    c.execute("UPDATE folders SET fs_uuid = ?1", [&former])
        .unwrap();
    let mut entry: i64 = c
        .query_row("SELECT id FROM entries WHERE parent_id IS NULL", [], |r| {
            r.get(0)
        })
        .unwrap();
    for name in loc.mount.mount_point.components().rev() {
        let Component::Normal(name) = name else { break };
        c.execute(
            "INSERT INTO entries (volume_id, parent_id, name, kind, size, mtime, changed_rev)
             VALUES (?1, NULL, x'', 1, 0, 0, 0)",
            [volume],
        )
        .unwrap();
        let above = c.last_insert_rowid();
        c.execute(
            "UPDATE entries SET parent_id = ?2, name = CAST(?3 AS BLOB) WHERE id = ?1",
            (entry, above, name.to_str().unwrap()),
        )
        .unwrap();
        entry = above;
    }
    former
}

#[test]
fn what_was_known_of_a_disk_goes_to_it() {
    let tmp = tempfile::tempdir().unwrap();
    let on = tempfile::tempdir_in(disk().unwrap_or(tmp.path().into())).unwrap();
    let root = fs::canonicalize(on.path()).unwrap();
    for d in ["a", "b"] {
        fs::create_dir(root.join(d)).unwrap();
        fs::write(root.join(d).join(format!("{d}.bin")), vec![5u8; 6000]).unwrap();
    }
    let mut idx = Index::open(tmp.path().join("i.db")).unwrap();
    let folder = folders::add(&idx, &root).unwrap();
    let id = folder.fs_uuid.clone();
    scan(&mut idx, &root);
    dupes::hash_candidates(&mut idx, &HashOptions::default(), &HashProgress::default()).unwrap();
    let (_, hash, dir) = known(&idx, "a.bin");
    assert!(hash.is_some());
    roles::set(&idx, dir, roles::Role::Archive, None).unwrap();

    let former = as_before(&idx, &root);
    // Still followed until it is scanned.
    assert!(folders::list(&idx).unwrap()[0].online());
    scan(&mut idx, &root);

    let (volume, now, dir) = known(&idx, "a.bin");
    assert_eq!(now, hash);
    let role: String = idx
        .connection()
        .query_row("SELECT role FROM roles WHERE entry_id = ?1", [dir], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(role, "archive");
    let volumes = idx.volumes().unwrap();
    let v = volumes.iter().find(|v| v.id == volume).unwrap();
    assert_eq!(v.fs_uuid, id);
    assert_eq!(folders::list(&idx).unwrap()[0].fs_uuid, id);
    let outside: i64 = idx
        .connection()
        .query_row(
            "SELECT count(*) FROM entries e JOIN volumes v ON v.id = e.volume_id
             WHERE v.fs_uuid = ?1 AND ?1 != ?2 AND e.kind = 0",
            [&former, &id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(outside, 0);
    // Nothing more the next time.
    scan(&mut idx, &root);
    assert_eq!(known(&idx, "a.bin"), (volume, hash, dir));
}

#[test]
fn another_disk_is_another_volume() {
    let Some(disk) = disk() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let (here, there) = (
        volume::locate(tmp.path()).unwrap(),
        volume::locate(&disk).unwrap(),
    );
    assert_ne!(here.volume.fs_uuid, there.volume.fs_uuid);
    // Linux: only where udev runs.
    let named = there.volume.fs_uuid.starts_with("uuid:") || cfg!(target_os = "linux");
    assert!(named && there.volume.total_bytes > Some(0), "{there:?}");
    assert!(
        volume::disks()
            .iter()
            .any(|d| d.fs_uuid == there.volume.fs_uuid)
    );
    assert!(volume::nested_mount_points(Path::new("/")).contains(&there.mount.mount_point));

    // Unplugged, its files are still known, out of reach.
    if cfg!(target_os = "macos") {
        let mut idx = Index::open(tmp.path().join("i.db")).unwrap();
        fs::write(disk.join("kept.bin"), "kept").unwrap();
        scan(&mut idx, &disk);
        let v = known(&idx, "kept.bin").0;
        assert!(VolumeLocator::new(&idx).unwrap().is_online(v));
        let out = std::process::Command::new("hdiutil")
            .args(["detach", "-force"])
            .arg(&disk)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(!VolumeLocator::new(&idx).unwrap().is_online(v));
        known(&idx, "kept.bin");
    }
}
