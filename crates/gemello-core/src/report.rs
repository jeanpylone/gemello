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
            online: locator.is_online(v.id),
            root_entry: default_node(index, v.id)?,
            volume: v,
        });
    }
    let (dup_groups, dup_reclaimable): (i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(sum(size * (phys - 1)), 0) FROM (
           SELECT max(size) AS size,
                  count(DISTINCT volume_id || ':' || coalesce(dev, '') || ':' || coalesce(inode, -id)) AS phys
           FROM entries WHERE kind = 0 AND full_h IS NOT NULL GROUP BY full_h
         ) WHERE phys > 1",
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

/// The volume root, descended through single-child placeholder chains
/// (`/` → `home` → `jp` → `Photos` when only Photos was scanned).
pub fn default_node(index: &Index, volume_id: i64) -> Result<Option<i64>, IndexError> {
    let conn = &index.conn;
    let Some(mut id) = conn
        .query_row(
            "SELECT id FROM entries WHERE volume_id = ?1 AND parent_id IS NULL",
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
    let abs = locator.resolve(volume_id, &rel);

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
        online: abs.is_some(),
        path: abs
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| format!("/{}", rel.display())),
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
            "SELECT total_bytes, dup_bytes, file_count FROM dir_digests WHERE entry_id = ?1",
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
             ORDER BY d.total_bytes DESC",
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

fn display(name: &[u8]) -> String {
    bytes_to_os(name).to_string_lossy().into_owned()
}
