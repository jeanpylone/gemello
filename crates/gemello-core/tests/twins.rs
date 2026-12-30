use std::fs;
use std::path::Path;

use gemello_core::Index;
use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::report;
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::twins::{self, TwinKind, TwinOptions};

/// A scratch folder under `target/tmp`: the system temporary folder can sit
/// in a folder Gemello treats as an application's (`AppData` on Windows),
/// which would take every test file out of the results.
fn scratch() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("gemello")
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap()
}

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
    let tmp = scratch();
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
    let tmp = scratch();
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
    let tmp = scratch();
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
    let tmp = scratch();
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

// Hard links are recognised on Unix only (no file ids on Windows yet).
#[cfg(unix)]
#[test]
fn reclaimable_breakdown() {
    let tmp = scratch();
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

    let tmp = scratch();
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
        keep: None,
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
                hash: f1_hash.clone(),
                keep: None,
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
    .find(|g| g.dirs.iter().any(|d| Path::new(&d.path).ends_with("A")))
    .unwrap();
    let entries: Vec<i64> = twin.dirs.iter().map(|d| d.entry_id).collect();
    assert!(
        cart::add(
            &idx,
            &Addition::Folders {
                entries,
                keep: None
            }
        )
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

#[test]
fn folder_roles() {
    use gemello_core::cart::{self, Addition};
    use gemello_core::plan::{self, Action, PlanOptions};
    use gemello_core::roles::{self, Role};

    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, d: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    };
    let (a, b, c, d) = (
        data(3, 100_000),
        data(5, 50_000),
        data(7, 30_000),
        data(9, 20_000),
    );
    w("Photos/a.jpg", &a);
    w("Photos/b.jpg", &b);
    w("Backup/Photos/a.jpg", &a);
    w("Backup/Photos/b.jpg", &b);
    w("Work/c.txt", &c);
    w("Downloads/Work/c.txt", &c);
    w("Ref/d.bin", &d);
    w("Copy/d.bin", &d);
    let idx = index_of(&root, &tmp.path().join("i.db"));

    let twins = twins::find_twins(
        &idx,
        &TwinOptions {
            min_bytes: 1,
            min_files: 1,
        },
    )
    .unwrap();
    let dir = |name: &str| {
        twins
            .iter()
            .flat_map(|g| &g.dirs)
            .find(|d| slashes(&d.path).ends_with(name))
            .unwrap_or_else(|| panic!("{name}"))
            .entry_id
    };
    let before = report::reclaim(&idx).unwrap();
    assert_eq!(before.reclaimable, 200_000);

    roles::set(
        &idx,
        dir("/Backup/Photos"),
        Role::Backup,
        Some(dir("root/Photos")),
    )
    .unwrap();
    roles::set(&idx, dir("/Downloads/Work"), Role::Transit, None).unwrap();
    roles::set(&idx, dir("/Copy"), Role::Reference, None).unwrap();
    assert_eq!(roles::list(&idx).unwrap().len(), 3);

    // Backups are wanted copies: not waste.
    let after = report::reclaim(&idx).unwrap();
    assert_eq!(after.reclaimable, 50_000);
    assert_eq!(after.expected, 150_000);

    // Nor offered for removal.
    let photos = twins
        .iter()
        .find(|g| {
            g.dirs
                .iter()
                .any(|d| slashes(&d.path).ends_with("/Backup/Photos"))
        })
        .unwrap();
    let r = cart::add(
        &idx,
        &Addition::Folders {
            entries: photos.dirs.iter().map(|d| d.entry_id).collect(),
            keep: None,
        },
    )
    .unwrap();
    assert!(!r.added);

    let mut idx = idx;
    let id = plan::create(
        &mut idx,
        &PlanOptions {
            action: Action::Quarantine,
            twins_min_size: Some(1),
            dupes_min_size: Some(1),
            included_min_size: None,
            rules: serde_json::from_str("{}").unwrap(),
        },
    )
    .unwrap();
    let items = plan::items(&idx, id).unwrap();
    let kept = |name: &str| {
        items
            .iter()
            .find(|i| i.op == "keep" && slashes(&i.path).ends_with(name))
            .unwrap_or_else(|| panic!("{name} not kept: {items:#?}"))
            .reason
            .clone()
            .unwrap()
    };
    // The reference wins over the copy-like name; transit copies go first.
    assert_eq!(kept("/Copy"), "reference");
    assert_eq!(kept("root/Work"), "others_in_transit");
    assert!(
        !items
            .iter()
            .any(|i| slashes(&i.path).contains("/Backup/") || slashes(&i.path).ends_with("/Photos")),
        "backups are left alone"
    );
}

#[test]
fn role_alerts_and_suggestions() {
    use gemello_core::alerts::{self, AlertKind};
    use gemello_core::roles::{self, Role};
    use std::time::{Duration, SystemTime};

    // Suggestions skip hidden folders: not `.tmpXXXX`.
    let tmp = scratch();
    let root = tmp.path().join("root");
    let old = SystemTime::now() - Duration::from_secs(3 * 86_400);
    let w = |rel: &str, d: &[u8], aged: bool| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, d).unwrap();
        if aged {
            fs::File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
    };
    // A sync that drifted.
    w("Sync/same.txt", &data(1, 1000), true);
    w("NAS/same.txt", &data(1, 1000), true);
    w("Sync/only_here.txt", &data(2, 1100), true);
    w("NAS/only_there.txt", &data(3, 1200), true);
    w("Sync/fresh.txt", &data(4, 1300), false);
    w("Sync/changed.txt", &data(5, 1400), true);
    w("NAS/changed.txt", &data(6, 1400), true);
    w("Sync/.stfolder/x", b"", false);
    // A backup missing a file.
    w("Src/kept.bin", &data(7, 2000), true);
    w("Src/lost.bin", &data(8, 2100), true);
    w("Bk/kept.bin", &data(7, 2000), true);
    // Important files, one of them unique.
    w("Imp/unique.bin", &data(9, 3000), true);
    w("Imp/shared.bin", &data(10, 3100), true);
    w("Elsewhere/shared.bin", &data(10, 3100), true);
    w("Downloads/a.zip", &data(11, 3200), false);
    let idx = index_of(&root, &tmp.path().join("i.db"));

    let dir = |rel: &str| {
        report::search(&idx, rel.rsplit('/').next().unwrap(), 50)
            .unwrap()
            .into_iter()
            .find(|h| h.is_dir && slashes(&h.path).ends_with(&format!("root/{rel}")))
            .unwrap_or_else(|| panic!("{rel}"))
            .entry_id
    };

    // Suggestions before any role.
    let s = alerts::suggestions(&idx).unwrap();
    let sugg = |rel: &str| {
        s.iter()
            .find(|x| slashes(&x.path).ends_with(&format!("root/{rel}")))
    };
    assert_eq!(
        sugg("Sync").map(|x| (x.role, x.because)),
        Some((Role::Sync, "syncthing"))
    );
    assert_eq!(sugg("Downloads").map(|x| x.role), Some(Role::Transit));

    roles::set(&idx, dir("Sync"), Role::Sync, Some(dir("NAS"))).unwrap();
    roles::set(&idx, dir("Bk"), Role::Backup, Some(dir("Src"))).unwrap();
    roles::set(&idx, dir("Imp"), Role::Important, None).unwrap();
    let s = alerts::suggestions(&idx).unwrap();
    assert!(!s.iter().any(|x| slashes(&x.path).ends_with("root/Sync")));

    let a = alerts::alerts(&idx).unwrap();
    let get = |k: AlertKind| {
        a.iter()
            .find(|x| x.kind == k)
            .unwrap_or_else(|| panic!("{k:?}: {a:#?}"))
    };
    let one = get(AlertKind::SyncOneSided);
    assert_eq!((one.here, one.there), (1, 1), "{one:#?}");
    assert_eq!(get(AlertKind::SyncDiverged).samples, vec!["changed.txt"]);
    assert_eq!(get(AlertKind::BackupMissing).samples, vec!["lost.bin"]);
    let single = get(AlertKind::SingleCopy);
    assert_eq!(
        (single.here, single.there),
        (1, 1),
        "unique, and shared on this machine only"
    );
}

#[cfg(unix)]
#[test]
fn twin_snapshots_share_their_space() {
    let tmp = scratch();
    let root = tmp.path().join("root");
    let (a, b) = (data(3, 40_000), data(5, 60_000));
    for d in ["snap1", "snap2", "copy"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    fs::write(root.join("snap1/a.bin"), &a).unwrap();
    fs::write(root.join("snap1/b.bin"), &b).unwrap();
    // A snapshot: the same files, hard linked.
    fs::hard_link(root.join("snap1/a.bin"), root.join("snap2/a.bin")).unwrap();
    fs::hard_link(root.join("snap1/b.bin"), root.join("snap2/b.bin")).unwrap();
    let idx = index_of(&root, &tmp.path().join("i.db"));
    let only_snapshots = twins::find_twins(
        &idx,
        &TwinOptions {
            min_bytes: 1,
            min_files: 1,
        },
    )
    .unwrap();
    // Two snapshots are one physical copy: nothing to reclaim.
    assert!(only_snapshots.iter().all(|g| g.reclaimable == 0));

    // A real copy next to them: removing it (or both snapshots) frees it once.
    fs::write(root.join("copy/a.bin"), &a).unwrap();
    fs::write(root.join("copy/b.bin"), &b).unwrap();
    let idx = index_of(&root, &tmp.path().join("i2.db"));
    let g = twins::find_twins(
        &idx,
        &TwinOptions {
            min_bytes: 1,
            min_files: 1,
        },
    )
    .unwrap();
    assert_eq!(g[0].dirs.len(), 3);
    assert_eq!(g[0].reclaimable, 100_000);
}

#[test]
fn local_settings_leave_files_out() {
    use gemello_core::settings::{self, Local, Scope};

    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, d: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    };
    let (small, big, dep) = (data(3, 2_000), data(5, 90_000), data(7, 30_000));
    w("a/small.txt", &small);
    w("b/small.txt", &small);
    w("a/big.bin", &big);
    w("b/big.bin", &big);
    w("p1/node_modules/lib.js", &dep);
    w("p2/node_modules/lib.js", &dep);
    w("p1/x.tmp", &dep);
    let mut idx = index_of(&root, &tmp.path().join("i.db"));
    assert_eq!(
        report::reclaim(&idx).unwrap().reclaimable,
        2_000 + 90_000 + 30_000 * 2
    );

    settings::set_local(
        &idx,
        Scope::Global,
        &Local {
            min_file_size: Some(10_000),
            ignore: Some(vec!["*.tmp".into()]),
        },
    )
    .unwrap();
    let p1 = report::search(&idx, "p1", 10)
        .unwrap()
        .into_iter()
        .find(|h| h.is_dir)
        .unwrap();
    settings::set_local(
        &idx,
        Scope::Dir(p1.entry_id),
        &Local {
            min_file_size: None,
            ignore: Some(vec!["node_modules".into()]),
        },
    )
    .unwrap();
    twins::analyze(&mut idx).unwrap();
    // Small files everywhere, *.tmp everywhere, p1's node_modules: out.
    assert_eq!(report::reclaim(&idx).unwrap().reclaimable, 90_000);
    // Counted by disk and under the folder with settings of its own.
    let stats = settings::ignored_stats(&idx).unwrap();
    let vol: Vec<_> = stats.volumes.values().copied().collect();
    assert_eq!(vol.len(), 1);
    assert_eq!(
        (
            vol[0].small_files,
            vol[0].small_bytes,
            vol[0].named_files,
            vol[0].named_bytes
        ),
        (2, 4_000, 2, 60_000)
    );
    let d = stats.dirs[&p1.entry_id];
    assert_eq!(
        (d.small_files, d.named_files, d.named_bytes),
        (0, 2, 60_000)
    );
    let g = dupes::find_duplicates(&idx, 1).unwrap();
    assert!(
        g.iter().all(|g| g
            .files
            .iter()
            .all(|f| !tail(&f.path, &root).starts_with("p1/"))),
        "{g:#?}"
    );
    // Folder twins too: `a` and `b` now differ only by ignored files.
    let t = twins::find_twins(
        &idx,
        &TwinOptions {
            min_bytes: 1,
            min_files: 1,
        },
    )
    .unwrap();
    assert!(
        t.iter()
            .any(|g| g.dirs.iter().any(|d| slashes(&d.path).ends_with("root/a")))
    );

    // Back to inherited: everything is back.
    settings::set_local(&idx, Scope::Global, &Local::default()).unwrap();
    settings::set_local(&idx, Scope::Dir(p1.entry_id), &Local::default()).unwrap();
    twins::analyze(&mut idx).unwrap();
    assert_eq!(
        report::reclaim(&idx).unwrap().reclaimable,
        2_000 + 90_000 + 30_000 * 2
    );
    assert_eq!(
        settings::ignored_stats(&idx).unwrap(),
        settings::IgnoredStats::default()
    );
}

#[test]
fn triage_queue() {
    use gemello_core::cart::{self, Addition};
    use gemello_core::triage::{self, QueueOptions, Which};

    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, d: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    };
    let (f1, f2, x) = (data(1, 50_000), data(2, 60_000), data(3, 40_000));
    for d in ["A", "B"] {
        w(&format!("{d}/f1.bin"), &f1);
        w(&format!("{d}/f2.bin"), &f2);
    }
    // Distinct from A and B on case-insensitive disks (macOS, Windows).
    w("k/x.bin", &x);
    w("k/only.txt", &data(9, 100));
    w("m/x.bin", &x);
    let idx = index_of(&root, &tmp.path().join("i.db"));
    let twins = twins::find_twins(
        &idx,
        &TwinOptions {
            min_bytes: 1,
            min_files: 1,
        },
    )
    .unwrap();
    let opts = |skip: &[&str]| QueueOptions {
        which: Which::All,
        min_size: 1,
        limit: 10,
        skip: skip.iter().map(|s| s.to_string()).collect(),
        system: false,
        file_kind: None,
        older_than: None,
    };
    let names = |q: &triage::Queue| -> Vec<String> {
        q.items
            .iter()
            .map(|i| {
                let p = &i.proposal.keep.as_ref().unwrap().path;
                format!("{}:{}", i.kind, tail(p, &root))
            })
            .collect()
    };

    // Folders first; their files are covered by the folder decision.
    let q = triage::queue(&idx, &twins, &[], &opts(&[])).unwrap();
    let why = || {
        twins
            .iter()
            .map(|g| {
                let a = gemello_core::cart::Addition::Folders {
                    entries: g.dirs.iter().map(|d| d.entry_id).collect(),
                    keep: None,
                };
                let r = gemello_core::cart::Proposer::new(&idx)
                    .unwrap()
                    .propose(&idx, &a);
                let paths: Vec<&str> = g.dirs.iter().map(|d| d.path.as_str()).collect();
                format!("{paths:?} -> {:?}", r.map(|p| (p.added, p.reason)))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(q.items.len(), 2, "{:?} / twins: {:?}", names(&q), why());
    let folders = &q.items[0];
    assert_eq!(folders.kind, "folders");
    assert_eq!(folders.proposal.remove.len(), 1);
    assert!(folders.proposal.why.is_some());
    assert_eq!(q.items[1].kind, "files");
    // Put off for later: the files inside come back (no folder decision).
    let later = triage::queue(&idx, &twins, &[], &opts(&[&folders.id])).unwrap();
    assert_eq!(later.items.len(), 3, "{:?}", names(&later));

    // Keep the other folder.
    let other = folders.proposal.remove[0].entry_id;
    let Addition::Folders { entries, .. } = &folders.addition else {
        panic!()
    };
    let added = cart::add(
        &idx,
        &Addition::Folders {
            entries: entries.clone(),
            keep: Some(other),
        },
    )
    .unwrap();
    assert!(added.added && added.grp.is_some());
    assert_eq!(added.keep.as_ref().unwrap().entry_id, other);
    assert_eq!(added.why.as_deref(), Some("chosen"));

    // Only x.bin is left; "not a duplicate" takes it out of the queue and
    // of the reclaimable figure.
    let q = triage::queue(&idx, &twins, &[], &opts(&[])).unwrap();
    assert_eq!(q.items.len(), 1);
    let before = report::reclaim(&idx).unwrap();
    triage::dismiss(&idx, &q.items[0].id).unwrap();
    assert!(
        triage::queue(&idx, &twins, &[], &opts(&[]))
            .unwrap()
            .items
            .is_empty()
    );
    let after = report::reclaim(&idx).unwrap();
    assert_eq!(before.reclaimable - after.reclaimable, 40_000);
    assert_eq!(after.expected, 40_000);
    triage::undismiss(&idx, &q.items[0].id).unwrap();
    assert_eq!(
        report::reclaim(&idx).unwrap().reclaimable,
        before.reclaimable
    );

    // Undo: the folders come back.
    cart::remove(&idx, added.grp.unwrap()).unwrap();
    assert_eq!(
        triage::queue(&idx, &twins, &[], &opts(&[]))
            .unwrap()
            .items
            .len(),
        2
    );
}

#[test]
fn clean_a_folder() {
    use gemello_core::cart;

    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, d: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    };
    let (x, z) = (data(1, 30_000), data(2, 20_000));
    w("old/x.bin", &x);
    w("old/sub/x2.bin", &x);
    w("old/z1.bin", &z);
    w("old/z2.bin", &z);
    w("old/unique.bin", &data(3, 10_000));
    w("keep/x.bin", &x);
    w("keep/x-again.bin", &x);
    let idx = index_of(&root, &tmp.path().join("i.db"));
    let old = report::search(&idx, "old", 10)
        .unwrap()
        .into_iter()
        .find(|h| h.is_dir && h.path.ends_with("old"))
        .unwrap();
    let r = cart::clean_folder(&idx, old.entry_id).unwrap();
    // x: both copies inside `old` go, both outside stay; z has no copy
    // elsewhere.
    assert_eq!((r.added, r.skipped), (1, 1));
    assert_eq!(r.bytes, 60_000);
    let v = cart::view(&idx).unwrap();
    let items = gemello_core::plan::items(&idx, v.plan.unwrap().id).unwrap();
    let removed: Vec<String> = items
        .iter()
        .filter(|i| i.op != "keep")
        .map(|i| tail(&i.path, &root))
        .collect();
    assert_eq!(removed.len(), 2, "{removed:?}");
    assert!(removed.iter().all(|p| p.starts_with("old/")));
    let kept = items.iter().find(|i| i.op == "keep").unwrap();
    assert!(tail(&kept.path, &root).starts_with("keep/"));
    assert_eq!(kept.reason.as_deref(), Some("outside_cleaned"));
}

#[test]
fn similar_pictures_through_the_cart() {
    use gemello_core::actions::{self, JobProgress};
    use gemello_core::cart::{self, Addition};
    use gemello_core::similar;
    use gemello_core::triage::{self, QueueOptions, Which};
    use image::{DynamicImage, imageops::FilterType};

    let tmp = scratch();
    let root = tmp.path().join("root");
    fs::create_dir_all(root.join("a")).unwrap();
    let big = DynamicImage::ImageRgb8(image::RgbImage::from_fn(800, 600, |x, y| {
        let (fx, fy) = (x as f32 / 800.0, y as f32 / 600.0);
        if ((fx - 0.3).powi(2) + (fy - 0.6).powi(2)) < 0.04 {
            image::Rgb([230, 40, 40])
        } else if (0.6..0.8).contains(&fx) && fy < 0.5 {
            image::Rgb([20, 20, 120])
        } else {
            let v = (fx * 120.0 + fy * 60.0) as u8;
            image::Rgb([v, v / 2 + 40, 200 - v / 2])
        }
    }));
    big.save(root.join("a/full.png")).unwrap();
    big.resize(400, 300, FilterType::Triangle)
        .save(root.join("a/small.png"))
        .unwrap();
    let mut idx = index_of(&root, &tmp.path().join("i.db"));
    similar::compute(&mut idx, &similar::Progress::default()).unwrap();
    let groups = similar::groups(&idx, similar::DEFAULT_DISTANCE, 100)
        .unwrap()
        .groups;
    assert_eq!(groups.len(), 1);

    // The queue proposes to keep the largest picture.
    let q = triage::queue(
        &idx,
        &[],
        &groups,
        &QueueOptions {
            which: Which::Photos,
            min_size: 1,
            limit: 10,
            skip: Default::default(),
            system: false,
            file_kind: None,
            older_than: None,
        },
    )
    .unwrap();
    assert_eq!(q.items.len(), 1);
    let item = &q.items[0];
    assert_eq!(item.proposal.why.as_deref(), Some("best_picture"));
    assert!(
        item.proposal
            .keep
            .as_ref()
            .unwrap()
            .path
            .ends_with("full.png")
    );

    // Accepted, executed: the small one goes to quarantine without any
    // byte comparison, and comes back.
    let added = cart::add(&idx, &item.addition).unwrap();
    assert!(added.added);
    let plan = cart::view(&idx).unwrap().plan.unwrap();
    let report = actions::execute(&mut idx, plan.id, &JobProgress::default()).unwrap();
    assert_eq!(report.done, 1, "{report:?}");
    assert!(root.join("a/full.png").exists());
    assert!(!root.join("a/small.png").exists());
    actions::undo(&mut idx, plan.id, &JobProgress::default()).unwrap();
    assert!(root.join("a/small.png").exists());

    // Not similar: refused.
    fs::write(root.join("a/other.bin"), data(4, 1000)).unwrap();
    let Addition::Photos { keep, .. } = &item.addition else {
        panic!()
    };
    let far = cart::add(
        &idx,
        &Addition::Photos {
            keep: *keep,
            remove: vec![999_999],
        },
    )
    .unwrap();
    assert!(!far.added);
}

#[test]
fn compare_two_folders() {
    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, d: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    };
    w("lhs/same.bin", &data(1, 5_000));
    w("rhs/same.bin", &data(1, 5_000));
    w("lhs/sub/moved.bin", &data(2, 6_000));
    w("rhs/other/moved.bin", &data(2, 6_000));
    w("lhs/changed.txt", &data(3, 1_000));
    w("rhs/changed.txt", &data(4, 1_200));
    // Same size, different content: told apart by the partial digest.
    w("lhs/edit.dat", &data(5, 7_000));
    w("rhs/edit.dat", &data(6, 7_000));
    w("lhs/left.txt", &data(7, 100));
    w("rhs/right.txt", &data(8, 200));
    let idx = index_of(&root, &tmp.path().join("i.db"));
    let dir = |name: &str| {
        report::search(&idx, name, 10)
            .unwrap()
            .into_iter()
            .find(|h| h.is_dir && Path::new(&h.path).ends_with(name))
            .unwrap()
            .entry_id
    };
    let c = report::compare(&idx, dir("lhs"), dir("rhs"), 100)
        .unwrap()
        .unwrap();
    let mut got: Vec<(String, String)> = c
        .rows
        .iter()
        .map(|r| {
            (
                r.status.to_string(),
                r.a.clone().or(r.b.clone()).unwrap_or_default(),
            )
        })
        .collect();
    got.sort();
    let want = [
        ("changed", "changed.txt"),
        ("changed", "edit.dat"),
        ("moved", "sub/moved.bin"),
        ("only_a", "left.txt"),
        ("only_b", "right.txt"),
        ("same", "same.bin"),
    ];
    assert_eq!(
        got,
        want.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect::<Vec<_>>()
    );
    let changed = c
        .rows
        .iter()
        .find(|r| r.a.as_deref() == Some("changed.txt"))
        .unwrap();
    assert_eq!((changed.size, changed.size_b), (1_000, Some(1_200)));
    assert!(changed.mtime_a.is_some() && changed.mtime_b.is_some());
}

#[test]
fn where_the_copies_of_a_folder_are() {
    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, d: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    };
    // `photos/2024` is copied whole in `backup/2024`, half in `old`, and
    // one of its files twice in itself.
    w("photos/2024/a.nef", &data(1, 9_000));
    w("photos/2024/b.nef", &data(2, 8_000));
    w("photos/2024/sub/c.nef", &data(3, 7_000));
    w("photos/2024/sub/c-copy.nef", &data(3, 7_000));
    w("photos/2024/unique.nef", &data(4, 6_000));
    w("backup/2024/a.nef", &data(1, 9_000));
    w("backup/2024/b.nef", &data(2, 8_000));
    w("backup/2024/sub/c.nef", &data(3, 7_000));
    w("old/a.nef", &data(1, 9_000));
    let idx = index_of(&root, &tmp.path().join("i.db"));
    let dir = |name: &str| {
        report::search(&idx, "2024", 10)
            .unwrap()
            .into_iter()
            .find(|h| h.is_dir && slashes(&h.path).ends_with(name))
            .unwrap()
            .entry_id
    };
    let e = report::elsewhere(&idx, dir("photos/2024"), 10)
        .unwrap()
        .unwrap();
    assert_eq!(e.dup_files, 4);
    assert_eq!(e.dup_bytes, 9_000 + 8_000 + 7_000 * 2);
    assert_eq!(e.inside_bytes, 7_000 * 2);
    let places: Vec<(String, u64, u64)> = e
        .places
        .iter()
        .map(|p| (tail(&p.path, &root), p.files, p.bytes))
        .collect();
    assert_eq!(
        places,
        vec![
            ("backup/2024".to_string(), 4, 9_000 + 8_000 + 7_000 * 2),
            ("old".to_string(), 1, 9_000),
        ]
    );
    assert_eq!(e.more, 0);
}

/// The analysis only writes what changed: the result must be what a first
/// analysis would give.
#[test]
fn updating_gives_what_starting_over_does() {
    let tmp = scratch();
    let root = tmp.path().join("root");
    let mut seed = 7u32;
    let mut rnd = move |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) % n
    };
    let path = |i: u32| root.join(format!("d{}/e{}/f{i}.bin", i % 4, i % 3));
    let write = |i: u32, content: u32| {
        fs::create_dir_all(path(i).parent().unwrap()).unwrap();
        fs::write(path(i), data(content as u8 + 1, 5_000 + content as usize)).unwrap();
    };
    for i in 0..60 {
        write(i, rnd(12));
    }
    let mut idx = index_of(&root, &tmp.path().join("index.db"));
    fn state(idx: &Index) -> Vec<String> {
        let mut out = Vec::new();
        for sql in [
            "SELECT entry_id || hex(strict_h) || hex(content_h) || ':' || total_bytes || ':' || file_count
                    || ':' || dup_bytes || ':' || linked_bytes FROM dir_digests ORDER BY entry_id",
            "SELECT hex(full_h) || ':' || size || ':' || phys || ':' || reclaim FROM dup_groups ORDER BY full_h",
        ] {
            let mut stmt = idx.connection().prepare(sql).unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
            out.extend(rows.map(Result::unwrap));
        }
        out
    }
    for round in 0..6 {
        for _ in 0..8 {
            let i = rnd(60);
            match rnd(3) {
                0 => {
                    let _ = fs::remove_file(path(i));
                }
                1 => write(i, 20 + round),
                _ => write(i, rnd(12)),
            }
        }
        if round == 3 {
            fs::remove_dir_all(root.join("d1")).unwrap();
        }
        #[cfg(unix)]
        if round == 4 {
            write(50, 3);
            let link = root.join("d0/linked.bin");
            fs::hard_link(path(50), link).unwrap();
        }
        scan::scan(
            &mut idx,
            &root,
            &ScanOptions::default(),
            &ScanProgress::default(),
        )
        .unwrap();
        dupes::hash_candidates(&mut idx, &HashOptions::default(), &HashProgress::default())
            .unwrap();
        twins::analyze(&mut idx).unwrap();
        let updated = state(&idx);
        idx.connection()
            .execute_batch("DELETE FROM dir_digests; DELETE FROM dup_groups;")
            .unwrap();
        twins::analyze(&mut idx).unwrap();
        assert_eq!(updated, state(&idx), "round {round}");
        // And what SQL says of the duplicates.
        let (n, reclaim): (i64, i64) = idx
            .connection()
            .query_row(
                "SELECT count(*), coalesce(sum(size * (phys - 1)), 0) FROM (
                   SELECT max(size) AS size, count(DISTINCT volume_id || ':' || coalesce(dev, '')
                          || ':' || coalesce(inode, -id)) AS phys
                   FROM entries WHERE kind = 0 AND full_h IS NOT NULL AND ignored = 0 GROUP BY full_h)
                 WHERE phys > 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let got: (i64, i64) = idx
            .connection()
            .query_row(
                "SELECT count(*), coalesce(sum(reclaim), 0) FROM dup_groups",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(got, (n, reclaim));
        assert!(n > 0);
    }
}
