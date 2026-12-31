//! Clones: copies sharing their data on disk. Needs a file system that can
//! (macOS; on Linux, `TMPDIR` on Btrfs or XFS, as the CI does).
#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::fs;
use std::path::Path;

use gemello_core::actions::{self, JobProgress};
use gemello_core::cart::{self, Addition};
use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::plan::{self, Action};
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::{Index, extents, twins, volume};

/// `n` bytes that nothing else holds, on disk.
fn write(path: &Path, seed: u8, n: usize) {
    let mut out = vec![0; n];
    let mut h = blake3::Hasher::new();
    h.update(&[seed]);
    h.finalize_xof().fill(&mut out);
    fs::write(path, out).unwrap();
    fs::File::open(path).unwrap().sync_all().unwrap();
}

#[test]
fn clones_take_the_room_of_one() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap().join("disk");
    let fs_type = volume::locate(tmp.path()).unwrap().mount.fs_type;
    if !extents::shares(&fs_type) {
        assert!(
            std::env::var_os("GEMELLO_CLONES").is_none(),
            "no clones on {fs_type}"
        );
        return;
    }
    for d in ["a", "clone", "copy"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    const N: usize = 3 << 20;
    let at = |p: &str| root.join(p);
    write(&at("a/film.bin"), 1, N);
    // The standard library clones where it can.
    fs::copy(at("a/film.bin"), at("clone/film.bin")).unwrap();
    write(&at("copy/film.bin"), 1, N);
    // Two clones, nothing else.
    write(&at("a/only.bin"), 2, N);
    fs::copy(at("a/only.bin"), at("clone/only.bin")).unwrap();

    let place = |p: &str| extents::place(&at(p)).unwrap().unwrap();
    assert_eq!(place("a/film.bin"), place("clone/film.bin"));
    assert_ne!(place("a/film.bin"), place("copy/film.bin"));
    assert!(place("a/film.bin") > 0);

    let mut idx = Index::open(tmp.path().join("i.db")).unwrap();
    let look = |idx: &mut Index| {
        let scanned = ScanProgress::default();
        scan::scan(idx, &root, &ScanOptions::default(), &scanned).unwrap();
        dupes::hash_candidates(idx, &HashOptions::default(), &HashProgress::default()).unwrap();
        twins::analyze(idx).unwrap();
        dupes::duplicates_page(idx, 0, 0, 10).unwrap()
    };
    let d = look(&mut idx);
    assert_eq!((d.total, d.reclaimable), (1, N as u64), "{d:#?}");
    let shared = d.items[0].files.iter().filter(|f| f.hardlink).count();
    assert_eq!((d.items[0].files.len(), shared), (3, 2));

    let room = |idx: &Index, name: &str| -> (i64, i64) {
        idx.connection()
            .query_row(
                "SELECT total_bytes - shared_bytes, held_bytes FROM dir_digests d
                 JOIN entries e ON e.id = d.entry_id WHERE e.name = CAST(?1 AS BLOB)",
                [name],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    };
    let n = N as i64;
    assert_eq!(room(&idx, "clone"), (2 * n, 2 * n), "all of it held by `a`");
    assert_eq!(room(&idx, "copy"), (n, 0));

    // Removing the clone with the original kept frees nothing.
    let id = |idx: &Index, p: &str| {
        let (dir, name) = p.split_once('/').unwrap();
        idx.connection()
            .query_row(
                "SELECT e.id FROM entries e JOIN entries p ON p.id = e.parent_id
                 WHERE e.name = CAST(?2 AS BLOB) AND p.name = CAST(?1 AS BLOB)",
                [dir, name],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
    };
    let folder: i64 = idx
        .connection()
        .query_row(
            "SELECT id FROM entries WHERE name = CAST('clone' AS BLOB)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let added = cart::add(&idx, &Addition::Purge { entry: folder }).unwrap();
    assert_eq!(added.bytes, 0, "{added:?}");
    cart::clear(&idx).unwrap();
    let both = id(&idx, "a/only.bin");
    let added = cart::add(&idx, &Addition::Purge { entry: both }).unwrap();
    assert_eq!(added.bytes, N as u64, "{added:?}");
    cart::clear(&idx).unwrap();

    // One of the two changes: three contents, two of `film` left.
    write(&at("clone/film.bin"), 3, N);
    let d = look(&mut idx);
    assert_eq!((d.total, d.reclaimable), (1, N as u64), "{d:#?}");
    assert_eq!(d.items[0].files.iter().filter(|f| f.hardlink).count(), 0);
    assert_eq!(room(&idx, "copy"), (n, 0));
}

/// Copies made into clones of the kept one, then given their own data again.
#[test]
fn copies_become_clones_and_back() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap().join("disk");
    if !extents::shares(&volume::locate(tmp.path()).unwrap().mount.fs_type) {
        assert!(std::env::var_os("GEMELLO_CLONES").is_none());
        return;
    }
    fs::create_dir_all(&root).unwrap();
    // More than Btrfs shares at once, and not whole blocks.
    const N: usize = (17 << 20) + 4321;
    let at = |p: &str| root.join(p);
    let (kept, copy) = (at("a.bin"), at("b.bin"));
    write(&kept, 1, N);
    write(&copy, 1, N);
    // The copy has a date and rights of its own.
    let date = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    let f = fs::File::options().write(true).open(&copy).unwrap();
    f.set_modified(date).unwrap();
    drop(f);
    fs::set_permissions(&copy, fs::Permissions::from_mode(0o440)).unwrap();
    // Too small to share anything.
    write(&at("s1"), 2, 100);
    write(&at("s2"), 2, 100);

    let mut idx = Index::open(tmp.path().join("i.db")).unwrap();
    scan::scan(
        &mut idx,
        &root,
        &ScanOptions::default(),
        &ScanProgress::default(),
    )
    .unwrap();
    dupes::hash_candidates(&mut idx, &HashOptions::default(), &HashProgress::default()).unwrap();
    twins::analyze(&mut idx).unwrap();
    let page = dupes::duplicates_page(&idx, 0, 0, 10).unwrap();
    assert_eq!(page.total, 2);
    for g in &page.items {
        let keep = g.files.iter().find(|f| f.path.ends_with("a.bin"));
        let hash = g.hash.clone();
        let keep = keep.map(|f| f.entry_id);
        assert!(
            cart::add(&idx, &Addition::Files { hash, keep })
                .unwrap()
                .added
        );
    }
    cart::set_action(&idx, Action::Reflink).unwrap();
    let v = cart::view(&idx).unwrap();
    let s = v.plan.unwrap();
    assert_eq!((v.checks.links.reflink, s.linked, s.removals), (1, 1, 2));
    let small = plan::items(&idx, s.id).unwrap();
    let small = small
        .iter()
        .find(|i| i.size == 100 && i.op != "keep")
        .unwrap();
    plan::set_excluded(&idx, s.id, small.grp, true).unwrap();

    let same = || {
        let (a, b) = (
            extents::place(&kept).unwrap(),
            extents::place(&copy).unwrap(),
        );
        a == b && a.is_some_and(|p| p > 0)
    };
    let intact = || {
        let m = fs::metadata(&copy).unwrap();
        assert_eq!(m.modified().unwrap(), date);
        assert_eq!(m.mode() & 0o777, 0o440);
        assert_eq!(fs::read(&copy).unwrap(), fs::read(&kept).unwrap());
    };
    assert!(!same());
    let r = actions::execute(&mut idx, s.id, &JobProgress::default()).unwrap();
    assert_eq!(
        (r.done, r.skipped, r.failed),
        (1, 0, 0),
        "{r:?} {:?}",
        plan::items(&idx, s.id)
    );
    assert!(same());
    intact();
    // The index knows at once: nothing is left to gain.
    assert_eq!(
        dupes::duplicates_page(&idx, 1000, 0, 10)
            .unwrap()
            .reclaimable,
        0
    );

    let r = actions::undo(&mut idx, s.id, &JobProgress::default()).unwrap();
    assert_eq!(
        (r.done, r.skipped, r.failed),
        (1, 0, 0),
        "{r:?} {:?}",
        plan::items(&idx, s.id)
    );
    assert!(!same());
    intact();
    assert_eq!(
        dupes::duplicates_page(&idx, 1000, 0, 10)
            .unwrap()
            .reclaimable,
        N as u64
    );
}
