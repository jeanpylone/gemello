//! Recommendations for the home page: batches of duplicates that can go to
//! the cart in one click, largest gain first.
//!
//! The candidates (which groups, how much they free) depend on the analysis
//! and the roles, and are cached by the hub; what is already in the cart is
//! taken out at each request.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::Serialize;

use crate::alerts::is_system_path;
use crate::cart::Addition;
use crate::index::{Index, IndexError};
use crate::roles::Roles;
use crate::twins::TwinGroup;
use crate::util::hex;

/// At most this many groups per recommendation (the rest comes next time).
const MAX_GROUPS: usize = 2000;
const BIG: i64 = 1 << 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecKind {
    /// Identical folders on these disks.
    Twins,
    /// Copies of files of 1 GiB or more.
    BigFiles,
    /// Files named like copies (`x (1).jpg`, `Copy of x`) with an original.
    CopyNames,
    /// Copies in transit folders (Downloads, Desktop…) that exist elsewhere.
    Transit,
}

#[derive(Debug, Clone, Serialize)]
pub struct Recommendation {
    pub id: String,
    pub kind: RecKind,
    pub reclaimable: u64,
    pub groups: u64,
    /// Disks involved (twins).
    pub volumes: Vec<String>,
    /// A few examples (folder or file paths).
    pub samples: Vec<String>,
}

/// A group of identical files as a candidate.
#[derive(Debug, Clone)]
struct FileGroup {
    hash: Vec<u8>,
    reclaim: u64,
    sample: String,
}

/// File-level candidates, computed once per analysis (and roles).
#[derive(Debug, Clone, Default)]
pub struct Candidates {
    big: Vec<FileGroup>,
    copy_names: Vec<FileGroup>,
    transit: Vec<FileGroup>,
}

fn file_groups(index: &Index, sql: &str) -> Result<Vec<FileGroup>, IndexError> {
    let mut stmt = index.conn.prepare(sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(FileGroup {
            hash: r.get(0)?,
            reclaim: r.get::<_, i64>(1)?.max(0) as u64,
            sample: String::from_utf8_lossy(&r.get::<_, Vec<u8>>(2)?).into_owned(),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn candidates(index: &Index) -> Result<Candidates, IndexError> {
    let big = file_groups(
        index,
        &format!(
            "SELECT g.full_h, g.reclaim,
                    (SELECT name FROM entries e WHERE e.full_h = g.full_h LIMIT 1)
             FROM dup_groups g WHERE g.size >= {BIG} AND g.reclaim > 0
             ORDER BY g.reclaim DESC LIMIT {MAX_GROUPS}"
        ),
    )?;
    // Copies by name, when the group also has a copy named normally.
    let copy_names = file_groups(
        index,
        &format!(
            "SELECT g.full_h, g.reclaim, min(e.name) FROM entries e NOT INDEXED
             JOIN dup_groups g ON g.full_h = e.full_h
             WHERE e.full_h IS NOT NULL AND e.kind = 0 AND g.reclaim > 0
               AND (e.name GLOB '*([0-9])*' OR e.name GLOB '*([0-9][0-9])*'
                    OR lower(CAST(e.name AS TEXT)) GLOB '*cop[yi]*'
                    OR lower(CAST(e.name AS TEXT)) GLOB '*kopie*')
             GROUP BY g.full_h
             HAVING count(*) < (SELECT count(*) FROM entries o WHERE o.full_h = g.full_h)
             ORDER BY g.reclaim DESC LIMIT {MAX_GROUPS}"
        ),
    )?;
    let transit = if crate::roles::fill_transit(index)? > 0 {
        file_groups(
            index,
            &format!(
                "SELECT g.full_h, g.reclaim, min(e.name) FROM temp.transit t
                 JOIN entries e ON e.id = t.id
                 JOIN dup_groups g ON g.full_h = e.full_h
                 WHERE e.kind = 0 AND g.reclaim > 0
                 GROUP BY g.full_h
                 HAVING count(*) < (SELECT count(*) FROM entries o WHERE o.full_h = g.full_h)
                 ORDER BY g.reclaim DESC LIMIT {MAX_GROUPS}"
            ),
        )?
    } else {
        Vec::new()
    };
    Ok(Candidates {
        big,
        copy_names,
        transit,
    })
}

/// What the cart already holds, and the groups said not to be duplicates
/// (triage).
pub struct InCart {
    pub entries: HashSet<i64>,
    pub hashes: HashSet<Vec<u8>>,
}

pub fn in_cart(index: &Index) -> Result<InCart, IndexError> {
    let mut out = InCart {
        entries: HashSet::new(),
        hashes: HashSet::new(),
    };
    for key in crate::triage::dismissed(index)? {
        let Some((kind, h)) = key.split_once(':') else {
            continue;
        };
        let Some(h) = crate::util::from_hex(h) else {
            continue;
        };
        if kind == "folders" {
            let mut stmt = index
                .conn
                .prepare_cached("SELECT entry_id FROM dir_digests WHERE content_h = ?1")?;
            for id in stmt.query_map([&h], |r| r.get(0))? {
                out.entries.insert(id?);
            }
        } else {
            out.hashes.insert(h);
        }
    }
    let Some(plan) = crate::cart::current(index)? else {
        return Ok(out);
    };
    let mut stmt = index.conn.prepare(
        "SELECT pi.entry_id, e.full_h FROM plan_items pi
         LEFT JOIN entries e ON e.id = pi.entry_id WHERE pi.plan_id = ?1",
    )?;
    let mut rows = stmt.query([plan])?;
    while let Some(r) = rows.next()? {
        out.entries.insert(r.get(0)?);
        if let Some(h) = r.get::<_, Option<Vec<u8>>>(1)? {
            out.hashes.insert(h);
        }
    }
    Ok(out)
}

/// Twin groups worth proposing: two copies or more outside wanted
/// (sync, backup, archive) folders, not already in the cart.
fn twin_batches<'a>(
    twins: &'a [TwinGroup],
    roles: &Roles,
    cart: &InCart,
) -> HashMap<BTreeSet<String>, Vec<&'a TwinGroup>> {
    let mut by_disks: HashMap<BTreeSet<String>, Vec<&TwinGroup>> = HashMap::new();
    for g in twins {
        if g.dirs.iter().any(|d| cart.entries.contains(&d.entry_id)) {
            continue;
        }
        let usable: Vec<_> = g
            .dirs
            .iter()
            .filter(|d| {
                (d.online || d.remote)
                    && !roles.of(d.volume_id, &d.path).is_some_and(|r| r.expected())
            })
            .collect();
        if usable.len() < 2 || usable.iter().any(|d| is_system_path(&d.path)) {
            continue;
        }
        let disks: BTreeSet<String> = usable.iter().map(|d| d.volume.clone()).collect();
        by_disks.entry(disks).or_default().push(g);
    }
    by_disks
}

fn twin_id(disks: &BTreeSet<String>) -> String {
    format!(
        "twins:{}",
        disks.iter().cloned().collect::<Vec<_>>().join("|")
    )
}

pub fn recommend(
    twins: &[TwinGroup],
    files: &Candidates,
    roles: &Roles,
    cart: &InCart,
) -> Vec<Recommendation> {
    let mut out = Vec::new();
    for (disks, groups) in twin_batches(twins, roles, cart) {
        let reclaimable = groups.iter().map(|g| g.reclaimable).sum();
        out.push(Recommendation {
            id: twin_id(&disks),
            kind: RecKind::Twins,
            reclaimable,
            groups: groups.len().min(MAX_GROUPS) as u64,
            volumes: disks.into_iter().collect(),
            samples: groups
                .iter()
                .take(3)
                .filter_map(|g| g.dirs.first().map(|d| d.path.clone()))
                .collect(),
        });
    }
    for (id, kind, list) in [
        ("big", RecKind::BigFiles, &files.big),
        ("copy_names", RecKind::CopyNames, &files.copy_names),
        ("transit", RecKind::Transit, &files.transit),
    ] {
        let left: Vec<&FileGroup> = list
            .iter()
            .filter(|g| !cart.hashes.contains(&g.hash))
            .collect();
        if left.is_empty() {
            continue;
        }
        out.push(Recommendation {
            id: id.into(),
            kind,
            reclaimable: left.iter().map(|g| g.reclaim).sum(),
            groups: left.len() as u64,
            volumes: Vec::new(),
            samples: left.iter().take(3).map(|g| g.sample.clone()).collect(),
        });
    }
    out.retain(|r| r.reclaimable > 0);
    out.sort_by_key(|r| std::cmp::Reverse(r.reclaimable));
    out
}

/// The groups of a recommendation, to add them to the cart.
pub fn additions(
    id: &str,
    twins: &[TwinGroup],
    files: &Candidates,
    roles: &Roles,
    cart: &InCart,
) -> Vec<Addition> {
    if id.starts_with("twins:") {
        return twin_batches(twins, roles, cart)
            .into_iter()
            .find(|(disks, _)| twin_id(disks) == id)
            .map(|(_, groups)| {
                groups
                    .into_iter()
                    .take(MAX_GROUPS)
                    .map(|g| Addition::Folders {
                        entries: g.dirs.iter().map(|d| d.entry_id).collect(),
                        keep: None,
                    })
                    .collect()
            })
            .unwrap_or_default();
    }
    let list = match id {
        "big" => &files.big,
        "copy_names" => &files.copy_names,
        "transit" => &files.transit,
        _ => return Vec::new(),
    };
    list.iter()
        .filter(|g| !cart.hashes.contains(&g.hash))
        .map(|g| Addition::Files {
            hash: hex(&g.hash),
            keep: None,
        })
        .collect()
}
