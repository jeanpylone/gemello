//! Action plans (SPEC F6): which copy to keep, what to do with the others.
//!
//! A plan is built from twin folders first (largest first), then duplicate
//! files, so overlapping groups are never counted twice and the space figure
//! is exact. Invariant: every removed item has a designated *kept* copy that
//! is itself never removed nor inside a removed folder.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::dupes::{self, DupGroup};
use crate::index::{Index, IndexError};
use crate::twins::{self, TwinGroup, TwinOptions};
use crate::util::now_secs;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// Move to `.gemello-quarantine/` on the same volume (reversible).
    Quarantine,
    /// Replace by a hard link to the kept copy (files on the same volume).
    Hardlink,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quarantine => "quarantine",
            Self::Hardlink => "hardlink",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Tie {
    /// Keep the oldest copy (the original, usually).
    #[default]
    Oldest,
    Newest,
    /// Keep the copy with the shortest path.
    Shortest,
}

/// How to choose the copy to keep, criteria in order.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Rules {
    /// Keep copies under these paths, in order of preference.
    #[serde(default)]
    pub prefer: Vec<String>,
    /// Remove copies under these paths first (backups, downloads…).
    #[serde(default)]
    pub avoid: Vec<String>,
    /// Avoid names like `x (1).jpg`, `Copy of x`, `x - Copie`.
    #[serde(default = "yes")]
    pub avoid_copy_names: bool,
    #[serde(default)]
    pub tie: Tie,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanOptions {
    pub action: Action,
    /// Include twin folders at least this big (quarantine only).
    pub twins_min_size: Option<u64>,
    /// Include duplicate files at least this big.
    pub dupes_min_size: Option<u64>,
    #[serde(default)]
    pub rules: Rules,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanItem {
    pub id: i64,
    pub grp: i64,
    pub kind: String,
    pub op: String,
    pub entry_id: i64,
    pub volume_id: i64,
    pub path: String,
    pub is_dir: bool,
    pub bytes: u64,
    pub mtime: i64,
    pub excluded: bool,
    pub status: String,
    pub message: Option<String>,
    pub dst: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanGroup {
    pub grp: i64,
    pub kind: String,
    pub excluded: bool,
    pub bytes: u64,
    pub items: Vec<PlanItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanSummary {
    pub id: i64,
    pub created: i64,
    pub status: String,
    pub options: PlanOptions,
    pub groups: u64,
    pub removals: u64,
    /// Exact bytes freed by the plan (after purging the quarantine).
    pub bytes: u64,
    pub done: u64,
    pub failed: u64,
    pub skipped: u64,
}

// ---------------------------------------------------------------------------
// Building

struct Member {
    entry_id: i64,
    volume_id: i64,
    path: String,
    mtime: i64,
    phys: Option<(i64, i64)>,
}

#[derive(Default)]
struct Guard {
    removed_dirs: HashSet<String>,
    removed_files: HashSet<String>,
    keepers: HashSet<String>,
    keeper_ancestors: HashSet<String>,
    kept_twin_dirs: Vec<String>,
}

impl Guard {
    /// Inside (or equal to) a folder already removed by the plan.
    fn is_removed(&self, path: &str) -> bool {
        self.removed_files.contains(path)
            || Path::new(path)
                .ancestors()
                .any(|a| self.removed_dirs.contains(a.to_string_lossy().as_ref()))
    }

    /// Removing `path` would take a kept copy with it.
    fn holds_keeper(&self, path: &str) -> bool {
        self.keepers.contains(path) || self.keeper_ancestors.contains(path)
    }

    fn keep(&mut self, path: &str, is_dir: bool) {
        self.keepers.insert(path.to_string());
        for a in Path::new(path).ancestors().skip(1) {
            self.keeper_ancestors
                .insert(a.to_string_lossy().into_owned());
        }
        if is_dir {
            self.kept_twin_dirs.push(path.to_string());
        }
    }

    fn in_kept_twin(&self, path: &str) -> bool {
        self.kept_twin_dirs.iter().any(|d| within(path, d))
    }
}

/// `path` is `prefix` or below it.
pub fn within(path: &str, prefix: &str) -> bool {
    let prefix = prefix.trim_end_matches(['/', '\\']);
    if prefix.is_empty() {
        return true;
    }
    path == prefix
        || (path.starts_with(prefix)
            && matches!(path.as_bytes().get(prefix.len()), Some(b'/' | b'\\')))
}

/// Names that look like copies: `x (1).jpg`, `Copy of x`, `x - Copie`, `x_copy`.
pub fn looks_like_copy(path: &str) -> bool {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_lowercase();
    if ["copy", "copie", "kopie", "copia"]
        .iter()
        .any(|w| name.contains(w))
    {
        return true;
    }
    // "(<digits>)"
    let b = name.as_bytes();
    let mut i = 0;
    while let Some(open) = b[i..].iter().position(|&c| c == b'(') {
        let start = i + open + 1;
        let digits = b[start..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 && b.get(start + digits) == Some(&b')') {
            return true;
        }
        i = start;
    }
    false
}

/// `(mtime, dev, inode)` of an entry.
type EntryMeta = (i64, Option<i64>, Option<i64>);

type RankKey = (usize, u8, u8, u8, i128, usize, usize, String);

fn rank(m: &Member, rules: &Rules, guard: &Guard) -> RankKey {
    let prefer = rules
        .prefer
        .iter()
        .position(|p| within(&m.path, p))
        .unwrap_or(rules.prefer.len());
    let avoid = rules.avoid.iter().any(|p| within(&m.path, p)) as u8;
    let outside_kept = !guard.in_kept_twin(&m.path) as u8;
    let copyish = (rules.avoid_copy_names && looks_like_copy(&m.path)) as u8;
    let tie = match rules.tie {
        Tie::Oldest => m.mtime as i128,
        Tie::Newest => -(m.mtime as i128),
        Tie::Shortest => 0,
    };
    let depth = m.path.matches(['/', '\\']).count();
    (
        prefer,
        avoid,
        outside_kept,
        copyish,
        tie,
        depth,
        m.path.len(),
        m.path.clone(),
    )
}

fn entry_meta(index: &Index, id: i64) -> Result<Option<EntryMeta>, IndexError> {
    Ok(index
        .conn
        .prepare_cached("SELECT mtime, dev, inode FROM entries WHERE id = ?1")?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?)
}

struct Row {
    grp: i64,
    kind: &'static str,
    op: &'static str,
    m: Member,
    is_dir: bool,
    bytes: u64,
}

/// Builds and stores a draft plan; returns its id.
pub fn create(index: &mut Index, opts: &PlanOptions) -> Result<i64, IndexError> {
    let twin_groups: Vec<TwinGroup> = match (opts.action, opts.twins_min_size) {
        (Action::Quarantine, Some(min)) => twins::find_twins(
            index,
            &TwinOptions {
                min_bytes: min,
                min_files: 1,
            },
        )?,
        _ => Vec::new(),
    };
    let dupe_groups: Vec<DupGroup> = match opts.dupes_min_size {
        Some(min) => dupes::find_duplicates(index, min)?,
        None => Vec::new(),
    };

    let mut guard = Guard::default();
    let mut rows: Vec<Row> = Vec::new();
    let mut grp = 0i64;

    for g in &twin_groups {
        let mut members = Vec::new();
        for d in g
            .dirs
            .iter()
            .filter(|d| d.online && !guard.is_removed(&d.path))
        {
            if let Some((mtime, dev, inode)) = entry_meta(index, d.entry_id)? {
                members.push(Member {
                    entry_id: d.entry_id,
                    volume_id: d.volume_id,
                    path: d.path.clone(),
                    mtime,
                    phys: dev.zip(inode),
                });
            }
        }
        if members.len() < 2 {
            continue;
        }
        members.sort_by_cached_key(|m| rank(m, &opts.rules, &guard));
        let mut it = members.into_iter();
        let keeper = it.next().expect("len >= 2");
        let removable: Vec<Member> = it.filter(|m| !guard.holds_keeper(&m.path)).collect();
        if removable.is_empty() {
            continue;
        }
        grp += 1;
        guard.keep(&keeper.path, true);
        rows.push(Row {
            grp,
            kind: "twin",
            op: "keep",
            m: keeper,
            is_dir: true,
            bytes: g.bytes,
        });
        for m in removable {
            guard.removed_dirs.insert(m.path.clone());
            rows.push(Row {
                grp,
                kind: "twin",
                op: "quarantine",
                m,
                is_dir: true,
                bytes: g.bytes,
            });
        }
    }

    for g in &dupe_groups {
        let mut members = Vec::new();
        for f in g
            .files
            .iter()
            .filter(|f| f.online && !guard.is_removed(&f.path))
        {
            if let Some((mtime, dev, inode)) = entry_meta(index, f.entry_id)? {
                members.push(Member {
                    entry_id: f.entry_id,
                    volume_id: f.volume_id,
                    path: f.path.clone(),
                    mtime,
                    phys: dev.zip(inode),
                });
            }
        }
        if members.len() < 2 {
            continue;
        }
        members.sort_by_cached_key(|m| rank(m, &opts.rules, &guard));
        let mut it = members.into_iter();
        let keeper = it.next().expect("len >= 2");
        let mut seen_phys: HashSet<(i64, i64, i64)> = HashSet::new();
        if let Some(p) = keeper.phys {
            seen_phys.insert((keeper.volume_id, p.0, p.1));
        }
        let mut removable = Vec::new();
        for m in it {
            if guard.holds_keeper(&m.path) {
                continue;
            }
            // Already a hard link of a copy we keep or remove: nothing to gain.
            if let Some(p) = m.phys
                && !seen_phys.insert((m.volume_id, p.0, p.1))
            {
                continue;
            }
            if opts.action == Action::Hardlink
                && (m.volume_id != keeper.volume_id
                    || m.phys.map(|p| p.0) != keeper.phys.map(|p| p.0))
            {
                continue; // hard links cannot cross file systems
            }
            removable.push(m);
        }
        if removable.is_empty() {
            continue;
        }
        grp += 1;
        guard.keep(&keeper.path, false);
        rows.push(Row {
            grp,
            kind: "dupe",
            op: "keep",
            m: keeper,
            is_dir: false,
            bytes: g.size,
        });
        for m in removable {
            guard.removed_files.insert(m.path.clone());
            rows.push(Row {
                grp,
                kind: "dupe",
                op: opts.action.as_str(),
                m,
                is_dir: false,
                bytes: g.size,
            });
        }
    }

    let conn = &index.conn;
    conn.execute_batch("BEGIN")?;
    let token = {
        let mut h = blake3::Hasher::new();
        h.update(
            &std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
                .to_le_bytes(),
        );
        h.update(&std::process::id().to_le_bytes());
        h.finalize().to_hex()[..8].to_string()
    };
    conn.execute(
        "INSERT INTO plans (created, status, rules_json, token) VALUES (?1, 'draft', ?2, ?3)",
        params![
            now_secs(),
            serde_json::to_string(opts).unwrap_or_default(),
            token
        ],
    )?;
    let plan_id = conn.last_insert_rowid();
    {
        let mut stmt = conn.prepare(
            "INSERT INTO plan_items (plan_id, grp, kind, op, entry_id, volume_id, path, is_dir, bytes, mtime)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?;
        for r in &rows {
            stmt.execute(params![
                plan_id,
                r.grp,
                r.kind,
                r.op,
                r.m.entry_id,
                r.m.volume_id,
                r.m.path,
                r.is_dir,
                r.bytes as i64,
                r.m.mtime
            ])?;
        }
    }
    conn.execute_batch("COMMIT")?;
    Ok(plan_id)
}

// ---------------------------------------------------------------------------
// Reading and editing

fn read_items(index: &Index, plan_id: i64, grp: Option<i64>) -> Result<Vec<PlanItem>, IndexError> {
    let mut stmt = index.conn.prepare_cached(
        "SELECT id, grp, kind, op, entry_id, volume_id, path, is_dir, bytes, mtime, excluded,
                status, message, dst
         FROM plan_items WHERE plan_id = ?1 AND (?2 IS NULL OR grp = ?2)
         ORDER BY grp, op != 'keep', path",
    )?;
    let rows = stmt.query_map(params![plan_id, grp], |r| {
        Ok(PlanItem {
            id: r.get(0)?,
            grp: r.get(1)?,
            kind: r.get(2)?,
            op: r.get(3)?,
            entry_id: r.get(4)?,
            volume_id: r.get(5)?,
            path: r.get(6)?,
            is_dir: r.get(7)?,
            bytes: r.get::<_, i64>(8)? as u64,
            mtime: r.get(9)?,
            excluded: r.get(10)?,
            status: r.get(11)?,
            message: r.get(12)?,
            dst: r.get(13)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn items(index: &Index, plan_id: i64) -> Result<Vec<PlanItem>, IndexError> {
    read_items(index, plan_id, None)
}

fn group_items(items: Vec<PlanItem>) -> Vec<PlanGroup> {
    let mut groups: Vec<PlanGroup> = Vec::new();
    for it in items {
        match groups.last_mut() {
            Some(g) if g.grp == it.grp => g.items.push(it),
            _ => groups.push(PlanGroup {
                grp: it.grp,
                kind: it.kind.clone(),
                excluded: it.excluded,
                bytes: 0,
                items: vec![it],
            }),
        }
    }
    for g in &mut groups {
        g.bytes = g
            .items
            .iter()
            .filter(|i| i.op != "keep")
            .map(|i| i.bytes)
            .sum();
    }
    groups
}

/// Groups of a plan, largest first.
pub fn groups(index: &Index, plan_id: i64) -> Result<Vec<PlanGroup>, IndexError> {
    let mut g = group_items(items(index, plan_id)?);
    g.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.grp.cmp(&b.grp)));
    Ok(g)
}

pub fn summary(index: &Index, plan_id: i64) -> Result<Option<PlanSummary>, IndexError> {
    let head: Option<(i64, String, String)> = index
        .conn
        .query_row(
            "SELECT created, status, rules_json FROM plans WHERE id = ?1",
            [plan_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((created, status, json)) = head else {
        return Ok(None);
    };
    let Ok(options) = serde_json::from_str::<PlanOptions>(&json) else {
        return Ok(None);
    };
    let (groups, removals, bytes, done, failed, skipped): (i64, i64, i64, i64, i64, i64) =
        index.conn.query_row(
            "SELECT count(DISTINCT grp), count(*), coalesce(sum(bytes), 0),
                    sum(status IN ('done', 'purged')), sum(status = 'failed'), sum(status = 'skipped')
             FROM plan_items WHERE plan_id = ?1 AND op != 'keep' AND NOT excluded",
            [plan_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                    r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                    r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                ))
            },
        )?;
    Ok(Some(PlanSummary {
        id: plan_id,
        created,
        status,
        options,
        groups: groups as u64,
        removals: removals as u64,
        bytes: bytes as u64,
        done: done as u64,
        failed: failed as u64,
        skipped: skipped as u64,
    }))
}

pub fn list(index: &Index) -> Result<Vec<PlanSummary>, IndexError> {
    let ids: Vec<i64> = index
        .conn
        .prepare("SELECT id FROM plans ORDER BY id DESC")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for id in ids {
        if let Some(s) = summary(index, id)? {
            out.push(s);
        }
    }
    Ok(out)
}

pub fn status(index: &Index, plan_id: i64) -> Result<Option<String>, IndexError> {
    Ok(index
        .conn
        .query_row("SELECT status FROM plans WHERE id = ?1", [plan_id], |r| {
            r.get(0)
        })
        .optional()?)
}

pub(crate) fn set_status(index: &Index, plan_id: i64, status: &str) -> Result<(), IndexError> {
    index.conn.execute(
        "UPDATE plans SET status = ?2 WHERE id = ?1",
        params![plan_id, status],
    )?;
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("plan not found")]
    NotFound,
    #[error("only draft plans can be changed")]
    NotDraft,
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Index(#[from] IndexError),
}

impl From<rusqlite::Error> for EditError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Index(e.into())
    }
}

fn require_draft(index: &Index, plan_id: i64) -> Result<(), EditError> {
    match status(index, plan_id)? {
        None => Err(EditError::NotFound),
        Some(s) if s == "draft" => Ok(()),
        Some(_) => Err(EditError::NotDraft),
    }
}

/// Includes or excludes a whole group.
pub fn set_excluded(
    index: &Index,
    plan_id: i64,
    grp: i64,
    excluded: bool,
) -> Result<(), EditError> {
    require_draft(index, plan_id)?;
    index.conn.execute(
        "UPDATE plan_items SET excluded = ?3 WHERE plan_id = ?1 AND grp = ?2",
        params![plan_id, grp, excluded],
    )?;
    Ok(())
}

/// Makes `item_id` the kept copy of its group, if that keeps the plan safe.
pub fn set_keeper(index: &Index, plan_id: i64, item_id: i64) -> Result<(), EditError> {
    require_draft(index, plan_id)?;
    let all = items(index, plan_id)?;
    let new = all
        .iter()
        .find(|i| i.id == item_id)
        .ok_or_else(|| EditError::Invalid("no such item".into()))?;
    let grp = new.grp;
    let old = all
        .iter()
        .find(|i| i.grp == grp && i.op == "keep")
        .ok_or_else(|| EditError::Invalid("group has no kept copy".into()))?;
    if old.id == new.id {
        return Ok(());
    }
    let removal_op = all
        .iter()
        .find(|i| i.grp == grp && i.op != "keep")
        .map(|i| i.op.clone())
        .unwrap_or_else(|| "quarantine".into());

    // The new keeper must not sit inside something another group removes,
    // and the old keeper (now removed) must not hold another group's keeper.
    for other in all.iter().filter(|i| i.grp != grp && !i.excluded) {
        if other.op != "keep" && within(&new.path, &other.path) {
            return Err(EditError::Invalid(format!(
                "{} is inside {}, removed by group {}",
                new.path, other.path, other.grp
            )));
        }
        if other.op == "keep" && within(&other.path, &old.path) {
            return Err(EditError::Invalid(format!(
                "{} holds {}, kept by group {}",
                old.path, other.path, other.grp
            )));
        }
    }
    let tx = index.conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE plan_items SET op = ?2 WHERE id = ?1",
        params![old.id, removal_op],
    )?;
    tx.execute("UPDATE plan_items SET op = 'keep' WHERE id = ?1", [new.id])?;
    tx.commit()?;
    Ok(())
}

/// Deletes a plan that was never executed.
pub fn delete(index: &Index, plan_id: i64) -> Result<(), EditError> {
    require_draft(index, plan_id)?;
    index
        .conn
        .execute("DELETE FROM plan_items WHERE plan_id = ?1", [plan_id])?;
    index
        .conn
        .execute("DELETE FROM plans WHERE id = ?1", [plan_id])?;
    Ok(())
}

/// Name of a plan's quarantine folder: `plan-<id>-<token>`.
pub fn quarantine_name(index: &Index, plan_id: i64) -> Result<String, IndexError> {
    let token: Option<String> =
        index
            .conn
            .query_row("SELECT token FROM plans WHERE id = ?1", [plan_id], |r| {
                r.get(0)
            })?;
    Ok(match token {
        Some(t) => format!("plan-{plan_id}-{t}"),
        None => format!("plan-{plan_id}"),
    })
}

/// Quarantine directory of a plan under `base` (a folder on the same file
/// system as the quarantined items).
pub fn quarantine_root(base: &Path, name: &str) -> std::path::PathBuf {
    base.join(".gemello-quarantine").join(name)
}

/// Kept copies indexed by group, for the executor.
pub(crate) fn keepers(items: &[PlanItem]) -> HashMap<i64, PlanItem> {
    items
        .iter()
        .filter(|i| i.op == "keep")
        .map(|i| (i.grp, i.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_helpers() {
        assert!(within("/a/b/c", "/a/b"));
        assert!(within("/a/b", "/a/b/"));
        assert!(!within("/a/bc", "/a/b"));
        assert!(looks_like_copy("/x/photo (1).jpg"));
        assert!(looks_like_copy("/x/Copy of photo.jpg"));
        assert!(looks_like_copy("/x/Photos - Copie"));
        assert!(!looks_like_copy("/x/photo (a).jpg"));
        assert!(!looks_like_copy("/x/IMG_2019.jpg"));
    }
}
