use std::fs;
use std::path::Path;

use gemello_core::Index;
use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::report;
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::twins::{self, TwinKind, TwinOptions};

fn data(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(seed).wrapping_add(seed))
        .collect()
}

fn index_of(root: &Path, db: &Path) -> Index {
    let mut idx = Index::open(db).unwrap();
    scan::scan(
        &mut idx,
        root,
        &ScanOptions::default(),
        &ScanProgress::default(),
    )
    .unwrap();
    dupes::hash_candidates(&mut idx, &HashOptions::default(), &HashProgress::default()).unwrap();
    twins::analyze(&mut idx).unwrap();
    idx
}

/// `/`-separated path, without Windows' `\\?\` prefix.
fn slashes(p: &str) -> String {
    p.trim_start_matches(r"\\?\").replace('\\', "/")
}

fn tail(path: &str, root: &Path) -> String {
    let root = slashes(fs::canonicalize(root).unwrap().to_str().unwrap());
    let path = slashes(path);
    path.strip_prefix(&root)
        .unwrap_or(&path)
        .trim_start_matches('/')
        .to_string()
}

#[test]
fn finds_maximal_twin_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    let w = |rel: &str, d: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    };
    let (a, b, c) = (data(3, 150_000), data(5, 90_000), data(7, 40_000));

    // Original.
    w("Photos/2019/a.jpg", &a);
    w("Photos/2019/b.jpg", &b);
    w("Photos/2019/sub/c.jpg", &c);
    w("Photos/2020/z.jpg", &data(11, 10_000)); // so that Photos is not a mere wrapper
    // Exact copy, wrapped in folders that contain nothing else.
    w("Backup/old/Photos-2019/a.jpg", &a);
    w("Backup/old/Photos-2019/b.jpg", &b);
    w("Backup/old/Photos-2019/sub/c.jpg", &c);
    // Same files, renamed and flattened.
    w("Reorg/x.jpg", &a);
    w("Reorg/b.jpg", &b);
    w("Reorg/c.jpg", &c);
    // Same sizes but different content: no twin.
    w("Other/a.jpg", &data(13, 150_000));
    w("Other/b.jpg", &data(17, 90_000));
    w("Other/c.jpg", &data(19, 40_000));

    let idx = index_of(&root, &tmp.path().join("i.db"));
    let groups = twins::find_twins(
        &idx,
        &TwinOptions {
            min_bytes: 1,
            min_files: 1,
        },
    )
    .unwrap();

    // `sub` twins are implied by their parents; Backup and Backup/old are
    // wrappers of Photos-2019.
    assert_eq!(groups.len(), 1, "{groups:#?}");
    let g = &groups[0];
    assert_eq!(g.kind, TwinKind::SameContent);
    assert_eq!(g.files, 3);
    assert_eq!(g.bytes, 280_000);
    assert_eq!(g.reclaimable, 560_000);
    let variant = |name: &str| {
        g.dirs
            .iter()
            .find(|d| tail(&d.path, &root) == name)
            .unwrap_or_else(|| panic!("{name} missing from {g:#?}"))
            .variant
    };
    assert_eq!(g.dirs.len(), 3);
    assert_eq!(variant("Photos/2019"), variant("Backup/old/Photos-2019"));
    assert_ne!(variant("Photos/2019"), variant("Reorg"));

    // With a size floor above the group, nothing is reported.
    let none = twins::find_twins(
        &idx,
        &TwinOptions {
            min_bytes: 1 << 20,
            min_files: 1,
        },
    )
    .unwrap();
    assert!(none.is_empty());

    // Duplication map: Photos holds 280 000 duplicated bytes out of 290 000.
    let root_id = report::default_node(&idx, 1).unwrap().unwrap();
    let view = report::tree(&idx, root_id, 1, 50).unwrap().unwrap();
    let photos = view
        .root
        .children
        .iter()
        .find(|n| n.name == "Photos")
        .unwrap();
    assert_eq!(photos.bytes, 290_000);
    assert_eq!(photos.dup_bytes, 280_000);
    assert_eq!(view.root.bytes, 290_000 + 280_000 * 2 + 280_000);
    assert_eq!(view.crumbs.last().unwrap().name, "root");
}

#[test]
fn identical_copies_are_identical() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("r");
    for top in ["A", "B"] {
        fs::create_dir_all(root.join(top).join("d")).unwrap();
        fs::write(root.join(top).join("one"), data(3, 5000)).unwrap();
        fs::write(root.join(top).join("d/two"), data(9, 7000)).unwrap();
    }
    let idx = index_of(&root, &tmp.path().join("i.db"));
    let groups = twins::find_twins(
        &idx,
        &TwinOptions {
            min_bytes: 1,
            min_files: 1,
        },
    )
    .unwrap();
    assert_eq!(groups.len(), 1, "{groups:#?}");
    assert_eq!(groups[0].kind, TwinKind::Identical);
    assert_eq!(groups[0].dirs.len(), 2);
}

#[test]
fn finds_included_and_scattered_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("r");
    let w = |rel: &str, d: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    };
    let photos: Vec<Vec<u8>> = (0..6).map(|i| data(11 + i, 50_000 + i as usize)).collect();
    for (i, p) in photos.iter().enumerate() {
        w(&format!("Photos/2019/IMG_{i}.jpg"), p);
    }
    // A sorted subset, renamed: contained in Photos/2019.
    w("Downloads/Tri/best-a.jpg", &photos[1]);
    w("Downloads/Tri/best-b.jpg", &photos[4]);
    // Copies of files spread over two folders: scattered.
    let (x, y) = (data(3, 40_000), data(5, 41_000));
    w("Music/x.flac", &x);
    w("Docs/y.pdf", &y);
    w("Mixed/x.flac", &x);
    w("Mixed/y.pdf", &y);
    // Holds a unique file: never reported.
    w("Partial/IMG_0.jpg", &photos[0]);
    w("Partial/unique.txt", &data(9, 30_000));

    let idx = index_of(&root, &tmp.path().join("i.db"));
    let inc = twins::find_inclusions(
        &idx,
        &TwinOptions {
            min_bytes: 1,
            min_files: 1,
        },
    )
    .unwrap();
    let find = |name: &str| inc.iter().find(|i| slashes(&i.dir.path).ends_with(name));
    let tri = find("Downloads/Tri").expect("Tri reported");
    assert_eq!(tri.kind, twins::InclusionKind::Contained);
    assert!(slashes(&tri.container.as_ref().unwrap().path).ends_with("Photos/2019"));
    assert_eq!(tri.files, 2);
    let mixed = find("/Mixed").expect("Mixed reported");
    assert_eq!(mixed.kind, twins::InclusionKind::Scattered);
    assert!(find("/Partial").is_none());
    // Downloads only wraps Tri: the highest fully duplicated folder is reported.
    assert!(
        inc.iter()
            .all(|i| !slashes(&i.dir.path).ends_with("/Downloads"))
    );

    // A contained folder inside a scattered one is still found.
    w("Inbox/Tri2/a.jpg", &photos[2]);
    w("Inbox/Tri2/b.jpg", &photos[3]);
    w("Inbox/song.flac", &x);
    let idx = index_of(&root, &tmp.path().join("i2.db"));
    let inc = twins::find_inclusions(
        &idx,
        &TwinOptions {
            min_bytes: 1,
            min_files: 1,
        },
    )
    .unwrap();
    let inbox = inc
        .iter()
        .find(|i| slashes(&i.dir.path).ends_with("/Inbox"))
        .expect("Inbox");
    assert_eq!(inbox.kind, twins::InclusionKind::Scattered);
    let tri2 = inc
        .iter()
        .find(|i| slashes(&i.dir.path).ends_with("Inbox/Tri2"))
        .expect("Tri2");
    assert_eq!(tri2.kind, twins::InclusionKind::Contained);
}

#[test]
fn global_tree_levels() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    let w = |rel: &str, d: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    };
    let (a, b, c) = (data(3, 150_000), data(5, 90_000), data(7, 40_000));
    w("Photos/2019/a.jpg", &a);
    w("Photos/2019/b.jpg", &b);
    w("Photos/2019/sub/c.jpg", &c);
    w("Photos/2020/z.jpg", &data(11, 10_000));
    // Same files, renamed and flattened: listed before the exact copy by id.
    w("Reorg/x.jpg", &a);
    w("Reorg/b.jpg", &b);
    w("Reorg/c.jpg", &c);
    // Exact copy, wrapped in folders that contain nothing else.
    w("Wrap/old/Photos-2019/a.jpg", &a);
    w("Wrap/old/Photos-2019/b.jpg", &b);
    w("Wrap/old/Photos-2019/sub/c.jpg", &c);
    w("Other/a.jpg", &data(13, 150_000));

    let idx = index_of(&root, &tmp.path().join("i.db"));
    let vol = idx.volumes().unwrap()[0].id;
    let top = report::default_node(&idx, vol).unwrap().unwrap();
    let level = |id: i64, order| report::dir_children(&idx, id, order, 100).unwrap().unwrap();
    let find = |l: &report::DirChildren, name: &str| {
        l.dirs.iter().find(|d| d.name == name).unwrap().clone()
    };

    let l = level(top, report::ChildOrder::Size);
    assert_eq!(l.dirs[0].name, "Photos", "largest first");
    let by_dup = level(top, report::ChildOrder::Duplicated);
    assert_eq!(by_dup.dirs.last().unwrap().name, "Other");
    let names: Vec<_> = level(top, report::ChildOrder::Name)
        .dirs
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert_eq!(names, ["Other", "Photos", "Reorg", "Wrap"]);

    let other = find(&l, "Other");
    assert_eq!((other.dup_bytes, other.twin), (0, None));
    let wrap = find(&l, "Wrap");
    let old = find(&level(wrap.entry_id, report::ChildOrder::Size), "old");
    let copy = find(
        &level(old.entry_id, report::ChildOrder::Size),
        "Photos-2019",
    );

    let photos = level(find(&l, "Photos").entry_id, report::ChildOrder::Size);
    let y2019 = find(&photos, "2019");
    assert!(y2019.has_subdirs);
    assert_eq!(y2019.dup_bytes, y2019.bytes);
    // The exact copy is preferred to the reorganised one.
    assert_eq!(y2019.twin, Some(copy.entry_id));
    // Its wrappers are not twins of the copy inside them.
    let inner = level(old.entry_id, report::ChildOrder::Size);
    assert_ne!(inner.dirs[0].twin, Some(wrap.entry_id));
    assert_ne!(inner.dirs[0].twin, Some(old.entry_id));

    let l2019 = level(y2019.entry_id, report::ChildOrder::Size);
    assert_eq!((l2019.own_files, l2019.own_bytes), (2, 240_000));
    assert_eq!(l2019.dirs.len(), 1);
    assert!(!l2019.dirs[0].has_subdirs);
}

#[test]
fn reclaimable_breakdown() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    let w = |rel: &str, d: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    };
    let (photo, video) = (data(3, 150_000), data(5, 90_000));
    w("a/p.JPG", &photo);
    w("b/p.jpg", &photo);
    w("c/p copy.jpg", &photo);
    w("a/v.mov", &video);
    w("b/v.mov", &video);
    w("a/unique.txt", &data(7, 40_000));
    // A hard link takes no extra space: not reclaimable.
    fs::hard_link(root.join("a/v.mov"), root.join("a/v-link.mov")).unwrap();

    let idx = index_of(&root, &tmp.path().join("i.db"));
    let r = report::reclaim(&idx).unwrap();
    assert_eq!(r.groups, 2);
    assert_eq!(r.reclaimable, 2 * 150_000 + 90_000);
    assert_eq!(r.duplicated, 3 * 150_000 + 2 * 90_000);
    assert_eq!(
        r.reclaimable,
        report::summary(&idx).unwrap().dup_reclaimable
    );
    let kind = |k| r.by_kind.iter().find(|s| s.key == k).unwrap().reclaimable;
    assert_eq!(kind(report::FileKind::Photos), 300_000);
    assert_eq!(kind(report::FileKind::Videos), 90_000);
    assert_eq!(r.by_kind[0].key, report::FileKind::Photos, "largest first");
    let small = r.by_size.iter().find(|s| s.key == 0).unwrap();
    assert_eq!((small.groups, small.reclaimable), (2, r.reclaimable));
}

#[test]
fn cart_fill_and_execute() {
    use gemello_core::actions::{self, JobProgress};
    use gemello_core::cart::{self, Addition};

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    let w = |rel: &str, d: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    };
    let (x, f1, f2) = (data(3, 120_000), data(5, 80_000), data(7, 60_000));
    w("loose/x.bin", &x);
    w("other/x (1).bin", &x);
    w("A/f1.bin", &f1);
    w("A/f2.bin", &f2);
    w("Backup/A/f1.bin", &f1);
    w("Backup/A/f2.bin", &f2);
    let mut idx = index_of(&root, &tmp.path().join("i.db"));

    let hash = |name: &str| {
        dupes::find_duplicates(&idx, 1)
            .unwrap()
            .into_iter()
            .find(|g| g.files.iter().any(|f| f.path.ends_with(name)))
            .unwrap()
            .hash
    };
    let files = Addition::Files {
        hash: hash("x.bin"),
    };
    let added = cart::add(&idx, &files).unwrap();
    assert!(added.added);
    assert_eq!(added.bytes, 120_000);
    let again = cart::add(&idx, &files).unwrap();
    assert_eq!(again.reason.as_deref(), Some("already in the cart"));

    // A file inside twin folders, then the folders: the folder decision
    // covers the file, whose group leaves the cart.
    let f1_hash = hash("f1.bin");
    assert!(
        cart::add(
            &idx,
            &Addition::Files {
                hash: f1_hash.clone()
            }
        )
        .unwrap()
        .added
    );
    let twin = twins::find_twins(
        &idx,
        &TwinOptions {
            min_bytes: 1,
            min_files: 1,
        },
    )
    .unwrap()
    .into_iter()
    .find(|g| g.dirs.iter().any(|d| d.path.ends_with("/A")))
    .unwrap();
    let entries: Vec<i64> = twin.dirs.iter().map(|d| d.entry_id).collect();
    assert!(
        cart::add(&idx, &Addition::Folders { entries })
            .unwrap()
            .added
    );
    let v = cart::view(&idx).unwrap();
    let plan = v.plan.unwrap();
    assert_eq!(
        plan.groups, 2,
        "the file group inside a removed folder is gone"
    );
    assert_eq!(plan.bytes, 120_000 + 140_000);
    assert_eq!(v.checks.disks.len(), 1);
    // The copy name is the one removed; the copy outside the backup is kept.
    let items = gemello_core::plan::items(&idx, plan.id).unwrap();
    let removed: Vec<_> = items
        .iter()
        .filter(|i| i.op != "keep")
        .map(|i| tail(&i.path, &root))
        .collect();
    assert!(
        removed.contains(&"other/x (1).bin".to_string()),
        "{removed:?}"
    );

    actions::execute(&mut idx, plan.id, &JobProgress::default()).unwrap();
    assert!(root.join("loose/x.bin").exists());
    assert!(!root.join("other/x (1).bin").exists());
    assert_eq!(
        cart::current(&idx).unwrap(),
        None,
        "an executed cart moves to the history"
    );
    assert!(cart::view(&idx).unwrap().plan.is_none());
}
