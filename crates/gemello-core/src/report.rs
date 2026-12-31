//! Read models for the hub: dashboard summary and duplication map.

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::index::{Index, IndexError, VolumeRecord};
use crate::paths::{PathResolver, VolumeLocator};
use crate::util::bytes_to_os;

#[derive(Debug, Clone, Serialize)]
pub struct VolumeSummary {
    #[serde(flatten)]
    pub volume: VolumeRecord,
    pub online: bool,
    /// Root of the interesting part of the tree (see [`default_node`]).
    pub root_entry: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub files: u64,
    pub bytes: u64,
    pub dup_groups: u64,
    /// Space freed by keeping one copy of each duplicate file.
    pub dup_reclaimable: u64,
    pub last_analysis: Option<i64>,
    pub volumes: Vec<VolumeSummary>,
}

pub fn summary(index: &Index) -> Result<Summary, IndexError> {
    let conn = &index.conn;
    let locator = VolumeLocator::new(index)?;
    let mut volumes = Vec::new();
    for v in index.volumes()? {
        volumes.push(VolumeSummary {
            online: locator.is_online(v.id) || v.remote,
            root_entry: default_node(index, v.id)?,
            volume: v,
        });
    }
    let (dup_groups, dup_reclaimable): (i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(sum(reclaim), 0) FROM dup_groups",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let last_analysis = conn.query_row("SELECT max(analysis_rev) FROM dir_digests", [], |r| {
        r.get(0)
    })?;
    Ok(Summary {
        files: volumes.iter().map(|v| v.volume.files).sum(),
        bytes: volumes.iter().map(|v| v.volume.bytes).sum(),
        dup_groups: dup_groups as u64,
        dup_reclaimable: dup_reclaimable as u64,
        last_analysis,
        volumes,
    })
}

/// Kinds of files, by extension, for the reclaimable breakdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Photos,
    Videos,
    Music,
    Documents,
    Archives,
    Other,
}

impl FileKind {
    pub const ALL: [FileKind; 6] = [
        Self::Videos,
        Self::Photos,
        Self::Archives,
        Self::Music,
        Self::Documents,
        Self::Other,
    ];

    pub fn of(name: &[u8]) -> Self {
        let Some(dot) = name.iter().rposition(|&b| b == b'.') else {
            return Self::Other;
        };
        let ext = name[dot + 1..].to_ascii_lowercase();
        match ext.as_slice() {
            b"jpg" | b"jpeg" | b"png" | b"gif" | b"heic" | b"heif" | b"hif" | b"webp" | b"tif"
            | b"tiff" | b"bmp" | b"cr2" | b"cr3" | b"nef" | b"arw" | b"dng" | b"orf" | b"rw2"
            | b"raf" | b"raw" | b"psd" | b"xcf" => Self::Photos,
            b"mp4" | b"mov" | b"avi" | b"mkv" | b"m4v" | b"mts" | b"m2ts" | b"wmv" | b"mpg"
            | b"mpeg" | b"3gp" | b"webm" | b"flv" | b"vob" => Self::Videos,
            b"mp3" | b"flac" | b"m4a" | b"aac" | b"wav" | b"ogg" | b"opus" | b"wma" | b"aiff"
            | b"alac" => Self::Music,
            b"pdf" | b"doc" | b"docx" | b"xls" | b"xlsx" | b"ppt" | b"pptx" | b"odt" | b"ods"
            | b"odp" | b"txt" | b"rtf" | b"md" | b"epub" | b"csv" => Self::Documents,
            b"zip" | b"7z" | b"rar" | b"tar" | b"gz" | b"tgz" | b"bz2" | b"xz" | b"zst"
            | b"iso" | b"img" | b"dmg" | b"vmdk" | b"vdi" | b"qcow2" | b"deb" | b"rpm" | b"exe"
            | b"msi" => Self::Archives,
            _ => Self::Other,
        }
    }
}

/// Size classes of duplicate files (lower bounds, in bytes).
pub const SIZE_CLASSES: [u64; 4] = [1 << 30, 100 << 20, 1 << 20, 0];

#[derive(Debug, Clone, Serialize)]
pub struct Slice<K> {
    pub key: K,
    pub groups: u64,
    pub reclaimable: u64,
}

/// What keeping one copy of each duplicate file would free, broken down.
#[derive(Debug, Clone, Serialize)]
pub struct Reclaim {
    pub groups: u64,
    /// Space freed by keeping one copy of each duplicate file (hard links
    /// count once: they take no extra space).
    pub reclaimable: u64,
    /// Space taken by every copy of those files, the kept one included.
    pub duplicated: u64,
    /// Copies that are wanted (sync, backup and archive folders): left out
    /// of `reclaimable`.
    pub expected: u64,
    pub by_kind: Vec<Slice<FileKind>>,
    /// By size class ([`SIZE_CLASSES`]: at least that many bytes).
    pub by_size: Vec<Slice<u64>>,
}

pub fn reclaim(index: &Index) -> Result<Reclaim, IndexError> {
    let mut by_kind: Vec<Slice<FileKind>> = FileKind::ALL
        .iter()
        .map(|&key| Slice {
            key,
            groups: 0,
            reclaimable: 0,
        })
        .collect();
    let mut by_size: Vec<Slice<u64>> = SIZE_CLASSES
        .iter()
        .map(|&key| Slice {
            key,
            groups: 0,
            reclaimable: 0,
        })
        .collect();
    let (mut groups, mut reclaimable, mut duplicated, mut expected) = (0u64, 0u64, 0u64, 0u64);
    // Copies in folders whose duplicates are wanted (roles) do not count.
    let wanted = crate::roles::fill_expected(index)? > 0;
    let mut stmt = index.conn.prepare(if wanted {
        "SELECT g.size, g.phys, g.reclaim,
                (SELECT name FROM entries e WHERE e.full_h = g.full_h LIMIT 1),
                (SELECT count(DISTINCT coalesce('p' || nullif(e.place, 0), e.dev || ':' || e.inode, 'id' || e.id))
                 FROM entries e JOIN temp.expected x ON x.id = e.id
                 WHERE e.full_h = g.full_h)
         FROM dup_groups g"
    } else {
        "SELECT g.size, g.phys, g.reclaim,
                (SELECT name FROM entries e WHERE e.full_h = g.full_h LIMIT 1), 0
         FROM dup_groups g"
    })?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let (size, phys, reclaim): (i64, i64, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let name: Option<Vec<u8>> = r.get(3)?;
        let wanted_copies: i64 = r.get(4)?;
        let (size, mut reclaim) = (size.max(0) as u64, reclaim.max(0) as u64);
        if wanted_copies > 0 {
            // One everyday copy is kept; wanted copies are not waste.
            let free = (phys - wanted_copies - 1).max(0) as u64 * size;
            expected += reclaim - free.min(reclaim);
            reclaim = free.min(reclaim);
            if reclaim == 0 {
                continue;
            }
        }
        groups += 1;
        reclaimable += reclaim;
        duplicated += size * phys.max(0) as u64;
        let kind = FileKind::of(name.as_deref().unwrap_or_default());
        for s in by_kind.iter_mut().filter(|s| s.key == kind) {
            s.groups += 1;
            s.reclaimable += reclaim;
        }
        if let Some(s) = by_size.iter_mut().find(|s| size >= s.key) {
            s.groups += 1;
            s.reclaimable += reclaim;
        }
    }
    by_kind.sort_by_key(|s| std::cmp::Reverse(s.reclaimable));
    Ok(Reclaim {
        groups,
        reclaimable,
        duplicated,
        expected,
        by_kind,
        by_size,
    })
}

/// The volume root, descended through single-child placeholder chains
/// (`/` → `home` → `jp` → `Photos` when only Photos was scanned).
pub fn default_node(index: &Index, volume_id: i64) -> Result<Option<i64>, IndexError> {
    let conn = &index.conn;
    let Some(mut id) = conn
        .query_row(
            "SELECT id FROM entries WHERE +volume_id = ?1 AND parent_id IS NULL",
            [volume_id],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
    else {
        return Ok(None);
    };
    loop {
        let mut stmt =
            conn.prepare_cached("SELECT id, kind FROM entries WHERE parent_id = ?1 LIMIT 2")?;
        let kids: Vec<(i64, i64)> = stmt
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        match kids.as_slice() {
            [(child, 1)] => id = *child,
            _ => return Ok(Some(id)),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TreeNode {
    /// `None` for the pseudo-node grouping a directory's own files.
    pub entry_id: Option<i64>,
    pub name: String,
    pub bytes: u64,
    pub dup_bytes: u64,
    pub files: u64,
    pub children: Vec<TreeNode>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Crumb {
    pub entry_id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TreeView {
    pub volume_id: i64,
    pub path: String,
    pub online: bool,
    pub crumbs: Vec<Crumb>,
    pub root: TreeNode,
}

/// Directory sizes and duplicated bytes under `entry_id`, `depth` levels deep,
/// keeping the `max_children` largest children per level (the rest is merged
/// into an "other" node). Requires a prior [`crate::twins::analyze`].
pub fn tree(
    index: &Index,
    entry_id: i64,
    depth: u32,
    max_children: usize,
) -> Result<Option<TreeView>, IndexError> {
    let conn = &index.conn;
    let Some((volume_id, name)) = conn
        .query_row(
            "SELECT volume_id, name FROM entries WHERE id = ?1 AND kind = 1",
            [entry_id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let Some(root) = node(index, entry_id, display(&name), depth, max_children)? else {
        return Ok(None);
    };

    let locator = VolumeLocator::new(index)?;
    let rel = PathResolver::new(index).dir(entry_id)?;
    let loc = locator.locate(volume_id, &rel);

    let mut crumbs = Vec::new();
    let mut cur = Some(entry_id);
    while let Some(id) = cur {
        let (parent, name): (Option<i64>, Vec<u8>) = conn
            .prepare_cached("SELECT parent_id, name FROM entries WHERE id = ?1")?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        crumbs.push(Crumb {
            entry_id: id,
            name: if parent.is_none() {
                "/".into()
            } else {
                display(&name)
            },
        });
        cur = parent;
    }
    crumbs.reverse();

    Ok(Some(TreeView {
        volume_id,
        online: loc.online,
        path: loc.path,
        crumbs,
        root,
    }))
}

fn node(
    index: &Index,
    id: i64,
    name: String,
    depth: u32,
    max_children: usize,
) -> Result<Option<TreeNode>, IndexError> {
    let conn = &index.conn;
    let Some((bytes, dup_bytes, files)) = conn
        .prepare_cached(
            "SELECT total_bytes - shared_bytes, dup_bytes, file_count FROM dir_digests WHERE entry_id = ?1",
        )?
        .query_row([id], |r| {
            Ok((
                r.get::<_, i64>(0)? as u64,
                r.get::<_, i64>(1)? as u64,
                r.get::<_, i64>(2)? as u64,
            ))
        })
        .optional()?
    else {
        return Ok(None);
    };
    let mut n = TreeNode {
        entry_id: Some(id),
        name,
        bytes,
        dup_bytes,
        files,
        children: Vec::new(),
    };
    if depth == 0 {
        return Ok(Some(n));
    }

    let subdirs: Vec<(i64, Vec<u8>)> = conn
        .prepare_cached(
            "SELECT e.id, e.name FROM entries e JOIN dir_digests d ON d.entry_id = e.id
             WHERE e.parent_id = ?1 AND e.kind = 1 AND d.total_bytes > 0
             ORDER BY d.total_bytes - d.shared_bytes DESC",
        )?
        .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;

    let (mut sub_bytes, mut sub_dup, mut sub_files) = (0, 0, 0);
    let mut other = TreeNode {
        entry_id: None,
        name: String::new(),
        bytes: 0,
        dup_bytes: 0,
        files: 0,
        children: Vec::new(),
    };
    let mut other_count = 0;
    for (k, (cid, cname)) in subdirs.into_iter().enumerate() {
        let deep = if k < max_children { depth - 1 } else { 0 };
        let Some(c) = node(index, cid, display(&cname), deep, max_children)? else {
            continue;
        };
        sub_bytes += c.bytes;
        sub_dup += c.dup_bytes;
        sub_files += c.files;
        if k < max_children {
            n.children.push(c);
        } else {
            other.bytes += c.bytes;
            other.dup_bytes += c.dup_bytes;
            other.files += c.files;
            other_count += 1;
        }
    }
    if other_count > 0 {
        other.name = format!("{other_count} other folders");
        n.children.push(other);
    }
    // The directory's own files.
    let own = TreeNode {
        entry_id: None,
        name: "(files)".into(),
        bytes: bytes.saturating_sub(sub_bytes),
        dup_bytes: dup_bytes.saturating_sub(sub_dup),
        files: files.saturating_sub(sub_files),
        children: Vec::new(),
    };
    if own.bytes > 0 {
        n.children.push(own);
    }
    Ok(Some(n))
}

// ---------------------------------------------------------------------------
// Folder tree: one level at a time, for every disk and machine.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChildOrder {
    /// Largest first.
    #[default]
    Size,
    /// Most bytes in duplicate files first.
    Duplicated,
    Name,
}

#[derive(Debug, Clone, Serialize)]
pub struct DirRow {
    pub entry_id: i64,
    pub name: String,
    pub bytes: u64,
    pub files: u64,
    pub dup_bytes: u64,
    /// Has sub-folders worth expanding.
    pub has_subdirs: bool,
    /// A folder elsewhere (not an ancestor or descendant) with the very same
    /// files: open both with `/compare`.
    pub twin: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DirChildren {
    pub entry_id: i64,
    pub volume_id: i64,
    /// Where the folder is now (or was last seen).
    pub path: String,
    pub online: bool,
    pub dirs: Vec<DirRow>,
    /// Sub-folders beyond the limit, summed.
    pub more: u64,
    pub more_bytes: u64,
    /// Files directly in the folder.
    pub own_files: u64,
    pub own_bytes: u64,
    pub own_dup_bytes: u64,
}

/// Sub-folders of `entry_id` with their totals (from the last analysis);
/// `None` if the folder is unknown or not analysed yet.
pub fn dir_children(
    index: &Index,
    entry_id: i64,
    order: ChildOrder,
    limit: usize,
) -> Result<Option<DirChildren>, IndexError> {
    let conn = &index.conn;
    let Some((volume_id, bytes, files, dup_bytes)) = conn
        .query_row(
            "SELECT e.volume_id, d.total_bytes - d.shared_bytes, d.file_count, d.dup_bytes
             FROM entries e JOIN dir_digests d ON d.entry_id = e.id
             WHERE e.id = ?1 AND e.kind = 1",
            [entry_id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)? as u64,
                    r.get::<_, i64>(2)? as u64,
                    r.get::<_, i64>(3)? as u64,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    // With each folder's (content, strict) digests, to look for twins.
    type Digests = (Vec<u8>, Vec<u8>);
    let mut rows: Vec<(DirRow, Digests)> = conn
        .prepare_cached(
            "SELECT e.id, e.name, d.total_bytes - d.shared_bytes, d.file_count, d.dup_bytes, d.content_h, d.strict_h,
                    EXISTS (SELECT 1 FROM entries c WHERE c.parent_id = e.id AND c.kind = 1)
             FROM entries e JOIN dir_digests d ON d.entry_id = e.id
             WHERE e.parent_id = ?1 AND e.kind = 1",
        )?
        .query_map([entry_id], |r| {
            Ok((
                DirRow {
                    entry_id: r.get(0)?,
                    name: display(&r.get::<_, Vec<u8>>(1)?),
                    bytes: r.get::<_, i64>(2)? as u64,
                    files: r.get::<_, i64>(3)? as u64,
                    dup_bytes: r.get::<_, i64>(4)? as u64,
                    has_subdirs: r.get(7)?,
                    twin: None,
                },
                (r.get(5)?, r.get(6)?),
            ))
        })?
        .collect::<Result<_, _>>()?;
    let (sub_bytes, sub_files, sub_dup) = rows.iter().fold((0, 0, 0), |(b, f, d), (r, _)| {
        (b + r.bytes, f + r.files, d + r.dup_bytes)
    });
    match order {
        ChildOrder::Size => rows.sort_by_key(|a| std::cmp::Reverse(a.0.bytes)),
        ChildOrder::Duplicated => {
            rows.sort_by_key(|a| std::cmp::Reverse((a.0.dup_bytes, a.0.bytes)))
        }
        ChildOrder::Name => rows.sort_by(|a, b| {
            a.0.name
                .to_lowercase()
                .cmp(&b.0.name.to_lowercase())
                .then_with(|| a.0.name.cmp(&b.0.name))
        }),
    }
    let rest = rows.split_off(rows.len().min(limit));

    // Twins: same content somewhere that is not this folder's own branch
    // (a folder wrapping a single sub-folder has the same content as it).
    // Exact copies (same names and layout) first.
    let mut parents = crate::twins::ParentCache::new(index);
    let mut same = conn.prepare_cached(
        "SELECT entry_id FROM dir_digests WHERE content_h = ?1 AND entry_id != ?2
         ORDER BY strict_h = ?3 DESC LIMIT 16",
    )?;
    let mut dirs = Vec::with_capacity(rows.len());
    for (mut row, (content, strict)) in rows {
        if row.bytes > 0 {
            let others: Vec<i64> = same
                .query_map(params![content, row.entry_id, strict], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            for o in others {
                if !parents.is_ancestor(o, row.entry_id)?
                    && !parents.is_ancestor(row.entry_id, o)?
                {
                    row.twin = Some(o);
                    break;
                }
            }
        }
        dirs.push(row);
    }

    let locator = VolumeLocator::new(index)?;
    let loc = locator.locate(volume_id, &PathResolver::new(index).dir(entry_id)?);
    Ok(Some(DirChildren {
        entry_id,
        volume_id,
        path: loc.path,
        online: loc.online,
        dirs,
        more: rest.len() as u64,
        more_bytes: rest.iter().map(|r| r.0.bytes).sum(),
        own_files: files.saturating_sub(sub_files),
        own_bytes: bytes.saturating_sub(sub_bytes),
        own_dup_bytes: dup_bytes.saturating_sub(sub_dup),
    }))
}

fn display(name: &[u8]) -> String {
    bytes_to_os(name).to_string_lossy().into_owned()
}

// ---------------------------------------------------------------------------
// Side-by-side comparison of two folders

#[derive(Debug, Clone, Serialize)]
pub struct CompareSide {
    pub entry_id: i64,
    pub path: String,
    /// Reachable from this machine, or on an agent.
    pub online: bool,
    pub remote: bool,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompareRow {
    /// `same` | `moved` | `changed` | `unverified` (same path and size, not
    /// hashed) | `only_a` | `only_b`
    pub status: &'static str,
    pub a: Option<String>,
    pub b: Option<String>,
    /// Entries of the files, for previews.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub b_id: Option<i64>,
    /// Size on the left (or on the right, for `only_b`).
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_b: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mtime_a: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mtime_b: Option<i64>,
}

impl CompareRow {
    fn of(status: &'static str, a: Option<&FileRow>, b: Option<&FileRow>) -> Self {
        CompareRow {
            status,
            a: a.map(|f| f.rel.clone()),
            b: b.map(|g| g.rel.clone()),
            a_id: a.map(|f| f.id),
            b_id: b.map(|g| g.id),
            size: a.or(b).map_or(0, |f| f.size),
            size_b: b.filter(|_| a.is_some()).map(|g| g.size),
            mtime_a: a.map(|f| f.mtime),
            mtime_b: b.map(|g| g.mtime),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CompareCounts {
    pub same: u64,
    pub moved: u64,
    pub changed: u64,
    pub only_a: u64,
    pub only_b: u64,
    pub unverified: u64,
    /// Bytes of A also present (anywhere) in B.
    pub a_bytes_in_b: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Comparison {
    pub a: CompareSide,
    pub b: CompareSide,
    pub counts: CompareCounts,
    /// Interesting rows first (differences), capped.
    pub rows: Vec<CompareRow>,
    pub truncated: bool,
}

pub(crate) struct FileRow {
    pub id: i64,
    pub rel: String,
    pub size: u64,
    pub mtime: i64,
    pub hash: Option<Vec<u8>>,
    pub partial: Option<Vec<u8>>,
}

pub(crate) fn files_below(index: &Index, dir: i64) -> Result<Vec<FileRow>, IndexError> {
    let mut stmt = index.conn.prepare_cached(
        "WITH RECURSIVE sub(id, path) AS (
           SELECT ?1, ''
           UNION ALL
           SELECT e.id, CASE WHEN sub.path = '' THEN CAST(e.name AS TEXT)
                             ELSE sub.path || '/' || CAST(e.name AS TEXT) END
           FROM entries e JOIN sub ON e.parent_id = sub.id
         )
         SELECT sub.path, e.size, e.full_h, e.mtime, e.partial_h, e.id FROM sub JOIN entries e ON e.id = sub.id
         WHERE e.kind = 0",
    )?;
    let rows = stmt.query_map([dir], |r| {
        Ok(FileRow {
            rel: r.get(0)?,
            size: r.get::<_, i64>(1)? as u64,
            hash: r.get(2)?,
            mtime: r.get(3)?,
            partial: r.get(4)?,
            id: r.get(5)?,
        })
    })?;
    Ok(rows
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|f| {
            let name = f.rel.rsplit('/').next().unwrap_or(&f.rel);
            !crate::dupes::is_junk(name.as_bytes())
        })
        .collect())
}

/// Compares the files of folders `a` and `b` by relative path and content.
pub fn compare(
    index: &Index,
    a: i64,
    b: i64,
    max_rows: usize,
) -> Result<Option<Comparison>, IndexError> {
    use std::collections::{HashMap, HashSet};
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut side = |id: i64| dir_side(index, &mut resolver, &locator, id);
    let (Some(sa), Some(sb)) = (side(a)?, side(b)?) else {
        return Ok(None);
    };
    let fa = files_below(index, a)?;
    let fb = files_below(index, b)?;
    let b_by_path: HashMap<&str, &FileRow> = fb.iter().map(|f| (f.rel.as_str(), f)).collect();
    let mut b_by_hash: HashMap<&[u8], Vec<&FileRow>> = HashMap::new();
    for f in &fb {
        if let Some(h) = &f.hash {
            b_by_hash.entry(h.as_slice()).or_default().push(f);
        }
    }
    let mut used_b: HashSet<&str> = HashSet::new();
    let mut counts = CompareCounts::default();
    let mut rows = Vec::new();
    for f in &fa {
        let same_path = b_by_path.get(f.rel.as_str()).copied();
        if let Some(g) = same_path {
            if f.hash.is_some() && f.hash == g.hash {
                used_b.insert(g.rel.as_str());
                counts.same += 1;
                counts.a_bytes_in_b += f.size;
                rows.push(CompareRow::of("same", Some(f), Some(g)));
                continue;
            }
            // Never hashed (no other file of that size): most likely the
            // same file, but not proven.
            let partials_differ = matches!((&f.partial, &g.partial), (Some(x), Some(y)) if x != y);
            if f.size == g.size && (f.hash.is_none() || g.hash.is_none()) && !partials_differ {
                used_b.insert(g.rel.as_str());
                counts.unverified += 1;
                rows.push(CompareRow::of("unverified", Some(f), Some(g)));
                continue;
            }
        }
        let elsewhere = f
            .hash
            .as_deref()
            .and_then(|h| b_by_hash.get(h))
            .and_then(|v| {
                v.iter()
                    .find(|g| !used_b.contains(g.rel.as_str()))
                    .or(v.first())
            })
            .copied();
        let row = match (elsewhere, same_path) {
            (Some(g), _) => {
                used_b.insert(g.rel.as_str());
                counts.moved += 1;
                counts.a_bytes_in_b += f.size;
                CompareRow::of("moved", Some(f), Some(g))
            }
            (None, Some(g)) => {
                used_b.insert(g.rel.as_str());
                counts.changed += 1;
                CompareRow::of("changed", Some(f), Some(g))
            }
            (None, None) => {
                counts.only_a += 1;
                CompareRow::of("only_a", Some(f), None)
            }
        };
        rows.push(row);
    }
    for g in &fb {
        if !used_b.contains(g.rel.as_str()) {
            counts.only_b += 1;
            rows.push(CompareRow::of("only_b", None, Some(g)));
        }
    }
    let rank = |s: &str| match s {
        "only_a" => 0,
        "changed" => 1,
        "only_b" => 2,
        "moved" => 3,
        "unverified" => 4,
        _ => 5,
    };
    rows.sort_by(|x, y| {
        rank(x.status).cmp(&rank(y.status)).then(
            x.a.as_ref()
                .or(x.b.as_ref())
                .cmp(&y.a.as_ref().or(y.b.as_ref())),
        )
    });
    let truncated = rows.len() > max_rows;
    rows.truncate(max_rows);
    Ok(Some(Comparison {
        a: sa,
        b: sb,
        counts,
        rows,
        truncated,
    }))
}

// ---------------------------------------------------------------------------
// Where the copies of a folder's files are

#[derive(Debug, Clone, Serialize)]
pub struct Elsewhere {
    pub dir: CompareSide,
    /// Files of the folder with a copy somewhere, and their size.
    pub dup_files: u64,
    pub dup_bytes: u64,
    /// Of those, the size with a copy inside the folder itself.
    pub inside_bytes: u64,
    /// Folders holding copies, the most of this folder first.
    pub places: Vec<Place>,
    /// More folders hold copies than listed.
    pub more: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Place {
    pub entry_id: i64,
    pub path: String,
    pub online: bool,
    pub remote: bool,
    /// Files of the folder found there, and their size.
    pub files: u64,
    pub bytes: u64,
    /// Size of that folder.
    pub total_bytes: u64,
    pub total_files: u64,
}

/// Where the copies of the files of folder `dir` are, grouped by folder.
///
/// A copy counts for the folder that sits where `dir` would: a file two levels
/// down in `dir` counts for the folder two levels above its copy, so that a
/// copied tree shows as one place rather than as each of its sub-folders.
pub fn elsewhere(index: &Index, dir: i64, max: usize) -> Result<Option<Elsewhere>, IndexError> {
    use std::collections::{HashMap, HashSet};
    /// Files of the folder looked at, at most.
    const FILES: i64 = 200_000;
    /// Copies of one content looked at, at most.
    const COPIES: i64 = 500;
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let Some(side) = dir_side(index, &mut resolver, &locator, dir)? else {
        return Ok(None);
    };
    // The sub-folders, with their depth below `dir`.
    let subdirs: HashMap<i64, i64> = index
        .conn
        .prepare(
            "WITH RECURSIVE t(id, depth) AS (
               SELECT ?1, 0
               UNION ALL SELECT e.id, t.depth + 1 FROM entries e JOIN t ON e.parent_id = t.id
               WHERE e.kind = 1)
             SELECT id, depth FROM t",
        )?
        .query_map([dir], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut files_stmt = index.conn.prepare_cached(
        "SELECT e.id, e.full_h, e.size FROM entries e
         WHERE e.parent_id = ?1 AND e.kind = 0 AND e.ignored = 0
           AND e.full_h IN (SELECT full_h FROM dup_groups)",
    )?;
    let mut mine: Vec<(i64, Vec<u8>, u64, i64)> = Vec::new();
    for (&d, &depth) in &subdirs {
        for row in files_stmt.query_map([d], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })? {
            let (id, h, size) = row?;
            mine.push((id, h, size as u64, depth));
        }
        if mine.len() as i64 >= FILES {
            break;
        }
    }
    let mut ancestors = HashSet::new();
    let mut parents: HashMap<i64, Option<i64>> = HashMap::new();
    let mut parent_of = |id: i64| -> Result<Option<i64>, IndexError> {
        if let Some(p) = parents.get(&id) {
            return Ok(*p);
        }
        let p: Option<i64> = index
            .conn
            .query_row("SELECT parent_id FROM entries WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
        parents.insert(id, p);
        Ok(p)
    };
    let mut up = Some(dir);
    while let Some(a) = up {
        ancestors.insert(a);
        up = parent_of(a)?;
    }
    let mut copies_stmt = index.conn.prepare_cached(
        "SELECT id, parent_id FROM entries
         WHERE full_h = ?1 AND kind = 0 AND ignored = 0 LIMIT ?2",
    )?;
    let mut by_hash: HashMap<Vec<u8>, Vec<(i64, i64)>> = HashMap::new();
    let mut found: HashMap<i64, (u64, u64)> = HashMap::new();
    let (mut dup_files, mut dup_bytes, mut inside_bytes) = (0u64, 0u64, 0u64);
    for (id, h, size, depth) in &mine {
        if !by_hash.contains_key(h) {
            let copies = copies_stmt
                .query_map(params![h, COPIES], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            by_hash.insert(h.clone(), copies);
        }
        let mut places = HashSet::new();
        let mut inside = false;
        for &(cid, parent) in &by_hash[h] {
            if cid == *id {
                continue;
            }
            if subdirs.contains_key(&parent) {
                inside = true;
                continue;
            }
            // The folder at the place of `dir`, for that copy.
            let mut place = parent;
            for _ in 0..*depth {
                match parent_of(place)? {
                    Some(p) => place = p,
                    None => break,
                }
            }
            if !ancestors.contains(&place) {
                places.insert(place);
            }
        }
        if places.is_empty() && !inside {
            continue;
        }
        dup_files += 1;
        dup_bytes += size;
        if inside {
            inside_bytes += size;
        }
        for p in places {
            let e = found.entry(p).or_default();
            e.0 += 1;
            e.1 += size;
        }
    }
    let mut ranked: Vec<(i64, (u64, u64))> = found.into_iter().collect();
    ranked.sort_by(|x, y| {
        y.1.1
            .cmp(&x.1.1)
            .then(y.1.0.cmp(&x.1.0))
            .then(x.0.cmp(&y.0))
    });
    let more = ranked.len().saturating_sub(max) as u64;
    let mut places = Vec::new();
    for (id, (files, bytes)) in ranked.into_iter().take(max) {
        let Some(s) = dir_side(index, &mut resolver, &locator, id)? else {
            continue;
        };
        places.push(Place {
            entry_id: id,
            path: s.path,
            online: s.online,
            remote: s.remote,
            files,
            bytes,
            total_bytes: s.bytes,
            total_files: s.files,
        });
    }
    Ok(Some(Elsewhere {
        dir: side,
        dup_files,
        dup_bytes,
        inside_bytes,
        places,
        more,
    }))
}

/// A folder: where it is, its size and file count.
fn dir_side(
    index: &Index,
    resolver: &mut PathResolver,
    locator: &VolumeLocator,
    id: i64,
) -> Result<Option<CompareSide>, IndexError> {
    let Some((vol, bytes, files)) = index
        .conn
        .query_row(
            "SELECT e.volume_id, coalesce(d.total_bytes, 0), coalesce(d.file_count, 0)
             FROM entries e LEFT JOIN dir_digests d ON d.entry_id = e.id
             WHERE e.id = ?1 AND e.kind = 1",
            [id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let rel = resolver.dir(id)?;
    let at = locator.locate(vol, &rel);
    Ok(Some(CompareSide {
        entry_id: id,
        path: at.path,
        online: at.online,
        remote: at.remote,
        files: files as u64,
        bytes: bytes as u64,
    }))
}

// ---------------------------------------------------------------------------
// Search, empty folders, previews

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub entry_id: i64,
    pub is_dir: bool,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub online: bool,
    pub remote: bool,
    /// Other copies of this file (0 when unique or unknown).
    pub copies: u64,
    /// Offline: when its disk was last seen (seconds).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen: Option<i64>,
}

/// `(id, volume, parent, name, kind, size, phys, id)` of a search hit.
type HitRow = (
    i64,
    i64,
    Option<i64>,
    Vec<u8>,
    i64,
    i64,
    Option<i64>,
    Option<i64>,
);

/// Entries whose name contains `q` (case-insensitive), folders first.
pub fn search(index: &Index, q: &str, limit: usize) -> Result<Vec<SearchHit>, IndexError> {
    let q = q.trim();
    if q.len() < 2 {
        return Ok(Vec::new());
    }
    let pattern = format!(
        "%{}%",
        q.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let rows: Vec<HitRow> = index
        .conn
        .prepare_cached(
            "SELECT e.id, e.volume_id, e.parent_id, e.name, e.kind,
                    coalesce(d.total_bytes - d.shared_bytes, e.size), g.phys, e.id
             FROM entries e
             LEFT JOIN dir_digests d ON d.entry_id = e.id
             LEFT JOIN dup_groups g ON g.full_h = e.full_h
             WHERE e.parent_id IS NOT NULL AND e.kind IN (0, 1)
               AND CAST(e.name AS TEXT) LIKE ?1 ESCAPE '\\'
             ORDER BY e.kind DESC, coalesce(d.total_bytes - d.shared_bytes, e.size) DESC
             LIMIT ?2",
        )?
        .query_map(params![pattern, limit as i64], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let seen: std::collections::HashMap<i64, Option<i64>> = index
        .conn
        .prepare("SELECT id, last_seen FROM volumes")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for (id, vol, parent, name, kind, size, phys, _) in rows {
        let rel = match parent {
            Some(p) => resolver.child(p, &name)?,
            None => continue,
        };
        let loc = locator.locate(vol, &rel);
        out.push(SearchHit {
            entry_id: id,
            is_dir: kind == 1,
            name: display(&name),
            path: loc.path,
            size: size as u64,
            online: loc.online,
            remote: loc.remote,
            copies: phys.map_or(0, |p| (p - 1).max(0) as u64),
            seen: (!loc.online && !loc.remote)
                .then(|| seen.get(&vol).copied().flatten())
                .flatten(),
        });
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct EmptyDir {
    pub entry_id: i64,
    pub path: String,
    pub online: bool,
}

/// Folders without any file below them (only the highest of a branch).
pub fn empty_dirs(index: &Index, limit: usize) -> Result<(u64, Vec<EmptyDir>), IndexError> {
    let base = "FROM dir_digests d JOIN entries e ON e.id = d.entry_id
                JOIN dir_digests pd ON pd.entry_id = e.parent_id
                WHERE d.file_count = 0 AND pd.file_count > 0";
    let total: i64 = index
        .conn
        .query_row(&format!("SELECT count(*) {base}"), [], |r| r.get(0))?;
    let rows: Vec<(i64, i64)> = index
        .conn
        .prepare(&format!(
            "SELECT e.id, e.volume_id {base} ORDER BY e.id LIMIT ?1"
        ))?
        .query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut out = Vec::new();
    for (id, vol) in rows {
        let loc = locator.locate(vol, &resolver.dir(id)?);
        out.push(EmptyDir {
            entry_id: id,
            path: loc.path,
            online: loc.online,
        });
    }
    Ok((total as u64, out))
}

/// Local path of an indexed file that looks like a picture (for previews).
pub fn image_path(index: &Index, entry_id: i64) -> Result<Option<std::path::PathBuf>, IndexError> {
    const IMAGES: &[&str] = &[
        "jpg", "jpeg", "png", "gif", "webp", "avif", "bmp", "svg", "tif", "tiff",
    ];
    path_of_kind(index, entry_id, 200 << 20, &|ext| IMAGES.contains(&ext))
}

/// Local path of any file, for the preview of its contents (served in parts:
/// no size limit), if reachable.
pub fn file_path(index: &Index, entry_id: i64) -> Result<Option<std::path::PathBuf>, IndexError> {
    path_of_kind(index, entry_id, i64::MAX, &|_| true)
}

/// Local path of a file of this machine's own disks (what other machines
/// may open), a link put in its place excepted.
pub fn own_file(index: &Index, entry_id: i64) -> Result<Option<std::path::PathBuf>, IndexError> {
    let own: bool = index.conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM entries WHERE id = ?1 AND kind = 0 AND remote_id IS NULL)",
        [entry_id],
        |r| r.get(0),
    )?;
    if !own {
        return Ok(None);
    }
    Ok(file_path(index, entry_id)?
        .filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file())))
}

/// A file indexed from another machine.
#[derive(Debug, Clone)]
pub struct RemoteFile {
    pub volume_id: i64,
    /// Its id there.
    pub remote_id: i64,
    pub name: String,
    pub size: u64,
}

pub fn remote_file(index: &Index, entry_id: i64) -> Result<Option<RemoteFile>, IndexError> {
    Ok(index
        .conn
        .query_row(
            "SELECT volume_id, remote_id, name, size FROM entries
             WHERE id = ?1 AND kind = 0 AND remote_id IS NOT NULL",
            [entry_id],
            |r| {
                Ok(RemoteFile {
                    volume_id: r.get(0)?,
                    remote_id: r.get(1)?,
                    name: display(&r.get::<_, Vec<u8>>(2)?),
                    size: r.get::<_, i64>(3)?.max(0) as u64,
                })
            },
        )
        .optional()?)
}

/// Local path of a picture a thumbnail can be made of (camera raw and HEIF
/// included), if reachable.
pub fn picture_path(
    index: &Index,
    entry_id: i64,
) -> Result<Option<std::path::PathBuf>, IndexError> {
    use crate::similar::{EXTENSIONS, HEIF, RAW};
    path_of_kind(index, entry_id, 200 << 20, &|ext| {
        EXTENSIONS.contains(&ext) || RAW.contains(&ext) || HEIF.contains(&ext)
    })
}

fn path_of_kind(
    index: &Index,
    entry_id: i64,
    max_size: i64,
    wanted: &dyn Fn(&str) -> bool,
) -> Result<Option<std::path::PathBuf>, IndexError> {
    // Volume, parent, name, size, content hash.
    type Row = (i64, i64, Vec<u8>, i64, Option<Vec<u8>>);
    let row: Option<Row> = index
        .conn
        .query_row(
            "SELECT volume_id, parent_id, name, size, full_h FROM entries WHERE id = ?1 AND kind = 0",
            [entry_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((vol, parent, name, size, full_h)) = row else {
        return Ok(None);
    };
    let ext = display(&name)
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_lowercase();
    if !wanted(&ext) || size > max_size {
        return Ok(None);
    }
    let mut resolver = PathResolver::new(index);
    let locator = VolumeLocator::new(index)?;
    let rel = resolver.child(parent, &name)?;
    if let Some(p) = locator.resolve(vol, &rel).filter(|p| p.exists()) {
        return Ok(Some(p));
    }
    // Out of reach (unplugged disk, another machine): any identical copy
    // here shows the same contents.
    let Some(h) = full_h else { return Ok(None) };
    let mut stmt = index.conn.prepare(
        "SELECT volume_id, parent_id, name FROM entries
         WHERE full_h = ?1 AND kind = 0 AND id <> ?2 LIMIT 50",
    )?;
    let others = stmt
        .query_map(rusqlite::params![h, entry_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (vol, parent, name) in others {
        let rel = resolver.child(parent, &name)?;
        if let Some(p) = locator.resolve(vol, &rel).filter(|p| p.exists()) {
            return Ok(Some(p));
        }
    }
    Ok(None)
}

/// Local path of a video or a sound file (a frame or its cover is shown).
pub fn media_path(index: &Index, entry_id: i64) -> Result<Option<std::path::PathBuf>, IndexError> {
    use crate::similar::{AUDIO, VIDEO};
    path_of_kind(index, entry_id, i64::MAX, &|ext| {
        VIDEO.contains(&ext) || AUDIO.contains(&ext)
    })
}
