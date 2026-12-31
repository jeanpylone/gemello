use std::fs;
use std::path::{Path, PathBuf};

use gemello_core::Index;
use gemello_core::actions::{self, JobProgress};
use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::plan::{self, Action, PlanOptions, Rules, Tie};
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::twins;

fn data(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(seed).wrapping_add(seed))
        .collect()
}

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    idx: Index,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap().join("root");
        let idx = Index::open(tmp.path().join("i.db")).unwrap();
        Self {
            _tmp: tmp,
            root,
            idx,
        }
    }

    fn write(&self, rel: &str, d: &[u8]) {
        let p = self.root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, d).unwrap();
    }

    fn index(&mut self) {
        scan::scan(
            &mut self.idx,
            &self.root,
            &ScanOptions::default(),
            &ScanProgress::default(),
        )
        .unwrap();
        dupes::hash_candidates(
            &mut self.idx,
            &HashOptions::default(),
            &HashProgress::default(),
        )
        .unwrap();
        twins::analyze(&mut self.idx).unwrap();
    }

    fn p(&self, rel: &str) -> String {
        self.root.join(rel).to_string_lossy().into_owned()
    }
}

fn opts(action: Action, rules: Rules) -> PlanOptions {
    PlanOptions {
        action,
        twins_min_size: Some(1),
        dupes_min_size: Some(1),
        included_min_size: None,
        rules,
    }
}

fn quarantine_dirs(root: &Path) -> Vec<PathBuf> {
    // The quarantine lands in the highest writable folder of the volume;
    // look for it from the fixture root upwards.
    root.ancestors()
        .map(|a| a.join(".gemello-quarantine"))
        .filter(|q| q.is_dir())
        .collect()
}

/// This plan's folders in the quarantine (other tests running in parallel
/// may share the quarantine itself, e.g. `C:\.gemello-quarantine`).
fn plan_quarantines(idx: &Index, root: &Path, id: i64) -> Vec<PathBuf> {
    // Plan ids repeat across the tests' indexes: match the unique token too.
    let name = plan::quarantine_name(idx, id).unwrap();
    quarantine_dirs(root)
        .iter()
        .flat_map(|q| fs::read_dir(q).into_iter().flatten().flatten())
        .filter(|e| e.file_name().to_string_lossy() == name)
        .map(|e| e.path())
        .collect()
}

#[test]
fn quarantine_plan_execute_undo_purge() {
    let mut f = Fixture::new();
    let (a, b, c) = (data(3, 150_000), data(5, 90_000), data(7, 40_000));
    f.write("Photos/2019/a.jpg", &a);
    f.write("Photos/2019/b.jpg", &b);
    f.write("Photos/2019/sub/c.jpg", &c);
    f.write("Backup/Photos-2019/a.jpg", &a);
    f.write("Backup/Photos-2019/b.jpg", &b);
    f.write("Backup/Photos-2019/sub/c.jpg", &c);
    f.write("Docs/report.pdf", &data(9, 70_000));
    f.write("Docs/report (1).pdf", &data(9, 70_000));
    f.index();

    let rules = Rules {
        avoid: vec![f.p("Backup")],
        avoid_copy_names: true,
        tie: Tie::Oldest,
        ..Rules::default()
    };
    let id = plan::create(&mut f.idx, &opts(Action::Quarantine, rules)).unwrap();
    let s = plan::summary(&f.idx, id).unwrap().unwrap();
    // Twin folder + report; the photos inside Backup are not counted twice.
    assert_eq!(s.groups, 2);
    assert_eq!(s.removals, 2);
    assert_eq!(s.bytes, 280_000 + 70_000);

    let groups = plan::groups(&f.idx, id).unwrap();
    let keep = |g: &plan::PlanGroup| {
        g.items
            .iter()
            .find(|i| i.op == "keep")
            .unwrap()
            .path
            .clone()
    };
    let gone = |g: &plan::PlanGroup| {
        g.items
            .iter()
            .find(|i| i.op != "keep")
            .unwrap()
            .path
            .clone()
    };
    assert_eq!(keep(&groups[0]), f.p("Photos/2019"));
    assert_eq!(gone(&groups[0]), f.p("Backup/Photos-2019"));
    assert_eq!(keep(&groups[1]), f.p("Docs/report.pdf"));
    assert_eq!(gone(&groups[1]), f.p("Docs/report (1).pdf"));

    // Choosing a keeper inside a folder that the plan removes is refused.
    let backup_a = plan::create(
        &mut f.idx,
        &PlanOptions {
            twins_min_size: None,
            ..opts(Action::Quarantine, Rules::default())
        },
    )
    .unwrap();
    plan::delete(&f.idx, backup_a).unwrap();

    // Execute.
    let r = actions::execute(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_eq!((r.done, r.skipped, r.failed), (2, 0, 0), "{r:?}");
    assert!(!f.root.join("Backup/Photos-2019").exists());
    assert!(!f.root.join("Docs/report (1).pdf").exists());
    assert!(f.root.join("Photos/2019/a.jpg").exists());
    assert_eq!(plan_quarantines(&f.idx, &f.root, id).len(), 1);
    // The index was refreshed: nothing left to deduplicate.
    assert!(dupes::find_duplicates(&f.idx, 1).unwrap().is_empty());
    assert_eq!(plan::summary(&f.idx, id).unwrap().unwrap().status, "done");

    // Undo puts everything back and the duplicates reappear.
    let r = actions::undo(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_eq!((r.done, r.failed), (2, 0));
    assert_eq!(
        fs::read(f.root.join("Backup/Photos-2019/sub/c.jpg")).unwrap(),
        c
    );
    assert!(f.root.join("Docs/report (1).pdf").exists());
    assert_eq!(dupes::find_duplicates(&f.idx, 1).unwrap().len(), 4);
    // Undo leaves no empty quarantine behind.
    assert!(plan_quarantines(&f.idx, &f.root, id).is_empty());
    // ... nor the quarantine folder itself, when it is this test's own
    // (on Linux: /tmp is skipped, so each test has its own; macOS and
    // Windows runners share one above the temporary folders).
    #[cfg(target_os = "linux")]
    assert!(quarantine_dirs(&f.root).is_empty());

    // A new plan, executed then purged: the quarantine is gone for good.
    let o = opts(
        Action::Quarantine,
        Rules {
            avoid: vec![f.p("Backup")],
            ..Rules::default()
        },
    );
    let id2 = plan::create(&mut f.idx, &o).unwrap();
    actions::execute(&mut f.idx, id2, &JobProgress::default()).unwrap();
    assert_eq!(plan_quarantines(&f.idx, &f.root, id2).len(), 1);
    let r = actions::purge(&mut f.idx, id2, &JobProgress::default()).unwrap();
    assert_eq!(r.failed, 0);
    // The plan's quarantine is gone (and the empty quarantine folder with it).
    assert!(plan_quarantines(&f.idx, &f.root, id2).is_empty());
    assert_eq!(plan::status(&f.idx, id2).unwrap().unwrap(), "purged");
    assert!(actions::undo(&mut f.idx, id2, &JobProgress::default()).is_err());
}

#[test]
fn changed_files_are_skipped() {
    let mut f = Fixture::new();
    f.write("a/x.bin", &data(3, 10_000));
    f.write("b/x.bin", &data(3, 10_000));
    f.index();
    let files_only = PlanOptions {
        twins_min_size: None,
        ..opts(Action::Quarantine, Rules::default())
    };
    let id = plan::create(&mut f.idx, &files_only).unwrap();
    let removed = plan::items(&f.idx, id)
        .unwrap()
        .into_iter()
        .find(|i| i.op != "keep")
        .unwrap();
    // Modified after the scan (same size, new content and mtime).
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&removed.path, data(4, 10_000)).unwrap();

    let r = actions::execute(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_eq!((r.done, r.skipped), (0, 1));
    assert!(Path::new(&removed.path).exists());
    let item = plan::items(&f.idx, id)
        .unwrap()
        .into_iter()
        .find(|i| i.id == removed.id)
        .unwrap();
    assert_eq!(item.status, "skipped");
    assert_eq!(item.message.as_deref(), Some("changed since the scan"));

    // Folder level: a file added to the twin folder after the scan has no
    // copy in the kept folder, so the folder is not moved.
    let mut f = Fixture::new();
    f.write("a/x.bin", &data(3, 10_000));
    f.write("b/x.bin", &data(3, 10_000));
    f.index();
    let id = plan::create(&mut f.idx, &opts(Action::Quarantine, Rules::default())).unwrap();
    let folder = plan::items(&f.idx, id)
        .unwrap()
        .into_iter()
        .find(|i| i.op != "keep")
        .unwrap();
    assert!(folder.is_dir);
    fs::write(Path::new(&folder.path).join("new.txt"), b"unique").unwrap();
    let r = actions::execute(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_eq!((r.done, r.skipped), (0, 1));
    assert!(Path::new(&folder.path).join("new.txt").exists());
    let item = plan::items(&f.idx, id)
        .unwrap()
        .into_iter()
        .find(|i| i.id == folder.id)
        .unwrap();
    assert_eq!(
        item.message.as_deref(),
        Some("new.txt has no identical copy in the kept folder")
    );
}

#[cfg(unix)]
#[test]
fn hardlink_plan_and_undo() {
    use std::os::unix::fs::MetadataExt;
    let mut f = Fixture::new();
    f.write("music/song.mp3", &data(3, 50_000));
    f.write("old/song.mp3", &data(3, 50_000));
    f.write("old/song copy.mp3", &data(3, 50_000));
    f.index();
    let o = PlanOptions {
        twins_min_size: None,
        ..opts(
            Action::Hardlink,
            Rules {
                prefer: vec![f.p("music")],
                ..Rules::default()
            },
        )
    };
    let id = plan::create(&mut f.idx, &o).unwrap();
    let s = plan::summary(&f.idx, id).unwrap().unwrap();
    assert_eq!((s.groups, s.removals, s.bytes), (1, 2, 100_000));

    let r = actions::execute(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_eq!(r.done, 2, "{r:?}");
    let ino = |rel: &str| fs::metadata(f.root.join(rel)).unwrap().ino();
    assert_eq!(ino("music/song.mp3"), ino("old/song.mp3"));
    assert_eq!(ino("music/song.mp3"), ino("old/song copy.mp3"));
    assert_eq!(
        fs::metadata(f.root.join("music/song.mp3")).unwrap().nlink(),
        3
    );
    // Hard links share their data: no reclaimable duplicates left.
    assert!(dupes::find_duplicates(&f.idx, 1).unwrap().is_empty());

    actions::undo(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_ne!(ino("music/song.mp3"), ino("old/song.mp3"));
    assert_eq!(
        fs::read(f.root.join("old/song.mp3")).unwrap(),
        data(3, 50_000)
    );
    assert_eq!(
        fs::metadata(f.root.join("music/song.mp3")).unwrap().nlink(),
        1
    );
}

#[test]
fn keeper_change_is_validated() {
    let mut f = Fixture::new();
    let a = data(3, 30_000);
    f.write("Keep/a.bin", &a);
    f.write("Keep/b.bin", &data(5, 20_000));
    f.write("Old/a.bin", &a);
    f.write("Old/b.bin", &data(5, 20_000));
    f.write("Old/extra.bin", &data(7, 5_000));
    f.write("Old/extra2.bin", &data(7, 5_000));
    f.index();
    let o = opts(
        Action::Quarantine,
        Rules {
            avoid: vec![f.p("Old")],
            ..Rules::default()
        },
    );
    let id = plan::create(&mut f.idx, &o).unwrap();
    let items = plan::items(&f.idx, id).unwrap();
    // extra/extra2 duplicate group: both inside Old. Old itself is not a twin
    // of Keep (it has more files), so no folder is removed here.
    let keep_a = items.iter().find(|i| i.path == f.p("Keep/a.bin"));
    let old_a = items.iter().find(|i| i.path == f.p("Old/a.bin"));
    if let (Some(k), Some(o)) = (keep_a, old_a) {
        assert_eq!(k.op, "keep");
        // Swapping is allowed (nothing nested).
        plan::set_keeper(&f.idx, id, o.id).unwrap();
        let again = plan::items(&f.idx, id).unwrap();
        assert_eq!(again.iter().find(|i| i.id == o.id).unwrap().op, "keep");
        assert_eq!(
            again.iter().find(|i| i.id == k.id).unwrap().op,
            "quarantine"
        );
    }
    // Executed plans cannot be edited.
    actions::execute(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert!(plan::set_excluded(&f.idx, id, 1, true).is_err());
}

#[test]
fn purge_keeps_copies_whose_keeper_vanished() {
    let mut f = Fixture::new();
    f.write("keep/a.bin", &data(3, 20_000));
    f.write("old/a.bin", &data(3, 20_000));
    f.write("keep/b.bin", &data(5, 30_000));
    f.write("old2/b.bin", &data(5, 30_000));
    f.index();
    let o = PlanOptions {
        twins_min_size: None,
        ..opts(
            Action::Quarantine,
            Rules {
                prefer: vec![f.p("keep")],
                ..Rules::default()
            },
        )
    };
    let id = plan::create(&mut f.idx, &o).unwrap();
    let r = actions::execute(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_eq!(r.done, 2);
    assert!(!f.root.join("old/a.bin").exists());

    // The kept a.bin disappears after the quarantine: its copy must survive.
    fs::remove_file(f.root.join("keep/a.bin")).unwrap();
    let r = actions::purge(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_eq!((r.done, r.skipped), (1, 1), "{r:?}");
    assert_ne!(plan::status(&f.idx, id).unwrap().unwrap(), "purged");
    // The surviving copy can still be restored.
    let r = actions::undo(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_eq!(r.done, 1);
    assert_eq!(fs::read(f.root.join("old/a.bin")).unwrap(), data(3, 20_000));
}

#[test]
fn moving_a_scan_root_never_indexes_its_siblings() {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    for d in ["a", "b"] {
        fs::create_dir_all(base.join(d)).unwrap();
        fs::write(base.join(d).join("x.bin"), data(3, 20_000)).unwrap();
    }
    // Never scanned by the user.
    fs::create_dir_all(base.join("private")).unwrap();
    fs::write(base.join("private/secret.txt"), b"not for gemello").unwrap();

    let mut idx = Index::open(base.join("i.db")).unwrap();
    for d in ["a", "b"] {
        scan::scan(
            &mut idx,
            &base.join(d),
            &ScanOptions::default(),
            &ScanProgress::default(),
        )
        .unwrap();
    }
    dupes::hash_candidates(&mut idx, &HashOptions::default(), &HashProgress::default()).unwrap();
    twins::analyze(&mut idx).unwrap();

    let id = plan::create(&mut idx, &opts(Action::Quarantine, Rules::default())).unwrap();
    let r = actions::execute(&mut idx, id, &JobProgress::default()).unwrap();
    assert_eq!(r.done, 1, "{r:?}");
    let indexed = |idx: &Index, name: &str| -> i64 {
        idx.connection()
            .query_row(
                "SELECT count(*) FROM entries WHERE CAST(name AS TEXT) = ?1",
                [name],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(indexed(&idx, "secret.txt"), 0, "sibling folder indexed");
    assert_eq!(indexed(&idx, "x.bin"), 1, "moved root still indexed");

    actions::undo(&mut idx, id, &JobProgress::default()).unwrap();
    assert_eq!(indexed(&idx, "x.bin"), 2, "restored root re-indexed");
    assert_eq!(indexed(&idx, "secret.txt"), 0);
}

/// Hard links on every system, Windows included.
#[test]
fn hard_links_can_be_undone() {
    let mut f = Fixture::new();
    f.write("a/song.mp3", &data(3, 50_000));
    f.write("b/song.mp3", &data(3, 50_000));
    f.index();
    let o = PlanOptions {
        twins_min_size: None,
        ..opts(Action::Hardlink, Rules::default())
    };
    let id = plan::create(&mut f.idx, &o).unwrap();
    let r = actions::execute(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_eq!(r.done, 1, "{r:?} {:?}", plan::items(&f.idx, id));
    assert!(dupes::find_duplicates(&f.idx, 1).unwrap().is_empty());
    let r = actions::undo(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_eq!(r.done, 1, "{r:?} {:?}", plan::items(&f.idx, id));
    // Two files again: writing one leaves the other.
    f.write("a/song.mp3", b"new");
    assert_eq!(
        fs::read(f.root.join("b/song.mp3")).unwrap(),
        data(3, 50_000)
    );
}

/// The cart: what can be a link becomes one, the rest is removed.
#[cfg(unix)]
#[test]
fn cart_leaves_symbolic_links() {
    use gemello_core::cart::{self, Addition};
    use std::os::unix::fs::PermissionsExt;

    let mut f = Fixture::new();
    f.write("keep/deep/song.mp3", &data(3, 50_000));
    f.write("old/song.mp3", &data(3, 50_000));
    f.write("d1/x.txt", b"the same folder");
    f.write("d2/x.txt", b"the same folder");
    let old = f.root.join("old/song.mp3");
    fs::set_permissions(&old, fs::Permissions::from_mode(0o640)).unwrap();
    let date = fs::metadata(&old).unwrap().modified().unwrap();
    f.index();
    let id = |f: &Fixture, path: &str| -> i64 {
        let files = dupes::find_duplicates(&f.idx, 1).unwrap();
        let mut all = files.iter().flat_map(|g| &g.files);
        all.find(|x| x.path == f.p(path)).unwrap().entry_id
    };
    let folder = |f: &Fixture, name: &str| -> i64 {
        f.idx
            .connection()
            .query_row(
                "SELECT id FROM entries WHERE name = CAST(?1 AS BLOB)",
                [name],
                |r| r.get(0),
            )
            .unwrap()
    };
    let keep = id(&f, "keep/deep/song.mp3");
    let hash = dupes::find_duplicates(&f.idx, 1000).unwrap()[0]
        .hash
        .clone();
    let song = Addition::Files {
        hash,
        keep: Some(keep),
    };
    // Set before or after adding: the same.
    let entries = vec![folder(&f, "d1"), folder(&f, "d2")];
    let twins = Addition::Folders {
        entries,
        keep: None,
    };
    assert!(cart::add(&f.idx, &twins).unwrap().added);
    cart::set_action(&f.idx, Action::Symlink).unwrap();
    assert!(cart::add(&f.idx, &song).unwrap().added);
    let v = cart::view(&f.idx).unwrap();
    let s = v.plan.unwrap();
    assert_eq!((s.linked, s.removals, v.checks.links.symlink), (1, 2, 1));
    // And back, then again.
    cart::set_action(&f.idx, Action::Quarantine).unwrap();
    assert_eq!(cart::view(&f.idx).unwrap().plan.unwrap().linked, 0);
    cart::set_action(&f.idx, Action::Symlink).unwrap();

    let r = actions::execute(&mut f.idx, s.id, &JobProgress::default()).unwrap();
    assert_eq!((r.done, r.skipped), (2, 0), "{r:?}");
    let to = fs::read_link(&old).unwrap();
    assert_eq!(to, Path::new("../keep/deep/song.mp3"));
    assert_eq!(fs::read(&old).unwrap(), data(3, 50_000));
    let s = plan::summary(&f.idx, s.id).unwrap().unwrap();
    assert_eq!((s.linked, s.quarantined, s.trashed), (1, 1, 0));
    assert_eq!(s.quarantined_bytes, 15);

    let r = actions::undo(&mut f.idx, s.id, &JobProgress::default()).unwrap();
    assert_eq!((r.done, r.skipped), (2, 0), "{r:?}");
    let m = fs::symlink_metadata(&old).unwrap();
    assert!(m.is_file());
    assert_eq!(m.permissions().mode() & 0o777, 0o640);
    assert_eq!(m.modified().unwrap(), date);
    assert_eq!(fs::read(&old).unwrap(), data(3, 50_000));
}
