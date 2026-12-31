//! Places without Gemello (SFTP, WebDAV, S3) are only read: their copies
//! never go, whatever role their folder has.

use std::fs;

use gemello_core::cart::{self, Addition};
use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::roles::{self, Role, Roles, SOURCE};
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::sync::{self, ApplyStats, RemoteVolume, SyncEntry};
use gemello_core::{Index, tags, twins};

#[test]
fn nothing_goes_from_a_source() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap().join("disk");
    for d in ["a", "b"] {
        fs::create_dir_all(root.join(d)).unwrap();
        fs::write(root.join(d).join("x.bin"), vec![7u8; 5000]).unwrap();
    }
    let mut idx = Index::open(tmp.path().join("i.db")).unwrap();
    let progress = ScanProgress::default();
    scan::scan(&mut idx, &root, &ScanOptions::default(), &progress).unwrap();
    dupes::hash_candidates(&mut idx, &HashOptions::default(), &HashProgress::default()).unwrap();
    let digest: Vec<u8> = idx
        .connection()
        .query_row(
            "SELECT full_h FROM entries WHERE full_h IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();

    let device = format!("{SOURCE}test");
    let node = sync::upsert_node(&idx, &device, "cloud", "sftp://h/x").unwrap();
    let volume = RemoteVolume {
        remote_id: 1,
        fs_uuid: device,
        label: None,
        fs_type: "sftp".into(),
        total_bytes: None,
        mount_point: "/".into(),
        fs_root: String::new(),
        removable: false,
    };
    let map = sync::apply_volumes(&idx, node, &[volume]).unwrap();
    let entry = |id, parent_id, name: &str, kind, full: Option<Vec<u8>>| SyncEntry {
        id,
        volume_id: 1,
        parent_id,
        name: name.into(),
        kind,
        size: if kind == 0 { 5000 } else { 0 },
        mtime: 1,
        inode: None,
        dev: None,
        nlink: None,
        partial: full.as_ref().map(|f| f[..16].to_vec()),
        full,
        media: None,
        sign: None,
        damage: None,
        place: None,
    };
    let entries = [
        entry(1, None, "", 1, None),
        entry(2, Some(1), "x.bin", 0, Some(digest.clone())),
    ];
    sync::apply_changes(&idx, &map, &[], &entries, &mut ApplyStats::default()).unwrap();
    twins::analyze(&mut idx).unwrap();

    let there = map[&1];
    let folder: i64 = idx
        .connection()
        .query_row(
            "SELECT id FROM entries WHERE volume_id = ?1 AND parent_id IS NULL",
            [there],
            |r| r.get(0),
        )
        .unwrap();
    let hash: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    // Even said to be a folder whose copies go first.
    for role in [None, Some(Role::Transit), Some(Role::Reference)] {
        match role {
            Some(r) => roles::set(&idx, folder, r, None).unwrap(),
            None => roles::clear(&idx, folder).unwrap(),
        }
        let r = Roles::load(&idx).unwrap();
        assert!(r.of(there, "cloud:/x.bin").unwrap().protected());
        assert!(r.shields(there, "cloud:/x.bin"));
        let p = tags::Protection::load(&idx).unwrap();
        assert!(p.shields(there, "cloud:/x.bin"));

        let hash = hash.clone();
        let a = cart::add(&idx, &Addition::Files { hash, keep: None }).unwrap();
        assert!(a.added, "{a:?}");
        assert!(a.remove.iter().all(|c| c.volume_id != there), "{a:?}");
        cart::clear(&idx).unwrap();
    }
}
