use std::fs;
use std::path::Path;

use gemello_core::Index;
use gemello_core::actions::{self, JobProgress};
use gemello_core::cart::{self, Addition};
use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::report;
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::tags::{self, Protection};
use gemello_core::twins;
use gemello_core::{bigdirs, deleted};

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

fn slashes(p: &str) -> String {
    p.trim_start_matches(r"\\?\").replace('\\', "/")
}

fn id_of(idx: &Index, rel: &str, dir: bool) -> i64 {
    report::search(idx, rel.rsplit('/').next().unwrap(), 50)
        .unwrap()
        .into_iter()
        .find(|h| h.is_dir == dir && slashes(&h.path).ends_with(&format!("root/{rel}")))
        .unwrap_or_else(|| panic!("{rel}"))
        .entry_id
}

#[test]
fn tags_follow_contents_and_protect() {
    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, bytes: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    w("Alpha/unique.bin", &data(3, 5000));
    w("Alpha/y.bin", &data(4, 6000));
    w("Bravo/y.bin", &data(4, 6000));
    w("Keep/z.bin", &data(5, 7000));
    w("Other/z.bin", &data(5, 7000));
    let mut idx = index_of(&root, &tmp.path().join("i.db"));

    // Built-in tags exist; the user's own are named once.
    let all = tags::list(&idx).unwrap();
    assert_eq!(all.len(), 2);
    let protected = tags::builtin(&idx, tags::PROTECTED).unwrap();
    let holidays = tags::create(&idx, "Holidays", Some("#AA3300")).unwrap();
    assert!(tags::create(&idx, " holidays ", None).is_err());
    assert!(tags::delete(&idx, protected).is_err());
    assert!(tags::create(&idx, "x", Some("red")).is_err());

    // A file of unique size has no digest yet: it gets one.
    let unique = id_of(&idx, "Alpha/unique.bin", false);
    let r = tags::apply(&idx, &[unique], holidays, true, None).unwrap();
    assert_eq!((r.files, r.unreadable), (1, 0));
    let on = tags::of(&idx, &[unique]).unwrap();
    assert_eq!(on[&unique][0].tag, holidays);

    // A content's tag is on every copy.
    let ya = id_of(&idx, "Alpha/y.bin", false);
    let yb = id_of(&idx, "Bravo/y.bin", false);
    tags::apply(&idx, &[ya], holidays, true, None).unwrap();
    assert!(
        tags::of(&idx, &[yb]).unwrap()[&yb]
            .iter()
            .any(|o| o.tag == holidays)
    );
    let t = tags::tagged(&idx, holidays, 10).unwrap();
    assert_eq!(t.files.len(), 2);
    assert_eq!(t.files.iter().find(|f| f.size == 6000).unwrap().copies, 2);

    // A folder's tag is inherited below it.
    let keep_dir = id_of(&idx, "Keep", true);
    let zk = id_of(&idx, "Keep/z.bin", false);
    tags::apply(&idx, &[keep_dir], protected, true, None).unwrap();
    let on = tags::of(&idx, &[zk]).unwrap();
    assert!(on[&zk].iter().any(|o| o.tag == protected && o.inherited));

    // Nothing in a protected folder is removed, even when the user keeps
    // the other copy.
    let zo = id_of(&idx, "Other/z.bin", false);
    tags::apply(&idx, &[zo], holidays, true, None).unwrap();
    let hash_of = |size: u64| {
        tags::tagged(&idx, holidays, 10)
            .unwrap()
            .files
            .into_iter()
            .find(|f| f.size == size)
            .unwrap()
            .hash
    };
    let hash = hash_of(7000);
    let r = cart::add(
        &idx,
        &Addition::Files {
            hash: hash.clone(),
            keep: Some(zo),
        },
    )
    .unwrap();
    assert!(
        r.remove
            .iter()
            .all(|c| !slashes(&c.path).contains("/Keep/"))
    );

    // Tagged after the cart was filled: the execution checks again.
    let y_hash = hash_of(6000);
    let r = cart::add(
        &idx,
        &Addition::Files {
            hash: y_hash,
            keep: Some(ya),
        },
    )
    .unwrap();
    assert!(r.added);
    let b_dir = id_of(&idx, "Bravo", true);
    tags::apply(&idx, &[b_dir], protected, true, None).unwrap();
    let plan = cart::current(&idx).unwrap().unwrap();
    let rep = actions::execute(&mut idx, plan, &JobProgress::default()).unwrap();
    assert!(root.join("Bravo/y.bin").exists());
    assert!(rep.skipped >= 1);

    // Protected contents; untagging.
    tags::apply(&idx, &[unique], protected, true, None).unwrap();
    let p = Protection::load(&idx).unwrap();
    assert!(p.content(&idx, unique).unwrap());
    assert!(!p.content(&idx, ya).unwrap());
    tags::apply(&idx, &[unique], protected, false, None).unwrap();
    assert!(
        !Protection::load(&idx)
            .unwrap()
            .content(&idx, unique)
            .unwrap()
    );
    tags::delete(&idx, holidays).unwrap();
    assert!(!tags::of(&idx, &[ya]).unwrap().contains_key(&ya));
}

#[test]
fn every_copy_goes_but_protected_ones() {
    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, bytes: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    w("Xray/movie.mov", &data(6, 9000));
    w("Yankee/movie.mov", &data(6, 9000));
    w("Zulu/movie.mov", &data(6, 9000));
    w("Xray/lonely.iso", &data(7, 9100));
    w("Xray/dear.jpg", &data(8, 9200));
    w("Yankee/dear.jpg", &data(8, 9200));
    let mut idx = index_of(&root, &tmp.path().join("i.db"));
    let protected = tags::builtin(&idx, tags::PROTECTED).unwrap();

    // A protected content: refused.
    let dear = id_of(&idx, "Xray/dear.jpg", false);
    tags::apply(&idx, &[dear], protected, true, None).unwrap();
    let r = cart::add(&idx, &Addition::Purge { entry: dear }).unwrap();
    assert!(!r.added);
    assert_eq!(r.reason.as_deref(), Some("protected"));

    // Copies in a protected folder stay; the others go, none kept.
    tags::apply(&idx, &[id_of(&idx, "Zulu", true)], protected, true, None).unwrap();
    let movie = id_of(&idx, "Yankee/movie.mov", false);
    let r = cart::add(&idx, &Addition::Purge { entry: movie }).unwrap();
    assert!(r.added);
    assert!(r.keep.is_none());
    assert_eq!((r.remove.len(), r.others.len(), r.bytes), (2, 1, 18_000));

    // A file of its own (no digest) goes too.
    let lonely = id_of(&idx, "Xray/lonely.iso", false);
    let r = cart::add(&idx, &Addition::Purge { entry: lonely }).unwrap();
    assert_eq!((r.added, r.remove.len()), (true, 1));

    let plan = cart::current(&idx).unwrap().unwrap();
    let rep = actions::execute(&mut idx, plan, &JobProgress::default()).unwrap();
    assert_eq!((rep.done, rep.failed, rep.skipped), (3, 0, 0));
    assert!(!root.join("Xray/movie.mov").exists());
    assert!(!root.join("Yankee/movie.mov").exists());
    assert!(!root.join("Xray/lonely.iso").exists());
    assert!(root.join("Zulu/movie.mov").exists());

    // Put back from the quarantine.
    actions::undo(&mut idx, plan, &JobProgress::default()).unwrap();
    assert!(root.join("Xray/movie.mov").exists());
    assert!(root.join("Xray/lonely.iso").exists());

    // Emptying the quarantine needs no kept copy either.
    let lonely = id_of(&idx, "Xray/lonely.iso", false);
    let r = cart::add(&idx, &Addition::Purge { entry: lonely }).unwrap();
    assert!(r.added);
    let plan = cart::current(&idx).unwrap().unwrap();
    actions::execute(&mut idx, plan, &JobProgress::default()).unwrap();
    let rep = actions::purge(&mut idx, plan, &JobProgress::default()).unwrap();
    assert_eq!((rep.done, rep.skipped, rep.failed), (1, 0, 0));
    assert!(!root.join("Xray/lonely.iso").exists());
}

#[test]
fn deleted_contents_are_spotted_again() {
    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, bytes: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    // A file of its own size: never hashed by the funnel until deleted.
    w("Alpha/old.iso", &data(9, 9300));
    w("Alpha/other.bin", &data(10, 9400));
    let db = tmp.path().join("i.db");
    let mut idx = index_of(&root, &db);
    let old = id_of(&idx, "Alpha/old.iso", false);
    assert!(
        cart::add(&idx, &Addition::Purge { entry: old })
            .unwrap()
            .added
    );
    let plan = cart::current(&idx).unwrap().unwrap();
    actions::execute(&mut idx, plan, &JobProgress::default()).unwrap();
    let v = deleted::view(&idx, 10).unwrap();
    assert_eq!((v.total, v.back.len()), (1, 0));
    assert_eq!(v.remembered[0].name, "old.iso");

    // It comes back (a backup restored): alone of its size, it is hashed
    // and pointed out.
    w("Bravo/restored.iso", &data(9, 9300));
    drop(idx);
    let mut idx = index_of(&root, &db);
    let v = deleted::view(&idx, 10).unwrap();
    assert_eq!(v.back.len(), 1);
    let b = &v.back[0];
    assert_eq!((b.copies.len(), b.size, b.cart_grp), (1, 9300, None));
    assert!(slashes(&b.copies[0].path).ends_with("Bravo/restored.iso"));
    assert!(b.deleted.is_some());

    // Deleted again: marked as in the cart.
    let r = cart::add(
        &idx,
        &Addition::Purge {
            entry: b.copies[0].entry_id,
        },
    )
    .unwrap();
    assert!(r.added);
    let v = deleted::view(&idx, 10).unwrap();
    assert_eq!(v.back[0].cart_grp, r.grp);
    cart::clear(&idx).unwrap();

    // Undoing the plan forgets it; so does "forget".
    actions::undo(&mut idx, plan, &JobProgress::default()).unwrap();
    assert_eq!(deleted::view(&idx, 10).unwrap().total, 0);
}

#[test]
fn big_files_as_a_list() {
    use gemello_core::big::{self, BigOptions, Sort};
    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, bytes: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    w("Alpha/film.mkv", &data(11, 20_000));
    w("Bravo/film.mkv", &data(11, 20_000));
    w("Alpha/disk.iso", &data(12, 19_000));
    w("WindowsApps/MSIXVC/GAME-1234", &data(15, 30_000));
    w("Keepers/backup.zip", &data(14, 18_000));
    let idx = index_of(&root, &tmp.path().join("i.db"));
    let keep = tags::builtin(&idx, tags::KEEP).unwrap();
    tags::apply(&idx, &[id_of(&idx, "Keepers", true)], keep, true, None).unwrap();
    let opts = BigOptions {
        min_size: 1000,
        limit: 10,
        ..Default::default()
    };
    let l = big::list(&idx, &opts).unwrap();
    // The film once with its two copies, the disk image; the game installed
    // as an application is left out, and so is the archive kept on purpose.
    let got: Vec<(&str, usize)> = l
        .files
        .iter()
        .map(|f| (f.name.as_str(), f.copies.len()))
        .collect();
    assert_eq!(got, vec![("film.mkv", 2), ("disk.iso", 1)]);
    assert_eq!(l.total, 2);
    assert_eq!(l.total_bytes, 59_000);
    assert_eq!(l.hidden_system, 1);
    let l = big::list(
        &idx,
        &BigOptions {
            system: true,
            sort: Sort::Size,
            ..opts.clone()
        },
    )
    .unwrap();
    assert_eq!(l.files[0].name, "GAME-1234");
    assert!(l.files[0].system);
    let l = big::list(
        &idx,
        &BigOptions {
            file_kind: Some("image".into()),
            ..opts.clone()
        },
    )
    .unwrap();
    assert_eq!(l.total, 1);
    // In the cart: marked, with its group to take it out again.
    let film = id_of(&idx, "Alpha/film.mkv", false);
    let r = cart::add(&idx, &Addition::Purge { entry: film }).unwrap();
    let l = big::list(&idx, &opts).unwrap();
    assert_eq!(l.files[0].cart_grp, r.grp);
}

#[test]
fn a_folder_in_the_explorer() {
    use gemello_core::browse::{self, Filter, Options, Sort};
    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, bytes: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    w("Photos/a.jpg", &data(21, 5_000));
    w("Photos/b.jpg", &data(22, 6_000));
    w("Photos/Trip/c.jpg", &data(23, 7_000));
    w("Backup/a.jpg", &data(21, 5_000));
    w("Backup/Trip/c.jpg", &data(23, 7_000));
    let idx = index_of(&root, &tmp.path().join("i.db"));
    let photos = id_of(&idx, "Photos", true);
    let opts = Options {
        limit: 50,
        ..Default::default()
    };
    let l = browse::list(&idx, photos, &opts).unwrap().unwrap();
    let got: Vec<(&str, bool, Option<u32>)> = l
        .items
        .iter()
        .map(|i| (i.name.as_str(), i.dir, i.copies))
        .collect();
    // The folder first, then the files: a.jpg has a copy, b.jpg none.
    assert_eq!(
        got,
        vec![
            ("Trip", true, None),
            ("a.jpg", false, Some(2)),
            ("b.jpg", false, Some(1))
        ]
    );
    assert_eq!(l.items[0].dup_bytes, Some(7_000));
    // The way down from the disk's top folder ends at its parent.
    assert_eq!(l.crumbs.last().map(|c| c.name.as_str()), Some("root"));
    let only = |filter| {
        browse::list(
            &idx,
            photos,
            &Options {
                filter,
                sort: Sort::Size,
                ..opts.clone()
            },
        )
        .unwrap()
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.name)
        .collect::<Vec<_>>()
    };
    assert_eq!(only(Filter::Duplicated), vec!["Trip", "a.jpg"]);
    assert_eq!(only(Filter::Unique), vec!["Trip", "b.jpg"]);
    let d = browse::details(&idx, id_of(&idx, "Photos/a.jpg", false))
        .unwrap()
        .unwrap();
    assert_eq!(d.copies, Some(2));
    assert_eq!(d.others.len(), 1);
    assert!(d.others[0].path.ends_with("a.jpg"));
    assert_eq!(d.hash.as_ref().map(String::len), Some(64));
}

#[test]
fn searching_with_criteria() {
    use gemello_core::query::{self, Order};
    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, bytes: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    w("Photos/plage.jpg", &data(31, 5_000));
    w("Photos/montagne.jpg", &data(32, 6_000));
    w("Films/plage.mkv", &data(33, 9_000));
    w("Backup/plage.jpg", &data(31, 5_000));
    let idx = index_of(&root, &tmp.path().join("i.db"));
    let names = |q: &str| {
        let f = query::find(&idx, q, None, Order::Name, 50).unwrap();
        f.hits
            .iter()
            .map(|h| format!("{}{}", h.name, if h.dir { "/" } else { "" }))
            .collect::<Vec<_>>()
    };
    assert_eq!(names("plage"), vec!["plage.jpg", "plage.jpg", "plage.mkv"]);
    assert_eq!(names("plage type:vidéo"), vec!["plage.mkv"]);
    assert_eq!(names("type:photo copies:1"), vec!["montagne.jpg"]);
    assert_eq!(names("doublon:oui"), vec!["plage.jpg", "plage.jpg"]);
    assert_eq!(
        query::count(&idx, "doublon:oui", None).unwrap(),
        (2, 10_000)
    );
    assert_eq!(
        names("taille>5500 est:fichier"),
        vec!["montagne.jpg", "plage.mkv"]
    );
    assert_eq!(names("plage -mkv"), vec!["plage.jpg", "plage.jpg"]);
    assert_eq!(names("est:dossier photo"), vec!["Photos/"]);
    // Inside one folder only.
    let photos = id_of(&idx, "Photos", true);
    let f = query::find(&idx, "plage", Some(photos), Order::Name, 50).unwrap();
    assert_eq!(f.hits.len(), 1);
    assert_eq!(f.hits[0].copies, Some(2));
    // A tag, on a content: every copy.
    let tag = tags::create(&idx, "Été", None).unwrap();
    tags::apply(
        &idx,
        &[id_of(&idx, "Photos/plage.jpg", false)],
        tag,
        true,
        None,
    )
    .unwrap();
    assert_eq!(names("étiquette:été"), vec!["plage.jpg", "plage.jpg"]);
    // Not understood: said so, nothing searched.
    let f = query::find(&idx, "couleur:bleu", None, Order::Name, 50).unwrap();
    assert_eq!(f.terms[0].error, Some("unknown_key"));
    assert!(f.hits.is_empty());
    let f = query::find(&idx, "taille>beaucoup", None, Order::Name, 50).unwrap();
    assert_eq!(f.terms[0].error, Some("bad_value"));
    // Kept by name.
    let s = vec![query::Saved {
        name: "Grosses vidéos".into(),
        query: "type:vidéo taille>1G".into(),
    }];
    query::set_saved(&idx, &s).unwrap();
    assert_eq!(query::saved(&idx).unwrap(), s);
}

#[test]
fn every_file_fingerprinted_checked_and_remembered() {
    use gemello_core::{background, browse, have};
    let tmp = scratch();
    let root = tmp.path().join("root");
    fs::create_dir_all(root.join("photos")).unwrap();
    fs::write(root.join("photos/alone.jpg"), data(3, 300_000)).unwrap();
    fs::write(root.join("photos/small.txt"), data(5, 1000)).unwrap();
    fs::write(root.join("photos/gone.bin"), data(9, 5000)).unwrap();
    let db = tmp.path().join("i.db");
    let mut idx = index_of(&root, &db);
    // Unique sizes: the analysis does not fingerprint them.
    let alone = id_of(&idx, "photos/alone.jpg", false);
    assert!(
        browse::details(&idx, alone)
            .unwrap()
            .unwrap()
            .hash
            .is_none()
    );
    let live = background::run_once(&idx, None).unwrap();
    assert_eq!(live.hashed, 3);
    let d = browse::details(&idx, alone).unwrap().unwrap();
    let hash = d.hash.clone().unwrap();
    assert_eq!(
        hash,
        gemello_core::util::hex(&blake3::hash(&data(3, 300_000)).as_bytes()[..])
    );
    assert_eq!(d.history[0].kind, "checked");
    let p = background::progress(&idx).unwrap();
    assert_eq!((p.files, p.hashed, p.checked, p.damaged), (3, 3, 3, 0));
    // Nothing due again before the period.
    let soon = gemello_core::util::now_secs() - 86_400;
    assert_eq!(background::run_once(&idx, Some(soon)).unwrap().verified, 0);

    // Damage: same size and date, other contents.
    let path = root.join("photos/alone.jpg");
    let mtime = fs::metadata(&path).unwrap().modified().unwrap();
    let mut bad = data(3, 300_000);
    bad[150_000] ^= 0xff;
    fs::write(&path, &bad).unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    let live = background::run_once(&idx, Some(i64::MAX)).unwrap();
    assert_eq!((live.verified, live.damaged), (2, 1));
    let list = background::damaged(&idx).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].entry_id, alone);
    assert_eq!(
        browse::details(&idx, alone).unwrap().unwrap().history[0].kind,
        "damaged"
    );
    let found = |q: &str| {
        let mut n: Vec<String> =
            gemello_core::query::find(&idx, q, None, gemello_core::query::Order::Name, 50)
                .unwrap()
                .hits
                .into_iter()
                .map(|h| h.name)
                .collect();
        n.sort();
        n
    };
    assert_eq!(found("est:abîmé"), vec!["alone.jpg"]);
    assert_eq!(
        found("sauvegarde:non"),
        vec!["alone.jpg", "gone.bin", "small.txt"]
    );
    assert!(found("backup:yes").is_empty());
    // Edited on purpose: the new contents are accepted.
    assert!(background::accept(&idx, alone).unwrap());
    assert!(background::damaged(&idx).unwrap().is_empty());

    // A file removed is remembered; asked about, it was had.
    let gone_hash = blake3::hash(&data(9, 5000)).to_hex().to_string();
    fs::remove_file(root.join("photos/gone.bin")).unwrap();
    scan::scan(
        &mut idx,
        &root,
        &ScanOptions::default(),
        &ScanProgress::default(),
    )
    .unwrap();
    let ask = |size: u64, hash: Option<&str>| {
        have::check(
            &idx,
            &[have::Ask {
                size,
                hash: hash.map(String::from),
            }],
        )
        .unwrap()
        .remove(0)
    };
    let a = ask(5000, Some(&gone_hash));
    assert_eq!(a.status, have::Status::Had);
    assert!(
        slashes(&a.past[0].0).ends_with("root/photos/gone.bin"),
        "{:?}",
        a.past
    );
    assert_eq!(ask(5000, None).status, have::Status::NeedHash);
    assert_eq!(ask(4999, None).status, have::Status::New);
    let small = blake3::hash(&data(5, 1000)).to_hex().to_string();
    let a = ask(1000, Some(&small));
    assert_eq!(a.status, have::Status::Have);
    assert_eq!(a.copies.len(), 1);
    let other = blake3::hash(&data(77, 1000)).to_hex().to_string();
    assert_eq!(ask(1000, Some(&other)).status, have::Status::New);
    assert_eq!(ask(0, None).status, have::Status::Empty);

    // A file whose contents change: its earlier contents are in its history.
    fs::write(root.join("photos/small.txt"), data(6, 1200)).unwrap();
    scan::scan(
        &mut idx,
        &root,
        &ScanOptions::default(),
        &ScanProgress::default(),
    )
    .unwrap();
    background::run_once(&idx, None).unwrap();
    let id = id_of(&idx, "photos/small.txt", false);
    let h = browse::details(&idx, id).unwrap().unwrap().history;
    assert!(
        h.iter()
            .any(|e| e.kind == "replaced" && e.size == Some(1000)),
        "{h:?}"
    );
}

#[test]
fn files_renamed_moved_copied_undone_and_ruled() {
    use gemello_core::ops::{self, Action, Kind, NewOp, Progress, Rule, SortBy};
    let tmp = scratch();
    let root = tmp.path().join("root");
    fs::create_dir_all(root.join("inbox")).unwrap();
    fs::create_dir_all(root.join("photos")).unwrap();
    fs::create_dir_all(root.join("album/sub")).unwrap();
    fs::write(root.join("inbox/a.jpg"), data(3, 4000)).unwrap();
    fs::write(root.join("inbox/b.txt"), data(4, 300)).unwrap();
    fs::write(root.join("album/sub/c.jpg"), data(5, 7000)).unwrap();
    let db = tmp.path().join("i.db");
    let mut idx = index_of(&root, &db);
    let p = Progress::default();
    let excl = |f: &mut dyn FnMut()| f();
    let run = |idx: &mut Index| {
        while ops::run_next(idx, None, &p, &excl).unwrap().is_some() {}
    };
    let id = |idx: &Index, rel: &str, dir: bool| id_of(idx, rel, dir);
    let last = |idx: &Index| ops::list(idx, 1).unwrap().remove(0);

    // Rename: the entry keeps its fingerprint.
    let a = id(&idx, "inbox/a.jpg", false);
    background_hash(&idx);
    ops::queue(
        &idx,
        &NewOp {
            kind: Kind::Rename,
            entry: Some(a),
            dest: None,
            name: Some("x.jpg".into()),
            subdir: None,
        },
        None,
        false,
    )
    .unwrap();
    run(&mut idx);
    assert_eq!(last(&idx).status, "done", "{:?}", last(&idx).message);
    assert!(root.join("inbox/x.jpg").exists());
    assert_eq!(id(&idx, "inbox/x.jpg", false), a);
    assert!(
        gemello_core::browse::details(&idx, a)
            .unwrap()
            .unwrap()
            .hash
            .is_some()
    );

    // Move into another folder, then undo.
    let photos = id(&idx, "photos", true);
    let op = ops::queue(
        &idx,
        &NewOp {
            kind: Kind::Move,
            entry: Some(a),
            dest: Some(photos),
            name: None,
            subdir: None,
        },
        None,
        false,
    )
    .unwrap();
    run(&mut idx);
    assert!(root.join("photos/x.jpg").exists() && !root.join("inbox/x.jpg").exists());
    assert_eq!(id(&idx, "photos/x.jpg", false), a);
    ops::undo(&idx, op).unwrap();
    run(&mut idx);
    assert!(root.join("inbox/x.jpg").exists() && !root.join("photos/x.jpg").exists());
    assert!(
        ops::list(&idx, 10)
            .unwrap()
            .iter()
            .any(|o| o.id == op && o.status == "undone")
    );

    // Copy a folder: verified, indexed with digests, undone.
    let album = id(&idx, "album", true);
    let op = ops::queue(
        &idx,
        &NewOp {
            kind: Kind::Copy,
            entry: Some(album),
            dest: Some(photos),
            name: None,
            subdir: None,
        },
        None,
        false,
    )
    .unwrap();
    run(&mut idx);
    assert_eq!(
        fs::read(root.join("photos/album/sub/c.jpg")).unwrap(),
        data(5, 7000)
    );
    let c2 = id(&idx, "album/sub/c.jpg", false);
    let copy = gemello_core::browse::details(&idx, id_of(&idx, "photos/album/sub/c.jpg", false))
        .unwrap()
        .unwrap();
    assert_eq!(copy.copies, Some(2), "{c2}");
    // Nothing is ever replaced.
    ops::queue(
        &idx,
        &NewOp {
            kind: Kind::Copy,
            entry: Some(album),
            dest: Some(photos),
            name: None,
            subdir: None,
        },
        None,
        false,
    )
    .unwrap();
    run(&mut idx);
    assert_eq!(last(&idx).status, "failed");
    ops::undo(&idx, op).unwrap();
    run(&mut idx);
    assert!(!root.join("photos/album").exists());
    assert!(root.join("album/sub/c.jpg").exists());

    // Invalid requests.
    assert!(
        ops::queue(
            &idx,
            &NewOp {
                kind: Kind::Move,
                entry: Some(album),
                dest: Some(id(&idx, "album/sub", true)),
                name: None,
                subdir: None
            },
            None,
            false
        )
        .is_err()
    );
    assert!(
        ops::queue(
            &idx,
            &NewOp {
                kind: Kind::Rename,
                entry: Some(album),
                dest: None,
                name: Some("a/b".into()),
                subdir: None
            },
            None,
            false
        )
        .is_err()
    );

    // A rule: photos of the inbox are proposed for a move, sorted by year.
    let inbox = id(&idx, "inbox", true);
    let rule = ops::save_rule(
        &idx,
        &Rule {
            id: 0,
            name: "Tri".into(),
            enabled: true,
            under: Some(inbox),
            query: "type:image".into(),
            action: Action::Move {
                to: photos,
                sort: SortBy::Year,
            },
            auto: false,
        },
    )
    .unwrap();
    assert_eq!(ops::run_rules(&idx, None).unwrap(), 1);
    assert_eq!(ops::run_rules(&idx, None).unwrap(), 0, "once per item");
    let proposed: Vec<i64> = ops::list(&idx, 50)
        .unwrap()
        .into_iter()
        .filter(|o| o.status == "proposed")
        .map(|o| o.id)
        .collect();
    assert_eq!(proposed.len(), 1);
    run(&mut idx);
    assert!(root.join("inbox/x.jpg").exists(), "proposed: waits");
    ops::decide(&idx, &proposed, true).unwrap();
    run(&mut idx);
    let year = fs::read_dir(root.join("photos"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .find(|n| n.len() == 4)
        .expect("year folder");
    assert!(root.join(format!("photos/{year}/x.jpg")).exists());
    assert_eq!(ops::rules(&idx).unwrap()[0].handled, 1);
    ops::delete_rule(&idx, rule).unwrap();

    // A new folder.
    ops::queue(
        &idx,
        &NewOp {
            kind: Kind::Mkdir,
            entry: None,
            dest: Some(photos),
            name: Some("Vacances".into()),
            subdir: None,
        },
        None,
        false,
    )
    .unwrap();
    run(&mut idx);
    assert!(root.join("photos/Vacances").is_dir());
    id(&idx, "photos/Vacances", true);
}

fn background_hash(idx: &Index) {
    gemello_core::background::run_once(idx, None).unwrap();
}

fn dirs(idx: &Index, min: u64, system: bool) -> gemello_core::big::BigList {
    let found = bigdirs::find(idx, min, 50_000).unwrap();
    let o = bigdirs::DirOptions {
        older_than: None,
        system,
        sort: Default::default(),
        offset: 0,
        limit: 50,
    };
    bigdirs::list(idx, &found, &o).unwrap()
}

#[test]
fn big_folders_at_the_right_level() {
    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: String, seed: u8, len: usize| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, data(seed, len)).unwrap();
    };
    for i in 0..10u8 {
        // A game: one thing, whatever its sub-folders.
        w(
            format!("Games/Quest/data/d{i}.res"),
            i + 1,
            2_000 + i as usize,
        );
        w(
            format!("Games/Quest/sound/s{i}.res"),
            i + 20,
            2_100 + i as usize,
        );
        // Photos spread over folders too small to stand alone.
        w(
            format!("Pictures/trip{i}/p.jpg"),
            i + 40,
            2_200 + i as usize,
        );
        // Two big folders: proposed apart, not the one above.
        w(format!("Work/one/w{i}"), i + 60, 2_300 + i as usize);
        w(format!("Work/two/w{i}"), i + 80, 2_400 + i as usize);
        w(format!("snap/app/w{i}"), i + 100, 2_500 + i as usize);
        w(format!("Few/w{i}"), i + 120, 100 + i as usize);
        // Months: the year above is proposed. A game's part: the game.
        w(format!("Roll/2023/03/w{i}"), i + 140, 2_600 + i as usize);
        w(format!("Roll/2023/04/w{i}"), i + 160, 2_700 + i as usize);
        w(
            format!("Epic/Ball/Data/Cooked/w{i}"),
            i + 180,
            2_800 + i as usize,
        );
    }
    w("Games/Quest/quest.exe".into(), 200, 900);
    w("Epic/Ball/.egstore/info".into(), 204, 90);
    // Only big files: listed as such, not as a folder.
    w("Films/a.mkv".into(), 201, 60_000);
    w("Films/b.mkv".into(), 202, 61_000);
    w("Films/a.srt".into(), 203, 16_000);
    let idx = index_of(&root, &tmp.path().join("i.db"));
    let shown = |l: &gemello_core::big::BigList| {
        let mut v: Vec<String> = l
            .files
            .iter()
            .map(|f| {
                let p = slashes(&f.copies[0].path);
                p.split_once("/root/").map(|x| x.1.to_string()).unwrap_or(p)
            })
            .collect();
        v.sort();
        v
    };
    let l = dirs(&idx, 15_000, false);
    assert_eq!(
        shown(&l),
        vec![
            "Epic/Ball",
            "Games/Quest",
            "Pictures",
            "Roll/2023",
            "Work/one",
            "Work/two"
        ]
    );
    assert_eq!(l.hidden_system, 1);
    let quest = l.files.iter().find(|f| f.name == "Quest").unwrap();
    assert_eq!((quest.name.as_str(), quest.files), ("Quest", Some(21)));
    assert_eq!(quest.size, 20_045 + 21_045 + 900);
    assert!(quest.mtime > 0);
    assert_eq!(dirs(&idx, 15_000, true).total, 7);

    // Kept on purpose, itself or something inside: not proposed.
    let keep = tags::builtin(&idx, tags::KEEP).unwrap();
    let kept = [
        id_of(&idx, "Pictures", true),
        id_of(&idx, "Games/Quest/sound", true),
    ];
    tags::apply(&idx, &kept, keep, true, None).unwrap();
    assert_eq!(
        shown(&dirs(&idx, 15_000, false)),
        vec!["Epic/Ball", "Roll/2023", "Work/one", "Work/two"]
    );
}

#[test]
fn a_whole_folder_goes_if_unchanged() {
    let tmp = scratch();
    let root = tmp.path().join("root");
    let w = |rel: &str, bytes: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    w("Game/quest.exe", &data(1, 3_000));
    w("Game/data/a.res", &data(2, 4_000));
    w("Game/data/empty", b"");
    w("Else/a.res", &data(2, 4_000));
    w("Dear/letter.txt", &data(3, 5_000));
    w("Dear/deep/note.txt", &data(4, 6_000));
    let mut idx = index_of(&root, &tmp.path().join("i.db"));
    let game = id_of(&idx, "Game", true);
    let copy = id_of(&idx, "Game/data/a.res", false);
    let hash = dupes::duplicates_page(&idx, 1, 0, 10).unwrap().items[0]
        .hash
        .clone();

    // A folder holding a protected content is refused.
    let protected = tags::builtin(&idx, tags::PROTECTED).unwrap();
    let note = id_of(&idx, "Dear/deep/note.txt", false);
    tags::apply(&idx, &[note], protected, true, None).unwrap();
    let dear = id_of(&idx, "Dear", true);
    let r = cart::add(&idx, &Addition::Purge { entry: dear }).unwrap();
    assert_eq!((r.added, r.reason.as_deref()), (false, Some("protected")));

    // So is one holding the copy the cart keeps.
    let keep_inside = Addition::Files {
        hash: hash.clone(),
        keep: Some(copy),
    };
    let r = cart::add(&idx, &keep_inside).unwrap();
    assert!(r.added);
    assert!(
        !cart::add(&idx, &Addition::Purge { entry: game })
            .unwrap()
            .added
    );
    cart::remove(&idx, r.grp.unwrap()).unwrap();

    // A copy inside already in the cart: covered by the folder.
    let other = Addition::Files {
        hash,
        keep: Some(id_of(&idx, "Else/a.res", false)),
    };
    assert!(cart::add(&idx, &other).unwrap().added);
    let r = cart::add(&idx, &Addition::Purge { entry: game }).unwrap();
    assert_eq!((r.added, r.bytes, r.remove.len()), (true, 7_000, 1));
    assert_eq!(cart::view(&idx).unwrap().entries, vec![game]);

    // A file added since the analysis: the folder stays.
    w("Game/data/save.dat", &data(9, 100));
    let plan = cart::current(&idx).unwrap().unwrap();
    let rep = actions::execute(&mut idx, plan, &JobProgress::default()).unwrap();
    assert_eq!((rep.done, rep.skipped), (0, 1));
    assert!(root.join("Game/quest.exe").exists());

    // So does one whose file changed without changing size.
    fs::remove_file(root.join("Game/data/save.dat")).unwrap();
    let f = fs::File::options()
        .write(true)
        .open(root.join("Game/quest.exe"))
        .unwrap();
    let was = f.metadata().unwrap().modified().unwrap();
    f.set_modified(was + std::time::Duration::from_secs(5))
        .unwrap();
    let rep = actions::execute(&mut idx, plan, &JobProgress::default()).unwrap();
    assert_eq!((rep.done, rep.skipped), (0, 1));

    // As analysed: it goes, comes back, goes for good. Nothing it held is
    // remembered as deleted (its files may live elsewhere).
    f.set_modified(was).unwrap();
    drop(f);
    let rep = actions::execute(&mut idx, plan, &JobProgress::default()).unwrap();
    assert_eq!((rep.done, rep.skipped, rep.failed), (1, 0, 0));
    assert!(!root.join("Game").exists() && root.join("Else/a.res").exists());
    assert_eq!(deleted::view(&idx, 10).unwrap().total, 0);
    actions::undo(&mut idx, plan, &JobProgress::default()).unwrap();
    assert!(root.join("Game/data/empty").exists());

    let game = id_of(&idx, "Game", true);
    assert!(
        cart::add(&idx, &Addition::Purge { entry: game })
            .unwrap()
            .added
    );
    let plan = cart::current(&idx).unwrap().unwrap();
    actions::execute(&mut idx, plan, &JobProgress::default()).unwrap();
    let rep = actions::purge(&mut idx, plan, &JobProgress::default()).unwrap();
    assert_eq!((rep.done, rep.skipped, rep.failed), (1, 0, 0));
    assert!(root.join("Dear/letter.txt").exists());
    assert!(!root.join("Game").exists());
}
