//! The cart: a draft plan filled one group at a time from any page, then
//! reviewed and executed in one place.
//!
//! It is an ordinary plan (`plans.cart = 1` while it is being filled): the
//! executor, its checks (byte comparison just before acting), the journal,
//! undo and purge apply unchanged. Executing it moves it to the history; the
//! next addition starts a new cart.
//!
//! Every addition keeps the plan safe, like [`crate::plan::create`]: one copy
//! of each group is kept, never inside something the cart removes, and no
//! removal takes a kept copy with it.

use std::collections::HashSet;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::dupes;
use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::plan::{self, Action, EditError, Guard, Member, PlanOptions, entry_meta, within};
use crate::roles::{Role, Roles};
use crate::settings;
use crate::util::now_secs;

/// The cart being filled, if any.
pub fn current(index: &Index) -> Result<Option<i64>, IndexError> {
    Ok(index
        .conn
        .query_row(
            "SELECT id FROM plans WHERE cart = 1 AND status = 'draft' ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?)
}

fn open(index: &Index) -> Result<i64, IndexError> {
    if let Some(id) = current(index)? {
        return Ok(id);
    }
    let opts = PlanOptions {
        action: Action::Quarantine,
        twins_min_size: None,
        dupes_min_size: None,
        included_min_size: None,
        rules: settings::keep_rules(index)?,
    };
    index.conn.execute(
        "INSERT INTO plans (created, status, rules_json, token, cart) VALUES (?1, 'draft', ?2, ?3, 1)",
        params![
            now_secs(),
            serde_json::to_string(&opts).unwrap_or_default(),
            plan::new_token()
        ],
    )?;
    Ok(index.conn.last_insert_rowid())
}

/// What to add, as the pages show it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Addition {
    /// A group of identical files (full digest, hexadecimal); `keep`: the
    /// copy to keep, chosen by the user (otherwise by the rules).
    Files {
        hash: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keep: Option<i64>,
    },
    /// Folders with the same content.
    Folders {
        entries: Vec<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keep: Option<i64>,
    },
    /// A folder whose content is entirely inside another one (kept).
    Included { dir: i64, container: i64 },
    /// Similar pictures (not identical): the user keeps one, the others go.
    Photos { keep: i64, remove: Vec<i64> },
    /// Photos of one burst, or versions of one song: the user keeps one (or
    /// more), those in `remove` go.
    Versions { keep: i64, remove: Vec<i64> },
    /// Every copy of a file goes: none is kept (the user confirmed twice).
    /// Refused for a protected content; copies in protected folders stay.
    /// For a folder: it goes with all it holds, wherever copies are.
    Purge { entry: i64 },
}

/// A copy, as an addition keeps or removes it.
#[derive(Debug, Clone, Serialize)]
pub struct Copy {
    pub entry_id: i64,
    pub volume_id: i64,
    /// The disk's name (filled by the triage queue).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub volume: String,
    pub path: String,
    /// Modification time (nanoseconds).
    pub mtime: i64,
}

impl From<&Member> for Copy {
    fn from(m: &Member) -> Self {
        Self {
            entry_id: m.entry_id,
            volume_id: m.volume_id,
            volume: String::new(),
            path: m.path.clone(),
            mtime: m.mtime,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Added {
    pub added: bool,
    /// Bytes the group frees.
    pub bytes: u64,
    /// Why nothing was added.
    pub reason: Option<String>,
    /// The group in the cart (to take it out again).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grp: Option<i64>,
    /// The copy kept, and why ([`plan::PlanItem::reason`] codes).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep: Option<Copy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remove: Vec<Copy>,
    /// Copies neither kept nor removed (protected by a role, or another copy
    /// of the same data through a hard link).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Copy>,
}

impl Added {
    fn no(reason: &str) -> Self {
        Self {
            reason: Some(reason.into()),
            ..Self::default()
        }
    }
}

/// What the cart already decided.
struct State {
    guard: Guard,
    entries: HashSet<i64>,
    next_grp: i64,
}

fn state(index: &Index, plan_id: i64) -> Result<State, IndexError> {
    let mut st = State {
        guard: Guard::with_roles(Roles::load(index)?),
        entries: HashSet::new(),
        next_grp: 1,
    };
    for i in plan::items(index, plan_id)? {
        st.next_grp = st.next_grp.max(i.grp + 1);
        if i.excluded {
            continue;
        }
        st.entries.insert(i.entry_id);
        if i.op == "keep" {
            st.guard.keep_dir(&i.path);
        } else {
            st.guard.removed_dirs.insert(i.path);
        }
    }
    Ok(st)
}

/// A folder as a plan member, whether it can be reached now, its size and
/// its content digest.
type Folder = (Member, bool, u64, Option<Vec<u8>>);

/// A folder, as a plan member.
fn folder(
    index: &Index,
    resolver: &mut PathResolver,
    locator: &VolumeLocator,
    id: i64,
) -> Result<Option<Folder>, IndexError> {
    let row: Option<(i64, Option<i64>, Option<Vec<u8>>)> = index
        .conn
        .query_row(
            "SELECT e.volume_id, d.total_bytes, d.content_h FROM entries e
             LEFT JOIN dir_digests d ON d.entry_id = e.id WHERE e.id = ?1 AND e.kind = 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((volume_id, bytes, content)) = row else {
        return Ok(None);
    };
    let Some((mtime, dev, inode)) = entry_meta(index, id)? else {
        return Ok(None);
    };
    let loc = locator.locate(volume_id, &resolver.dir(id)?);
    Ok(Some((
        Member {
            entry_id: id,
            volume_id,
            path: loc.path,
            mtime,
            phys: dev.zip(inode),
        },
        loc.online || loc.remote,
        bytes.unwrap_or(0).max(0) as u64,
        content,
    )))
}

/// Adds a group to the cart (created if needed).
pub fn add(index: &Index, a: &Addition) -> Result<Added, EditError> {
    let plan_id = open(index)?;
    let rules = plan::summary(index, plan_id)?
        .map(|s| s.options.rules)
        .unwrap_or_default();
    let mut st = state(index, plan_id)?;
    add_in(index, plan_id, &rules, &mut st, a, Mode::default())
}

/// How an addition is made.
#[derive(Debug, Clone, Default)]
struct Mode {
    /// Only remove copies inside this folder.
    only_within: Option<String>,
    /// Never remove copies in hidden, system or application folders.
    cautious: bool,
    /// Only say what would be added.
    dry: bool,
}

impl Mode {
    fn within(&self, path: &str) -> Mode {
        Mode {
            only_within: Some(path.to_string()),
            ..self.clone()
        }
    }
}

/// Copies inside a folder that also exist elsewhere: each group keeps a
/// copy outside the folder and removes the ones inside ("clean what
/// exists elsewhere"). Copies elsewhere are never removed this way.
pub fn clean_folder(index: &Index, dir: i64) -> Result<AddedAll, EditError> {
    /// Groups added at most at once.
    const MAX: usize = 20_000;
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let Some((folder, _, _, _)) = folder(index, &mut resolver, &locator, dir)? else {
        return Err(EditError::Invalid(format!("no folder {dir}")));
    };
    let hashes: Vec<Vec<u8>> = index
        .conn
        .prepare(
            "WITH RECURSIVE t(id) AS (
               SELECT ?1 UNION ALL SELECT e.id FROM entries e JOIN t ON e.parent_id = t.id)
             SELECT DISTINCT e.full_h FROM entries e JOIN t ON t.id = e.id
             JOIN dup_groups g ON g.full_h = e.full_h
             WHERE e.kind = 0 AND e.ignored = 0
             ORDER BY g.reclaim DESC LIMIT ?2",
        )?
        .query_map(params![dir, MAX as i64], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let plan_id = open(index)?;
    let rules = plan::summary(index, plan_id)?
        .map(|s| s.options.rules)
        .unwrap_or_default();
    let mut st = state(index, plan_id)?;
    let mut out = AddedAll::default();
    let mode = Mode {
        cautious: true,
        ..Mode::default()
    };
    for h in hashes {
        let hash = crate::util::hex(&h);
        let Some(g) = dupes::group(index, &hash)? else {
            continue;
        };
        // The copy kept: one outside the folder, chosen by the rules.
        let mut outside = Vec::new();
        for f in g.files.iter().filter(|f| f.online || f.remote) {
            if within(&f.path, &folder.path) {
                continue;
            }
            if let Some((mtime, dev, inode)) = entry_meta(index, f.entry_id)? {
                outside.push(Member {
                    entry_id: f.entry_id,
                    volume_id: f.volume_id,
                    path: f.path.clone(),
                    mtime,
                    phys: dev.zip(inode),
                });
            }
        }
        // A copy in a sync, backup, archive or reference folder is the
        // safest to keep; otherwise the rules decide.
        let protected = outside.iter().find(|m| {
            st.guard
                .roles
                .of(m.volume_id, &m.path)
                .is_some_and(Role::protected)
        });
        let keep = match protected.map(|m| m.entry_id).or_else(|| {
            plan::choose(outside, &rules, &Guard::default()).map(|(k, _, _)| k.entry_id)
        }) {
            Some(k) => k,
            None => {
                out.skipped += 1;
                continue;
            }
        };
        let a = Addition::Files {
            hash,
            keep: Some(keep),
        };
        match add_in(
            index,
            plan_id,
            &rules,
            &mut st,
            &a,
            mode.within(&folder.path),
        ) {
            Ok(r) if r.added => {
                out.added += 1;
                out.bytes += r.bytes;
            }
            Ok(_) | Err(EditError::Invalid(_)) => out.skipped += 1,
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// Says what adding groups would do, without touching the cart (the
/// triage queue). Each proposal sees the previous ones as decided: files
/// inside a folder proposed for removal are not proposed again.
pub struct Proposer {
    plan_id: i64,
    rules: plan::Rules,
    st: State,
}

impl Proposer {
    pub fn new(index: &Index) -> Result<Self, IndexError> {
        Ok(match current(index)? {
            Some(id) => Self {
                plan_id: id,
                rules: plan::summary(index, id)?
                    .map(|s| s.options.rules)
                    .unwrap_or_default(),
                st: state(index, id)?,
            },
            None => Self {
                plan_id: 0,
                rules: settings::keep_rules(index)?,
                st: State {
                    guard: Guard::with_roles(Roles::load(index)?),
                    entries: HashSet::new(),
                    next_grp: 1,
                },
            },
        })
    }

    pub fn propose(&mut self, index: &Index, a: &Addition) -> Result<Added, EditError> {
        let dry = Mode {
            dry: true,
            ..Mode::default()
        };
        match add_in(index, self.plan_id, &self.rules, &mut self.st, a, dry) {
            Err(EditError::Invalid(r)) => Ok(Added::no(&r)),
            r => r,
        }
    }
}

/// Several groups at once (a recommendation).
#[derive(Debug, Clone, Default, Serialize)]
pub struct AddedAll {
    pub added: u64,
    pub skipped: u64,
    pub bytes: u64,
    /// The additions that could not be made (positions in the request).
    #[serde(skip)]
    pub refused: Vec<usize>,
}

/// Copies inside hidden, system or application folders are never removed
/// this way (see [`crate::alerts::is_system_path`]): a recommendation is
/// accepted without looking at each group.
pub fn add_all(index: &Index, all: &[Addition]) -> Result<AddedAll, EditError> {
    let plan_id = open(index)?;
    let rules = plan::summary(index, plan_id)?
        .map(|s| s.options.rules)
        .unwrap_or_default();
    let mut st = state(index, plan_id)?;
    let mut out = AddedAll::default();
    for (i, a) in all.iter().enumerate() {
        let mode = Mode {
            cautious: true,
            ..Mode::default()
        };
        match add_in(index, plan_id, &rules, &mut st, a, mode) {
            Ok(r) if r.added => {
                out.added += 1;
                out.bytes += r.bytes;
            }
            Ok(_) | Err(EditError::Invalid(_)) => {
                out.skipped += 1;
                out.refused.push(i);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

fn add_in(
    index: &Index,
    plan_id: i64,
    rules: &plan::Rules,
    st: &mut State,
    a: &Addition,
    mode: Mode,
) -> Result<Added, EditError> {
    if let Addition::Photos { keep, remove } = a {
        return add_photos(index, plan_id, st, *keep, remove, true, mode.dry);
    }
    if let Addition::Versions { keep, remove } = a {
        return add_photos(index, plan_id, st, *keep, remove, false, mode.dry);
    }
    if let Addition::Purge { entry } = a {
        return add_purge(index, plan_id, st, *entry, mode.dry);
    }
    let cautious = mode.cautious;
    let usable = |m: &Member| !st.entries.contains(&m.entry_id) && !st.guard.is_removed(&m.path);

    // Candidates, and the copy that must be kept (inclusions).
    let (kind, is_dir, bytes, mut members, forced): (&str, bool, u64, Vec<Member>, Option<i64>) =
        match a {
            Addition::Files { hash, keep } => {
                let Some(g) = dupes::group(index, hash)? else {
                    return Err(EditError::Invalid("unknown group of files".into()));
                };
                let mut members = Vec::new();
                for f in g.files.iter().filter(|f| f.online || f.remote) {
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
                ("dupe", false, g.size, members, *keep)
            }
            Addition::Folders { entries, keep } => {
                let locator = VolumeLocator::new(index)?;
                let mut resolver = PathResolver::new(index);
                let (mut members, mut content, mut bytes) = (Vec::new(), None, 0);
                for &id in entries {
                    let Some((m, reachable, b, c)) = folder(index, &mut resolver, &locator, id)?
                    else {
                        return Err(EditError::Invalid(format!("no folder {id}")));
                    };
                    // The pages say these are twins: make sure they are.
                    if c.is_none() || content.get_or_insert_with(|| c.clone()) != &c {
                        return Err(EditError::Invalid("these folders differ".into()));
                    }
                    bytes = b;
                    if reachable {
                        members.push(m);
                    }
                }
                ("twin", true, bytes, members, *keep)
            }
            Addition::Photos { .. } | Addition::Versions { .. } | Addition::Purge { .. } => {
                unreachable!("handled above")
            }
            Addition::Included { dir, container } => {
                let locator = VolumeLocator::new(index)?;
                let mut resolver = PathResolver::new(index);
                let (Some((d, dr, db, _)), Some((c, cr, _, _))) = (
                    folder(index, &mut resolver, &locator, *dir)?,
                    folder(index, &mut resolver, &locator, *container)?,
                ) else {
                    return Err(EditError::Invalid("no such folder".into()));
                };
                if within(&d.path, &c.path) || within(&c.path, &d.path) {
                    return Err(EditError::Invalid("nested folders".into()));
                }
                let members = [(d, dr), (c, cr)]
                    .into_iter()
                    .filter(|(_, r)| *r)
                    .map(|(m, _)| m)
                    .collect();
                ("included", true, db, members, Some(*container))
            }
        };

    // In the cart, or inside a folder the cart removes.
    let in_cart = members
        .iter()
        .any(|m| st.entries.contains(&m.entry_id) || st.guard.is_removed(&m.path));
    members.retain(|m| usable(m));
    if members.len() < 2 {
        return Ok(Added::no(if in_cart {
            "already in the cart"
        } else {
            "fewer than two copies available"
        }));
    }
    let all_members: Vec<Member> = members.clone();
    let chosen = match forced {
        // A folder inside another: the container is the kept copy; or the
        // copy the user chose.
        Some(f) => {
            let Some(at) = members.iter().position(|m| m.entry_id == f) else {
                return Ok(Added::no(if kind == "included" {
                    "the containing folder is not available"
                } else {
                    "the chosen copy is not available"
                }));
            };
            let keeper = members.remove(at);
            let rest: Vec<Member> = members
                .into_iter()
                .filter(|m| {
                    st.guard.can_remove(m)
                        && !st
                            .guard
                            .roles
                            .of(m.volume_id, &m.path)
                            .is_some_and(Role::expected)
                })
                .collect();
            let why = if kind == "included" {
                "container"
            } else if mode.only_within.is_some() {
                "outside_cleaned"
            } else {
                "chosen"
            };
            (!rest.is_empty()).then_some((keeper, why, rest))
        }
        None => plan::choose(members, rules, &st.guard),
    };
    let Some((keeper, why, rest)) = chosen else {
        return Ok(Added::no(
            "nothing to remove without losing a kept or protected copy",
        ));
    };
    let removable: Vec<Member> = rest
        .into_iter()
        .filter(|m| !cautious || !crate::alerts::is_system_path(&m.path))
        .filter(|m| {
            mode.only_within
                .as_deref()
                .is_none_or(|p| within(&m.path, p))
        })
        // Hard links of the kept copy take no room.
        .filter(|m| is_dir || !m.same_data(&keeper))
        .collect();
    if removable.is_empty() {
        return Ok(Added::no("nothing to remove without losing a kept copy"));
    }
    let freed: Vec<u64> = if is_dir {
        removable
            .iter()
            .map(|m| crate::twins::freed(index, m.entry_id))
            .collect::<Result<_, _>>()?
    } else {
        let files: Vec<_> = removable.iter().map(|m| (m, bytes)).collect();
        plan::freed(index, &files)?
    };
    let proposal = |grp| Added {
        added: true,
        bytes: freed.iter().sum(),
        reason: None,
        grp,
        keep: Some(Copy::from(&keeper)),
        why: Some(why.to_string()),
        remove: removable.iter().map(Copy::from).collect(),
        others: all_members
            .iter()
            .filter(|m| {
                m.entry_id != keeper.entry_id && !removable.iter().any(|r| r.entry_id == m.entry_id)
            })
            .map(Copy::from)
            .collect(),
    };
    if mode.dry {
        let out = proposal(None);
        // Later groups of the same queue see this one as decided.
        st.entries.insert(keeper.entry_id);
        st.guard.keep_dir(&keeper.path);
        for m in &removable {
            st.entries.insert(m.entry_id);
            st.guard.removed_dirs.insert(m.path.clone());
        }
        return Ok(out);
    }

    let tx = index.conn.unchecked_transaction()?;
    if is_dir {
        let gone: Vec<&str> = removable.iter().map(|m| m.path.as_str()).collect();
        drop_covered(&tx, plan_id, &gone)?;
    }
    {
        let mut insert = tx.prepare(
            "INSERT INTO plan_items (plan_id, grp, kind, op, entry_id, volume_id, path, is_dir, bytes, mtime, reason, size)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )?;
        let keeper_bytes = if kind == "included" { 0 } else { bytes };
        for (op, m, b) in std::iter::once(("keep", &keeper, keeper_bytes)).chain(
            removable
                .iter()
                .zip(&freed)
                .map(|(m, &b)| ("quarantine", m, b)),
        ) {
            insert.execute(params![
                plan_id,
                st.next_grp,
                kind,
                op,
                m.entry_id,
                m.volume_id,
                m.path,
                is_dir,
                b as i64,
                m.mtime,
                (op == "keep").then_some(why),
                (!is_dir).then_some(bytes as i64)
            ])?;
        }
    }
    tx.commit()?;
    if kind == "dupe" {
        plan::assign(index, plan_id, Some(st.next_grp))?;
    }
    let out = proposal(Some(st.next_grp));
    st.next_grp += 1;
    st.entries.insert(keeper.entry_id);
    st.guard.keep_dir(&keeper.path);
    for m in &removable {
        st.entries.insert(m.entry_id);
        st.guard.removed_dirs.insert(m.path.clone());
    }
    Ok(out)
}

/// Takes a group out of the cart.
pub fn remove(index: &Index, grp: i64) -> Result<(), EditError> {
    let Some(plan_id) = current(index)? else {
        return Err(EditError::NotFound);
    };
    index.conn.execute(
        "DELETE FROM plan_items WHERE plan_id = ?1 AND grp = ?2",
        params![plan_id, grp],
    )?;
    Ok(())
}

/// Empties the cart.
pub fn clear(index: &Index) -> Result<(), EditError> {
    match current(index)? {
        Some(id) => plan::delete(index, id),
        None => Ok(()),
    }
}

/// What becomes of the copies in the cart: removed, or replaced by a link to
/// the kept one where that is possible.
pub fn set_action(index: &Index, action: Action) -> Result<(), EditError> {
    match current(index)? {
        Some(id) => plan::set_action(index, id, action),
        None => Err(EditError::NotFound),
    }
}

/// Removals on one disk.
#[derive(Debug, Clone, Serialize)]
pub struct DiskShare {
    pub volume_id: i64,
    pub volume: String,
    pub node: String,
    pub items: u64,
    pub bytes: u64,
    pub online: bool,
}

/// What to know before executing the cart.
#[derive(Debug, Clone, Serialize)]
pub struct Checks {
    pub disks: Vec<DiskShare>,
    /// Removals on disks that are not reachable now (skipped if executed).
    pub offline: u64,
    /// Kept copies on removable disks: once the others are gone, they may be
    /// the only copy, on a disk that is not always plugged in.
    pub kept_on_removable: u64,
    /// Files every copy of which goes (no copy kept).
    pub purges: u64,
    /// Folders deleted with all they hold.
    pub folders: u64,
    /// Copies that can become each kind of link.
    pub links: plan::Linkable,
}

#[derive(Debug, Clone, Serialize)]
pub struct CartView {
    pub plan: Option<plan::PlanSummary>,
    pub checks: Checks,
    /// Entries in the cart (to mark them on the pages).
    pub entries: Vec<i64>,
}

pub fn view(index: &Index) -> Result<CartView, IndexError> {
    let mut checks = Checks {
        disks: Vec::new(),
        offline: 0,
        kept_on_removable: 0,
        purges: 0,
        folders: 0,
        links: plan::Linkable::default(),
    };
    let Some(plan_id) = current(index)? else {
        return Ok(CartView {
            plan: None,
            checks,
            entries: Vec::new(),
        });
    };
    let locator = VolumeLocator::new(index)?;
    let volumes = index.volumes()?;
    let items = plan::items(index, plan_id)?;
    for i in items.iter().filter(|i| !i.excluded) {
        let Some(v) = volumes.iter().find(|v| v.id == i.volume_id) else {
            continue;
        };
        let online = locator.is_online(v.id) || v.remote;
        if i.op == "keep" {
            checks.kept_on_removable += v.removable as u64;
            continue;
        }
        checks.offline += !online as u64;
        match checks.disks.iter_mut().find(|d| d.volume_id == v.id) {
            Some(d) => {
                d.items += 1;
                d.bytes += i.bytes;
            }
            None => checks.disks.push(DiskShare {
                volume_id: v.id,
                volume: v.display_name(),
                node: v.node.clone(),
                items: 1,
                bytes: i.bytes,
                online,
            }),
        }
    }
    checks.links = plan::linkable(index, plan_id)?;
    checks.disks.sort_by_key(|d| std::cmp::Reverse(d.bytes));
    checks.purges = items
        .iter()
        .filter(|i| i.kind == "purge" && !i.is_dir && !i.excluded)
        .map(|i| i.grp)
        .collect::<HashSet<_>>()
        .len() as u64;
    checks.folders = items
        .iter()
        .filter(|i| i.kind == "purge" && i.is_dir && !i.excluded)
        .count() as u64;
    Ok(CartView {
        plan: plan::summary(index, plan_id)?,
        checks,
        entries: items.iter().map(|i| i.entry_id).collect(),
    })
}

/// Two pictures this far apart (bits of their fingerprints) are not the
/// same picture: never removed as similar.
const PHOTO_DISTANCE: u32 = 2 * crate::similar::MAX_DISTANCE;

/// Removals already in the cart inside folders now removed (`gone`) are
/// covered: they leave, with the groups left with their kept copy only.
fn drop_covered(
    conn: &rusqlite::Connection,
    plan_id: i64,
    gone: &[&str],
) -> Result<(), IndexError> {
    let removals: Vec<(i64, String)> = conn
        .prepare("SELECT id, path FROM plan_items WHERE plan_id = ?1 AND op != 'keep'")?
        .query_map([plan_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, _) in removals
        .iter()
        .filter(|(_, p)| gone.iter().any(|g| within(p, g)))
    {
        conn.execute("DELETE FROM plan_items WHERE id = ?1", [id])?;
    }
    conn.execute(
        "DELETE FROM plan_items WHERE plan_id = ?1 AND grp IN (
           SELECT grp FROM plan_items WHERE plan_id = ?1
           GROUP BY grp HAVING sum(op != 'keep') = 0)",
        [plan_id],
    )?;
    Ok(())
}

/// A whole folder goes to the quarantine, with all it holds. Refused when it
/// holds, or is in, something protected or wanted, or holds a copy the cart
/// keeps.
fn add_purge_folder(
    index: &Index,
    plan_id: i64,
    st: &mut State,
    entry: i64,
    dry: bool,
) -> Result<Added, EditError> {
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let Some((m, reachable, _, _)) = folder(index, &mut resolver, &locator, entry)? else {
        return Err(EditError::Invalid(format!("no file or folder {entry}")));
    };
    let bytes = crate::twins::freed(index, entry)?;
    // The root of a disk, or a folder only known for what it holds.
    if m.mtime == 0 || resolver.dir(entry)?.as_os_str().is_empty() {
        return Ok(Added::no("not a folder that can be removed"));
    }
    if !reachable {
        return Ok(Added::no("nothing to remove"));
    }
    if st.entries.contains(&entry) || st.guard.is_removed(&m.path) {
        return Ok(Added::no("already in the cart"));
    }
    let wanted = st
        .guard
        .roles
        .of(m.volume_id, &m.path)
        .is_some_and(Role::expected);
    if wanted || !st.guard.can_remove(&m) || crate::bigdirs::holds_protected(index, entry)? {
        return Ok(Added::no("protected"));
    }
    let grp = st.next_grp;
    if !dry {
        let tx = index.conn.unchecked_transaction()?;
        drop_covered(&tx, plan_id, &[&m.path])?;
        tx.execute(
            "INSERT INTO plan_items (plan_id, grp, kind, op, entry_id, volume_id, path, is_dir, bytes, mtime)
             VALUES (?1, ?2, 'purge', 'quarantine', ?3, ?4, ?5, 1, ?6, ?7)",
            params![plan_id, grp, entry, m.volume_id, m.path, bytes as i64, m.mtime],
        )?;
        tx.commit()?;
        st.next_grp += 1;
    }
    st.entries.insert(entry);
    st.guard.removed_dirs.insert(m.path.clone());
    Ok(Added {
        added: true,
        bytes,
        grp: (!dry).then_some(grp),
        remove: vec![Copy::from(&m)],
        ..Added::default()
    })
}

/// Every copy of a file's content (just the file when it has no digest):
/// all go to the quarantine, none is kept. Copies out of reach, in the cart
/// already, or in folders whose role or tag protects them stay.
fn add_purge(
    index: &Index,
    plan_id: i64,
    st: &mut State,
    entry: i64,
    dry: bool,
) -> Result<Added, EditError> {
    let row: Option<(i64, Option<Vec<u8>>)> = index
        .conn
        .query_row(
            "SELECT size, full_h FROM entries WHERE id = ?1 AND kind = 0",
            [entry],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((size, full_h)) = row else {
        return add_purge_folder(index, plan_id, st, entry, dry);
    };
    if crate::tags::Protection::load(index)?.content(index, entry)? {
        return Ok(Added::no("protected"));
    }
    let ids: Vec<i64> = match &full_h {
        Some(h) => index
            .conn
            .prepare("SELECT id FROM entries WHERE full_h = ?1 AND kind = 0 ORDER BY id")?
            .query_map([h], |r| r.get(0))?
            .collect::<Result<_, _>>()?,
        None => vec![entry],
    };
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut removable: Vec<Member> = Vec::new();
    let mut others: Vec<Member> = Vec::new();
    for id in ids {
        let (vol, parent, name): (i64, i64, Vec<u8>) = index.conn.query_row(
            "SELECT volume_id, parent_id, name FROM entries WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let Some((mtime, dev, inode)) = entry_meta(index, id)? else {
            continue;
        };
        let loc = locator.locate(vol, &resolver.child(parent, &name)?);
        let m = Member {
            entry_id: id,
            volume_id: vol,
            path: loc.path,
            mtime,
            phys: dev.zip(inode),
        };
        let wanted = st
            .guard
            .roles
            .of(m.volume_id, &m.path)
            .is_some_and(Role::expected);
        if (loc.online || loc.remote)
            && !st.entries.contains(&id)
            && !st.guard.is_removed(&m.path)
            && st.guard.can_remove(&m)
            && !wanted
        {
            removable.push(m);
        } else {
            others.push(m);
        }
    }
    if removable.is_empty() {
        return Ok(Added::no("nothing to remove"));
    }
    let files: Vec<_> = removable.iter().map(|m| (m, size.max(0) as u64)).collect();
    let freed = plan::freed(index, &files)?;
    let result = Added {
        added: true,
        bytes: freed.iter().sum(),
        reason: None,
        grp: (!dry).then_some(st.next_grp),
        keep: None,
        why: None,
        remove: removable.iter().map(Copy::from).collect(),
        others: others.iter().map(Copy::from).collect(),
    };
    if !dry {
        let tx = index.conn.unchecked_transaction()?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO plan_items (plan_id, grp, kind, op, entry_id, volume_id, path, is_dir, bytes, mtime, size)
                 VALUES (?1, ?2, 'purge', 'quarantine', ?3, ?4, ?5, 0, ?6, ?7, ?8)",
            )?;
            for (m, freed) in removable.iter().zip(&freed) {
                insert.execute(params![
                    plan_id,
                    st.next_grp,
                    m.entry_id,
                    m.volume_id,
                    m.path,
                    *freed as i64,
                    m.mtime,
                    size
                ])?;
            }
        }
        tx.commit()?;
        st.next_grp += 1;
        for m in &removable {
            st.entries.insert(m.entry_id);
        }
    }
    Ok(result)
}

/// volume, size, fingerprint, width, height, parent, name
type PhotoRow = (i64, i64, Option<i64>, i64, i64, i64, Vec<u8>);

/// A group of similar pictures: `keep` stays, `remove` go. They differ, so
/// the executor only checks that the kept picture still exists. `alike`: they
/// must look the same; otherwise be of the same burst (or song).
fn add_photos(
    index: &Index,
    plan_id: i64,
    st: &mut State,
    keep: i64,
    remove: &[i64],
    alike: bool,
    dry: bool,
) -> Result<Added, EditError> {
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    // (member, size, fingerprint, pixels)
    let mut load = |id: i64| -> Result<Option<(Member, u64, u64, u64)>, EditError> {
        let row: Option<PhotoRow> = index
            .conn
            .query_row(
                "SELECT e.volume_id, e.size, p.phash, coalesce(p.width, 0), coalesce(p.height, 0),
                        e.parent_id, e.name
                 FROM entries e LEFT JOIN phashes p ON p.entry_id = e.id
                 WHERE e.id = ?1 AND e.kind = 0",
                [id],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .optional()?;
        let Some((volume_id, size, phash, w, h, parent, name)) = row else {
            return Ok(None);
        };
        let phash = match phash {
            Some(p) => p,
            None if alike => return Ok(None),
            None => 0,
        };
        let Some((mtime, dev, inode)) = entry_meta(index, id)? else {
            return Ok(None);
        };
        let loc = locator.locate(volume_id, &resolver.child(parent, &name)?);
        if !(loc.online || loc.remote) {
            return Ok(None);
        }
        Ok(Some((
            Member {
                entry_id: id,
                volume_id,
                path: loc.path,
                mtime,
                phys: dev.zip(inode),
            },
            size.max(0) as u64,
            phash as u64,
            (w.max(0) * h.max(0)) as u64,
        )))
    };
    let Some((keeper, keep_size, keep_hash, keep_px)) = load(keep)? else {
        return Ok(Added::no("the kept picture is not available"));
    };
    let usable = |m: &Member| !st.entries.contains(&m.entry_id) && !st.guard.is_removed(&m.path);
    if !usable(&keeper) {
        return Ok(Added::no("already in the cart"));
    }
    let mut removable = Vec::new();
    let mut others = Vec::new();
    let mut best = alike;
    // Pictures tagged protected are never removed for another one.
    let shield = crate::tags::Protection::load(index)?;
    for &id in remove.iter().filter(|&&id| id != keep) {
        let Some((m, size, hash, px)) = load(id)? else {
            continue;
        };
        let related = if alike {
            (hash ^ keep_hash).count_ones() <= PHOTO_DISTANCE
        } else {
            crate::library::same_moment_or_song(index, keep, id)?
        };
        if !related {
            return Err(EditError::Invalid("these pictures are not similar".into()));
        }
        best &= (keep_px, keep_size) >= (px, size);
        let protected = st
            .guard
            .roles
            .of(m.volume_id, &m.path)
            .is_some_and(Role::expected);
        let same_data = m.same_data(&keeper);
        let protected = protected || shield.content(index, m.entry_id)?;
        if usable(&m) && st.guard.can_remove(&m) && !protected && !same_data {
            removable.push((m, size));
        } else {
            others.push(m);
        }
    }
    if removable.is_empty() {
        return Ok(Added::no("nothing to remove without losing a kept copy"));
    }
    let why = if best { "best_picture" } else { "chosen" };
    let files: Vec<_> = removable.iter().map(|(m, s)| (m, *s)).collect();
    let each = plan::freed(index, &files)?;
    let freed: u64 = each.iter().sum();
    let out = |grp| Added {
        added: true,
        bytes: freed,
        reason: None,
        grp,
        keep: Some(Copy::from(&keeper)),
        why: Some(why.to_string()),
        remove: removable.iter().map(|(m, _)| Copy::from(m)).collect(),
        others: others.iter().map(Copy::from).collect(),
    };
    let result = out((!dry).then_some(st.next_grp));
    if !dry {
        let tx = index.conn.unchecked_transaction()?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO plan_items (plan_id, grp, kind, op, entry_id, volume_id, path, is_dir, bytes, mtime, reason, size)
                 VALUES (?1, ?2, 'similar', ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9, ?10)",
            )?;
            for (op, m, b, size) in std::iter::once(("keep", &keeper, keep_size, keep_size)).chain(
                removable
                    .iter()
                    .zip(&each)
                    .map(|((m, size), &b)| ("quarantine", m, b, *size)),
            ) {
                insert.execute(params![
                    plan_id,
                    st.next_grp,
                    op,
                    m.entry_id,
                    m.volume_id,
                    m.path,
                    b as i64,
                    m.mtime,
                    (op == "keep").then_some(why),
                    size as i64
                ])?;
            }
        }
        tx.commit()?;
        st.next_grp += 1;
    }
    st.entries.insert(keeper.entry_id);
    for (m, _) in &removable {
        st.entries.insert(m.entry_id);
    }
    Ok(result)
}
