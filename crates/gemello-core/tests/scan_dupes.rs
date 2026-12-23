use std::fs;
use std::path::Path;

use gemello_core::Index;
use gemello_core::dupes::{self, DupGroup, HashOptions, HashProgress};
use gemello_core::scan::{self, ScanOptions, ScanProgress, ScanStats};

fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

fn scan(idx: &mut Index, root: &Path) -> ScanStats {
    scan::scan(idx, root, &ScanOptions::default(), &ScanProgress::default())
        .unwrap()
        .stats
}

/// Hashing then analysis, as `gemello scan` does.
fn hash(idx: &mut Index) -> dupes::HashReport {
    let r = dupes::hash_candidates(idx, &HashOptions::default(), &HashProgress::default()).unwrap();
    gemello_core::twins::analyze(idx).unwrap();
    r
}

fn group_names(g: &DupGroup) -> Vec<String> {
    g.files
        .iter()
        .map(|f| {
            let p = Path::new(&f.path);
            let parent = p.parent().unwrap().file_name().unwrap().to_string_lossy();
            format!("{parent}/{}", p.file_name().unwrap().to_string_lossy())
        })
        .collect()
}

#[test]
fn scan_hash_and_rescan() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("data");
    let w = |rel: &str, data: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, data).unwrap();
    };

    let big = pattern(300_000, 1);
    let mut big_other = big.clone();
    big_other[150_000] ^= 0xff; // same size, same ends, different middle

    w("a/photo.jpg", &big);
    w("b/photo copy.jpg", &big);
    w("a/note.txt", b"hello");
    w("b/sub/note.txt", b"hello");
    w("c/v1.bin", &pattern(200_000, 9));
    w("c/v2.bin", &{
        let mut v = pattern(200_000, 9);
        v[100_000] ^= 1;
        v
    });
    w("d/almost.jpg", &big_other);
    w("a/Thumbs.db", b"junk");
    w("b/Thumbs.db", b"junk");
    w("a/empty", b"");
    w("b/empty", b"");
    w("@eaDir/photo.jpg", &big); // excluded by default
    #[cfg(unix)]
    fs::hard_link(root.join("a/photo.jpg"), root.join("a/photo-link.jpg")).unwrap();

    let mut idx = Index::open(tmp.path().join("index.db")).unwrap();

    // First scan.
    let s = scan(&mut idx, &root);
    assert_eq!(s.removed, 0);
    assert_eq!(s.changed, 0);
    let h = hash(&mut idx);
    assert_eq!(h.errors + h.skipped_offline + h.skipped_changed, 0);

    let groups = dupes::find_duplicates(&idx, 1).unwrap();
    assert_eq!(groups.len(), 2, "photo + note, got {groups:#?}");

    let photo = &groups[0];
    assert_eq!(photo.size, 300_000);
    assert_eq!(photo.reclaimable, 300_000, "hard link counts once");
    #[cfg(unix)]
    {
        assert_eq!(
            group_names(photo),
            ["a/photo-link.jpg", "a/photo.jpg", "b/photo copy.jpg"]
        );
        assert_eq!(photo.files.iter().filter(|f| f.hardlink).count(), 2);
    }
    let note = &groups[1];
    assert_eq!(group_names(note), ["a/note.txt", "sub/note.txt"]);
    assert_eq!(note.reclaimable, 5);

    // Unchanged rescan: no writes, no hashing.
    let s = scan(&mut idx, &root);
    assert_eq!((s.added, s.changed, s.removed), (0, 0, 0));
    let h = hash(&mut idx);
    assert_eq!(h.partial_hashed + h.full_hashed, 0);

    // Modify one copy (same size: only mtime tells), delete a directory, add a new copy.
    // Sleep past the file system timestamp granularity.
    std::thread::sleep(std::time::Duration::from_millis(50));
    w("b/photo copy.jpg", &pattern(300_000, 2));
    fs::remove_dir_all(root.join("c")).unwrap();
    w("e/note again.txt", b"hello");
    let s = scan(&mut idx, &root);
    assert_eq!(s.changed, 1);
    assert_eq!(s.removed, 3, "c/ and its two files");
    assert_eq!(s.added, 2, "e/ and its file");
    hash(&mut idx);

    let groups = dupes::find_duplicates(&idx, 1).unwrap();
    assert_eq!(groups.len(), 1, "{groups:#?}");
    assert_eq!(groups[0].files.len(), 3, "three notes");
    assert_eq!(groups[0].reclaimable, 10);
}

#[test]
fn subdirectory_scan_shares_volume_tree() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("vol");
    fs::create_dir_all(root.join("x/deep")).unwrap();
    fs::create_dir_all(root.join("y")).unwrap();
    fs::write(root.join("x/deep/f"), b"same content").unwrap();
    fs::write(root.join("y/f"), b"same content").unwrap();

    let mut idx = Index::open(tmp.path().join("index.db")).unwrap();
    scan(&mut idx, &root.join("x"));
    scan(&mut idx, &root.join("y"));
    hash(&mut idx);
    let groups = dupes::find_duplicates(&idx, 1).unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(idx.volumes().unwrap().len(), 1);

    // Scanning the parent afterwards reuses the same entries.
    let s = scan(&mut idx, &root);
    assert_eq!(s.removed, 0);
    assert_eq!(s.added, 0, "x and y already exist as entries");
}

#[test]
fn tiny_batches_and_keyset_pages_match() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("d");
    // 30 duplicate pairs of various sizes, plus singletons and hard links.
    for i in 0..30u8 {
        let data = pattern(1_000 + i as usize * 7_919, i);
        for dir in ["a", "b"] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join(format!("f{i}")), &data).unwrap();
        }
        fs::write(
            root.join("a").join(format!("single{i}")),
            pattern(500 + i as usize, 99),
        )
        .unwrap();
    }
    let run = |batch: u64| {
        let mut idx = Index::open(tmp.path().join(format!("i{batch}.db"))).unwrap();
        scan::scan(
            &mut idx,
            &root,
            &ScanOptions::default(),
            &ScanProgress::default(),
        )
        .unwrap();
        let opts = HashOptions {
            batch,
            ..HashOptions::default()
        };
        dupes::hash_candidates(&mut idx, &opts, &HashProgress::default()).unwrap();
        gemello_core::twins::analyze(&mut idx).unwrap();
        idx
    };
    let whole = run(1_000_000);
    let tiny = run(1);
    let sig = |idx: &Index| {
        let mut v: Vec<(String, u64, usize)> = dupes::find_duplicates(idx, 1)
            .unwrap()
            .into_iter()
            .map(|g| (g.hash, g.reclaimable, g.files.len()))
            .collect();
        v.sort();
        v
    };
    assert_eq!(sig(&whole).len(), 30);
    assert_eq!(sig(&whole), sig(&tiny));

    // Keyset pages of 7 cover the same groups as one big query.
    let mut paged = Vec::new();
    let mut cursor: Option<Vec<u8>> = None;
    loop {
        let (groups, next) = dupes::groups_after(&tiny, 1, cursor.as_deref(), 7).unwrap();
        paged.extend(
            groups
                .into_iter()
                .map(|g| (g.hash, g.reclaimable, g.files.len())),
        );
        match next {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    paged.sort();
    assert_eq!(paged, sig(&tiny));

    // SQL pagination: totals over everything, items for the page only.
    let page = dupes::duplicates_page(&tiny, 1, 25, 10).unwrap();
    assert_eq!(page.total, 30);
    assert_eq!(page.items.len(), 5);
    let all = dupes::find_duplicates(&tiny, 1).unwrap();
    assert_eq!(
        page.reclaimable,
        all.iter().map(|g| g.reclaimable).sum::<u64>()
    );
    assert!(all.windows(2).all(|w| w[0].reclaimable >= w[1].reclaimable));
}
