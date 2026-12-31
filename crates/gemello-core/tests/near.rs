//! Folders nearly the same: found, completed, then one of them goes.

use std::fs;
use std::path::PathBuf;

use gemello_core::Index;
use gemello_core::actions::{self, JobProgress};
use gemello_core::cart::{self, Addition};
use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::near::{self, Near, NearKind};
use gemello_core::ops::{self, Progress};
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::{triage, twins};

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    idx: Index,
}

fn data(seed: u32) -> Vec<u8> {
    (0..2000u32)
        .flat_map(|i| (i * 7 + seed * 1_000_003).to_le_bytes())
        .collect()
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::Builder::new()
            .prefix("gemello")
            .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
            .unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap().join("root");
        fs::create_dir_all(&root).unwrap();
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
    fn refresh(&mut self) {
        let (o, p) = (ScanOptions::default(), ScanProgress::default());
        scan::scan(&mut self.idx, &self.root, &o, &p).unwrap();
        let (o, p) = (HashOptions::default(), HashProgress::default());
        dupes::hash_candidates(&mut self.idx, &o, &p).unwrap();
        twins::analyze(&mut self.idx).unwrap();
    }
    fn near(&self) -> Vec<Near> {
        near::find_near(&self.idx, 1).unwrap()
    }
    fn id(&self, rel: &str) -> i64 {
        let mut id: i64 = self
            .idx
            .connection()
            .query_row(
                "SELECT id FROM entries WHERE name = CAST('root' AS BLOB)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        for part in rel.split('/') {
            id = self
                .idx
                .connection()
                .query_row(
                    "SELECT id FROM entries WHERE parent_id = ?1 AND name = CAST(?2 AS BLOB)",
                    rusqlite::params![id, part],
                    |r| r.get(0),
                )
                .unwrap();
        }
        id
    }
    fn run(&mut self) -> ops::Op {
        let p = Progress::default();
        let id = ops::run_next(&mut self.idx, None, &p, &|f| f())
            .unwrap()
            .unwrap();
        let all = ops::list(&self.idx, 50).unwrap();
        all.into_iter().find(|o| o.id == id).unwrap()
    }
    fn exists(&self, rel: &str) -> bool {
        self.root.join(rel).exists()
    }
}

/// The last parts of the paths of a pair.
fn names(n: &Near) -> (String, String) {
    let last = |p: &str| p.rsplit(['/', '\\']).next().unwrap().to_string();
    (last(&n.a.path), last(&n.b.path))
}

#[test]
fn two_versions_of_a_folder() {
    let mut f = Fixture::new();
    for i in 0..20 {
        let d = data(i);
        // Another layout on the second side.
        f.write(&format!("disk/Photos 2019/{i}.jpg"), &d);
        f.write(&format!("old/backup/Photos/{}/{i}.jpg", i % 3), &d);
    }
    f.write("disk/Photos 2019/sub/new/only here.jpg", &data(100));
    f.write("disk/Photos 2019/0/0.jpg", &data(101));
    f.write("old/backup/Photos/only there.jpg", &data(102));
    f.write("old/other.txt", &data(103));
    f.write("disk/Photos 2019/Thumbs.db", b"junk");
    f.write("disk/Photos 2019/empty", b"");
    f.refresh();

    let l = f.near();
    assert_eq!(l.len(), 1, "{l:#?}");
    let n = l[0].clone();
    assert_eq!(n.kind, NearKind::Alike);
    let (mut here, mut there) = ((n.only_a, n.only_a_bytes), (n.only_b, n.only_b_bytes));
    if names(&n).0 == "Photos" {
        std::mem::swap(&mut here, &mut there);
    }
    assert_eq!(n.common_files, 20);
    assert_eq!((here, there), ((2, 16_000), (1, 8_000)));

    // The second is completed: a name taken gets a number.
    let (from, into) = (f.id("disk/Photos 2019"), f.id("old/backup/Photos"));
    near::complete(&f.idx, from, into).unwrap();
    let op = f.run();
    assert_eq!((op.status.as_str(), op.count), ("done", Some(2)), "{op:?}");
    assert!(op.message.is_none(), "{op:?}");
    assert!(f.exists("old/backup/Photos/sub/new/only here.jpg"));
    let taken = f.root.join("old/backup/Photos/0/0 (2).jpg");
    assert_eq!(fs::read(taken).unwrap(), data(101));
    let kept = f.root.join("old/backup/Photos/0/0.jpg");
    assert_eq!(fs::read(kept).unwrap(), data(0));
    assert!(near::complete(&f.idx, from, into).is_err(), "nothing more");

    // Undone: the copies go, and the folders made for them.
    let undo = ops::undo(&f.idx, op.id).unwrap();
    let u = f.run();
    assert_eq!((u.id, u.status.as_str()), (undo, "done"), "{u:?}");
    assert!(!f.exists("old/backup/Photos/sub"));
    assert!(!f.exists("old/backup/Photos/0/0 (2).jpg"));
    assert!(f.exists("old/backup/Photos/0/0.jpg"));

    // Again; then the first can go at once, checked file by file.
    near::complete(&f.idx, from, into).unwrap();
    assert_eq!(f.run().status, "done");
    let added = cart::add(
        &f.idx,
        &Addition::Included {
            dir: from,
            container: into,
        },
    )
    .unwrap();
    assert!(added.added, "{added:?}");
    let plan = cart::view(&f.idx).unwrap().plan.unwrap().id;
    let done = actions::execute(&mut f.idx, plan, &JobProgress::default()).unwrap();
    assert_eq!((done.done, done.failed), (1, 0), "{done:?}");
    assert!(!f.exists("disk/Photos 2019"));
}

#[test]
fn a_folder_mostly_in_a_bigger_one() {
    let mut f = Fixture::new();
    for i in 0..60 {
        f.write(&format!("library/{}/{i}.jpg", i % 5), &data(i));
    }
    for i in 0..9 {
        f.write(&format!("camera/DCIM/IMG_{i}.jpg"), &data(i));
    }
    f.write("camera/DCIM/IMG_new.jpg", &data(900));
    // Exact twins, and folders with little in common, are not for here.
    for i in 200..205 {
        f.write(&format!("twin1/{i}"), &data(i));
        f.write(&format!("x/twin2/{i}"), &data(i));
        f.write(&format!("little1/{i}"), &data(i + 100));
    }
    f.write("little2/300", &data(300));
    for i in 0..4 {
        f.write(&format!("little2/u{i}"), &data(400 + i));
    }
    f.refresh();
    let l = f.near();
    assert_eq!(l.len(), 1, "{l:#?}");
    let n = &l[0];
    assert_eq!(n.kind, NearKind::Inside);
    assert_eq!(names(n), ("DCIM".into(), "library".into()));
    assert_eq!((n.common_files, n.only_a, n.only_b), (9, 1, 51));

    let key = n.key.clone();
    triage::dismiss(&f.idx, &key).unwrap();
    assert!(f.near().is_empty());
    triage::undismiss(&f.idx, &key).unwrap();

    // One inside the other: refused.
    let (dcim, camera) = (f.id("camera/DCIM"), f.id("camera"));
    assert!(near::complete(&f.idx, dcim, camera).is_err());
}
