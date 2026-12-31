//! A renamed file is not read again, on every system.

use std::fs;

use gemello_core::Index;
use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::scan::{self, ScanOptions, ScanProgress};

/// Several times: on Windows, the date of a folder is not always written
/// at once where its parent lists it.
#[test]
fn renamed_files_keep_their_fingerprint() {
    for _ in 0..15 {
        rename_and_scan();
    }
}

fn rename_and_scan() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap().join("root");
    fs::create_dir_all(root.join("dir")).unwrap();
    for n in ["one.bin", "two.bin", "dir/three.bin"] {
        fs::write(root.join(n), vec![7u8; 5000]).unwrap();
    }
    let mut idx = Index::open(tmp.path().join("i.db")).unwrap();
    let scan = |idx: &mut Index| {
        scan::scan(
            idx,
            &root,
            &ScanOptions::default(),
            &ScanProgress::default(),
        )
        .unwrap()
    };
    let known = |idx: &Index, name: &str| -> (i64, Option<Vec<u8>>) {
        idx.connection()
            .query_row(
                "SELECT id, full_h FROM entries WHERE CAST(name AS TEXT) = ?1",
                [name],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    };
    scan(&mut idx);
    dupes::hash_candidates(&mut idx, &HashOptions::default(), &HashProgress::default()).unwrap();
    let (one, three) = (known(&idx, "one.bin"), known(&idx, "three.bin"));
    assert!(one.1.is_some() && three.1.is_some());

    fs::rename(root.join("one.bin"), root.join("été.bin")).unwrap();
    fs::rename(root.join("dir"), root.join("folder")).unwrap();
    scan(&mut idx);
    assert_eq!(known(&idx, "été.bin"), one);
    assert_eq!(known(&idx, "three.bin"), three);

    // An index made when those numbers were not known: nothing is lost.
    idx.connection()
        .execute("UPDATE entries SET inode = NULL, dev = NULL", [])
        .unwrap();
    scan(&mut idx);
    assert_eq!(known(&idx, "été.bin"), one);
    let without: i64 = idx
        .connection()
        .query_row(
            "SELECT count(*) FROM entries WHERE kind = 0 AND inode IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(without, 0);
}
