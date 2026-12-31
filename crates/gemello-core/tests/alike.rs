//! Drafts of a document: found by their words, whatever their format.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use gemello_core::cart::{self, Addition};
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::{Index, alike, background, media, triage};

fn zipped(path: &Path, part: &str, xml: &str) {
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    z.start_file(part, zip::write::SimpleFileOptions::default())
        .unwrap();
    z.write_all(xml.as_bytes()).unwrap();
    z.finish().unwrap();
}

fn words(from: usize, n: usize) -> String {
    (from..from + n)
        .map(|i| format!("mot{} et{}", i * 37 % 1009, i % 11))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn drafts_of_a_document() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap().join("docs");
    fs::create_dir_all(root.join("old")).unwrap();
    let word = |t: &str| format!("<w:document><w:p>{t}</w:p></w:document>");
    let part = "word/document.xml";
    zipped(&root.join("Rapport.docx"), part, &word(&words(0, 300)));
    zipped(
        &root.join("old/rapport v2.docx"),
        part,
        &word(&format!("{} une fin en plus", words(0, 330))),
    );
    let odt = format!("<o><text:p>{}</text:p></o>", words(0, 300));
    zipped(&root.join("copie de rapport.odt"), "content.xml", &odt);
    zipped(&root.join("autre.docx"), part, &word(&words(500, 300)));
    // The same words under other names, other numbers: not versions.
    for (n, sum) in [("facture mars", 120), ("facture avril", 130)] {
        let t = format!("{} total {sum}", words(700, 200));
        zipped(&root.join(format!("{n}.docx")), part, &word(&t));
    }

    let mut idx = Index::open(tmp.path().join("i.db")).unwrap();
    let opts = ScanOptions::default();
    scan::scan(&mut idx, &root, &opts, &ScanProgress::default()).unwrap();
    media::run_batch(&idx, 100, &|| true).unwrap();
    let batch = |idx: &Index| alike::run_batch(idx, Duration::from_secs(60), &|| true).unwrap();
    assert_eq!(batch(&idx), 0, "digests first");
    background::run_once(&idx, None).unwrap();
    let left = |idx: &Index| alike::progress(idx, alike::Kind::Document).unwrap().left;
    assert_eq!(left(&idx), 6);
    assert_eq!(batch(&idx), 6);
    assert_eq!((left(&idx), batch(&idx)), (0, 0));

    let g = alike::groups(&idx).unwrap();
    assert_eq!(g.len(), 1, "{g:#?}");
    assert_eq!(g[0].versions.len(), 3);

    // One kept, the others go; what is not a version is refused.
    let id = |name: &str| -> i64 {
        idx.connection()
            .query_row(
                "SELECT id FROM entries WHERE name = CAST(?1 AS BLOB)",
                [name],
                |r| r.get(0),
            )
            .unwrap()
    };
    let keep = |remove: &str| Addition::Versions {
        keep: id("Rapport.docx"),
        remove: vec![id(remove)],
    };
    assert!(cart::add(&idx, &keep("autre.docx")).is_err());
    let added = cart::add(&idx, &keep("rapport v2.docx")).unwrap();
    assert!(added.added && added.bytes > 0, "{added:?}");

    triage::dismiss(&idx, &g[0].key).unwrap();
    assert!(alike::groups(&idx).unwrap().is_empty());
}
