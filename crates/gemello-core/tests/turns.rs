//! A machine with much to read: its folders have a size at once, and it
//! reads in turns.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gemello_core::dupes::{HashOptions, HashProgress, RemoteDigest, RemoteHasher};
use gemello_core::sync::{self, ApplyStats, RemoteVolume, SyncEntry};
use gemello_core::{Index, twins};

const GB: i64 = 1 << 30;
const DIRS: i64 = 1200;

struct Nas {
    index: PathBuf,
    /// Asked for whole files, and how many the last time.
    asked: Cell<(u32, usize)>,
}

fn sizes(index: &Path) -> i64 {
    Index::open(index)
        .unwrap()
        .connection()
        .query_row(
            "SELECT coalesce(max(total_bytes), 0) FROM dir_digests",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

impl RemoteHasher for Nas {
    fn hash(&self, _: i64, ids: &[i64], full: bool) -> Result<Vec<RemoteDigest>, String> {
        // Its sizes are known before it reads anything.
        assert_eq!(sizes(&self.index), 6 * GB);
        if full {
            self.asked.set((self.asked.get().0 + 1, ids.len()));
        }
        Ok(ids
            .iter()
            .map(|&remote_id| RemoteDigest {
                remote_id,
                partial: (!full).then_some([1; 16]),
                full: full.then_some([2; 32]),
                error: None,
            })
            .collect())
    }
}

#[test]
fn sizes_first_then_reading_in_turns() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("i.db");
    let mut idx = Index::open(&path).unwrap();
    let node = sync::upsert_node(&idx, "NAS", "nas", "h:1").unwrap();
    let volume = RemoteVolume {
        remote_id: 1,
        fs_uuid: "uuid:nas".into(),
        label: None,
        fs_type: "ext4".into(),
        total_bytes: None,
        mount_point: "/share".into(),
        fs_root: String::new(),
        removable: false,
    };
    let map = sync::apply_volumes(&idx, node, &[volume]).unwrap();
    let entry = |id, parent_id, name: String, size: i64| SyncEntry {
        id,
        volume_id: 1,
        parent_id,
        name: name.into(),
        kind: i64::from(size == 0),
        size,
        mtime: 1,
        inode: None,
        dev: None,
        nlink: None,
        partial: None,
        full: None,
        media: None,
        sign: None,
        damage: None,
        place: None,
    };
    let mut entries = vec![entry(1, None, String::new(), 0)];
    entries.extend((2..DIRS).map(|i| entry(i, Some(1), format!("d{i}"), 0)));
    entries.extend((0..6).map(|i| entry(DIRS + i, Some(2 + i), "film".into(), GB)));
    sync::apply_changes(&idx, &map, &[], &entries, &mut ApplyStats::default()).unwrap();

    let nas = Nas {
        index: path,
        asked: Cell::default(),
    };
    let opts = HashOptions {
        remote_for: Some(Duration::ZERO),
        ..HashOptions::default()
    };
    let mut left = Vec::new();
    loop {
        let r = twins::compare(&mut idx, &opts, &HashProgress::default(), Some(&nas)).unwrap();
        left.push(r.postponed);
        if r.postponed == 0 {
            break;
        }
    }
    // The starts of the files, then two whole ones (2 GB) at a time.
    assert_eq!(left, [6, 4, 2, 0]);
    assert_eq!(nas.asked.get(), (3, 2));
    let groups: i64 = idx
        .connection()
        .query_row("SELECT count(*) FROM dup_groups", [], |r| r.get(0))
        .unwrap();
    assert_eq!(groups, 1);
}
