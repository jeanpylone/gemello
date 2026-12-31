//! Folders that take a lot of room with many small files (a game, a project,
//! years of photos): the list of big files ([`crate::big`]) misses them.
//!
//! Only one folder is proposed for the same files, at the level that makes
//! sense to act on: going down from each disk, a folder is split into its
//! big sub-folders unless most of its small files are spread out in it, or
//! it looks like one thing (a program, a project).

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, params};

use crate::big::{BigCopy, BigFile, BigList, Sort, cart_entries};
use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::plan::within;
use crate::tags::{KEEP, PROTECTED, tagged_folders};

/// Files from this size are in the list of big files: they do not count to
/// find the folders.
pub const BIG_FILE: u64 = 100 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BigDir {
    pub entry_id: i64,
    pub bytes: u64,
    pub files: u64,
    /// Bytes of its files that have a copy somewhere.
    pub dup_bytes: u64,
    /// Latest modification of a file in it (nanoseconds).
    pub mtime: i64,
}

struct Node {
    id: i64,
    name: Vec<u8>,
    parent: Option<usize>,
    children: Vec<usize>,
    bytes: u64,
    files: u64,
    dup: u64,
    small: u64,
    /// Only there to hold a folder that was added: never read itself.
    placeholder: bool,
}

/// Where people keep things: split, never proposed as one.
const HOMES: [&str; 3] = ["home", "homes", "Users"];

/// Where stores put programs: each of them is one thing.
const STORES: [&str; 5] = [
    "steamapps",
    "Steam",
    "SteamLibrary",
    "XboxGames",
    "WindowsApps",
];

/// Names of files that mean "this folder is one thing".
const MARKERS: [&str; 15] = [
    ".git",
    "package.json",
    "Cargo.toml",
    "composer.json",
    "pom.xml",
    "go.mod",
    "CMakeLists.txt",
    "Makefile",
    "pyproject.toml",
    "Gemfile",
    // Games: Epic, Unreal, Steam, Xbox, EA.
    ".egstore",
    "Binaries",
    "steam_appid.txt",
    "MicrosoftGame.config",
    "__Installer",
];

/// The folders holding at least `min` bytes in files under `big_file`
/// (biggest first). Reads the whole index: to be kept until the next analysis.
pub fn find(index: &Index, min: u64, big_file: u64) -> Result<Vec<BigDir>, IndexError> {
    let min = min.max(1);
    let mut nodes: Vec<Node> = Vec::new();
    let mut at: HashMap<i64, usize> = HashMap::new();
    let mut parents: Vec<Option<i64>> = Vec::new();
    {
        let mut stmt = index.conn.prepare(
            "SELECT e.id, e.parent_id, e.name, e.mtime, d.total_bytes - d.shared_bytes - d.held_bytes, d.file_count, d.dup_bytes
             FROM dir_digests d JOIN entries e ON e.id = d.entry_id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let id = r.get(0)?;
            let bytes = r.get::<_, i64>(4)?.max(0) as u64;
            at.insert(id, nodes.len());
            parents.push(r.get(1)?);
            nodes.push(Node {
                id,
                name: r.get(2)?,
                parent: None,
                children: Vec::new(),
                bytes,
                files: r.get::<_, i64>(5)?.max(0) as u64,
                dup: r.get::<_, i64>(6)?.max(0) as u64,
                small: bytes,
                placeholder: r.get::<_, i64>(3)? == 0,
            });
        }
    }
    let mut roots = Vec::new();
    for (i, p) in parents.into_iter().enumerate() {
        match p.and_then(|p| at.get(&p).copied()) {
            Some(p) => {
                nodes[i].parent = Some(p);
                nodes[p].children.push(i);
            }
            None => roots.push(i),
        }
    }
    {
        let mut stmt = index.conn.prepare(
            "SELECT parent_id, name, size FROM entries
             WHERE kind = 0 AND size >= ?1 AND NOT ignored",
        )?;
        let mut rows = stmt.query([big_file.min(i64::MAX as u64) as i64])?;
        while let Some(r) = rows.next()? {
            if crate::dupes::is_junk(r.get_ref(1)?.as_blob().unwrap_or_default()) {
                continue;
            }
            let size = r.get::<_, i64>(2)?.max(0) as u64;
            let mut up = at.get(&r.get(0)?).copied();
            while let Some(i) = up {
                nodes[i].small = nodes[i].small.saturating_sub(size);
                up = nodes[i].parent;
            }
        }
    }

    let mut found: Vec<usize> = Vec::new();
    let mut todo = roots.clone();
    while let Some(i) = todo.pop() {
        let n = &nodes[i];
        if n.small < min {
            continue;
        }
        let kids: Vec<usize> = n
            .children
            .iter()
            .copied()
            .filter(|&c| nodes[c].small >= min)
            .collect();
        let name = String::from_utf8_lossy(&n.name);
        let in_homes = n
            .parent
            .is_some_and(|p| HOMES.iter().any(|h| nodes[p].name == h.as_bytes()));
        let parent_is = |name: &str| n.parent.is_some_and(|p| nodes[p].name == name.as_bytes());
        let container = n.parent.is_none()
            || STORES.contains(&name.as_ref())
            || (name == "common" && parent_is("steamapps"))
            || n.placeholder
            || in_homes
            || HOMES.contains(&name.as_ref())
            // The administrator's own folder, at the top of a system disk.
            || (name == "root" && n.parent.is_some_and(|p| nodes[p].parent.is_none()))
            || crate::alerts::is_transit_name(&name);
        let program = parent_is("common") || parent_is("XboxGames") || parent_is("WindowsApps");
        if !container && (program || one_thing(index, n.id)?) {
            found.push(i);
            continue;
        }
        let spread = n.small
            - kids
                .iter()
                .map(|&k| nodes[k].small)
                .sum::<u64>()
                .min(n.small);
        // Months, days, numbered parts: the folder above is what people know.
        let parts = !kids.is_empty() && kids.iter().all(|&k| is_part(&nodes[k].name));
        // Mostly big files: they are listed themselves.
        let worth = n.small >= n.bytes / 4;
        if !container && worth && (kids.is_empty() || parts || spread >= n.small / 2) {
            found.push(i);
        } else {
            todo.extend(kids);
        }
    }

    // When each was last touched: its files are read once, in table order.
    let mut owner: Vec<Option<u32>> = vec![None; nodes.len()];
    for (k, &i) in found.iter().enumerate() {
        let mut below = vec![i];
        while let Some(j) = below.pop() {
            owner[j] = Some(k as u32);
            below.extend(&nodes[j].children);
        }
    }
    let mut mtimes = vec![0i64; found.len()];
    if !found.is_empty() {
        let mut stmt = index.conn.prepare(
            "SELECT parent_id, mtime FROM entries NOT INDEXED WHERE kind = 0 AND NOT ignored",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            if let Some(k) = at.get(&r.get(0)?).and_then(|&i| owner[i]) {
                let m = &mut mtimes[k as usize];
                *m = (*m).max(r.get(1)?);
            }
        }
    }
    let mut out: Vec<BigDir> = found
        .iter()
        .zip(mtimes)
        .map(|(&i, mtime)| BigDir {
            entry_id: nodes[i].id,
            bytes: nodes[i].bytes,
            files: nodes[i].files,
            dup_bytes: nodes[i].dup,
            mtime,
        })
        .collect();
    out.sort_by_key(|d| (std::cmp::Reverse(d.bytes), d.entry_id));
    Ok(out)
}

/// `03`, `720`, or a camera's own `113D7100`, `100CANON`.
fn is_part(name: &[u8]) -> bool {
    let digits = name.iter().take_while(|b| b.is_ascii_digit()).count();
    (digits == name.len() && (1..=3).contains(&digits))
        || (name.len() == 8
            && (3..8).contains(&digits)
            && name
                .iter()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_'))
}

/// A program or a project: its parts make no sense apart.
fn one_thing(index: &Index, dir: i64) -> Result<bool, IndexError> {
    let mut stmt = index
        .conn
        .prepare_cached("SELECT name FROM entries WHERE parent_id = ?1 LIMIT 5000")?;
    let mut rows = stmt.query([dir])?;
    while let Some(r) = rows.next()? {
        let name: Vec<u8> = r.get(0)?;
        let name = String::from_utf8_lossy(&name);
        if MARKERS.contains(&name.as_ref()) {
            return Ok(true);
        }
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
        if matches!(
            ext.as_deref(),
            Some("exe" | "dll" | "so" | "dylib" | "pak" | "x86_64" | "asar")
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Games sit in application folders, but each is the user's to remove.
fn is_system(path: &str) -> bool {
    let p = path.replace('\\', "/");
    let game = ["/steamapps/common/", "/XboxGames/"]
        .iter()
        .any(|g| p.contains(g));
    !game && crate::alerts::is_system_path(path)
}

pub struct DirOptions {
    /// Only those not modified since (seconds).
    pub older_than: Option<i64>,
    pub system: bool,
    pub sort: Sort,
    pub offset: usize,
    pub limit: usize,
}

/// The rows to show for `found` ([`find`]), without the folders kept on
/// purpose (tag Keep or Protected on them, above or inside).
pub fn list(index: &Index, found: &[BigDir], o: &DirOptions) -> Result<BigList, IndexError> {
    let mut kept = tagged_folders(index, KEEP)?;
    kept.extend(tagged_folders(index, PROTECTED)?);
    let in_cart = cart_entries(index)?;
    let names: HashMap<i64, String> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect();
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let before = o.older_than.map(|s| s.saturating_mul(1_000_000_000));
    let (mut files, mut hidden_system) = (Vec::new(), 0);
    for d in found {
        if before.is_some_and(|b| d.mtime >= b) {
            continue;
        }
        // The list may be older than the index.
        let vol: Option<i64> = index
            .conn
            .query_row(
                "SELECT volume_id FROM entries WHERE id = ?1 AND kind = 1",
                [d.entry_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(vol) = vol else { continue };
        let loc = locator.locate(vol, &resolver.dir(d.entry_id)?);
        if kept
            .iter()
            .any(|(v, p)| *v == vol && (within(&loc.path, p) || within(p, &loc.path)))
        {
            continue;
        }
        let system = is_system(&loc.path);
        if system && !o.system {
            hidden_system += 1;
            continue;
        }
        files.push(BigFile {
            key: format!("dir:{}", d.entry_id),
            name: loc
                .path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .to_string(),
            kind: "folder",
            size: d.bytes,
            mtime: d.mtime,
            copies: vec![BigCopy {
                entry_id: d.entry_id,
                volume: names.get(&vol).cloned().unwrap_or_default(),
                online: loc.online,
                remote: loc.remote,
                path: loc.path,
                system,
            }],
            system,
            cart_grp: in_cart.get(&d.entry_id).copied(),
            files: Some(d.files),
            elsewhere: Some(d.dup_bytes),
            deleted: None,
            hash: None,
        });
    }
    if o.sort == Sort::Oldest {
        files.sort_by_key(|f| f.mtime);
    }
    Ok(BigList {
        total: files.len(),
        total_bytes: files.iter().map(|f| f.size).sum(),
        files: files
            .into_iter()
            .skip(o.offset)
            .take(o.limit.max(1))
            .collect(),
        hidden_system,
    })
}

/// A folder holds a content that must never be lost (tag Protected).
pub(crate) fn holds_protected(index: &Index, dir: i64) -> Result<bool, IndexError> {
    let contents: HashSet<Vec<u8>> = index
        .conn
        .prepare(
            "SELECT c.full_h FROM content_tags c JOIN tags t ON t.id = c.tag_id
             WHERE t.builtin = ?1",
        )?
        .query_map([PROTECTED], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    if contents.is_empty() {
        return Ok(false);
    }
    let mut stmt = index.conn.prepare(
        "WITH RECURSIVE t(id) AS (
           SELECT ?1 UNION ALL SELECT e.id FROM entries e JOIN t ON e.parent_id = t.id WHERE e.kind = 1)
         SELECT e.full_h FROM t JOIN entries e ON e.parent_id = t.id
         WHERE e.kind = 0 AND e.full_h IS NOT NULL",
    )?;
    let mut rows = stmt.query(params![dir])?;
    while let Some(r) = rows.next()? {
        if contents.contains(r.get_ref(0)?.as_blob().unwrap_or_default()) {
            return Ok(true);
        }
    }
    Ok(false)
}
