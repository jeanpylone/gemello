//! Files and folders that change place keep what is known of them, and hard
//! links are counted once.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gemello_core::Index;
use gemello_core::actions::{self, JobProgress};
use gemello_core::browse;
use gemello_core::cart::{self, Addition};
use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::moves::Moves;
use gemello_core::scan::{self, ScanOptions, ScanProgress, ScanStats};
use gemello_core::{plan, twins};

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    idx: Index,
    moves: Arc<Moves>,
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
            moves: Arc::default(),
        }
    }
    fn write(&self, rel: &str, data: &[u8]) {
        let p = self.root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, data).unwrap();
    }
    fn mv(&self, a: &str, b: &str) {
        fs::rename(self.root.join(a), self.root.join(b)).unwrap();
    }
    fn scan(&mut self, dir: &str, shallow: bool) -> ScanStats {
        let opts = ScanOptions {
            shallow,
            moves: self.moves.clone(),
            ..ScanOptions::default()
        };
        let dir = self.root.join(dir);
        scan::scan(&mut self.idx, &dir, &opts, &ScanProgress::default())
            .unwrap()
            .stats
    }
    /// Fingerprints what has to be; how many files were read.
    fn hash(&mut self) -> u64 {
        let r = dupes::hash_candidates(
            &mut self.idx,
            &HashOptions::default(),
            &HashProgress::default(),
        )
        .unwrap();
        twins::analyze(&mut self.idx).unwrap();
        r.partial_hashed + r.full_hashed
    }
    fn id(&self, name: &str) -> i64 {
        self.one(&format!(
            "SELECT id FROM entries WHERE name = CAST('{name}' AS BLOB)"
        ))
    }
    fn one(&self, sql: &str) -> i64 {
        self.idx
            .connection()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }
    fn exec(&self, sql: &str) {
        self.idx.connection().execute_batch(sql).unwrap();
    }
    fn hashed(&self) -> i64 {
        self.one("SELECT count(*) FROM entries WHERE kind = 0 AND full_h IS NOT NULL")
    }
    fn details(&self, name: &str) -> browse::Details {
        browse::details(&self.idx, self.id(name)).unwrap().unwrap()
    }
}

fn library() -> Fixture {
    let mut f = Fixture::new();
    for d in ["a/album/sub", "b"] {
        for n in 0..5u8 {
            f.write(&format!("{d}/{n}.jpg"), &vec![n + 1; 5000]);
        }
    }
    f.write("a/x.txt", b"xx");
    f.write("b/y.txt", b"y");
    f.scan("", false);
    assert!(f.hash() > 0);
    assert_eq!(f.hashed(), 10);
    f
}

#[test]
fn a_renamed_folder_is_not_read_again() {
    let mut f = library();
    let (album, photo) = (f.id("album"), f.id("sub"));
    f.exec(&format!(
        "INSERT INTO roles (entry_id, role, added) VALUES ({album}, 'archive', 1)"
    ));
    f.mv("a/album", "a/holidays");
    f.write("a/holidays/sub/new.txt", b"in the meantime");
    let s = f.scan("a", true);
    assert_eq!((s.added, s.changed, s.removed), (1, 1, 0));
    assert_eq!((f.id("holidays"), f.id("sub")), (album, photo));
    assert_eq!(f.one("SELECT count(*) FROM roles"), 1);
    assert_eq!(f.hashed(), 10);
    assert_eq!(f.hash(), 0);
}

#[test]
fn a_folder_moved_elsewhere_is_not_read_again() {
    // The folder it left is listed first, then last, then both in one scan.
    for order in [vec!["a", "b"], vec!["b", "a"], vec![""]] {
        let mut f = library();
        let album = f.id("album");
        f.exec(&format!(
            "INSERT INTO roles (entry_id, role, added) VALUES ({album}, 'archive', 1);
             INSERT INTO dir_tags (entry_id, tag_id, added) VALUES ({album}, 1, 1);
             INSERT INTO phashes SELECT id, size, mtime, 42, 8, 8 FROM entries WHERE kind = 0;
             INSERT OR REPLACE INTO meta (entry_id, mtime, kind, camera)
               SELECT id, mtime, 1, 'Canon' FROM entries WHERE kind = 0;"
        ));
        f.mv("a/album", "b/album");
        f.mv("a/x.txt", "b/x.txt");
        for d in &order {
            f.scan(d, order.len() > 1);
        }
        assert_eq!(f.hashed(), 10, "{order:?}");
        assert_eq!(f.hash(), 0, "{order:?}");
        let album = f.id("album");
        for t in ["roles", "dir_tags"] {
            assert_eq!(
                f.one(&format!(
                    "SELECT count(*) FROM {t} WHERE entry_id = {album}"
                )),
                1,
                "{t} {order:?}"
            );
        }
        for t in ["phashes", "meta"] {
            assert!(
                f.one(&format!("SELECT count(*) FROM {t}")) >= 10,
                "{t} {order:?}"
            );
        }
        let canon = "SELECT count(*) FROM meta WHERE camera = 'Canon' AND lat IS NULL";
        assert!(f.one(canon) >= 10, "{order:?}");
    }
}

#[test]
fn names_exchanged_and_files_replaced() {
    let mut f = library();
    let of = |f: &Fixture, n: &str| {
        f.one(&format!(
            "SELECT unicode(hex(full_h)) * 256 + unicode(substr(hex(full_h), 2)) FROM entries
             WHERE name = CAST('{n}' AS BLOB) AND parent_id = {}",
            f.id("b")
        ))
    };
    let (zero, one) = (of(&f, "0.jpg"), of(&f, "1.jpg"));
    f.mv("b/0.jpg", "b/t");
    f.mv("b/1.jpg", "b/0.jpg");
    f.mv("b/t", "b/1.jpg");
    f.scan("b", true);
    assert_eq!((of(&f, "0.jpg"), of(&f, "1.jpg")), (one, zero));
    assert_eq!(f.hash(), 0);

    // Renamed, then written to: another content.
    f.mv("b/2.jpg", "b/2 bis.jpg");
    std::thread::sleep(std::time::Duration::from_millis(30));
    f.write("b/2 bis.jpg", &[77; 5000]);
    f.scan("b", true);
    assert_eq!(
        f.one("SELECT full_h IS NULL AND partial_h IS NULL FROM entries WHERE name = CAST('2 bis.jpg' AS BLOB)"),
        1
    );
    // Another extension: what was read as a picture is read again.
    f.exec("INSERT INTO phashes SELECT id, size, mtime, 42, 8, 8 FROM entries WHERE kind = 0");
    f.mv("b/3.jpg", "b/3.txt");
    f.scan("b", true);
    let id = f.id("3.txt");
    assert_eq!(
        f.one(&format!(
            "SELECT count(*) FROM phashes WHERE entry_id = {id}"
        )),
        0
    );
    assert_eq!(f.hashed(), 9);
}

fn link(root: &Path, a: &str, b: &str) {
    let b = root.join(b);
    fs::create_dir_all(b.parent().unwrap()).unwrap();
    fs::hard_link(root.join(a), b).unwrap();
}

#[test]
fn hard_links_take_their_room_once() {
    let mut f = Fixture::new();
    // Three snapshots of one file, one of them alone in having another file.
    f.write("snaps/s1/deep/big", &[1; 100_000]);
    link(&f.root, "snaps/s1/deep/big", "snaps/s2/deep2/big");
    link(&f.root, "snaps/s1/deep/big", "snaps/s2/big again");
    f.write("snaps/s2/own", &[2; 10_000]);
    f.write("elsewhere/copy", &[1; 100_000]);
    f.scan("", false);
    f.hash();

    let d = f.details("snaps");
    assert_eq!(
        (d.size, d.apparent, d.freed, d.dup_bytes),
        (110_000, Some(310_000), None, Some(100_000))
    );
    let d = f.details("s2");
    assert_eq!(
        (d.size, d.apparent, d.freed, d.dup_bytes),
        (110_000, Some(210_000), Some(10_000), Some(100_000))
    );
    let d = f.details("s1");
    assert_eq!((d.size, d.apparent, d.freed), (100_000, None, Some(0)));
    let d = f.details("elsewhere");
    assert_eq!((d.size, d.apparent, d.freed), (100_000, None, None));

    // The copy is kept: the three links go, and free their data once.
    let hash: String = f
        .idx
        .connection()
        .query_row(
            "SELECT lower(hex(full_h)) FROM entries WHERE name = CAST('copy' AS BLOB)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let keep = |id| Addition::Files {
        hash: hash.clone(),
        keep: Some(id),
    };
    let added = cart::add(&f.idx, &keep(f.id("copy"))).unwrap();
    assert_eq!((added.remove.len(), added.bytes), (3, 100_000));
    let view = cart::view(&f.idx).unwrap();
    assert_eq!(view.checks.disks[0].bytes, 100_000);
    // Done for good, then undone: each link is checked, moved, put back.
    let id = view.plan.unwrap().id;
    let links = [
        "snaps/s1/deep/big",
        "snaps/s2/deep2/big",
        "snaps/s2/big again",
    ];
    let done = actions::execute(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_eq!((done.done, done.bytes), (3, 100_000));
    assert!(links.iter().all(|l| !f.root.join(l).exists()));
    let back = actions::undo(&mut f.idx, id, &JobProgress::default()).unwrap();
    assert_eq!(back.done, 3);
    assert!(links.iter().all(|l| f.root.join(l).exists()));
    f.scan("", false);
    f.hash();

    // One of the links is kept: only the copy goes.
    let added = cart::add(&f.idx, &keep(f.id("big again"))).unwrap();
    assert_eq!((added.remove.len(), added.bytes), (1, 100_000));
    cart::clear(&f.idx).unwrap();

    // A folder whose files are linked from outside frees only its own.
    let added = cart::add(&f.idx, &Addition::Purge { entry: f.id("s2") }).unwrap();
    assert_eq!((added.remove.len(), added.bytes), (1, 10_000));

    // A link outside the indexed folders: removing the others frees nothing.
    let out = f.root.parent().unwrap().join("outside");
    fs::hard_link(f.root.join("snaps/s1/deep/big"), out).unwrap();
    f.scan("", false);
    f.hash();
    cart::clear(&f.idx).unwrap();
    let added = cart::add(&f.idx, &keep(f.id("copy"))).unwrap();
    assert_eq!((added.remove.len(), added.bytes), (3, 0));
    assert_eq!(f.details("snaps").freed, Some(10_000));

    let id = plan::create(
        &mut f.idx,
        &plan::PlanOptions {
            action: plan::Action::Quarantine,
            twins_min_size: None,
            dupes_min_size: Some(1),
            included_min_size: None,
            rules: plan::Rules {
                prefer: vec![f.root.join("elsewhere").display().to_string()],
                ..plan::Rules::default()
            },
        },
    )
    .unwrap();
    let items = plan::items(&f.idx, id).unwrap();
    assert_eq!(items.len(), 4);
    assert!(items.iter().all(|i| i.op == "keep" || i.bytes == 0));
}
