//! Folders that are nearly the same: most of their files are common, a few
//! are missing on one side or the other. And what it takes to make one of
//! them hold everything, so that the other can go.
//!
//! No sampling: for each folder with enough duplicates, the folders holding
//! copies of its files are weighed by what they hold of it, exactly.

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::dupes::is_junk;
use crate::index::{Index, IndexError};
use crate::ops::OpError;
use crate::paths::{PathResolver, VolumeLocator};
use crate::roles::{Role, Roles};
use crate::twins::{Marks, Tree, TwinDir, digest_of};
use crate::util::{hex, now_secs};

/// Both hold about the same files: what is common, of the bigger one.
const NEAR: f64 = 0.6;
/// Most of the files of one are in the other, which holds more.
const MOSTLY: f64 = 0.8;
/// Folders holding more files are looked into rather than weighed.
const MAX_FILES: usize = 20_000;
/// Files looked at in all: what takes the most room goes first.
const MAX_WORK: usize = 3_000_000;
/// Contents found in more places say nothing of two folders.
const MAX_PLACES: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NearKind {
    /// Two versions of the same folder.
    Alike,
    /// `a` is mostly, or wholly, inside `b`, which holds more.
    Inside,
}

#[derive(Debug, Clone, Serialize)]
pub struct Near {
    pub kind: NearKind,
    pub a: TwinDir,
    pub b: TwinDir,
    pub a_files: u64,
    pub a_bytes: u64,
    pub b_files: u64,
    pub b_bytes: u64,
    /// Files of `a` whose content is in `b`.
    pub common_files: u64,
    pub common_bytes: u64,
    /// Files whose content is missing on the other side.
    pub only_a: u64,
    pub only_a_bytes: u64,
    pub only_b: u64,
    pub only_b_bytes: u64,
    /// To say it is not worth showing (see [`crate::triage::dismiss`]).
    pub key: String,
}

type Digest = [u8; 32];

struct File {
    size: u64,
    full: Option<Digest>,
}

/// Best first.
pub fn find_near(index: &Index, min_bytes: u64) -> Result<Vec<Near>, IndexError> {
    let conn = &index.conn;
    let tree = Tree::load(conn)?;
    let roles = Roles::load(index)?;
    let dismissed: HashSet<String> = crate::triage::dismissed(index)?.into_iter().collect();
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let volumes: HashMap<i64, String> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect();

    let wanted = |i: u32| {
        let n = &tree.nodes[i as usize];
        n.bytes >= min_bytes.max(1) && n.files >= 3 && n.dup_bytes * 2 >= n.bytes
    };
    // From the top of each branch down to what is alike.
    let mut tops: Vec<u32> = (0..tree.nodes.len() as u32)
        .filter(|&i| {
            let p = tree.nodes[i as usize].parent;
            wanted(i) && (p == u32::MAX || !wanted(p))
        })
        .collect();
    tops.sort_by_key(|&i| std::cmp::Reverse(tree.nodes[i as usize].dup_bytes));
    let mut work: VecDeque<u32> = tops.into();

    let mut by_content: HashMap<(u64, u64), Vec<u32>> = HashMap::new();
    for (i, n) in tree.nodes.iter().enumerate() {
        by_content
            .entry((n.content, n.bytes))
            .or_default()
            .push(i as u32);
    }
    by_content.retain(|_, v| v.len() > 1);

    let mut files_in = conn.prepare(
        "SELECT name, size, full_h FROM entries WHERE parent_id = ?1 AND kind = 0 AND ignored = 0",
    )?;
    let mut copies_of = conn
        .prepare("SELECT parent_id FROM entries WHERE full_h = ?1 AND kind = 0 AND ignored = 0")?;
    // The files below a folder; none when they are too many.
    let mut files = |dir: u32, own: Option<&mut Marks>| -> Result<Option<Vec<File>>, IndexError> {
        let mut own = own;
        let mut out = Vec::new();
        let mut todo = vec![dir];
        while let Some(i) = todo.pop() {
            if let Some(m) = own.as_deref_mut() {
                m.set(i);
            }
            todo.extend_from_slice(tree.inside(i));
            let mut rows = files_in.query([tree.ids[i as usize]])?;
            while let Some(r) = rows.next()? {
                if is_junk(r.get_ref(0)?.as_blob().unwrap_or_default()) {
                    continue;
                }
                out.push(File {
                    size: r.get::<_, i64>(1)?.max(0) as u64,
                    full: digest_of(r.get_ref(2)?),
                });
            }
            if out.len() > MAX_FILES {
                return Ok(None);
            }
        }
        Ok(Some(out))
    };

    let mut own = Marks::new(tree.nodes.len());
    let mut held = Marks::new(tree.nodes.len());
    let mut done = 0usize;
    // Where each content is, kept from one folder to the next: a slice of
    // `parents`. MAX_WORK bounds both.
    let mut places: HashMap<Digest, (u32, u32)> = HashMap::new();
    let mut parents: Vec<u32> = Vec::new();
    let mut found: Vec<(u32, u32, NearKind, u64)> = Vec::new();
    while let Some(dir) = work.pop_front() {
        let me = &tree.nodes[dir as usize];
        let down = |work: &mut VecDeque<u32>| {
            work.extend(tree.inside(dir).iter().copied().filter(|&c| wanted(c)));
        };
        // Only wraps a sub-folder, or is too big to be one thing.
        let wraps = tree.inside(dir).iter().any(|&c| {
            let c = &tree.nodes[c as usize];
            c.bytes == me.bytes && c.files == me.files
        });
        if wraps || me.files as usize > MAX_FILES {
            down(&mut work);
            continue;
        }
        // The very same folder elsewhere: shown with the twins.
        if by_content.get(&(me.content, me.bytes)).is_some_and(|v| {
            v.iter()
                .any(|&o| !tree.is_within(o, dir) && !tree.is_within(dir, o))
        }) {
            continue;
        }
        if done > MAX_WORK {
            break;
        }
        own.clear();
        let Some(mine) = files(dir, Some(&mut own))? else {
            down(&mut work);
            continue;
        };
        done += mine.len();
        let mut contents: HashMap<Digest, u64> = HashMap::new();
        let (mut all_n, mut all_bytes) = (0u64, 0u64);
        for f in mine.iter().filter(|f| f.size > 0) {
            match f.full {
                Some(h) if contents.insert(h, f.size).is_some() => {}
                _ => {
                    all_n += 1;
                    all_bytes += f.size;
                }
            }
        }
        // What each folder outside holds of it.
        let mut weight: HashMap<u32, (u64, u64)> = HashMap::new();
        for (h, size) in &contents {
            held.clear();
            let (from, to) = match places.get(h) {
                Some(&at) => at,
                None => {
                    let from = parents.len();
                    let mut rows = copies_of.query([&h[..]])?;
                    while parents.len() - from < MAX_PLACES
                        && let Some(r) = rows.next()?
                    {
                        let at = r.get::<_, Option<i64>>(0)?.and_then(|p| tree.find(p));
                        parents.extend(at);
                    }
                    // Several in one folder count once.
                    parents[from..].sort_unstable();
                    let mut last = None;
                    let mut end = from;
                    for i in from..parents.len() {
                        if last != Some(parents[i]) {
                            last = Some(parents[i]);
                            parents[end] = parents[i];
                            end += 1;
                        }
                    }
                    parents.truncate(end);
                    let at = (from as u32, end as u32);
                    places.insert(*h, at);
                    at
                }
            };
            for &at in &parents[from as usize..to as usize] {
                if own.has(at) {
                    continue;
                }
                for p in tree.up(at) {
                    if !held.set(p) {
                        break;
                    }
                    let w = weight.entry(p).or_default();
                    w.0 += 1;
                    w.1 += size;
                }
            }
        }
        let share = |n: u64, of: u64| n as f64 / of.max(1) as f64;
        let mut alike: Option<(f64, u32)> = None;
        let mut inside: Option<(f64, u32)> = None;
        for (&p, &(n, bytes)) in &weight {
            if tree.is_within(dir, p) {
                continue; // holds the folder itself
            }
            let it = &tree.nodes[p as usize];
            // The smaller share of the two: neither one big file nor many
            // tiny ones make folders alike.
            let both = share(n, all_n.max(it.files)).min(share(bytes, all_bytes.max(it.bytes)));
            let mine = share(n, all_n).min(share(bytes, all_bytes));
            // As good: the deepest, the folder itself rather than what holds it.
            let better = |now: Option<(f64, u32)>, s: f64| match now {
                None => true,
                Some((t, q)) => {
                    let d = |i: u32| (tree.nodes[i as usize].depth, tree.ids[i as usize]);
                    s > t + 1e-9 || (s > t - 1e-9 && d(p) > d(q))
                }
            };
            if both >= NEAR && better(alike, both) {
                alike = Some((both, p));
            }
            // A whole disk "holds" anything.
            if mine >= MOSTLY && it.parent != u32::MAX && better(inside, mine) {
                inside = Some((mine, p));
            }
        }
        let best = alike
            .map(|(_, p)| (p, NearKind::Alike))
            .or(inside.map(|(_, p)| (p, NearKind::Inside)));
        let Some((p, kind)) = best else {
            down(&mut work);
            continue;
        };
        let common = weight[&p].1;
        // All of it in one sub-folder: that is the one to show.
        match tree
            .inside(dir)
            .iter()
            .find(|&&c| wanted(c) && tree.nodes[c as usize].dup_bytes >= common)
        {
            Some(&c) => work.push_front(c),
            None => found.push((dir, p, kind, common)),
        }
    }

    found.sort_by_key(|f| (std::cmp::Reverse(f.3), f.0, f.1));
    let mut kept: Vec<(u32, u32)> = Vec::new();
    let mut out = Vec::new();
    let related = |x: u32, y: u32| tree.is_within(x, y) || tree.is_within(y, x);
    for (a, b, kind, _) in found {
        // Seen from the other side, or from a folder above.
        if kept
            .iter()
            .any(|&(x, y)| (related(a, x) && related(b, y)) || (related(a, y) && related(b, x)))
        {
            continue;
        }
        kept.push((a, b));
        let mut describe = |i: u32| -> Result<TwinDir, IndexError> {
            let (id, volume_id) = (tree.ids[i as usize], tree.nodes[i as usize].volume);
            let loc = locator.locate(volume_id, &resolver.dir(id)?);
            Ok(TwinDir {
                entry_id: id,
                volume_id,
                volume: volumes.get(&volume_id).cloned().unwrap_or_default(),
                online: loc.online,
                remote: loc.remote,
                path: loc.path,
                variant: 0,
            })
        };
        let (da, db) = (describe(a)?, describe(b)?);
        // A backup looks like what it saves: on purpose.
        let on_purpose = |d: &TwinDir| roles.of(d.volume_id, &d.path).is_some_and(Role::expected);
        if on_purpose(&da) || on_purpose(&db) {
            continue;
        }
        let digest = |i: u32| -> Result<String, IndexError> {
            Ok(hex(&conn.query_row(
                "SELECT content_h FROM dir_digests WHERE entry_id = ?1",
                [tree.ids[i as usize]],
                |r| r.get::<_, Vec<u8>>(0),
            )?))
        };
        let mut both = [digest(a)?, digest(b)?];
        both.sort();
        let key = format!("near:{}", both.concat());
        if dismissed.contains(&key) {
            continue;
        }
        let (na, nb) = (&tree.nodes[a as usize], &tree.nodes[b as usize]);
        let fa = files(a, None)?.unwrap_or_default();
        let set = |v: &[File]| -> HashSet<Digest> { v.iter().filter_map(|f| f.full).collect() };
        let missing = |v: &[File], there: &HashSet<Digest>| {
            v.iter()
                .filter(|f| f.size > 0 && f.full.is_none_or(|h| !there.contains(&h)))
                .fold((0, 0), |(n, b), f| (n + 1, b + f.size))
        };
        let (only_a, only_b) = match files(b, None)? {
            Some(fb) => (missing(&fa, &set(&fb)), missing(&fb, &set(&fa))),
            None => {
                // Too many: each content of `a` looked for in it.
                let mut there = HashSet::new();
                for h in set(&fa) {
                    let mut rows = copies_of.query([&h[..]])?;
                    while let Some(r) = rows.next()? {
                        let at = r.get::<_, Option<i64>>(0)?.and_then(|p| tree.find(p));
                        if at.is_some_and(|at| tree.is_within(at, b)) {
                            there.insert(h);
                            break;
                        }
                    }
                }
                let a = missing(&fa, &there);
                let common = (fa.len() as u64 - a.0, na.bytes.saturating_sub(a.1));
                let rest = |x: u64, y: u64| x.saturating_sub(y);
                (a, (rest(nb.files, common.0), rest(nb.bytes, common.1)))
            }
        };
        let total = fa.iter().filter(|f| f.size > 0);
        let (n, bytes) = total.fold((0u64, 0u64), |(n, b), f| (n + 1, b + f.size));
        out.push(Near {
            kind,
            a: da,
            b: db,
            a_files: na.files,
            a_bytes: na.bytes,
            b_files: nb.files,
            b_bytes: nb.bytes,
            common_files: n - only_a.0,
            common_bytes: bytes - only_a.1,
            only_a: only_a.0,
            only_a_bytes: only_a.1,
            only_b: only_b.0,
            only_b_bytes: only_b.1,
            key,
        });
    }
    Ok(out)
}

/// A file to add to a folder, and where in it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Missing {
    /// Path in the folder it comes from, then in the one it goes to.
    pub from: String,
    pub to: String,
    pub size: u64,
}

/// The files of `from` whose content is nowhere in `into`: they keep their
/// place, or get a number when another file has it.
pub fn missing(index: &Index, from: i64, into: i64) -> Result<Vec<Missing>, IndexError> {
    let there = crate::report::files_below(index, into)?;
    let mut taken: HashSet<String> = there.iter().map(|f| f.rel.to_lowercase()).collect();
    let mut known: HashSet<Vec<u8>> = there.into_iter().filter_map(|f| f.hash).collect();
    let mut mine = crate::report::files_below(index, from)?;
    mine.sort_by(|a, b| a.rel.cmp(&b.rel));
    let mut out = Vec::new();
    for f in mine {
        // Once is enough for files that are the same.
        if f.size == 0 || f.hash.is_some_and(|h| !known.insert(h)) {
            continue;
        }
        let (stem, ext) = match f.rel.rfind('.') {
            Some(i) if i > f.rel.rfind('/').map_or(0, |s| s + 1) => f.rel.split_at(i),
            _ => (f.rel.as_str(), ""),
        };
        let mut to = f.rel.clone();
        let mut n = 2;
        while !taken.insert(to.to_lowercase()) {
            to = format!("{stem} ({n}){ext}");
            n += 1;
        }
        out.push(Missing {
            from: f.rel,
            to,
            size: f.size,
        });
    }
    Ok(out)
}

/// Queues the copy into `into` of all that only `from` holds: then `from`
/// can go, nothing is lost.
pub fn complete(index: &Index, from: i64, into: i64) -> Result<i64, OpError> {
    const MAX: usize = 20_000;
    let bad = |m: &str| Err(OpError::Invalid(m.into()));
    let folder = |id| crate::browse::details(index, id).map(|d| d.filter(|d| d.dir));
    let (Some(a), Some(b)) = (folder(from)?, folder(into)?) else {
        return bad("no such folder");
    };
    if crate::ops::inside(index, from, into)? || crate::ops::inside(index, into, from)? {
        return bad("one of these folders is inside the other");
    }
    let items = missing(index, from, into)?;
    if items.is_empty() {
        return bad("nothing is missing");
    }
    if items.len() > MAX {
        return bad("too many files are missing");
    }
    index.conn.execute(
        "INSERT INTO ops (kind, entry_id, dest_id, src, dest, bytes, status, items, created)
         VALUES ('merge', ?1, ?2, ?3, ?4, ?5, 'queued', ?6, ?7)",
        rusqlite::params![
            from,
            into,
            a.path,
            b.path,
            items.iter().map(|i| i.size).sum::<u64>() as i64,
            serde_json::to_string(&items).unwrap_or_default(),
            now_secs()
        ],
    )?;
    Ok(index.conn.last_insert_rowid())
}
