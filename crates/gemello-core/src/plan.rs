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

use crate::dupes;
use crate::index::{Index, IndexError};
use crate::links::{At, Links};
use crate::roles::{Role, Roles};
use crate::twins::{self, TwinGroup, TwinOptions};
use crate::util::now_secs;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// Move to `.gemello-quarantine/` on the same volume (reversible).
    Quarantine,
    /// Replace by a hard link to the kept copy (files on the same volume).
    Hardlink,
    /// Share the data of the kept copy (clones: Btrfs, XFS, APFS).
    Reflink,
    /// Replace by a symbolic link to the kept copy (same machine).
    Symlink,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quarantine => "quarantine",
            Self::Hardlink => "hardlink",
            Self::Reflink => "reflink",
            Self::Symlink => "symlink",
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
    /// Include folders entirely contained in another one, at least this big
    /// (quarantine only; the container is kept).
    #[serde(default)]
    pub included_min_size: Option<u64>,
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
    /// What removing it frees (0: other hard links keep the data).
    pub bytes: u64,
    /// Its size, checked before acting.
    pub size: u64,
    pub mtime: i64,
    pub excluded: bool,
    pub status: String,
    pub message: Option<String>,
    pub dst: Option<String>,
    /// Kept copy: why this one (`reference`, `preferred`, `oldest`…;
    /// `chosen` when picked by hand).
    pub reason: Option<String>,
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
    /// In the trash of the desktop: emptied there, not by Gemello.
    pub trashed: u64,
    /// Copies replaced by a link, or to be.
    pub linked: u64,
    /// In the quarantine now.
    pub quarantined: u64,
    pub quarantined_bytes: u64,
    /// When it was executed (its quarantine is purged some days after).
    pub executed: Option<i64>,
    /// The cart being filled.
    pub cart: bool,
}

// ---------------------------------------------------------------------------
// Building

#[derive(Clone)]
pub(crate) struct Member {
    pub(crate) entry_id: i64,
    pub(crate) volume_id: i64,
    pub(crate) path: String,
    pub(crate) mtime: i64,
    pub(crate) phys: Option<(i64, i64)>,
}

impl Member {
    /// What tells its data from any other; places do not depend on the
    /// device (each Btrfs subvolume has its own).
    fn data(&self) -> Option<(i64, i64, i64)> {
        self.phys
            .map(|(dev, n)| (self.volume_id, if n < 0 { 0 } else { dev }, n))
    }

    fn at(&self) -> At {
        At {
            volume_id: self.volume_id,
            dev: self.phys.map(|p| p.0),
        }
    }

    /// One copy on disk for both.
    pub(crate) fn same_data(&self, other: &Member) -> bool {
        self.data().is_some() && self.data() == other.data()
    }
}

/// What the plan already decided about folders. Only twin folders are
/// remembered: a file belongs to a single duplicate group, so file-level
/// decisions never interact and need no memory (this keeps plans of
/// millions of files cheap).
#[derive(Default)]
pub(crate) struct Guard {
    pub(crate) removed_dirs: HashSet<String>,
    kept_dirs: HashSet<String>,
    kept_ancestors: HashSet<String>,
    /// Folder roles: protected folders are never removed, wanted copies
    /// are left alone, transit copies go first.
    pub(crate) roles: Roles,
}

impl Guard {
    pub(crate) fn with_roles(roles: Roles) -> Self {
        Self {
            roles,
            ..Self::default()
        }
    }

    /// `m` may be removed: it holds no kept folder and no protected one.
    pub(crate) fn can_remove(&self, m: &Member) -> bool {
        !self.holds_keeper(&m.path) && !self.roles.shields(m.volume_id, &m.path)
    }

    /// Inside (or equal to) a folder already removed by the plan.
    pub(crate) fn is_removed(&self, path: &str) -> bool {
        Path::new(path)
            .ancestors()
            .any(|a| self.removed_dirs.contains(a.to_string_lossy().as_ref()))
    }

    /// Removing `path` would take a kept folder with it.
    pub(crate) fn holds_keeper(&self, path: &str) -> bool {
        self.kept_dirs.contains(path) || self.kept_ancestors.contains(path)
    }

    pub(crate) fn keep_dir(&mut self, path: &str) {
        self.kept_dirs.insert(path.to_string());
        for a in Path::new(path).ancestors().skip(1) {
            self.kept_ancestors.insert(a.to_string_lossy().into_owned());
        }
    }

    fn in_kept_twin(&self, path: &str) -> bool {
        Path::new(path)
            .ancestors()
            .any(|a| self.kept_dirs.contains(a.to_string_lossy().as_ref()))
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

/// `(mtime, dev, inode)` of an entry; for shared data (see
/// [`crate::extents`]), its place, negative, instead of the inode.
pub(crate) type EntryMeta = (i64, Option<i64>, Option<i64>);

pub(crate) type RankKey = (u8, usize, u8, u8, u8, i128, usize, usize, String);

/// Why the kept copy was chosen: the first criterion that set it apart from
/// the next best copy.
fn reason(keeper: &RankKey, next: &RankKey, rules: &Rules) -> &'static str {
    if keeper.0 != next.0 {
        return if keeper.0 == 0 {
            "reference"
        } else {
            "others_in_transit"
        };
    }
    if keeper.1 != next.1 {
        return "preferred";
    }
    if keeper.2 != next.2 {
        return "others_avoided";
    }
    if keeper.3 != next.3 {
        return "in_kept_folder";
    }
    if keeper.4 != next.4 {
        return "not_a_copy_name";
    }
    if keeper.5 != next.5 {
        return match rules.tie {
            Tie::Oldest => "oldest",
            Tie::Newest => "newest",
            Tie::Shortest => "shortest",
        };
    }
    if keeper.6 != next.6 || keeper.7 != next.7 {
        return "shortest";
    }
    "first"
}

/// The copy to keep among `members` (wanted copies left aside), why, and
/// the copies that may be removed (hard links not yet deduplicated).
pub(crate) fn choose(
    mut members: Vec<Member>,
    rules: &Rules,
    guard: &Guard,
) -> Option<(Member, &'static str, Vec<Member>)> {
    members.retain(|m| {
        !guard
            .roles
            .of(m.volume_id, &m.path)
            .is_some_and(Role::expected)
    });
    if members.len() < 2 {
        return None;
    }
    let mut ranked: Vec<(RankKey, Member)> = members
        .into_iter()
        .map(|m| (rank(&m, rules, guard), m))
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0));
    let why = reason(&ranked[0].0, &ranked[1].0, rules);
    let mut it = ranked.into_iter().map(|(_, m)| m);
    let keeper = it.next()?;
    let removable: Vec<Member> = it.filter(|m| guard.can_remove(m)).collect();
    (!removable.is_empty()).then_some((keeper, why, removable))
}

pub(crate) fn rank(m: &Member, rules: &Rules, guard: &Guard) -> RankKey {
    let role = match guard.roles.of(m.volume_id, &m.path) {
        Some(Role::Reference) => 0,
        Some(Role::Transit) => 2,
        _ => 1,
    };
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
        role,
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

pub(crate) fn entry_meta(index: &Index, id: i64) -> Result<Option<EntryMeta>, IndexError> {
    Ok(index
        .conn
        .prepare_cached("SELECT mtime, dev, CASE WHEN place > 0 THEN -place ELSE inode END FROM entries WHERE id = ?1")?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?)
}

/// Bytes that removing each of these files (with its size) frees, all going
/// together: the data of a file with several hard links or clones goes with
/// the last. A clone out of the index is not known; a snapshot goes in time.
pub(crate) fn freed(index: &Index, files: &[(&Member, u64)]) -> Result<Vec<u64>, IndexError> {
    let mut links: HashMap<(i64, i64, i64), i64> = HashMap::new();
    for k in files.iter().filter_map(|(m, _)| m.data()) {
        *links.entry(k).or_default() += 1;
    }
    let mut nlink = index.conn.prepare_cached(
        "SELECT max(coalesce(e.nlink, 1),
                        CASE WHEN e.place > 0 THEN
                          (SELECT count(*) FROM entries o WHERE o.full_h = e.full_h
                             AND o.volume_id = e.volume_id AND o.place = e.place)
                        ELSE 1 END)
             FROM entries e WHERE e.id = ?1",
    )?;
    let mut counted = HashSet::new();
    files
        .iter()
        .map(|(m, size)| {
            let Some(k) = m.data() else { return Ok(*size) };
            let n: i64 = nlink.query_row([m.entry_id], |r| r.get(0))?;
            Ok(if links[&k] >= n && counted.insert(k) {
                *size
            } else {
                0
            })
        })
        .collect()
}

/// Unique suffix of a plan's quarantine folders.
pub(crate) fn new_token() -> String {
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
}

/// Builds and stores a draft plan; returns its id. Rows are written as they
/// are decided, inside one transaction.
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

    let token = new_token();
    let tx = index.conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO plans (created, status, rules_json, token) VALUES (?1, 'draft', ?2, ?3)",
        params![
            now_secs(),
            serde_json::to_string(opts).unwrap_or_default(),
            token
        ],
    )?;
    let plan_id = tx.last_insert_rowid();
    let mut insert = tx.prepare(
        "INSERT INTO plan_items (plan_id, grp, kind, op, entry_id, volume_id, path, is_dir, bytes, mtime, reason, size)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
    )?;
    let mut emit = |grp: i64,
                    kind: &str,
                    op: &str,
                    m: &Member,
                    is_dir: bool,
                    bytes: u64,
                    reason: Option<&str>,
                    size: Option<u64>| {
        insert
            .execute(params![
                plan_id,
                grp,
                kind,
                op,
                m.entry_id,
                m.volume_id,
                m.path,
                is_dir,
                bytes as i64,
                m.mtime,
                reason,
                size.map(|s| s as i64)
            ])
            .map(|_| ())
    };

    let mut guard = Guard::with_roles(Roles::load(index)?);
    let links = Links::load(index)?;
    let mut grp = 0i64;

    for g in &twin_groups {
        let mut members = Vec::new();
        for d in g
            .dirs
            .iter()
            .filter(|d| (d.online || d.remote) && !guard.is_removed(&d.path))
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
        let Some((keeper, why, removable)) = choose(members, &opts.rules, &guard) else {
            continue;
        };
        grp += 1;
        guard.keep_dir(&keeper.path);
        emit(grp, "twin", "keep", &keeper, true, g.bytes, Some(why), None)?;
        for m in removable {
            guard.removed_dirs.insert(m.path.clone());
            let freed = twins::freed(index, m.entry_id)?;
            emit(grp, "twin", "quarantine", &m, true, freed, None, None)?;
        }
    }
    drop(twin_groups);

    // Folders entirely contained in another one: keep the container.
    if let (Action::Quarantine, Some(min)) = (opts.action, opts.included_min_size) {
        let inclusions = twins::find_inclusions(
            index,
            &TwinOptions {
                min_bytes: min,
                min_files: 1,
            },
        )?;
        for inc in inclusions {
            let Some(c) = &inc.container else { continue };
            // The user's rules win: never remove a preferred folder (or keep
            // an avoided one) just because it is included elsewhere.
            let pref = |p: &str| {
                opts.rules
                    .prefer
                    .iter()
                    .position(|x| within(p, x))
                    .unwrap_or(usize::MAX)
            };
            let avoided = |p: &str| opts.rules.avoid.iter().any(|x| within(p, x));
            if pref(&inc.dir.path) < pref(&c.path) || (avoided(&c.path) && !avoided(&inc.dir.path))
            {
                continue;
            }
            if !(inc.dir.online || inc.dir.remote)
                || !(c.online || c.remote)
                || guard.is_removed(&inc.dir.path)
                || guard.is_removed(&c.path)
                || guard.holds_keeper(&inc.dir.path)
                || guard.roles.shields(inc.dir.volume_id, &inc.dir.path)
                || guard
                    .roles
                    .of(inc.dir.volume_id, &inc.dir.path)
                    .is_some_and(Role::expected)
            {
                continue;
            }
            let (Some(dm), Some(cm)) = (
                entry_meta(index, inc.dir.entry_id)?,
                entry_meta(index, c.entry_id)?,
            ) else {
                continue;
            };
            grp += 1;
            let keeper = Member {
                entry_id: c.entry_id,
                volume_id: c.volume_id,
                path: c.path.clone(),
                mtime: cm.0,
                phys: None,
            };
            let removed = Member {
                entry_id: inc.dir.entry_id,
                volume_id: inc.dir.volume_id,
                path: inc.dir.path.clone(),
                mtime: dm.0,
                phys: None,
            };
            guard.keep_dir(&keeper.path);
            guard.removed_dirs.insert(removed.path.clone());
            emit(
                grp,
                "included",
                "keep",
                &keeper,
                true,
                inc.container_bytes,
                Some("container"),
                None,
            )?;
            emit(
                grp,
                "included",
                "quarantine",
                &removed,
                true,
                twins::freed(index, removed.entry_id)?,
                None,
                None,
            )?;
        }
    }

    if let Some(min) = opts.dupes_min_size {
        let mut cursor: Option<Vec<u8>> = None;
        loop {
            let (page, next) = dupes::groups_after(index, min, cursor.as_deref(), 5000)?;
            for g in &page {
                let mut members = Vec::new();
                for f in g
                    .files
                    .iter()
                    .filter(|f| (f.online || f.remote) && !guard.is_removed(&f.path))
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
                let Some((keeper, why, rest)) = choose(members, &opts.rules, &guard) else {
                    continue;
                };
                let mut removable = Vec::new();
                for m in rest {
                    // Already a hard link of the copy we keep: nothing to gain.
                    if m.same_data(&keeper) {
                        continue;
                    }
                    if !links.possible(opts.action, m.at(), keeper.at(), g.size) {
                        continue;
                    }
                    removable.push(m);
                }
                if removable.is_empty() {
                    continue;
                }
                grp += 1;
                emit(grp, "dupe", "keep", &keeper, false, g.size, Some(why), None)?;
                let files: Vec<_> = removable.iter().map(|m| (m, g.size)).collect();
                for (m, freed) in removable.iter().zip(freed(index, &files)?) {
                    emit(
                        grp,
                        "dupe",
                        opts.action.as_str(),
                        m,
                        false,
                        freed,
                        None,
                        Some(g.size),
                    )?;
                }
            }
            match next {
                Some(c) => cursor = Some(c),
                None => break,
            }
        }
    }
    drop(emit);
    drop(insert);
    tx.commit()?;
    Ok(plan_id)
}

// ---------------------------------------------------------------------------
// Reading and editing

fn read_items(index: &Index, plan_id: i64, grp: Option<i64>) -> Result<Vec<PlanItem>, IndexError> {
    let mut stmt = index.conn.prepare_cached(
        "SELECT id, grp, kind, op, entry_id, volume_id, path, is_dir, bytes, mtime, excluded,
                status, message, dst, reason, coalesce(size, bytes)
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
            reason: r.get(14)?,
            size: r.get::<_, i64>(15)? as u64,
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

/// The items of a plan as a table: one line per file or folder, what is kept
/// next to what goes.
pub fn csv(groups: &[PlanGroup]) -> String {
    fn cell(v: &str) -> String {
        // A spreadsheet would run a name starting like a formula.
        let v = if v.starts_with(['=', '+', '-', '@', '\t', '\r']) {
            format!("'{v}")
        } else {
            v.to_string()
        };
        if v.contains(['"', ',', ';', '\n', '\r']) {
            format!("\"{}\"", v.replace('"', "\"\""))
        } else {
            v
        }
    }
    // The mark that makes spreadsheets read accents right.
    let mut out = String::from(
        "\u{feff}group,kind,included,action,type,path,bytes,modified,status,message,moved_to\r\n",
    );
    for (n, g) in groups.iter().enumerate() {
        for i in &g.items {
            let t = i.mtime.div_euclid(1_000_000_000);
            let (y, m, d) = crate::util::civil(t);
            let s = t.rem_euclid(86_400);
            let line = [
                (n + 1).to_string(),
                g.kind.clone(),
                if g.excluded { "no" } else { "yes" }.into(),
                i.op.clone(),
                if i.is_dir { "folder" } else { "file" }.into(),
                cell(&i.path),
                i.size.to_string(),
                format!(
                    "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
                    s / 3600,
                    s / 60 % 60,
                    s % 60
                ),
                if i.op == "keep" {
                    String::new()
                } else {
                    i.status.clone()
                },
                cell(i.message.as_deref().unwrap_or_default()),
                cell(i.dst.as_deref().unwrap_or_default()),
            ];
            out.push_str(&line.join(","));
            out.push_str("\r\n");
        }
    }
    out
}

pub fn summary(index: &Index, plan_id: i64) -> Result<Option<PlanSummary>, IndexError> {
    let head: Option<(i64, String, String, Option<i64>, bool)> = index
        .conn
        .query_row(
            "SELECT created, status, rules_json, executed, cart FROM plans WHERE id = ?1",
            [plan_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((created, status, json, executed, cart)) = head else {
        return Ok(None);
    };
    let Ok(options) = serde_json::from_str::<PlanOptions>(&json) else {
        return Ok(None);
    };
    let [groups, removals, bytes, done, failed, skipped, trashed, linked, held, held_bytes]: [i64; 10] =
        index.conn.query_row(
            "SELECT count(DISTINCT grp), count(*), coalesce(sum(bytes), 0),
                    sum(status IN ('done', 'purged')), sum(status = 'failed'), sum(status = 'skipped'),
                    sum(op = 'quarantine' AND status = 'done' AND dst NOT LIKE '%.gemello-quarantine%'),
                    sum(op != 'quarantine'),
                    sum(op = 'quarantine' AND status = 'done' AND dst LIKE '%.gemello-quarantine%'),
                    sum(CASE WHEN op = 'quarantine' AND status = 'done' AND dst LIKE '%.gemello-quarantine%' THEN bytes END)
             FROM plan_items WHERE plan_id = ?1 AND op != 'keep' AND NOT excluded",
            [plan_id],
            |r| {
                let mut n = [0; 10];
                for (i, n) in n.iter_mut().enumerate() {
                    *n = r.get::<_, Option<i64>>(i)?.unwrap_or(0);
                }
                Ok(n)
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
        trashed: trashed as u64,
        linked: linked as u64,
        quarantined: held as u64,
        quarantined_bytes: held_bytes as u64,
        executed,
        cart,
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

/// An executed item that went to the trash of the desktop, not to a
/// quarantine: Gemello never empties it.
pub fn trashed(i: &PlanItem) -> bool {
    i.op == "quarantine"
        && i.status == "done"
        && i.dst
            .as_ref()
            .is_some_and(|d| !d.contains(".gemello-quarantine"))
}

/// Plans executed before `before` whose quarantine is still there, oldest
/// first.
pub fn quarantine_expired(index: &Index, before: i64) -> Result<Vec<i64>, IndexError> {
    let in_quarantine = "EXISTS (SELECT 1 FROM plan_items i WHERE i.plan_id = p.id
        AND i.op = 'quarantine' AND i.status = 'done' AND i.dst";
    Ok(index
        .conn
        .prepare(&format!(
            "SELECT p.id FROM plans p WHERE p.status IN ('done', 'partial')
             AND p.executed IS NOT NULL AND p.executed < ?1
             AND ({in_quarantine} LIKE '%.gemello-quarantine%')
               OR NOT {in_quarantine} NOT LIKE '%.gemello-quarantine%'))
             ORDER BY p.id"
        ))?
        .query_map([before], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

pub fn status(index: &Index, plan_id: i64) -> Result<Option<String>, IndexError> {
    Ok(index
        .conn
        .query_row("SELECT status FROM plans WHERE id = ?1", [plan_id], |r| {
            r.get(0)
        })
        .optional()?)
}

/// The plan is no longer the cart being filled: the next additions start a
/// new one.
pub fn close_cart(index: &Index, id: i64) -> Result<(), IndexError> {
    index
        .conn
        .execute("UPDATE plans SET cart = 0 WHERE id = ?1", [id])?;
    Ok(())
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

pub(crate) fn require_draft(index: &Index, plan_id: i64) -> Result<(), EditError> {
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
    // Folders with a protected role are never removed.
    let roles = Roles::load(index)?;
    if roles.shields(old.volume_id, &old.path) {
        return Err(EditError::Invalid(format!(
            "{} is in a protected folder (reference, sync, backup or archive)",
            old.path
        )));
    }
    let tx = index.conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE plan_items SET op = ?2, reason = NULL WHERE id = ?1",
        params![old.id, removal_op],
    )?;
    tx.execute(
        "UPDATE plan_items SET op = 'keep', reason = 'chosen' WHERE id = ?1",
        [new.id],
    )?;
    tx.commit()?;
    // Another kept copy: what can be a link to it differs.
    assign(index, plan_id, Some(grp))?;
    Ok(())
}

/// How many copies of a plan could become each kind of link.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Linkable {
    pub reflink: u64,
    pub hardlink: u64,
    pub symlink: u64,
}

/// Copies of identical files in a plan, with their size, next to the kept
/// one: `(item, op, copy, kept, size)`.
type Pair = (i64, String, At, At, u64);

fn pairs(index: &Index, plan_id: i64, grp: Option<i64>) -> Result<Vec<Pair>, IndexError> {
    Ok(index
        .conn
        .prepare_cached(
            "SELECT i.id, i.op, i.volume_id, e.dev, k.volume_id, ke.dev, coalesce(i.size, i.bytes)
             FROM plan_items i
             JOIN plan_items k ON k.plan_id = i.plan_id AND k.grp = i.grp AND k.op = 'keep'
             JOIN entries e ON e.id = i.entry_id
             JOIN entries ke ON ke.id = k.entry_id
             WHERE i.plan_id = ?1 AND (?2 IS NULL OR i.grp = ?2)
               AND i.op != 'keep' AND i.kind = 'dupe' AND NOT i.excluded",
        )?
        .query_map(params![plan_id, grp], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                At {
                    volume_id: r.get(2)?,
                    dev: r.get(3)?,
                },
                At {
                    volume_id: r.get(4)?,
                    dev: r.get(5)?,
                },
                r.get::<_, i64>(6)?.max(0) as u64,
            ))
        })?
        .collect::<Result<_, _>>()?)
}

pub(crate) fn linkable(index: &Index, plan_id: i64) -> Result<Linkable, IndexError> {
    let links = Links::load(index)?;
    let mut n = Linkable::default();
    for (_, _, copy, kept, size) in pairs(index, plan_id, None)? {
        let can = |a| u64::from(links.possible(a, copy, kept, size));
        n.reflink += can(Action::Reflink);
        n.hardlink += can(Action::Hardlink);
        n.symlink += can(Action::Symlink);
    }
    Ok(n)
}

/// Gives each copy of identical files (of one group, or all) the action of
/// the plan where it is possible, the quarantine elsewhere.
pub(crate) fn assign(index: &Index, plan_id: i64, grp: Option<i64>) -> Result<(), IndexError> {
    let json: String = index.conn.query_row(
        "SELECT rules_json FROM plans WHERE id = ?1",
        [plan_id],
        |r| r.get(0),
    )?;
    let action =
        serde_json::from_str::<PlanOptions>(&json).map_or(Action::Quarantine, |o| o.action);
    // One group: just added, or already so.
    if action == Action::Quarantine && grp.is_some() {
        return Ok(());
    }
    let links = Links::load(index)?;
    let tx = index.conn.unchecked_transaction()?;
    for (id, op, copy, kept, size) in pairs(index, plan_id, grp)? {
        let to = if links.possible(action, copy, kept, size) {
            action
        } else {
            Action::Quarantine
        };
        if op != to.as_str() {
            tx.execute(
                "UPDATE plan_items SET op = ?2 WHERE id = ?1",
                params![id, to.as_str()],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Changes what becomes of the copies of a draft.
pub(crate) fn set_action(index: &Index, plan_id: i64, action: Action) -> Result<(), EditError> {
    require_draft(index, plan_id)?;
    index.conn.execute(
        "UPDATE plans SET rules_json = json_set(rules_json, '$.action', ?2) WHERE id = ?1",
        params![plan_id, action.as_str()],
    )?;
    assign(index, plan_id, None)?;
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
