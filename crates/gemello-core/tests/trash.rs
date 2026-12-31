//! The trash of another disk than the user's. `GEMELLO_DISK` is a folder of
//! such a disk (the CI mounts some); nothing is tested without.
#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use gemello_core::actions::{self, JobProgress};
use gemello_core::cart::{self, Addition};
use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::{Index, settings, trash, twins};

#[test]
fn to_the_trash_of_another_disk_and_back() {
    let Some(disk) = std::env::var_os("GEMELLO_DISK").map(PathBuf::from) else {
        return;
    };
    let disk = fs::canonicalize(disk).unwrap();
    let dev = |p: &std::path::Path| fs::metadata(p).unwrap().dev();
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    assert_ne!(dev(&disk), dev(&home), "the same disk");

    let root = disk.join("été 1");
    for n in ["a", "b"] {
        fs::create_dir_all(root.join(n)).unwrap();
        fs::write(root.join(n).join("photo.bin"), vec![3u8; 9000]).unwrap();
    }
    // Straight to it, twice under the same name.
    let there: Vec<PathBuf> = (0..2)
        .map(|_| {
            let p = root.join("x.txt");
            fs::write(&p, "x").unwrap();
            let t = trash::put(&p).unwrap();
            assert!(!p.exists() && t.exists() && dev(&t) == dev(&disk), "{t:?}");
            t
        })
        .collect();
    assert_ne!(there[0], there[1]);
    let bin = if cfg!(target_os = "macos") {
        ".Trashes/"
    } else {
        ".Trash-"
    };
    assert!(there[0].to_string_lossy().contains(bin), "{there:?}");

    if !trash::available() {
        return; // root
    }
    // Through the cart, then put back.
    let tmp = tempfile::tempdir_in(home).unwrap();
    let mut idx = Index::open(tmp.path().join("i.db")).unwrap();
    settings::set(&idx, settings::TRASH, &true).unwrap();
    scan::scan(
        &mut idx,
        &disk,
        &ScanOptions::default(),
        &ScanProgress::default(),
    )
    .unwrap();
    dupes::hash_candidates(&mut idx, &HashOptions::default(), &HashProgress::default()).unwrap();
    twins::analyze(&mut idx).unwrap();
    // What the trash holds is not indexed.
    let n: i64 = idx
        .connection()
        .query_row(
            "SELECT count(*) FROM entries WHERE CAST(name AS TEXT) LIKE 'x.txt%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
    let hash: Vec<u8> = idx
        .connection()
        .query_row(
            "SELECT full_h FROM entries WHERE full_h IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let hash = hash.iter().map(|b| format!("{b:02x}")).collect();
    let a = cart::add(&idx, &Addition::Files { hash, keep: None }).unwrap();
    assert!(a.added, "{a:?}");
    let plan = cart::current(&idx).unwrap().unwrap();
    let r = actions::execute(&mut idx, plan, &JobProgress::default()).unwrap();
    assert_eq!((r.done, r.failed), (1, 0), "{r:?}");
    let left = || {
        ["a", "b"]
            .iter()
            .filter(|n| root.join(n).join("photo.bin").exists())
            .count()
    };
    assert_eq!(left(), 1);
    let dst: String = idx
        .connection()
        .query_row(
            "SELECT dst FROM plan_items WHERE dst IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(dst.contains(bin), "{dst}");
    let r = actions::undo(&mut idx, plan, &JobProgress::default()).unwrap();
    assert_eq!((r.done, r.failed), (1, 0), "{r:?}");
    assert_eq!(left(), 2);
}
