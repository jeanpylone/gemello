//! On a folder that plays the server.

use std::fs;
use std::path::{Path, PathBuf};

use gemello_core::actions::{ActRequest, Keeper, Outcome, Target};

use super::*;
use crate::sources::Each;

struct Folder {
    root: PathBuf,
    /// Shown as `alias` too: the same files at another place.
    alias: bool,
}

impl Folder {
    fn at(&self, p: &[u8]) -> PathBuf {
        let p = std::str::from_utf8(p).unwrap();
        let p = match p.strip_prefix("alias/") {
            Some(r) if self.alias => format!("a/{r}"),
            _ => p.to_string(),
        };
        self.root.join(p)
    }
}

impl Store for Folder {
    fn walk(&mut self, _: Each) -> anyhow::Result<()> {
        unreachable!()
    }
    fn read(
        &mut self,
        path: &[u8],
        offset: u64,
        len: u64,
        size: u64,
        each: &mut dyn FnMut(&[u8]) -> bool,
    ) -> anyhow::Result<()> {
        let b = fs::read(self.at(path))?;
        anyhow::ensure!(b.len() as u64 == size);
        each(&b[offset as usize..(offset + len) as usize]);
        Ok(())
    }
    fn list(&mut self, dir: &[u8]) -> anyhow::Result<Vec<Item>> {
        let mut out = Vec::new();
        for e in fs::read_dir(self.at(dir))? {
            let e = e?;
            let m = e.metadata()?;
            out.push(Item {
                name: e.file_name().into_string().unwrap().into_bytes(),
                kind: if m.is_dir() {
                    EntryKind::Dir
                } else {
                    EntryKind::File
                },
                size: if m.is_dir() { 0 } else { m.len() },
                mtime: 7,
                md5: None,
            });
        }
        Ok(out)
    }
    fn stat(&mut self, path: &[u8]) -> anyhow::Result<Option<Item>> {
        let p = self.at(path);
        if !p.exists() {
            return Ok(None);
        }
        let up = p.parent().unwrap().strip_prefix(&self.root)?;
        let up = up.to_str().unwrap().replace('\\', "/");
        let name = p.file_name().unwrap().to_str().unwrap().as_bytes();
        Ok(self
            .list(up.as_bytes())?
            .into_iter()
            .find(|i| i.name == name))
    }
    fn mkdir(&mut self, path: &[u8]) -> anyhow::Result<()> {
        Ok(fs::create_dir(self.at(path))?)
    }
    fn rename(&mut self, from: &[u8], to: &[u8], _: bool) -> anyhow::Result<()> {
        Ok(fs::rename(self.at(from), self.at(to))?)
    }
    fn remove(&mut self, path: &[u8], is_dir: bool) -> anyhow::Result<()> {
        let p = self.at(path);
        if is_dir {
            fs::remove_dir(p)?;
        } else {
            fs::remove_file(p)?;
        }
        Ok(())
    }
}

fn put(root: &Path, files: &[(&str, &str)]) {
    for (p, text) in files {
        let p = root.join(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
}

fn target(path: &str, is_dir: bool, size: u64) -> Target {
    Target {
        path: path.into(),
        is_dir,
        size,
        mtime: 7,
    }
}

fn move_out(f: &mut Folder, target: Target, keeper: Keeper) -> Result<PathBuf, String> {
    let r = Work(f).run(&ActRequest::Quarantine {
        qname: "plan-1".into(),
        target,
        keeper,
    });
    match r.unwrap_or_else(|o| o) {
        Outcome::Done { dst, .. } => Ok(dst.unwrap()),
        Outcome::Skipped { reason } | Outcome::Failed { reason } => Err(reason),
        o => panic!("{o:?}"),
    }
}

fn digest(s: &str) -> [u8; 32] {
    *blake3::hash(s.as_bytes()).as_bytes()
}

#[test]
fn out_back_and_gone() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    put(
        &root,
        &[
            ("a/x", "same"),
            ("b/é x", "same"),
            ("b/other", "diff"),
            ("c/d/1", "one"),
            ("c/2", "two"),
        ],
    );
    let mut f = Folder {
        root: root.clone(),
        alias: false,
    };
    let kept = || Keeper::Path("/a/x".into());

    // Not the same, changed, gone, itself: nothing moves.
    let mut refused = |t: Target, k: Keeper, why: &str| {
        let e = move_out(&mut f, t, k).unwrap_err();
        assert!(e.contains(why), "{e}");
    };
    refused(target("/b/other", false, 4), kept(), "differs");
    refused(target("/b/é x", false, 5), kept(), "changed");
    refused(target("/b/nothing", false, 4), kept(), "no longer");
    refused(target("/a/x", false, 4), kept(), "already the same");
    refused(target("/b/../a/x", false, 4), kept(), "not a file");
    refused(target("/", true, 0), kept(), "not a file");
    let gone = Keeper::Path("/a/gone".into());
    refused(target("/b/é x", false, 4), gone, "missing");
    let other = Keeper::Digests(vec![digest("else")]);
    refused(target("/b/é x", false, 4), other, "differs");
    let part = Keeper::Digests(vec![digest("one")]);
    refused(target("/c", true, 0), part, "2 has no identical copy");
    assert!(!root.join(".gemello-quarantine").exists());

    // Out and back.
    let dst = move_out(&mut f, target("/b/é x", false, 4), kept()).unwrap();
    assert!(!root.join("b/é x").exists());
    assert_eq!(
        fs::read(root.join(".gemello-quarantine/plan-1/b/é x")).unwrap(),
        b"same"
    );
    let back = ActRequest::Restore {
        path: "/b/é x".into(),
        dst,
    };
    assert!(matches!(Work(&mut f).run(&back), Ok(Outcome::Done { .. })));
    assert_eq!(fs::read(root.join("b/é x")).unwrap(), b"same");
    assert!(!root.join(".gemello-quarantine").exists());

    // A folder, then for good; not once its kept copy is another.
    let both = || Keeper::Digests(vec![digest("one"), digest("two")]);
    let dst = move_out(&mut f, target("/c", true, 0), both()).unwrap();
    let mut purge = |dst: PathBuf, keeper: Keeper| {
        let r = Work(&mut f).run(&ActRequest::Purge {
            qname: "plan-1".into(),
            dst,
            is_dir: true,
            keeper,
        });
        matches!(r, Ok(Outcome::Done { .. }))
    };
    assert!(!purge("/b".into(), Keeper::Present(None)));
    assert!(!purge(dst.clone(), Keeper::Digests(vec![digest("one")])));
    assert!(root.join(".gemello-quarantine/plan-1/c/d/1").exists());
    assert!(purge(dst, both()));
    assert!(!root.join(".gemello-quarantine").exists());
    assert!(root.join("a/x").exists() && root.join("b/other").exists());

    Work(&mut f).allowed().unwrap();
    assert!(!root.join(".gemello-quarantine").exists());
}

/// The kept copy is the same file, shown at another place: put back.
#[test]
fn the_kept_copy_itself() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), &[("a/x", "same")]);
    let mut f = Folder {
        root: tmp.path().into(),
        alias: true,
    };
    let k = Keeper::Path("/a/x".into());
    let e = move_out(&mut f, target("/alias/x", false, 4), k).unwrap_err();
    assert!(e.contains("itself"), "{e}");
    assert_eq!(fs::read(tmp.path().join("a/x")).unwrap(), b"same");
    assert!(!tmp.path().join(".gemello-quarantine").exists());
}
