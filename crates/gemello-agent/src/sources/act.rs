//! Removing copies from a source, once allowed there (SFTP and WebDAV):
//! what an agent does for its files, done from here. Nothing is deleted at
//! once: a copy is read again, compared, then moved to
//! `.gemello-quarantine` in the folder of the source.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gemello_core::actions::{ActRequest, Keeper, Outcome, Seal, Target};
use gemello_core::dupes::is_junk;
use gemello_core::{hash, util};

use super::{Config, EntryKind, Item, QUARANTINE, READ_ONLY, Store, connect, join, valid};

fn skipped(reason: impl Into<String>) -> Outcome {
    Outcome::Skipped {
        reason: reason.into(),
    }
}

fn failed(e: anyhow::Error) -> Outcome {
    Outcome::Failed {
        reason: format!("{e:#}"),
    }
}

fn done(dst: Option<PathBuf>) -> Outcome {
    Outcome::Done { dst, undo: None }
}

/// What stops an operation is its outcome.
type Step<T> = Result<T, Outcome>;

/// `/a/b`, as in the index, to `a/b`.
fn inside(p: &Path) -> Step<Vec<u8>> {
    // Written down as text to be undone: it must come back the same.
    let s = p.to_str().ok_or_else(|| skipped("its name is not text"))?;
    let s = if cfg!(windows) {
        s.replace('\\', "/")
    } else {
        s.to_string()
    };
    let b = s.trim_start_matches('/').as_bytes();
    if b.is_empty() || !b.split(|c| *c == b'/').all(valid) {
        return Err(skipped("not a file or folder of this source"));
    }
    Ok(b.to_vec())
}

fn outside(rel: &[u8]) -> PathBuf {
    PathBuf::from(format!("/{}", String::from_utf8_lossy(rel)))
}

fn parent(path: &[u8]) -> &[u8] {
    match path.iter().rposition(|b| *b == b'/') {
        Some(i) => &path[..i],
        None => b"",
    }
}

fn name(path: &[u8]) -> &[u8] {
    path.rsplit(|b| *b == b'/').next().unwrap_or_default()
}

/// Files that count when folders are compared.
fn counts(path: &[u8], size: u64) -> bool {
    size > 0 && !is_junk(name(path))
}

/// Runs operations on a source, over one connection. Its files can always be
/// read again, to remove their copies elsewhere.
pub struct Actor {
    config: Config,
    writable: bool,
    store: Option<Box<dyn Store>>,
}

impl Actor {
    /// `writable`: allowed by the user; else only read.
    pub fn new(config: Config, writable: bool) -> Self {
        Self {
            config,
            writable,
            store: None,
        }
    }

    /// Blocking.
    pub fn act(&mut self, req: &ActRequest) -> Outcome {
        if !self.writable && !matches!(req, ActRequest::Digests { .. }) {
            return skipped(READ_ONLY);
        }
        let store = match &mut self.store {
            Some(s) => s,
            None => match connect(&self.config) {
                Ok(s) => self.store.insert(s),
                Err(e) => return failed(e),
            },
        };
        let r = Work(store.as_mut()).run(req).unwrap_or_else(|o| o);
        if matches!(r, Outcome::Failed { .. }) {
            // Perhaps for want of a connection.
            self.store = None;
        }
        r
    }
}

struct Work<'a>(&'a mut dyn Store);

impl Work<'_> {
    fn run(&mut self, req: &ActRequest) -> Step<Outcome> {
        match req {
            ActRequest::Quarantine {
                qname,
                target,
                keeper,
            } => self.quarantine(qname, target, keeper),
            ActRequest::Restore { path, dst } => self.restore(&inside(path)?, &inside(dst)?),
            ActRequest::Purge {
                qname,
                dst,
                is_dir,
                keeper,
            } => self.purge(qname, &inside(dst)?, *is_dir, keeper),
            ActRequest::Digests { path, is_dir } => {
                let digests = self.digests(&inside(path)?, *is_dir)?;
                Ok(Outcome::Digests { digests })
            }
            _ => Err(skipped(READ_ONLY)),
        }
    }

    fn stat(&mut self, path: &[u8]) -> Step<Option<Item>> {
        self.0.stat(path).map_err(failed)
    }

    fn file(&mut self, path: &[u8]) -> Step<Option<Item>> {
        Ok(self.stat(path)?.filter(|i| i.kind == EntryKind::File))
    }

    /// Read now, whole.
    fn digest(&mut self, path: &[u8], size: u64) -> Step<hash::Full> {
        let mut h = blake3::Hasher::new();
        let mut got = 0;
        if size > 0 {
            self.0
                .read(path, 0, size, size, &mut |b| {
                    h.update(b);
                    got += b.len() as u64;
                    true
                })
                .map_err(failed)?;
        }
        if got != size {
            return Err(skipped("changed since the scan"));
        }
        Ok(*h.finalize().as_bytes())
    }

    /// The files under a folder: path below it, size, date.
    fn files(&mut self, dir: &[u8]) -> Step<Vec<(Vec<u8>, u64, i64)>> {
        let mut out = Vec::new();
        let mut todo = vec![Vec::new()];
        while let Some(rel) = todo.pop() {
            let at = if rel.is_empty() {
                dir.to_vec()
            } else {
                join(dir, &rel)
            };
            for i in self.0.list(&at).map_err(failed)? {
                if !valid(&i.name) {
                    return Err(skipped("it holds a name that cannot be handled"));
                }
                let path = join(&rel, &i.name);
                match i.kind {
                    EntryKind::Dir => todo.push(path),
                    EntryKind::File => out.push((path, i.size, i.mtime)),
                    _ => {}
                }
            }
        }
        Ok(out)
    }

    fn digests(&mut self, path: &[u8], is_dir: bool) -> Step<Vec<hash::Full>> {
        if !is_dir {
            let i = self.file(path)?.ok_or_else(|| skipped("missing"))?;
            return Ok(vec![self.digest(path, i.size)?]);
        }
        self.files(path)?
            .iter()
            .filter(|(p, size, _)| counts(p, *size))
            .map(|(p, size, _)| self.digest(&join(path, p), *size))
            .collect()
    }

    /// Still what was indexed, and the same as its kept copy.
    fn check(&mut self, path: &[u8], t: &Target, keeper: &Keeper) -> Step<()> {
        if t.is_dir {
            return self.check_dir(path, keeper);
        }
        self.unchanged(path, t)?;
        self.check_file(path, t.size, keeper)?;
        // Reading can take long.
        self.unchanged(path, t)
    }

    fn unchanged(&mut self, path: &[u8], t: &Target) -> Step<()> {
        let i = self
            .file(path)?
            .ok_or_else(|| skipped("no longer exists"))?;
        if i.size != t.size || i.mtime != t.mtime {
            return Err(skipped("changed since the scan"));
        }
        Ok(())
    }

    fn check_file(&mut self, path: &[u8], size: u64, keeper: &Keeper) -> Step<()> {
        let same = match keeper {
            Keeper::Digests(d) => d.contains(&self.digest(path, size)?),
            Keeper::Path(k) => {
                let k = inside(k)?;
                if k == path {
                    return Err(skipped("already the same file as the kept copy"));
                }
                let i = self
                    .file(&k)?
                    .ok_or_else(|| skipped("kept copy is missing"))?;
                i.size == size && self.digest(&k, size)? == self.digest(path, size)?
            }
            Keeper::Present(None) => true,
            Keeper::Present(Some(k)) => {
                if self.file(&inside(k)?)?.is_none() {
                    return Err(skipped("kept picture is missing"));
                }
                true
            }
            Keeper::Unchanged(_) => return Err(skipped("a file, not a folder")),
        };
        if same {
            Ok(())
        } else {
            Err(skipped("content differs from the kept copy"))
        }
    }

    fn check_dir(&mut self, path: &[u8], keeper: &Keeper) -> Step<()> {
        if self.stat(path)?.is_none_or(|i| i.kind != EntryKind::Dir) {
            return Err(skipped("folder no longer exists"));
        }
        let files = self.files(path)?;
        let kept: HashSet<hash::Full> = match keeper {
            Keeper::Unchanged(seal) => {
                let mut now = Seal::default();
                for (p, size, mtime) in &files {
                    now.add(p, *size, *mtime);
                }
                if now != *seal {
                    return Err(skipped("changed since the scan"));
                }
                return Ok(());
            }
            Keeper::Digests(d) => d.iter().copied().collect(),
            Keeper::Path(k) => {
                let k = inside(k)?;
                if k == path {
                    return Err(skipped("already the same folder as the kept copy"));
                }
                self.digests(&k, true)?.into_iter().collect()
            }
            Keeper::Present(_) => {
                return Err(skipped("similar pictures are files, not folders"));
            }
        };
        for (p, size, _) in files.iter().filter(|(p, size, _)| counts(p, *size)) {
            if !kept.contains(&self.digest(&join(path, p), *size)?) {
                return Err(skipped(format!(
                    "{} has no identical copy in the kept folder",
                    String::from_utf8_lossy(p)
                )));
            }
        }
        Ok(())
    }

    fn mkdirs(&mut self, path: &[u8]) -> Step<()> {
        if path.is_empty() || self.stat(path)?.is_some_and(|i| i.kind == EntryKind::Dir) {
            return Ok(());
        }
        self.mkdirs(parent(path))?;
        self.0.mkdir(path).map_err(failed)
    }

    /// Never over something else.
    fn rename(&mut self, from: &[u8], to: &[u8], is_dir: bool) -> Step<()> {
        if self.stat(to)?.is_some() {
            return Err(skipped(format!(
                "{} already exists",
                String::from_utf8_lossy(to)
            )));
        }
        let Err(e) = self.0.rename(from, to, is_dir) else {
            return Ok(());
        };
        // Perhaps done, and only the answer was lost.
        match (self.0.stat(from), self.0.stat(to)) {
            (Ok(None), Ok(Some(_))) => Ok(()),
            _ => Err(failed(e)),
        }
    }

    fn quarantine(&mut self, qname: &str, t: &Target, keeper: &Keeper) -> Step<Outcome> {
        let path = inside(&t.path)?;
        self.check(&path, t, keeper)?;
        let to = [QUARANTINE, b"/", qname.as_bytes(), b"/", &path].concat();
        self.mkdirs(parent(&to))?;
        self.rename(&path, &to, t.is_dir)?;
        if let Keeper::Path(k) | Keeper::Present(Some(k)) = keeper {
            // A server can show one file at two places.
            let k = inside(k)?;
            if self.stat(&k)?.is_none() {
                self.rename(&to, &path, t.is_dir)?;
                self.prune(parent(&to));
                return Err(skipped("it is the kept copy itself, seen at another place"));
            }
        }
        Ok(done(Some(outside(&to))))
    }

    fn restore(&mut self, path: &[u8], from: &[u8]) -> Step<Outcome> {
        if self.stat(path)?.is_some() {
            return Err(skipped("original location is occupied"));
        }
        let Some(i) = self.stat(from)? else {
            return Err(failed(anyhow::anyhow!(
                "{} is no longer there",
                String::from_utf8_lossy(from)
            )));
        };
        self.mkdirs(parent(path))?;
        self.rename(from, path, i.kind == EntryKind::Dir)?;
        self.prune(parent(from));
        Ok(done(None))
    }

    fn purge(&mut self, qname: &str, at: &[u8], is_dir: bool, keeper: &Keeper) -> Step<Outcome> {
        let root = [QUARANTINE, b"/", qname.as_bytes(), b"/"].concat();
        if !at.starts_with(&root) {
            return Err(skipped("not in the quarantine of this plan"));
        }
        let Some(i) = self.stat(at)? else {
            return Ok(Outcome::Done {
                dst: None,
                undo: Some("already gone".into()),
            });
        };
        if is_dir != (i.kind == EntryKind::Dir) {
            return Err(skipped("changed since it was put there"));
        }
        // A folder deleted on purpose has no kept copy.
        if is_dir && !matches!(keeper, Keeper::Present(None)) {
            self.check_dir(at, keeper)?;
        } else if !is_dir {
            self.check_file(at, i.size, keeper)?;
        }
        self.delete(at, is_dir)?;
        self.prune(parent(at));
        Ok(done(None))
    }

    /// One by one: a folder goes when it is empty.
    fn delete(&mut self, path: &[u8], is_dir: bool) -> Step<()> {
        if is_dir {
            for i in self.0.list(path).map_err(failed)? {
                if !valid(&i.name) {
                    return Err(skipped("it holds a name that cannot be handled"));
                }
                self.delete(&join(path, &i.name), i.kind == EntryKind::Dir)?;
            }
        }
        self.0.remove(path, is_dir).map_err(failed)
    }

    /// Removes the empty folders of the quarantine, from `dir` up.
    fn prune(&mut self, mut dir: &[u8]) {
        while dir.starts_with(QUARANTINE)
            && self.0.list(dir).is_ok_and(|l| l.is_empty())
            && self.0.remove(dir, true).is_ok()
        {
            dir = parent(dir);
        }
    }

    /// Can things be moved there? Told now rather than by the first plan.
    fn allowed(&mut self) -> Step<()> {
        let mut rand = [0u8; 8];
        getrandom::fill(&mut rand).map_err(|e| failed(anyhow::anyhow!("{e}")))?;
        let base = [QUARANTINE, b"/try-", util::hex(&rand).as_bytes()].concat();
        let (a, b) = (join(&base, b"a"), join(&base, b"b"));
        self.mkdirs(&a)?;
        let r = self.rename(&a, &b, true);
        let _ = self.0.remove(if r.is_ok() { &b } else { &a }, true);
        self.prune(&base);
        r
    }
}

/// Checks that things can be moved on a source. Blocking.
pub(super) fn try_out(c: &Config) -> anyhow::Result<()> {
    let mut store = connect(c)?;
    Work(store.as_mut()).allowed().map_err(|o| match o {
        Outcome::Failed { reason } | Outcome::Skipped { reason } => anyhow::anyhow!("{reason}"),
        _ => anyhow::anyhow!("unexpected answer"),
    })
}

#[cfg(test)]
#[path = "act_tests.rs"]
mod tests;
