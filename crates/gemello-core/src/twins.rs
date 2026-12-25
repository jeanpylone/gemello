//! Directory digests and twin folders (SPEC F4).
//!
//! Two digests per directory, computed bottom-up in one pass:
//!
//! - **content**: an order-independent multiset hash of the identities of all
//!   files in the subtree (lane-wise wrapping sum of their digests). Equal for
//!   folders holding the same files, whatever their names and layout.
//! - **strict**: BLAKE3 over the children sorted by name (name, kind,
//!   identity / sub-directory strict digest). Equal for exact copies.
//!
//! A file's identity is its full digest. Files never hashed by the funnel had
//! no candidate twin anywhere, so they get a unique identity: they can never
//! make two folders look alike.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::dupes::is_junk;
use crate::index::{Index, IndexError, Kind};
use crate::paths::{PathResolver, VolumeLocator};
use crate::util::now_secs;

type Digest = [u8; 32];

#[derive(Debug, Clone, Default, Serialize)]
pub struct AnalyzeReport {
    pub dirs: u64,
    pub files: u64,
    pub elapsed_ms: u64,
}

struct Dir {
    id: i64,
    parent: Option<usize>,
    name: Vec<u8>,
    /// Hash of the directory's own files (sorted by name), if any.
    files_part: Option<Digest>,
    content: [u64; 4],
    bytes: u64,
    files: u64,
    dup_bytes: u64,
    /// Bytes of files with other hard links: removing this folder does not
    /// free them (timeshift-like snapshots share most of their files).
    linked_bytes: u64,
    /// Left out by the settings (an ignored pattern): with all its content.
    ignored: bool,
    strict: Digest,
}

/// Rebuilds `dup_groups` from the digests in `entries`.
pub(crate) const DUP_GROUPS_SQL: &str = "DELETE FROM dup_groups;
     INSERT INTO dup_groups (full_h, size, phys, reclaim)
       SELECT full_h, size, phys, size * (phys - 1) FROM (
         SELECT full_h, max(size) AS size,
                count(DISTINCT volume_id || ':' || coalesce(dev, '') || ':' || coalesce(inode, -id)) AS phys
         FROM entries WHERE kind = 0 AND full_h IS NOT NULL AND ignored = 0
         GROUP BY full_h
       ) WHERE phys > 1;";

/// [`DUP_GROUPS_SQL`] before entries could be ignored (schema v4 to v9).
pub(crate) const DUP_GROUPS_SQL_V4: &str = "DELETE FROM dup_groups;
     INSERT INTO dup_groups (full_h, size, phys, reclaim)
       SELECT full_h, size, phys, size * (phys - 1) FROM (
         SELECT full_h, max(size) AS size,
                count(DISTINCT volume_id || ':' || coalesce(dev, '') || ':' || coalesce(inode, -id)) AS phys
         FROM entries WHERE kind = 0 AND full_h IS NOT NULL
         GROUP BY full_h
       ) WHERE phys > 1;";

/// Recomputes `dir_digests` for every indexed directory.
pub fn analyze(index: &mut Index) -> Result<AnalyzeReport, IndexError> {
    let started = Instant::now();
    let conn = &index.conn;

    // All directories.
    let mut dirs: Vec<Dir> = Vec::new();
    let mut idx_of: HashMap<i64, usize> = HashMap::new();
    let mut parent_ids: Vec<Option<i64>> = Vec::new();
    let mut dir_volume: Vec<i64> = Vec::new();
    let mut dir_was_ignored: Vec<bool> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, parent_id, name, volume_id, ignored FROM entries WHERE kind = 1",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, Vec<u8>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, bool>(4)?,
            ))
        })?;
        for row in rows {
            let (id, parent, name, volume, was_ignored) = row?;
            idx_of.insert(id, dirs.len());
            parent_ids.push(parent);
            dir_volume.push(volume);
            dir_was_ignored.push(was_ignored);
            dirs.push(Dir {
                id,
                parent: None,
                name,
                files_part: None,
                content: [0; 4],
                bytes: 0,
                files: 0,
                dup_bytes: 0,
                linked_bytes: 0,
                ignored: false,
                strict: [0; 32],
            });
        }
    }
    for (d, p) in dirs.iter_mut().zip(&parent_ids) {
        d.parent = p.and_then(|p| idx_of.get(&p).copied());
    }
    drop(parent_ids);

    // Directories top-down (BFS); walked backwards for the bottom-up digests.
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); dirs.len()];
    let mut order: Vec<usize> = Vec::with_capacity(dirs.len());
    for (i, d) in dirs.iter().enumerate() {
        match d.parent {
            Some(p) => children[p].push(i),
            None => order.push(i),
        }
    }
    let mut k = 0;
    while k < order.len() {
        let i = order[k];
        children[i].sort_by(|&a, &b| dirs[a].name.cmp(&dirs[b].name));
        order.extend_from_slice(&children[i]);
        k += 1;
    }

    // What the settings leave out (Global › Machine › Disk › Folder), then
    // the duplicate groups without it.
    apply_settings(
        conn,
        index,
        &mut dirs,
        &order,
        &children,
        &dir_volume,
        &dir_was_ignored,
    )?;
    drop((dir_volume, dir_was_ignored));

    // Duplicate groups: digests shared by at least two distinct physical
    // files (hard links count once). Materialised for fast paging.
    conn.execute_batch(&format!("BEGIN; {DUP_GROUPS_SQL} COMMIT;"))?;
    let dup: HashSet<Digest> = {
        let mut stmt = conn.prepare("SELECT full_h FROM dup_groups")?;
        stmt.query_map([], |r| r.get::<_, Vec<u8>>(0))?
            .filter_map(|r| r.ok().and_then(|v| v.try_into().ok()))
            .collect()
    };

    // Files and symlinks, streamed in (parent, name) order: one hasher alive at a time.
    let mut file_count = 0u64;
    {
        let mut stmt = conn.prepare(
            "SELECT id, parent_id, name, kind, size, full_h, nlink, ignored FROM entries
             WHERE kind IN (0, 2) ORDER BY parent_id, name",
        )?;
        let mut rows = stmt.query([])?;
        let mut current: Option<(usize, blake3::Hasher)> = None;
        let flush = |cur: Option<(usize, blake3::Hasher)>, dirs: &mut Vec<Dir>| {
            if let Some((i, h)) = cur {
                dirs[i].files_part = Some(*h.finalize().as_bytes());
            }
        };
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            let Some(&di) = r.get::<_, Option<i64>>(1)?.and_then(|p| idx_of.get(&p)) else {
                continue;
            };
            let name: Vec<u8> = r.get(2)?;
            let kind = Kind::from_i64(r.get(3)?);
            let size = r.get::<_, i64>(4)? as u64;
            let full: Option<Digest> = r
                .get::<_, Option<Vec<u8>>>(5)?
                .and_then(|v| v.try_into().ok());

            if current.as_ref().is_none_or(|(i, _)| *i != di) {
                flush(current.take(), &mut dirs);
                current = Some((di, blake3::Hasher::new()));
            }
            let h = &mut current.as_mut().expect("set above").1;
            let ignored: bool = r.get(7)?;
            match kind {
                Some(Kind::File) if !is_junk(&name) && !ignored => {
                    let identity = file_identity(id, size, full);
                    h.update(b"F");
                    h.update(&(name.len() as u64).to_le_bytes());
                    h.update(&name);
                    h.update(&identity);
                    let d = &mut dirs[di];
                    add_lanes(&mut d.content, &lanes(&identity));
                    d.bytes += size;
                    d.files += 1;
                    if full.is_some_and(|f| dup.contains(&f)) {
                        d.dup_bytes += size;
                    }
                    if r.get::<_, Option<i64>>(6)?.is_some_and(|n| n > 1) {
                        d.linked_bytes += size;
                    }
                    file_count += 1;
                }
                Some(Kind::Symlink) => {
                    h.update(b"L");
                    h.update(&(name.len() as u64).to_le_bytes());
                    h.update(&name);
                }
                _ => {}
            }
        }
        flush(current, &mut dirs);
    }

    for &i in order.iter().rev() {
        let mut h = blake3::Hasher::new();
        h.update(b"D");
        h.update(&dirs[i].files_part.unwrap_or([0; 32]));
        let (mut content, mut bytes, mut files, mut dup_bytes, mut linked) = (
            dirs[i].content,
            dirs[i].bytes,
            dirs[i].files,
            dirs[i].dup_bytes,
            dirs[i].linked_bytes,
        );
        for &c in children[i].iter().filter(|&&c| !dirs[c].ignored) {
            let c = &dirs[c];
            h.update(&(c.name.len() as u64).to_le_bytes());
            h.update(&c.name);
            h.update(&c.strict);
            add_lanes(&mut content, &c.content);
            bytes += c.bytes;
            files += c.files;
            dup_bytes += c.dup_bytes;
            linked += c.linked_bytes;
        }
        let d = &mut dirs[i];
        d.strict = *h.finalize().as_bytes();
        (d.content, d.bytes, d.files, d.dup_bytes, d.linked_bytes) =
            (content, bytes, files, dup_bytes, linked);
    }

    // Persist.
    let rev = now_secs();
    conn.execute_batch("BEGIN; DELETE FROM dir_digests;")?;
    {
        let mut stmt = conn.prepare(
            "INSERT INTO dir_digests (entry_id, strict_h, content_h, total_bytes, file_count, dup_bytes, analysis_rev, linked_bytes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for d in &dirs {
            stmt.execute(params![
                d.id,
                &d.strict[..],
                &lanes_to_bytes(&d.content)[..],
                d.bytes as i64,
                d.files as i64,
                d.dup_bytes as i64,
                rev,
                d.linked_bytes as i64
            ])?;
        }
    }
    // Tells readers caching results (the hub) that they changed.
    conn.execute_batch(
        "INSERT INTO counters (name, value) VALUES ('analysis', 1)
           ON CONFLICT(name) DO UPDATE SET value = value + 1;
         COMMIT",
    )?;

    Ok(AnalyzeReport {
        dirs: dirs.len() as u64,
        files: file_count,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

fn file_identity(id: i64, size: u64, full: Option<Digest>) -> Digest {
    match full {
        Some(f) => f,
        None if size == 0 => *blake3::hash(b"gemello:empty").as_bytes(),
        None => {
            let mut h = blake3::Hasher::new();
            h.update(b"gemello:unique:");
            h.update(&id.to_le_bytes());
            *h.finalize().as_bytes()
        }
    }
}

fn lanes(d: &Digest) -> [u64; 4] {
    std::array::from_fn(|i| u64::from_le_bytes(d[i * 8..i * 8 + 8].try_into().expect("8 bytes")))
}

fn add_lanes(acc: &mut [u64; 4], x: &[u64; 4]) {
    for (a, b) in acc.iter_mut().zip(x) {
        *a = a.wrapping_add(*b);
    }
}

fn lanes_to_bytes(l: &[u64; 4]) -> Digest {
    let mut out = [0u8; 32];
    for (i, v) in l.iter().enumerate() {
        out[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
    }
    out
}

// ---------------------------------------------------------------------------
// Twin folders

#[derive(Debug, Clone)]
pub struct TwinOptions {
    /// Ignore folders smaller than this.
    pub min_bytes: u64,
    pub min_files: u64,
}

impl Default for TwinOptions {
    fn default() -> Self {
        Self {
            min_bytes: 1 << 20,
            min_files: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TwinKind {
    /// Same names, same layout, same content.
    Identical,
    /// Same files, but renamed or organised differently.
    SameContent,
}

#[derive(Debug, Clone, Serialize)]
pub struct TwinDir {
    pub entry_id: i64,
    pub volume_id: i64,
    pub volume: String,
    pub path: String,
    pub online: bool,
    /// On another node.
    pub remote: bool,
    /// Folders with the same variant are exact copies of each other (same
    /// names and layout); different variants hold the same files differently.
    pub variant: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TwinGroup {
    pub kind: TwinKind,
    pub bytes: u64,
    pub files: u64,
    pub reclaimable: u64,
    pub dirs: Vec<TwinDir>,
}

struct Member {
    id: i64,
    volume_id: i64,
    strict: Vec<u8>,
    /// Bytes not freed by removing it (hard links).
    linked: u64,
}

/// Groups of twin folders, largest reclaimable space first.
///
/// Only maximal twins are reported: a group is dropped when all members'
/// parents are twins of each other (the parents' group already says it all),
/// and a folder that merely wraps another member is replaced by it.
pub fn find_twins(index: &Index, opts: &TwinOptions) -> Result<Vec<TwinGroup>, IndexError> {
    let conn = &index.conn;
    let mut stmt = conn.prepare(
        "SELECT d.entry_id, e.volume_id, d.content_h, d.strict_h, d.total_bytes, d.file_count,
                d.linked_bytes
         FROM dir_digests d JOIN entries e ON e.id = d.entry_id AND e.ignored = 0
         WHERE d.file_count >= ?2 AND d.total_bytes >= ?1 AND d.content_h IN (
           SELECT content_h FROM dir_digests
           WHERE file_count >= ?2 AND total_bytes >= ?1
           GROUP BY content_h HAVING count(*) > 1
         )
         ORDER BY d.content_h, d.total_bytes",
    )?;
    let rows = stmt.query_map(
        params![opts.min_bytes as i64, opts.min_files.max(1) as i64],
        |r| {
            Ok((
                Member {
                    id: r.get(0)?,
                    volume_id: r.get(1)?,
                    strict: r.get(3)?,
                    linked: r.get::<_, i64>(6)?.max(0) as u64,
                },
                r.get::<_, Vec<u8>>(2)?,
                r.get::<_, i64>(4)? as u64,
                r.get::<_, i64>(5)? as u64,
            ))
        },
    )?;

    let mut raw: Vec<(Vec<u8>, u64, u64, Vec<Member>)> = Vec::new();
    for row in rows {
        let (m, content, bytes, files) = row?;
        match raw.last_mut() {
            Some((c, b, f, ms)) if *c == content && *b == bytes && *f == files => ms.push(m),
            _ => raw.push((content, bytes, files, vec![m])),
        }
    }
    // Raw group of every folder appearing in one.
    let group_of: HashMap<i64, usize> = raw
        .iter()
        .enumerate()
        .flat_map(|(g, r)| r.3.iter().map(move |m| (m.id, g)))
        .collect();

    let mut parents = ParentCache::new(index);
    let volumes: HashMap<i64, String> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect();
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);

    let mut groups = Vec::new();
    for (g, (_, bytes, files, members)) in raw.into_iter().enumerate() {
        // A folder that merely wraps another member (`Backup/old/Photos`):
        // keep the deepest one, which is the actual copy.
        let ids: HashSet<i64> = members.iter().map(|m| m.id).collect();
        let mut wrappers = HashSet::new();
        for m in &members {
            let mut cur = parents.get(m.id)?;
            while let Some(p) = cur {
                if ids.contains(&p) {
                    wrappers.insert(p);
                }
                cur = parents.get(p)?;
            }
        }
        let kept: Vec<Member> = members
            .into_iter()
            .filter(|m| !wrappers.contains(&m.id))
            .collect();
        if kept.len() < 2 {
            continue;
        }
        // Implied when the parents are distinct folders, all twins of each
        // other in another group (siblings in one folder are never implied).
        let mut parent_ids = HashSet::new();
        let mut parent_groups = HashSet::new();
        for m in &kept {
            let p = parents.get(m.id)?;
            parent_ids.insert(p);
            parent_groups.insert(p.and_then(|p| group_of.get(&p).copied()));
        }
        if parent_ids.len() == kept.len()
            && parent_groups.len() == 1
            && let Some(Some(pg)) = parent_groups.iter().next()
            && *pg != g
        {
            continue;
        }

        let mut variants: Vec<&[u8]> = Vec::new();
        let mut kinds: Vec<usize> = Vec::with_capacity(kept.len());
        for m in &kept {
            let v = match variants.iter().position(|v| *v == m.strict.as_slice()) {
                Some(i) => i,
                None => {
                    variants.push(&m.strict);
                    variants.len() - 1
                }
            };
            kinds.push(v);
        }
        let kind = if variants.len() == 1 {
            TwinKind::Identical
        } else {
            TwinKind::SameContent
        };
        // Hard-linked files take space once: each copy owns its unlinked
        // bytes, and the linked ones count as one more copy (snapshots of
        // one another are a single physical copy). One copy is kept.
        let unlinked: u64 = kept.iter().map(|m| bytes.saturating_sub(m.linked)).sum();
        let linked = kept.iter().map(|m| m.linked.min(bytes)).max().unwrap_or(0);
        let reclaimable = (unlinked + linked).saturating_sub(bytes);
        let mut dirs = Vec::with_capacity(kept.len());
        for (m, &variant) in kept.iter().zip(&kinds) {
            let rel = resolver.dir(m.id)?;
            let volume = volumes.get(&m.volume_id).cloned().unwrap_or_default();
            let loc = locator.locate(m.volume_id, &rel);
            dirs.push(TwinDir {
                entry_id: m.id,
                volume_id: m.volume_id,
                online: loc.online,
                remote: loc.remote,
                path: loc.path,
                volume,
                variant,
            });
        }
        dirs.sort_by(|a, b| a.variant.cmp(&b.variant).then(a.path.cmp(&b.path)));
        groups.push(TwinGroup {
            kind,
            bytes,
            files,
            reclaimable,
            dirs,
        });
    }
    groups.sort_by(|a, b| {
        b.reclaimable
            .cmp(&a.reclaimable)
            .then(a.dirs[0].path.cmp(&b.dirs[0].path))
    });
    Ok(groups)
}

/// Cached `entries.parent_id` lookups.
pub(crate) struct ParentCache<'a> {
    index: &'a Index,
    map: HashMap<i64, Option<i64>>,
}

impl<'a> ParentCache<'a> {
    pub(crate) fn new(index: &'a Index) -> Self {
        Self {
            index,
            map: HashMap::new(),
        }
    }

    /// `a` is a strict ancestor of `b`.
    pub(crate) fn is_ancestor(&mut self, a: i64, b: i64) -> Result<bool, IndexError> {
        let mut cur = self.get(b)?;
        while let Some(p) = cur {
            if p == a {
                return Ok(true);
            }
            cur = self.get(p)?;
        }
        Ok(false)
    }

    pub(crate) fn get(&mut self, id: i64) -> Result<Option<i64>, IndexError> {
        if let Some(p) = self.map.get(&id) {
            return Ok(*p);
        }
        let p: Option<i64> = self
            .index
            .conn
            .prepare_cached("SELECT parent_id FROM entries WHERE id = ?1")?
            .query_row([id], |r| r.get(0))?;
        self.map.insert(id, p);
        Ok(p)
    }
}

// ---------------------------------------------------------------------------
// Inclusions: folders whose every file also exists elsewhere

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum InclusionKind {
    /// Every file has a copy inside one other folder (which holds more).
    Contained,
    /// Every file has a copy elsewhere, but spread over several places.
    Scattered,
}

#[derive(Debug, Clone, Serialize)]
pub struct Inclusion {
    pub kind: InclusionKind,
    pub dir: TwinDir,
    pub bytes: u64,
    pub files: u64,
    /// The smallest folder holding a copy of every file (contained only).
    pub container: Option<TwinDir>,
    pub container_bytes: u64,
    pub container_files: u64,
    /// Bytes freed by removing `dir`.
    pub reclaimable: u64,
}

/// Folders entirely duplicated elsewhere but not twins of another folder
/// (renamed subsets, sorted copies, partial backups), largest first.
/// Only the highest such folder of a branch is reported.
pub fn find_inclusions(index: &Index, opts: &TwinOptions) -> Result<Vec<Inclusion>, IndexError> {
    const MAX_CANDIDATES: usize = 2000;
    const MAX_FILES: usize = 20_000;
    let conn = &index.conn;
    // Fully duplicated folders whose parent is not fully duplicated.
    let cands: Vec<(i64, i64, u64, u64, Vec<u8>)> = conn
        .prepare(
            "SELECT d.entry_id, e.volume_id, d.total_bytes, d.file_count, d.content_h
             FROM dir_digests d JOIN entries e ON e.id = d.entry_id
             LEFT JOIN dir_digests pd ON pd.entry_id = e.parent_id
             WHERE d.total_bytes >= ?1 AND d.file_count >= ?2 AND d.dup_bytes = d.total_bytes
               AND NOT (pd.entry_id IS NOT NULL AND pd.dup_bytes = pd.total_bytes AND pd.total_bytes > d.total_bytes)
             ORDER BY d.total_bytes DESC
             LIMIT ?3",
        )?
        .query_map(
            params![opts.min_bytes as i64, opts.min_files.max(1) as i64, MAX_CANDIDATES as i64],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get::<_, i64>(2)? as u64,
                    r.get::<_, i64>(3)? as u64,
                    r.get(4)?,
                ))
            },
        )?
        .collect::<Result<_, _>>()?;

    let mut parents = ParentCache::new(index);
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let volumes: HashMap<i64, String> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect();
    let mut same_content = conn.prepare_cached(
        "SELECT entry_id FROM dir_digests WHERE content_h = ?1 AND entry_id != ?2",
    )?;
    let mut wrapped_child = conn.prepare_cached(
        "SELECT count(*) FROM entries c JOIN dir_digests cd ON cd.entry_id = c.id
         WHERE c.parent_id = ?1 AND c.kind = 1 AND cd.total_bytes = ?2 AND cd.file_count = ?3",
    )?;

    // Worklist: maximal candidates first; a scattered folder is explored
    // further, since a sub-folder of it may be fully contained somewhere.
    let mut work: std::collections::VecDeque<(i64, i64, u64, u64, Vec<u8>, bool)> = cands
        .into_iter()
        .map(|(d, v, b, f, c)| (d, v, b, f, c, true))
        .collect();
    let mut evaluated = 0usize;
    let mut out = Vec::new();
    while let Some((dir, volume_id, bytes, files, content, top)) = work.pop_front() {
        evaluated += 1;
        if evaluated > 5 * MAX_CANDIDATES {
            break;
        }
        // A folder that only wraps a sub-folder: report the sub-folder.
        if wrapped_child.query_row(params![dir, bytes as i64, files as i64], |r| {
            r.get::<_, i64>(0)
        })? > 0
        {
            continue;
        }
        // Exact twins (other than its own wrappers) are reported by `find_twins`.
        let same: Vec<i64> = same_content
            .query_map(params![content, dir], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut is_twin = false;
        for other in same {
            let related = parents.is_ancestor(other, dir)? || parents.is_ancestor(dir, other)?;
            if !related {
                is_twin = true;
                break;
            }
        }
        if is_twin {
            continue;
        }
        // Files of the subtree with their digest.
        let mine: Vec<(i64, Vec<u8>)> = conn
            .prepare_cached(
                "WITH RECURSIVE sub(id) AS (
                   SELECT ?1 UNION ALL SELECT e.id FROM entries e JOIN sub ON e.parent_id = sub.id
                 )
                 SELECT e.id, e.full_h FROM entries e JOIN sub ON e.id = sub.id
                 WHERE e.kind = 0 AND e.full_h IS NOT NULL",
            )?
            .query_map([dir], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        if mine.is_empty() || mine.len() > MAX_FILES {
            continue;
        }
        let own: HashSet<i64> = mine.iter().map(|m| m.0).collect();
        let mut hashes: Vec<Vec<u8>> = mine.into_iter().map(|m| m.1).collect();
        hashes.sort();
        hashes.dedup();

        // Folders holding a copy of every file, outside this folder.
        let mut common: Option<HashSet<i64>> = None;
        let mut complete = true;
        for h in &hashes {
            let copies: Vec<i64> = conn
                .prepare_cached("SELECT id FROM entries WHERE full_h = ?1 AND kind = 0")?
                .query_map([h], |r| r.get(0))?
                .collect::<Result<Vec<i64>, _>>()?
                .into_iter()
                .filter(|id| !own.contains(id))
                .collect();
            if copies.is_empty() {
                complete = false; // only duplicated inside the folder itself
                break;
            }
            let mut holders = HashSet::new();
            for c in copies {
                let mut cur = parents.get(c)?;
                while let Some(p) = cur {
                    holders.insert(p);
                    cur = parents.get(p)?;
                }
            }
            common = Some(match common {
                None => holders,
                Some(prev) => prev.intersection(&holders).copied().collect(),
            });
        }
        if !complete {
            continue;
        }
        // An ancestor trivially "holds" the folder: drop them.
        let mut ancestors = HashSet::new();
        let mut cur = Some(dir);
        while let Some(p) = cur {
            ancestors.insert(p);
            cur = parents.get(p)?;
        }
        // The deepest holder, i.e. the smallest folder holding them all.
        let mut holders = Vec::new();
        for c in common.unwrap_or_default() {
            if ancestors.contains(&c) {
                continue;
            }
            let mut depth = 0;
            let mut cur = parents.get(c)?;
            while let Some(p) = cur {
                depth += 1;
                cur = parents.get(p)?;
            }
            holders.push((depth, c));
        }
        holders.sort_unstable_by(|a, b| b.cmp(a));
        // Folders scanned since the last analysis have no totals yet.
        let mut best = None;
        for (_, c) in holders {
            let row: Option<(i64, i64, i64)> = conn
                .query_row(
                    "SELECT e.volume_id, d.total_bytes, d.file_count FROM entries e
                     JOIN dir_digests d ON d.entry_id = e.id WHERE e.id = ?1",
                    [c],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some(row) = row {
                best = Some((c, row));
                break;
            }
        }

        let describe =
            |id: i64, vol: i64, resolver: &mut PathResolver| -> Result<TwinDir, IndexError> {
                let rel = resolver.dir(id)?;
                let loc = locator.locate(vol, &rel);
                Ok(TwinDir {
                    entry_id: id,
                    volume_id: vol,
                    volume: volumes.get(&vol).cloned().unwrap_or_default(),
                    online: loc.online,
                    remote: loc.remote,
                    path: loc.path,
                    variant: 0,
                })
            };
        let d = describe(dir, volume_id, &mut resolver)?;
        let (kind, container, cb, cf) = match best {
            Some((c, (cvol, cbytes, cfiles))) => (
                InclusionKind::Contained,
                Some(describe(c, cvol, &mut resolver)?),
                cbytes as u64,
                cfiles as u64,
            ),
            None => (InclusionKind::Scattered, None, 0, 0),
        };
        if kind == InclusionKind::Scattered {
            let children: Vec<(i64, i64, u64, u64, Vec<u8>)> = conn
                .prepare_cached(
                    "SELECT c.id, c.volume_id, cd.total_bytes, cd.file_count, cd.content_h
                     FROM entries c JOIN dir_digests cd ON cd.entry_id = c.id
                     WHERE c.parent_id = ?1 AND c.kind = 1 AND cd.dup_bytes = cd.total_bytes
                       AND cd.total_bytes >= ?2 AND cd.file_count >= ?3",
                )?
                .query_map(
                    params![dir, opts.min_bytes as i64, opts.min_files.max(1) as i64],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get::<_, i64>(2)? as u64,
                            r.get::<_, i64>(3)? as u64,
                            r.get(4)?,
                        ))
                    },
                )?
                .collect::<Result<_, _>>()?;
            for (c, v, b, f, h) in children {
                work.push_back((c, v, b, f, h, false));
            }
            // Below the top, only containments are worth reporting.
            if !top {
                continue;
            }
        }
        out.push(Inclusion {
            kind,
            dir: d,
            bytes,
            files,
            container,
            container_bytes: cb,
            container_files: cf,
            reclaimable: bytes,
        });
    }
    out.sort_by(|a, b| {
        b.reclaimable
            .cmp(&a.reclaimable)
            .then(a.dir.path.cmp(&b.dir.path))
    });
    Ok(out)
}

/// Flags entries that the settings leave out (`entries.ignored`): files
/// below the minimum size or matching an ignored pattern, folders matching
/// one (with all their content). Only changed flags are written.
fn apply_settings(
    conn: &rusqlite::Connection,
    index: &Index,
    dirs: &mut [Dir],
    order: &[usize],
    children: &[Vec<usize>],
    dir_volume: &[i64],
    dir_was_ignored: &[bool],
) -> Result<(), IndexError> {
    use crate::settings::{IGNORED_STATS, IgnoredStats};
    let resolver = crate::settings::Resolver::load(index)?;
    if resolver.is_default() {
        conn.execute("UPDATE entries SET ignored = 0 WHERE ignored = 1", [])?;
        crate::settings::set(index, IGNORED_STATS, &IgnoredStats::default())?;
        return Ok(());
    }
    let nodes: HashMap<i64, i64> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.node_id))
        .collect();
    // Settings in effect in each folder (shared between folders that have
    // no local settings of their own).
    let mut table: Vec<crate::settings::Effective> = Vec::new();
    let mut eff: Vec<usize> = vec![0; dirs.len()];
    // The closest folder above (or at) each folder with settings of its own,
    // and the one above that: ignored files are counted for all of them.
    let mut scope: Vec<Option<usize>> = vec![None; dirs.len()];
    let mut scope_up: HashMap<usize, Option<usize>> = HashMap::new();
    for &i in order {
        let base = match dirs[i].parent {
            Some(p) => eff[p],
            None => {
                let v = dir_volume[i];
                table.push(resolver.volume(nodes.get(&v).copied().unwrap_or(0), v));
                table.len() - 1
            }
        };
        let above = dirs[i].parent.and_then(|p| scope[p]);
        eff[i] = match resolver.dir(&table[base], dirs[i].id) {
            Some(e) => {
                table.push(e);
                scope[i] = Some(i);
                scope_up.insert(i, above);
                table.len() - 1
            }
            None => {
                scope[i] = above;
                base
            }
        };
        for &c in &children[i] {
            dirs[c].ignored = dirs[i].ignored || table[eff[i]].ignores(&dirs[c].name);
        }
    }

    let mut changed: Vec<(i64, bool)> = dirs
        .iter()
        .zip(dir_was_ignored)
        .filter(|(d, was)| d.ignored != **was)
        .map(|(d, _)| (d.id, d.ignored))
        .collect();
    let idx_of: HashMap<i64, usize> = dirs.iter().enumerate().map(|(i, d)| (d.id, i)).collect();
    let mut stats = IgnoredStats::default();
    {
        let mut stmt = conn.prepare(
            "SELECT id, parent_id, name, size, ignored, kind FROM entries WHERE kind IN (0, 2)",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let (id, parent, size, was, kind): (i64, Option<i64>, i64, bool, i64) =
                (r.get(0)?, r.get(1)?, r.get(3)?, r.get(4)?, r.get(5)?);
            let Some(&p) = parent.and_then(|p| idx_of.get(&p)) else {
                continue;
            };
            let e = &table[eff[p]];
            let size = size.max(0) as u64;
            let named =
                dirs[p].ignored || (!e.ignore.is_empty() && e.ignores(&r.get::<_, Vec<u8>>(2)?));
            let now = named || size < e.min_file_size;
            if now && kind == 0 {
                stats
                    .volumes
                    .entry(dir_volume[p])
                    .or_default()
                    .add(!named, size);
                let mut at = scope[p];
                while let Some(d) = at {
                    stats.dirs.entry(dirs[d].id).or_default().add(!named, size);
                    at = scope_up.get(&d).copied().flatten();
                }
            }
            if now != was {
                changed.push((id, now));
            }
        }
    }
    crate::settings::set(index, IGNORED_STATS, &stats)?;
    if !changed.is_empty() {
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached("UPDATE entries SET ignored = ?2 WHERE id = ?1")?;
            for (id, flag) in changed {
                stmt.execute(params![id, flag])?;
            }
        }
        tx.commit()?;
    }
    Ok(())
}
