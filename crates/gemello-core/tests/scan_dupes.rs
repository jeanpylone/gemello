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

fn hash(idx: &mut Index) -> dupes::HashReport {
    dupes::hash_candidates(idx, &HashOptions::default(), &HashProgress::default()).unwrap()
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
