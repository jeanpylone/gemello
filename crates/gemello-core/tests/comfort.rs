//! Many files renamed at once, plans as tables, the space used over time.

use std::fs;
use std::path::PathBuf;

use gemello_core::ops::{self, Progress};
use gemello_core::plan::{self, Action, PlanOptions, Rules};
use gemello_core::rename::{self, Order, Request};
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::{Index, dupes, twins, usage};

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    idx: Index,
}

fn fixture(files: &[(&str, &str)]) -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap().join("root");
    for (i, (rel, text)) in files.iter().enumerate() {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
        // One day apart, the last ones first: 2024-06-15 12:00 UTC and before.
        let t = 1_718_452_800 - 86_400 * i as u64;
        fs::File::options()
            .write(true)
            .open(&p)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(t))
            .unwrap();
    }
    let mut idx = Index::open(tmp.path().join("i.db")).unwrap();
    scan::scan(
        &mut idx,
        &root,
        &ScanOptions::default(),
        &ScanProgress::default(),
    )
    .unwrap();
    dupes::hash_candidates(&mut idx, &Default::default(), &Default::default()).unwrap();
    twins::analyze(&mut idx).unwrap();
    Fixture {
        _tmp: tmp,
        root,
        idx,
    }
}

impl Fixture {
    fn id(&self, name: &str) -> i64 {
        gemello_core::query::find(
            &self.idx,
            &format!("\"{name}\""),
            None,
            gemello_core::query::Order::Name,
            10,
        )
        .unwrap()
        .hits
        .iter()
        .find(|h| h.name == name)
        .unwrap()
        .entry_id
    }
    fn run(&mut self) {
        ops::run_next(&mut self.idx, None, &Progress::default(), &|f| f())
            .unwrap()
            .unwrap();
    }
    fn names(&self, dir: &str) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.root.join(dir))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }
    fn indexed(&self, dir: &str) -> Vec<String> {
        let id = self.id(dir);
        let o = gemello_core::browse::Options {
            limit: 100,
            ..Default::default()
        };
        let l = gemello_core::browse::list(&self.idx, id, &o)
            .unwrap()
            .unwrap();
        let mut v: Vec<String> = l.items.into_iter().map(|i| i.name).collect();
        v.sort();
        v
    }
}

#[test]
fn many_files_renamed_then_put_back() {
    let mut f = fixture(&[
        ("pics/IMG_10.jpg", "a"),
        ("pics/IMG_9.jpg", "b"),
        ("pics/IMG_9.cr2", "raw"),
        ("pics/notes.txt", "c"),
    ]);
    let before = f.names("pics");
    let r = Request {
        folder: Some(f.id("pics")),
        except: vec![f.id("notes.txt")],
        pattern: "Trip {n:3}".into(),
        start: 1,
        ..Default::default()
    };
    // Nothing moves when only looking; the RAW keeps its JPEG's name.
    let lines = rename::preview(&f.idx, &r).unwrap();
    let to: Vec<&str> = lines.iter().map(|l| l.to.as_str()).collect();
    assert_eq!(to, ["Trip 001.cr2", "Trip 001.jpg", "Trip 002.jpg"]);
    assert_eq!(f.names("pics"), before);

    let id = rename::queue(&f.idx, &r).unwrap();
    f.run();
    let after = ["Trip 001.cr2", "Trip 001.jpg", "Trip 002.jpg", "notes.txt"];
    assert_eq!(f.names("pics"), after);
    assert_eq!(f.indexed("pics"), after);
    let op = &ops::list(&f.idx, 1).unwrap()[0];
    assert_eq!(
        (op.status.as_str(), op.count, op.can_undo),
        ("done", Some(3), true)
    );
    assert_eq!(op.message, None);

    // Every number up by one: each name is free when it is taken.
    let r = Request {
        folder: Some(f.id("pics")),
        except: vec![f.id("notes.txt")],
        pattern: "Trip {n:3}".into(),
        start: 2,
        ..Default::default()
    };
    rename::queue(&f.idx, &r).unwrap();
    f.run();
    assert_eq!(
        f.names("pics"),
        ["Trip 002.cr2", "Trip 002.jpg", "Trip 003.jpg", "notes.txt"]
    );
    assert_eq!(fs::read(f.root.join("pics/Trip 002.jpg")).unwrap(), b"b");
    let last = ops::list(&f.idx, 1).unwrap()[0].id;
    for op in [last, id] {
        ops::undo(&f.idx, op).unwrap();
        f.run();
    }
    assert_eq!(f.names("pics"), before);
    assert_eq!(f.indexed("pics"), before);
    assert_eq!(fs::read(f.root.join("pics/IMG_10.jpg")).unwrap(), b"a");
}

#[test]
fn dates_order_and_names_in_use() {
    let mut f = fixture(&[("d/new.txt", "1"), ("d/old.txt", "2"), ("d/x.txt", "3")]);
    let ids = vec![f.id("new.txt"), f.id("old.txt")];
    let r = Request {
        entries: ids.clone(),
        pattern: "{n} {year}{month} {camera}".into(),
        start: 9,
        order: Order::Date,
        ..Default::default()
    };
    let l = rename::preview(&f.idx, &r).unwrap();
    // The oldest first, as many digits as the last needs, no trailing space.
    assert_eq!(l[0].from, "old.txt");
    assert_eq!(l[0].to, "09 202406.txt");
    assert_eq!(l[1].to, "10 202406.txt");

    // A name in use, whatever its case, is never taken.
    let r = Request {
        entries: ids,
        pattern: "X".into(),
        start: 1,
        ..Default::default()
    };
    rename::queue(&f.idx, &r).unwrap();
    // One is renamed by somebody else in the meantime.
    fs::remove_file(f.root.join("d/old.txt")).unwrap();
    f.run();
    assert_eq!(f.names("d"), ["X_2.txt", "x.txt"]);
    let op = &ops::list(&f.idx, 1).unwrap()[0];
    assert_eq!(op.status, "done");
    assert!(
        op.message
            .as_ref()
            .unwrap()
            .starts_with("1 of 2 not renamed"),
        "{op:?}"
    );
    let same = Request {
        folder: Some(f.id("d")),
        ..Default::default()
    };
    assert!(rename::queue(&f.idx, &same).is_err(), "no name changes");
    for bad in ["a/b", "{what}", "{n"] {
        let r = Request {
            pattern: bad.into(),
            ..same.clone()
        };
        assert!(rename::queue(&f.idx, &r).is_err(), "{bad}");
    }
}

#[test]
fn a_plan_as_a_table() {
    // Windows refuses quotes in names.
    let (name, written) = if cfg!(windows) {
        ("=one, x.txt", "=one, x.txt")
    } else {
        ("=one, \"x\".txt", "=one, \"\"x\"\".txt")
    };
    let mut f = fixture(&[
        (&format!("a/{name}"), "same text"),
        ("b/two.txt", "same text"),
    ]);
    let id = plan::create(
        &mut f.idx,
        &PlanOptions {
            action: Action::Quarantine,
            twins_min_size: None,
            dupes_min_size: Some(1),
            included_min_size: None,
            rules: Rules::default(),
        },
    )
    .unwrap();
    let csv = plan::csv(&plan::groups(&f.idx, id).unwrap());
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 3, "{csv}");
    assert!(
        lines[0].ends_with(
            "group,kind,included,action,type,path,bytes,modified,status,message,moved_to"
        )
    );
    assert!(
        csv.contains(&format!("{written}\",9,2024-06-15T12:00:00Z")),
        "{csv}"
    );
}

#[test]
fn the_space_used_day_after_day() {
    let f = fixture(&[("a.txt", "12345")]);
    usage::record(&f.idx, 100).unwrap();
    usage::record(&f.idx, 100).unwrap();
    usage::record(&f.idx, 103).unwrap();
    let h = usage::history(&f.idx).unwrap();
    assert_eq!(h.len(), 1);
    let days: Vec<(i64, u64, u64)> = h[0]
        .points
        .iter()
        .map(|p| (p.day, p.files, p.bytes))
        .collect();
    assert_eq!(days, [(100, 1, 5), (103, 1, 5)]);
    assert_eq!(usage::week(&f.idx, 106).unwrap(), None);
    f.idx
        .connection()
        .execute("UPDATE usage SET files = 4, bytes = 2 WHERE day = 103", [])
        .unwrap();
    let w = usage::week(&f.idx, 107).unwrap().unwrap();
    assert_eq!((w.since, w.files, w.bytes, w.freed), (100, 3, -3, 0));
    assert!(usage::today() > 20_000);
}
