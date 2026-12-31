//! Places without Gemello: a server over SFTP, a WebDAV cloud, an S3
//! bucket. The hub lists and reads them itself; in the index each is a
//! machine with one volume, whose device ID starts with [`SOURCE`].
//!
//! Read only (see [`gemello_core::roles::Roles`]), until the user allows
//! copies to be removed there (see [`act`]).

mod act;
mod http;
mod login;
mod s3;
mod sftp;
mod tls;
mod webdav;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use gemello_core::index::Kind as EntryKind;
use gemello_core::paths::{PathResolver, VolumeLocator};
pub use gemello_core::roles::SOURCE;
use gemello_core::sync::{self, ApplyStats, NodeRecord, RemoteVolume, SyncEntry};
use gemello_core::{Index, hash, roles};
use serde::{Deserialize, Serialize};

pub use act::Actor;
pub use sftp::ASKPASS;

/// Said when asked to change something there.
pub const READ_ONLY: &str = "this source is read only";
/// Where removed copies wait, in the folder of the source.
const QUARANTINE: &[u8] = b".gemello-quarantine";
/// Previews of files that are fetched whole.
const PREVIEW_MAX: u64 = 64 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Sftp,
    Webdav,
    S3,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Sftp => "sftp",
            Kind::Webdav => "webdav",
            Kind::S3 => "s3",
        }
    }
}

/// How to reach a source. No `Debug`: it holds a password.
#[derive(Clone, Serialize, Deserialize)]
pub struct Config {
    pub kind: Kind,
    #[serde(default)]
    pub name: String,
    /// `host[:port]/folder`, `https://…/folder`, `https://endpoint/bucket/prefix`.
    pub address: String,
    /// S3: the access key.
    #[serde(default)]
    pub user: String,
    /// S3: the secret key. SFTP: empty with a key known to `ssh`.
    #[serde(default)]
    pub password: String,
    /// S3 only; empty: from the address.
    #[serde(default)]
    pub region: String,
    /// The certificate accepted by the user, none vouching for it (SHA-256).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate: Option<String>,
}

/// A name found in a folder.
pub struct Item {
    pub name: Vec<u8>,
    pub kind: EntryKind,
    pub size: u64,
    /// Nanoseconds.
    pub mtime: i64,
    /// Told by the server.
    pub md5: Option<Md5Sum>,
}

type Md5Sum = [u8; 16];

/// What a folder holds, or why it could not be read; false: stop there.
type Each<'a> = &'a mut dyn FnMut(&[u8], Result<Vec<Item>>) -> bool;

/// Paths are relative to the folder of the source, without `/` at the ends.
trait Store: Send {
    /// Every folder, each after the one that holds it. Fails when the first
    /// cannot be read.
    fn walk(&mut self, each: Each) -> Result<()>;
    /// Reads `len` bytes from `offset` of a file that should have `size`;
    /// `each` returns false to stop.
    fn read(
        &mut self,
        path: &[u8],
        offset: u64,
        len: u64,
        size: u64,
        each: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<()>;

    // To remove copies (see [`act`]).
    /// What a folder holds.
    fn list(&mut self, dir: &[u8]) -> Result<Vec<Item>>;
    /// What is there now, if anything.
    fn stat(&mut self, path: &[u8]) -> Result<Option<Item>> {
        let (dir, name) = match path.iter().rposition(|b| *b == b'/') {
            Some(i) => (&path[..i], &path[i + 1..]),
            None => (&b""[..], path),
        };
        Ok(self.list(dir)?.into_iter().find(|i| i.name == name))
    }
    fn mkdir(&mut self, _path: &[u8]) -> Result<()> {
        bail!(READ_ONLY)
    }
    /// Never replaces what is at `to`.
    fn rename(&mut self, _from: &[u8], _to: &[u8], _is_dir: bool) -> Result<()> {
        bail!(READ_ONLY)
    }
    /// A file, or an empty folder.
    fn remove(&mut self, _path: &[u8], _is_dir: bool) -> Result<()> {
        bail!(READ_ONLY)
    }
}

/// The certificate of the server is vouched for by nobody: the user can
/// accept it, by its digest.
#[derive(Debug)]
pub struct UnknownCertificate(pub String);

impl std::fmt::Display for UnknownCertificate {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "the certificate of this server is not known")
    }
}

impl std::error::Error for UnknownCertificate {}

/// The file is not of the size known.
fn changed() -> anyhow::Error {
    anyhow::anyhow!("changed since it was indexed")
}

fn connect(c: &Config) -> Result<Box<dyn Store>> {
    Ok(match c.kind {
        Kind::Sftp => Box::new(sftp::Sftp::connect(c)?),
        Kind::Webdav => Box::new(webdav::Dav::connect(c)?),
        Kind::S3 => Box::new(s3::Bucket::connect(c)?),
    })
}

/// Reads its first folder.
fn check(c: &Config) -> Result<()> {
    let mut first = None;
    connect(c)?.walk(&mut |_, items| {
        first = Some(items.map(|_| ()));
        false
    })?;
    first.unwrap_or(Ok(()))
}

pub fn is_source(device_id: &str) -> bool {
    device_id.starts_with(SOURCE)
}

// ---------------------------------------------------------------------------
// Settings, in a file of their own: the index can be copied around.

fn file(index_path: &Path) -> PathBuf {
    index_path.with_file_name("sources.json")
}

static FILE: Mutex<()> = Mutex::new(());

fn load(index_path: &Path) -> Result<HashMap<String, Config>> {
    match std::fs::read(file(index_path)) {
        Ok(b) => serde_json::from_slice(&b).context("sources.json"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(e) => Err(e).context("sources.json"),
    }
}

fn save(index_path: &Path, all: &HashMap<String, Config>) -> Result<()> {
    use std::io::Write;
    let path = file(index_path);
    let tmp = path.with_extension("json.new");
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&tmp)?;
    f.write_all(&serde_json::to_vec_pretty(all)?)?;
    f.sync_all()?;
    Ok(std::fs::rename(&tmp, &path)?)
}

fn config(index_path: &Path, device_id: &str) -> Result<Config> {
    load(index_path)?
        .remove(device_id)
        .context("the settings of this source are missing: remove it and add it again")
}

/// Checks that a source answers and records it; returns its id and name.
/// Blocking.
pub fn add(index_path: &Path, mut c: Config) -> Result<(i64, String)> {
    for s in [&mut c.name, &mut c.address, &mut c.user, &mut c.region] {
        *s = s.trim().to_string();
    }
    if c.address.chars().any(char::is_control) || c.user.chars().any(char::is_control) {
        bail!("this address is not valid");
    }
    let place = place(&c)?;
    if c.name.is_empty() {
        c.name = place.clone();
    }
    if let Err(e) = check(&c) {
        if c.kind != Kind::Sftp
            && c.certificate.is_none()
            && http::untrusted(&e)
            && let Some(print) = http::certificate(&http::Base::parse(&c.address)?)
        {
            return Err(UnknownCertificate(print).into());
        }
        return Err(e);
    }
    let mut rand = [0u8; 10];
    getrandom::fill(&mut rand).map_err(|e| anyhow::anyhow!("{e}"))?;
    let device = format!(
        "{SOURCE}{}",
        data_encoding::BASE32_NOPAD.encode(&rand).to_lowercase()
    );
    {
        let _one = FILE.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = load(index_path)?;
        all.insert(device.clone(), c.clone());
        save(index_path, &all)?;
    }
    let idx = Index::open(index_path)?;
    Ok((sync::upsert_node(&idx, &device, &c.name, &place)?, c.name))
}

/// Its address as shown: never with a password.
fn place(c: &Config) -> Result<String> {
    Ok(match c.kind {
        Kind::Sftp => {
            let a = sftp::Address::parse(c)?;
            a.to_string()
        }
        Kind::Webdav | Kind::S3 => http::Base::parse(&c.address)?.to_string(),
    })
}

/// Forgets how to reach it.
pub fn forget(index_path: &Path, device_id: &str) -> Result<()> {
    let _one = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = load(index_path)?;
    if all.remove(device_id).is_some() {
        save(index_path, &all)?;
    }
    roles::allow_source(&Index::open(index_path)?, device_id, false)?;
    Ok(())
}

/// The sources copies can be removed from, if allowed.
pub fn can_remove(index_path: &Path) -> HashSet<String> {
    let all = load(index_path).unwrap_or_default().into_iter();
    all.filter(|(_, c)| c.kind != Kind::S3)
        .map(|(d, _)| d)
        .collect()
}

/// Lets copies be removed from a source, or no longer. Its folder then stops
/// being a safety copy, unless it was given another role. Blocking.
pub fn allow(index_path: &Path, node: &NodeRecord, yes: bool) -> Result<()> {
    let c = config(index_path, &node.device_id)?;
    if yes {
        if c.kind == Kind::S3 {
            bail!(READ_ONLY);
        }
        act::try_out(&c).context("nothing can be moved there")?;
    }
    let idx = Index::open(index_path)?;
    roles::allow_source(&idx, &node.device_id, yes)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Stopping

static STOPPED: Mutex<Option<HashSet<i64>>> = Mutex::new(None);

/// Asks what runs for this source to stop, or lets it start again.
pub fn stop(node_id: i64, yes: bool) {
    let mut s = STOPPED.lock().unwrap_or_else(|e| e.into_inner());
    let s = s.get_or_insert_default();
    if yes {
        s.insert(node_id);
    } else {
        s.remove(&node_id);
    }
}

fn stopped(node_id: i64) -> bool {
    STOPPED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|s| s.contains(&node_id))
}

// ---------------------------------------------------------------------------
// Listing

struct Known {
    id: i64,
    kind: i64,
    size: i64,
    mtime: i64,
}

/// Lists the source and brings its part of the index up to date. `on`: files
/// seen so far. A folder that cannot be read keeps what was known of it.
/// Blocking.
pub fn sync(index_path: &Path, node: &NodeRecord, on: &mut dyn FnMut(u64)) -> Result<ApplyStats> {
    let idx = Index::open(index_path)?;
    let r = list(index_path, &idx, node, on);
    match &r {
        Ok(_) => sync::set_sync_state(&idx, node.id, Some(1), None)?,
        Err(e) => sync::set_sync_state(&idx, node.id, None, Some(&format!("{e:#}")))?,
    }
    r
}

fn list(
    index_path: &Path,
    idx: &Index,
    node: &NodeRecord,
    on: &mut dyn FnMut(u64),
) -> Result<ApplyStats> {
    let c = config(index_path, &node.device_id)?;
    let map = sync::apply_volumes(
        idx,
        node.id,
        &[RemoteVolume {
            remote_id: 1,
            fs_uuid: node.device_id.clone(),
            label: Some(node.name.clone()),
            fs_type: c.kind.as_str().into(),
            total_bytes: None,
            mount_point: "/".into(),
            fs_root: String::new(),
            removable: false,
        }],
    )?;
    let volume = map[&1];

    // What is known, by folder and name.
    let mut known: HashMap<i64, HashMap<Vec<u8>, Known>> = HashMap::new();
    let mut last = 1;
    {
        let mut stmt = idx.connection().prepare(
            "SELECT e.remote_id, p.remote_id, e.name, e.kind, e.size, e.mtime
             FROM entries e JOIN entries p ON p.id = e.parent_id WHERE e.volume_id = ?1",
        )?;
        let mut rows = stmt.query([volume])?;
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            last = last.max(id);
            known.entry(r.get(1)?).or_default().insert(
                r.get(2)?,
                Known {
                    id,
                    kind: r.get(3)?,
                    size: r.get(4)?,
                    mtime: r.get(5)?,
                },
            );
        }
    }
    let entry = |id: i64, parent: Option<i64>, i: &Item| SyncEntry {
        id,
        volume_id: 1,
        parent_id: parent,
        name: i.name.clone(),
        kind: i.kind as i64,
        size: i.size as i64,
        mtime: i.mtime,
        inode: None,
        dev: None,
        nlink: None,
        partial: None,
        full: None,
        media: None,
        sign: None,
        damage: None,
        place: None,
    };
    let mut stats = ApplyStats::default();
    let first = last == 1 && {
        let n: i64 = idx.connection().query_row(
            "SELECT count(*) FROM entries WHERE volume_id = ?1",
            [volume],
            |r| r.get(0),
        )?;
        n == 0
    };

    let mut ids: HashMap<Vec<u8>, i64> = HashMap::from([(Vec::new(), 1)]);
    let mut files = 0;
    let mut result = Ok(());
    let mut fresh: Vec<SyncEntry> = Vec::new();
    let mut gone: Vec<i64> = Vec::new();
    if first {
        let root = Item {
            name: Vec::new(),
            kind: EntryKind::Dir,
            size: 0,
            mtime: 0,
            md5: None,
        };
        fresh.push(entry(1, None, &root));
    }
    let mut sums: HashMap<i64, Md5Sum> = HashMap::new();
    let mut store = connect(&c)?;
    store.walk(&mut |dir, items| {
        if stopped(node.id) {
            result = Err(anyhow::anyhow!("stopped"));
            return false;
        }
        let Some(&parent) = ids.get(dir) else {
            return true;
        };
        let items = match items {
            Ok(i) => i,
            Err(e) => {
                tracing::warn!("{}: {}: {e:#}", node.name, String::from_utf8_lossy(dir));
                return true;
            }
        };
        let mut before = known.remove(&parent).unwrap_or_default();
        let mut seen: HashSet<&[u8]> = HashSet::new();
        for i in &items {
            if !valid(&i.name) || i.name == QUARANTINE || !seen.insert(&i.name) {
                continue;
            }
            files += u64::from(i.kind == EntryKind::File);
            let was = before.remove(&i.name);
            let id = match &was {
                Some(k) if k.kind == i.kind as i64 => k.id,
                _ => {
                    gone.extend(was.iter().map(|k| k.id));
                    last += 1;
                    last
                }
            };
            if !was.is_some_and(|k| {
                k.id == id
                    && (i.kind == EntryKind::Dir || (k.size == i.size as i64 && k.mtime == i.mtime))
            }) {
                fresh.push(entry(id, Some(parent), i));
            }
            if i.kind == EntryKind::Dir {
                ids.insert(join(dir, &i.name), id);
            }
            if let Some(m) = i.md5 {
                sums.insert(id, m);
            }
        }
        gone.extend(before.into_values().map(|k| k.id));
        on(files);
        if fresh.len() + gone.len() > 2000 {
            result = sync::apply_changes(idx, &map, &gone, &fresh, &mut stats).map_err(Into::into);
            fresh.clear();
            gone.clear();
        }
        result.is_ok()
    })?;
    result?;
    sync::apply_changes(idx, &map, &gone, &fresh, &mut stats)?;
    SUMS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default()
        .insert(node.id, sums);
    if first {
        // A copy elsewhere is most often a safety copy: said so on its
        // folder, where it can be changed.
        let root: i64 = idx.connection().query_row(
            "SELECT id FROM entries WHERE volume_id = ?1 AND parent_id IS NULL",
            [volume],
            |r| r.get(0),
        )?;
        roles::set(idx, root, roles::Role::Archive, None)?;
    }
    Ok(stats)
}

/// Names a folder can hold.
fn valid(name: &[u8]) -> bool {
    !name.is_empty() && name != b"." && name != b".." && !name.contains(&b'/') && !name.contains(&0)
}

fn join(dir: &[u8], name: &[u8]) -> Vec<u8> {
    if dir.is_empty() {
        name.to_vec()
    } else {
        [dir, b"/", name].concat()
    }
}

// ---------------------------------------------------------------------------
// Digests

/// Connections used at once.
const READERS: usize = 3;
/// What the last listing of each source (by node) told of its files (by
/// their id there).
static SUMS: Mutex<Option<HashMap<i64, HashMap<i64, Md5Sum>>>> = Mutex::new(None);

/// Failures in a row before giving up: the network is down.
const FAILURES: usize = 5;

struct Job {
    id: i64,
    path: Vec<u8>,
    size: u64,
    mtime: i64,
}

/// Reads the source's files that may have a copy: the ends of those with the
/// size of another file, all of those with the same ends as well. Stops
/// after `budget`; returns how many were read. Blocking.
pub fn digest(index_path: &Path, node: &NodeRecord, budget: Duration) -> Result<u64> {
    let c = config(index_path, &node.device_id)?;
    let until = Instant::now() + budget;
    let mut done = by_md5(index_path, node, &|| {
        Instant::now() < until && !stopped(node.id)
    })?;
    for full in [false, true] {
        let idx = Index::open(index_path)?;
        let sql = if full {
            "SELECT e.id, e.size, e.mtime FROM entries e
             JOIN volumes v ON v.id = e.volume_id
             WHERE v.node_id = ?1 AND e.kind = 0 AND e.size > 0 AND e.full_h IS NULL
               AND e.partial_h IS NOT NULL
               AND EXISTS (SELECT 1 FROM entries o WHERE o.size = e.size AND o.kind = 0
                           AND o.id != e.id AND o.partial_h = e.partial_h)
             ORDER BY e.id"
        } else {
            "SELECT e.id, e.size, e.mtime FROM entries e
             JOIN volumes v ON v.id = e.volume_id
             WHERE v.node_id = ?1 AND e.kind = 0 AND e.size > 0 AND e.partial_h IS NULL
               AND EXISTS (SELECT 1 FROM entries o WHERE o.size = e.size AND o.kind = 0
                           AND o.id != e.id)
             ORDER BY e.id"
        };
        let jobs: Vec<Job> = {
            let mut stmt = idx.connection().prepare(sql)?;
            let rows: Vec<(i64, i64, i64)> = stmt
                .query_map([node.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<std::result::Result<_, _>>()?;
            rows.into_iter()
                .map(|(id, size, mtime)| {
                    Ok(Job {
                        id,
                        path: path_of(&idx, id)?,
                        size: size.max(0) as u64,
                        mtime,
                    })
                })
                .collect::<Result<_>>()?
        };
        if jobs.is_empty() {
            continue;
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let (tx, rx) = std::sync::mpsc::sync_channel(64);
        let go = || Instant::now() < until && !stopped(node.id);
        let r: Result<u64> = std::thread::scope(|s| {
            for _ in 0..READERS.min(jobs.len()) {
                let (tx, next, jobs, c, go) = (tx.clone(), &next, &jobs, &c, &go);
                s.spawn(move || {
                    let mut failures = 0;
                    let mut store = None;
                    while go() {
                        let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(j) = jobs.get(n) else { return };
                        let r = match &mut store {
                            Some(s) => Ok(s),
                            None => connect(c).map(|s| store.insert(s)),
                        }
                        .and_then(|s| read_digest(s.as_mut(), j, full, go));
                        match &r {
                            Ok(_) => failures = 0,
                            Err(_) => {
                                failures += 1;
                                store = None;
                            }
                        }
                        if tx.send((n, r)).is_err() || failures >= FAILURES {
                            return;
                        }
                    }
                });
            }
            drop(tx);
            let mut stored = 0;
            let mut last = None;
            let mut set = idx.connection().prepare(
                "UPDATE entries SET partial_h = ?4, full_h = ?5
                 WHERE id = ?1 AND size = ?2 AND mtime = ?3",
            )?;
            for (n, r) in rx {
                let j = &jobs[n];
                match r {
                    Ok(Some((partial, all))) => {
                        let all = all.as_ref().map(|f| &f[..]);
                        set.execute((j.id, j.size as i64, j.mtime, &partial[..], all))?;
                        stored += 1;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        tracing::debug!(
                            "{}: {}: {e:#}",
                            node.name,
                            String::from_utf8_lossy(&j.path)
                        );
                        last = Some(e);
                    }
                }
            }
            match last {
                Some(e) if stored == 0 => Err(e),
                _ => Ok(stored),
            }
        });
        done += r?;
    }
    Ok(done)
}

/// Finds the copies on this machine of files whose MD5 is known, without
/// reading them there: a removal still reads both.
fn by_md5(index_path: &Path, node: &NodeRecord, go: &dyn Fn() -> bool) -> Result<u64> {
    let sums = SUMS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|s| s.remove(&node.id))
        .unwrap_or_default();
    if sums.is_empty() {
        return Ok(0);
    }
    let idx = Index::open(index_path)?;
    let mut by_size: HashMap<i64, Vec<(i64, i64, Md5Sum)>> = HashMap::new();
    {
        let mut stmt = idx.connection().prepare(
            "SELECT e.id, e.size, e.mtime, e.remote_id FROM entries e
             JOIN volumes v ON v.id = e.volume_id
             WHERE v.node_id = ?1 AND e.kind = 0 AND e.size > 0 AND e.partial_h IS NULL",
        )?;
        let mut rows = stmt.query([node.id])?;
        while let Some(r) = rows.next()? {
            if let Some(m) = sums.get(&r.get(3)?) {
                let of = by_size.entry(r.get(1)?).or_default();
                of.push((r.get(0)?, r.get(2)?, *m));
            }
        }
    }
    let locator = VolumeLocator::new(&idx)?;
    let mut resolver = PathResolver::new(&idx);
    let mut here = idx.connection().prepare(
        "SELECT volume_id, parent_id, name FROM entries
         WHERE size = ?1 AND kind = 0 AND remote_id IS NULL AND parent_id IS NOT NULL",
    )?;
    let mut set = idx.connection().prepare(
        "UPDATE entries SET partial_h = ?4, full_h = ?5
         WHERE id = ?1 AND size = ?2 AND mtime = ?3",
    )?;
    let mut done = 0;
    for (size, mut there) in by_size {
        let files: Vec<(i64, i64, Vec<u8>)> = here
            .query_map([size], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<std::result::Result<_, _>>()?;
        for (volume, parent, name) in files {
            if there.is_empty() {
                break;
            }
            if !go() {
                return Ok(done);
            }
            let rel = resolver.child(parent, &name)?;
            let Some(path) = locator.resolve(volume, &rel) else {
                continue;
            };
            let Ok((md5, partial, full)) = digests_here(&path, size as u64) else {
                continue;
            };
            for (id, mtime, _) in there.extract_if(.., |t| t.2 == md5) {
                set.execute((id, size, mtime, &partial[..], &full[..]))?;
                done += 1;
            }
        }
    }
    Ok(done)
}

/// All the digests of a file of this machine, read once.
fn digests_here(path: &Path, size: u64) -> Result<(Md5Sum, hash::Partial, hash::Full)> {
    use md5::Digest;
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let (mut md5, mut all, mut ends) = (
        md5::Md5::new(),
        blake3::Hasher::new(),
        hash::Ends::new(size),
    );
    let mut buf = vec![0; 1 << 20];
    let mut at = 0;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        md5.update(&buf[..n]);
        all.update(&buf[..n]);
        ends.add_at(at, &buf[..n]);
        at += n as u64;
    }
    if at != size {
        return Err(changed());
    }
    let full = *all.finalize().as_bytes();
    let partial = if size > hash::SMALL_FILE {
        ends.finish()
    } else {
        hash::truncate(&full)
    };
    Ok((md5.finalize().into(), partial, full))
}

type Digests = (hash::Partial, Option<hash::Full>);

/// The same digests as [`gemello_core::hash`] makes of a local file. `None`:
/// stopped.
fn read_digest(
    store: &mut dyn Store,
    j: &Job,
    full: bool,
    go: &dyn Fn() -> bool,
) -> Result<Option<Digests>> {
    let mut part = |offset: u64, len: u64, h: &mut dyn FnMut(&[u8])| -> Result<bool> {
        let (mut got, mut on) = (0, true);
        store.read(&j.path, offset, len, j.size, &mut |b| {
            got += b.len() as u64;
            h(b);
            // Long files are left, not the last bytes of a short one.
            on = go() || got == len;
            on
        })?;
        if on && got != len {
            return Err(changed());
        }
        Ok(on)
    };
    let mut ends = hash::Ends::new(j.size);
    if !full && j.size > hash::SMALL_FILE {
        let b = hash::PARTIAL_BLOCK;
        let on = part(0, b, &mut |d| ends.add(d))? && part(j.size - b, b, &mut |d| ends.add(d))?;
        return Ok(on.then(|| (ends.finish(), None)));
    }
    let mut all = blake3::Hasher::new();
    let mut at = 0u64;
    let on = part(0, j.size, &mut |d| {
        all.update(d);
        ends.add_at(at, d);
        at += d.len() as u64;
    })?;
    let whole: hash::Full = *all.finalize().as_bytes();
    let partial = if j.size > hash::SMALL_FILE {
        ends.finish()
    } else {
        hash::truncate(&whole)
    };
    Ok(on.then_some((partial, Some(whole))))
}

fn path_of(idx: &Index, entry: i64) -> Result<Vec<u8>> {
    let mut stmt = idx
        .connection()
        .prepare_cached("SELECT name, parent_id FROM entries WHERE id = ?1")?;
    let mut path = Vec::new();
    let mut at = entry;
    loop {
        let (name, parent): (Vec<u8>, Option<i64>) =
            stmt.query_row([at], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let Some(p) = parent else { return Ok(path) };
        path = if path.is_empty() {
            name
        } else {
            join(&name, &path)
        };
        at = p;
    }
}

// ---------------------------------------------------------------------------
// Reading a file

/// The source holding a volume, if it is one.
pub(crate) fn of_volume(index_path: &Path, volume_id: i64) -> Result<Option<Config>> {
    let idx = Index::open(index_path)?;
    let v = idx.volumes()?.into_iter().find(|v| v.id == volume_id);
    match v.filter(|v| is_source(&v.fs_uuid)) {
        Some(v) => config(index_path, &v.fs_uuid).map(Some),
        None => Ok(None),
    }
}

/// `(path, size)` of a file of a source, by its id there.
fn target(index_path: &Path, volume_id: i64, id: i64) -> Result<(Vec<u8>, u64)> {
    let idx = Index::open(index_path)?;
    let (entry, size): (i64, i64) = idx.connection().query_row(
        "SELECT id, size FROM entries WHERE volume_id = ?1 AND remote_id = ?2 AND kind = 0",
        [volume_id, id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok((path_of(&idx, entry)?, size.max(0) as u64))
}

/// Reads part of a file, for the pages: `each` takes the bytes and returns
/// false to stop. Blocking.
pub(crate) fn read(
    index_path: &Path,
    c: &Config,
    volume_id: i64,
    id: i64,
    (offset, len): (u64, u64),
    each: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<()> {
    let (path, size) = target(index_path, volume_id, id)?;
    if len == 0 {
        return Ok(());
    }
    connect(c)?.read(&path, offset, len, size, each)
}

/// Fetches a file (not a large one) and has `look` look at it. Blocking.
pub(crate) fn with_file<T>(
    index_path: &Path,
    c: &Config,
    volume_id: i64,
    id: i64,
    look: impl FnOnce(&Path) -> T,
) -> Result<T> {
    use std::io::Write;
    let (path, size) = target(index_path, volume_id, id)?;
    if size > PREVIEW_MAX {
        bail!("too large to be fetched");
    }
    let name = path.rsplit(|b| *b == b'/').next().unwrap_or_default();
    let name = String::from_utf8_lossy(name);
    let ext: String = name
        .rsplit_once('.')
        .map(|(_, e)| e.chars().filter(char::is_ascii_alphanumeric).collect())
        .unwrap_or_default();
    let tmp = tempfile::Builder::new()
        .prefix("gemello-")
        .suffix(&format!(".{ext}"))
        .tempfile()?;
    let mut f = tmp.as_file();
    let mut failed = None;
    if size > 0 {
        connect(c)?.read(&path, 0, size, size, &mut |b| match f.write_all(b) {
            Ok(()) => true,
            Err(e) => {
                failed = Some(e);
                false
            }
        })?;
    }
    if let Some(e) = failed {
        return Err(e.into());
    }
    Ok(look(tmp.path()))
}

#[cfg(test)]
mod tests;
