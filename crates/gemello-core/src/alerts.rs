//! Alerts from folder roles (a sync that drifted, a backup missing files,
//! important files with a single copy…) and suggested roles (sync markers,
//! telling folder names).

use std::collections::{HashMap, HashSet};

use rusqlite::params;
use serde::Serialize;

use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::roles::{self, Role};
use crate::settings;
use crate::util::now_secs;

const NS: i64 = 1_000_000_000;
const DAY: i64 = 86_400;
/// A file on one side of a sync only is normal for a while.
const SYNC_GRACE: i64 = DAY;
/// A backup older than its source by this much is late.
const BACKUP_LATE: i64 = 7 * DAY;
/// Files left in a transit folder this long should be filed away.
const TRANSIT_OLD: i64 = 30 * DAY;
const SAMPLES: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    /// Files on one side of a sync only (`here`: in the folder, `there`: in
    /// its peer), for more than a day.
    SyncOneSided,
    /// Files present on both sides of a sync with different contents.
    SyncDiverged,
    /// Files of the source missing from its backup (`since`: newest change
    /// in the backup).
    BackupMissing,
    /// Files of an important folder with a single copy (`here`), or copies
    /// on this machine only (`there`).
    SingleCopy,
    /// Files only in a transit folder for more than 30 days.
    TransitOld,
    /// Files of an archive with no other copy anywhere.
    ArchiveOnlyCopy,
}

#[derive(Debug, Clone, Serialize)]
pub struct Alert {
    pub kind: AlertKind,
    pub entry_id: i64,
    pub path: String,
    pub peer_path: Option<String>,
    pub here: u64,
    pub there: u64,
    pub bytes: u64,
    /// A few of the files concerned, relative to the folder.
    pub samples: Vec<String>,
    pub since: Option<i64>,
}

/// A file below a folder.
struct File {
    rel: String,
    size: i64,
    mtime: i64,
    full_h: Option<Vec<u8>>,
    id: i64,
}

/// Every file below `root`, with its path relative to it.
fn files_below(index: &Index, root: i64) -> Result<Vec<File>, IndexError> {
    let mut stmt = index.conn.prepare(
        "WITH RECURSIVE t(id) AS (
           SELECT ?1 UNION ALL SELECT e.id FROM entries e JOIN t ON e.parent_id = t.id)
         SELECT e.id, e.parent_id, e.name, e.kind, e.size, e.mtime, e.full_h
         FROM entries e JOIN t ON e.id = t.id",
    )?;
    let mut dirs: HashMap<i64, (Option<i64>, Vec<u8>)> = HashMap::new();
    let mut raw = Vec::new();
    let mut rows = stmt.query([root])?;
    while let Some(r) = rows.next()? {
        let (id, parent, name, kind): (i64, Option<i64>, Vec<u8>, i64) =
            (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
        if kind == 1 {
            dirs.insert(id, (parent, name));
        } else if kind == 0 {
            raw.push((
                id,
                parent,
                name,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, Option<Vec<u8>>>(6)?,
            ));
        }
    }
    let mut cache: HashMap<i64, String> = HashMap::new();
    fn rel_of(
        id: i64,
        root: i64,
        dirs: &HashMap<i64, (Option<i64>, Vec<u8>)>,
        cache: &mut HashMap<i64, String>,
    ) -> String {
        if id == root {
            return String::new();
        }
        if let Some(p) = cache.get(&id) {
            return p.clone();
        }
        let (parent, name) = dirs.get(&id).cloned().unwrap_or((None, Vec::new()));
        let base = parent.map_or(String::new(), |p| rel_of(p, root, dirs, cache));
        let p = join(&base, &name);
        cache.insert(id, p.clone());
        p
    }
    Ok(raw
        .into_iter()
        .map(|(id, parent, name, size, mtime, full_h)| {
            let base = parent.map_or(String::new(), |p| rel_of(p, root, &dirs, &mut cache));
            File {
                rel: join(&base, &name),
                size,
                mtime,
                full_h,
                id,
            }
        })
        .collect())
}

fn join(base: &str, name: &[u8]) -> String {
    let name = String::from_utf8_lossy(name);
    if base.is_empty() {
        name.into_owned()
    } else {
        format!("{base}/{name}")
    }
}

/// Machines holding another copy of `f` (empty: the only copy).
fn other_nodes(index: &Index, f: &File) -> Result<HashSet<i64>, IndexError> {
    let Some(h) = &f.full_h else {
        return Ok(HashSet::new());
    };
    let mut stmt = index.conn.prepare_cached(
        "SELECT DISTINCT v.node_id FROM entries e JOIN volumes v ON v.id = e.volume_id
         WHERE e.full_h = ?1 AND e.id != ?2 AND e.kind = 0",
    )?;
    let nodes = stmt
        .query_map(params![h, f.id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(nodes)
}

fn node_of(index: &Index, entry_id: i64) -> Result<i64, IndexError> {
    Ok(index.conn.query_row(
        "SELECT v.node_id FROM entries e JOIN volumes v ON v.id = e.volume_id WHERE e.id = ?1",
        [entry_id],
        |r| r.get(0),
    )?)
}

struct Tally {
    here: u64,
    there: u64,
    bytes: u64,
    samples: Vec<String>,
}

impl Tally {
    fn new() -> Self {
        Self {
            here: 0,
            there: 0,
            bytes: 0,
            samples: Vec::new(),
        }
    }
    fn add(&mut self, f: &File, here: bool) {
        if here {
            self.here += 1;
        } else {
            self.there += 1;
        }
        self.bytes += f.size.max(0) as u64;
        if self.samples.len() < SAMPLES {
            self.samples.push(f.rel.clone());
        }
    }
    fn any(&self) -> bool {
        self.here + self.there > 0
    }
}

/// Every alert, most important first.
pub fn alerts(index: &Index) -> Result<Vec<Alert>, IndexError> {
    let now = now_secs();
    let mut out = Vec::new();
    for r in roles::list(index)? {
        let alert = |kind, t: Tally, since| Alert {
            kind,
            entry_id: r.entry_id,
            path: r.path.clone(),
            peer_path: r.peer.as_ref().map(|p| p.path.clone()),
            here: t.here,
            there: t.there,
            bytes: t.bytes,
            samples: t.samples,
            since,
        };
        match r.role {
            Role::Sync | Role::Backup => {
                let Some(peer) = &r.peer else { continue };
                let mine = files_below(index, r.entry_id)?;
                let theirs = files_below(index, peer.entry_id)?;
                let by_rel = |v: &[File]| -> HashMap<String, usize> {
                    v.iter()
                        .enumerate()
                        .map(|(i, f)| (f.rel.clone(), i))
                        .collect()
                };
                let (mi, ti) = (by_rel(&mine), by_rel(&theirs));
                let old = |f: &File| f.mtime / NS < now - SYNC_GRACE;
                if r.role == Role::Sync {
                    let (mut one, mut diverged) = (Tally::new(), Tally::new());
                    for f in mine.iter().filter(|f| !ti.contains_key(&f.rel) && old(f)) {
                        one.add(f, true);
                    }
                    for f in theirs.iter().filter(|f| !mi.contains_key(&f.rel) && old(f)) {
                        one.add(f, false);
                    }
                    for f in &mine {
                        if let Some(&j) = ti.get(&f.rel) {
                            let g = &theirs[j];
                            let differs = f.size != g.size
                                || matches!((&f.full_h, &g.full_h), (Some(a), Some(b)) if a != b);
                            if differs && old(f) && old(g) {
                                diverged.add(f, true);
                            }
                        }
                    }
                    if one.any() {
                        out.push(alert(AlertKind::SyncOneSided, one, None));
                    }
                    if diverged.any() {
                        out.push(alert(AlertKind::SyncDiverged, diverged, None));
                    }
                } else {
                    // The peer is the source; this folder its backup.
                    let hashes: HashSet<&[u8]> =
                        mine.iter().filter_map(|f| f.full_h.as_deref()).collect();
                    let newest_backup = mine.iter().map(|f| f.mtime / NS).max();
                    let mut missing = Tally::new();
                    for f in &theirs {
                        let same = mi.get(&f.rel).is_some_and(|&i| mine[i].size == f.size);
                        let copied = f.full_h.as_deref().is_some_and(|h| hashes.contains(h));
                        // Recent changes may simply not be backed up yet.
                        if !same && !copied && f.mtime / NS < now - SYNC_GRACE {
                            missing.add(f, false);
                        }
                    }
                    let late = newest_backup
                        .is_none_or(|b| theirs.iter().any(|f| f.mtime / NS > b + BACKUP_LATE));
                    if missing.any() && (late || missing.there > 0) {
                        out.push(alert(AlertKind::BackupMissing, missing, newest_backup));
                    }
                }
            }
            Role::Important => {
                let node = node_of(index, r.entry_id)?;
                let mut t = Tally::new();
                for f in files_below(index, r.entry_id)?
                    .iter()
                    .filter(|f| f.size > 0)
                {
                    let nodes = other_nodes(index, f)?;
                    if nodes.is_empty() {
                        t.add(f, true);
                    } else if nodes.iter().all(|&n| n == node) {
                        t.add(f, false);
                    }
                }
                if t.any() {
                    out.push(alert(AlertKind::SingleCopy, t, None));
                }
            }
            Role::Transit => {
                let mut t = Tally::new();
                for f in files_below(index, r.entry_id)?
                    .iter()
                    .filter(|f| f.size > 0 && f.mtime / NS < now - TRANSIT_OLD)
                {
                    if other_nodes(index, f)?.is_empty() {
                        t.add(f, true);
                    }
                }
                if t.any() {
                    out.push(alert(AlertKind::TransitOld, t, None));
                }
            }
            Role::Archive => {
                let mut t = Tally::new();
                for f in files_below(index, r.entry_id)?
                    .iter()
                    .filter(|f| f.size > 0)
                {
                    if other_nodes(index, f)?.is_empty() {
                        t.add(f, true);
                    }
                }
                if t.any() {
                    out.push(alert(AlertKind::ArchiveOnlyCopy, t, None));
                }
            }
            Role::Reference => {}
        }
    }
    let weight = |k: AlertKind| match k {
        AlertKind::BackupMissing | AlertKind::SingleCopy => 0,
        AlertKind::SyncDiverged | AlertKind::SyncOneSided => 1,
        AlertKind::ArchiveOnlyCopy => 2,
        AlertKind::TransitOld => 3,
    };
    out.sort_by_key(|a| (weight(a.kind), std::cmp::Reverse(a.bytes)));
    Ok(out)
}

// ---------------------------------------------------------------------------
// Suggestions

#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    pub entry_id: i64,
    pub path: String,
    pub role: Role,
    pub peer: Option<roles::PeerView>,
    /// What gave it away: `syncthing`, `resilio`, `nextcloud`, `dropbox`,
    /// `qsync`, `name`, `card_import`.
    pub because: &'static str,
}

const MAX_SUGGESTIONS: usize = 30;

/// Folders that hold system or application files, not the user's.
const SYSTEM: [&str; 28] = [
    "usr",
    "var",
    "etc",
    "opt",
    "lib",
    "snap",
    "boot",
    "proc",
    "sys",
    "run",
    "drive_c",
    "AppData",
    "Library",
    "node_modules",
    "site-packages",
    "steamapps",
    "Program Files",
    "Program Files (x86)",
    "ProgramData",
    "Windows",
    "qml",
    // Windows Store and Xbox games, and what Windows keeps for itself.
    "WindowsApps",
    "XboxGames",
    "MSIXVC",
    "$Recycle.Bin",
    "System Volume Information",
    "$WINDOWS.~BT",
    "Steam",
];

/// Inside a hidden folder (caches, application data, trash, quarantines)
/// or a system or application folder: not the user's own files, and not
/// something to clean up from a recommendation (removing a copy inside an
/// installed application breaks it).
pub fn is_system_path(path: &str) -> bool {
    path.split(['/', '\\']).any(is_system_name)
}

/// The same for the name of one folder.
pub(crate) fn is_system_name(name: &str) -> bool {
    (name.starts_with('.') && name.len() > 1) || SYSTEM.contains(&name)
}

/// Suggestions the user dismissed (entry ids).
pub const DISMISSED: &str = "dismissed_suggestions";

/// Marker names (inside the synced folder) and what they reveal.
const MARKERS: [(&str, &str); 6] = [
    (".stfolder", "syncthing"),
    // Qsync puts one in every synced folder: the topmost one is kept.
    (".qsync", "qsync"),
    (".sync", "resilio"),
    (".owncloudsync.log", "nextcloud"),
    (".dropbox", "dropbox"),
    (".dropbox.cache", "dropbox"),
];

/// Folder names that tell their role.
const NAMES: [(&str, Role); 10] = [
    ("backup", Role::Backup),
    ("backups", Role::Backup),
    ("sauvegarde", Role::Backup),
    ("sauvegardes", Role::Backup),
    ("downloads", Role::Transit),
    ("téléchargements", Role::Transit),
    ("telechargements", Role::Transit),
    ("desktop", Role::Transit),
    ("bureau", Role::Transit),
    ("dcim", Role::Transit),
];

/// A folder where things arrive (downloads, desktop, camera cards).
pub(crate) fn is_transit_name(name: &str) -> bool {
    let name = name.to_lowercase();
    NAMES.iter().any(|(n, r)| *r == Role::Transit && *n == name)
}

pub fn suggestions(index: &Index) -> Result<Vec<Suggestion>, IndexError> {
    let existing = roles::list(index)?;
    let dismissed: HashSet<i64> = settings::get::<Vec<i64>>(index, DISMISSED)?
        .unwrap_or_default()
        .into_iter()
        .collect();
    let removable: HashSet<i64> = index
        .volumes()?
        .into_iter()
        .filter(|v| v.removable)
        .map(|v| v.id)
        .collect();

    // (folder, role, because), from one pass over the names.
    let mut found: Vec<(i64, i64, Role, &'static str)> = Vec::new();
    {
        let mut stmt = index.conn.prepare(
            "SELECT id, parent_id, kind, lower(CAST(name AS TEXT)), volume_id, CAST(name AS TEXT)
             FROM entries
             WHERE length(name) BETWEEN 4 AND 17 AND lower(CAST(name AS TEXT)) IN
               ('.stfolder', '.sync', '.owncloudsync.log', '.dropbox', '.dropbox.cache',
                '.qsync', 'backup', 'backups', 'sauvegarde', 'sauvegardes', 'downloads',
                'téléchargements', 'telechargements', 'desktop', 'bureau', 'dcim')",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let (id, parent, kind, name, volume, original): (
                i64,
                Option<i64>,
                i64,
                String,
                i64,
                String,
            ) = (
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            );
            if let Some(&(_, because)) = MARKERS.iter().find(|(m, _)| *m == name)
                && let Some(p) = parent
            {
                found.push((p, volume, Role::Sync, because));
                continue;
            }
            if kind != 1 {
                continue;
            }
            if let Some(&(_, role)) = NAMES.iter().find(|(n, _)| *n == name) {
                if name == "dcim" && !removable.contains(&volume) {
                    continue; // a camera card or phone, not a photo library
                }
                // The system's Desktop and Downloads are capitalised; a
                // lowercase `desktop` is application data.
                if role == Role::Transit && !original.starts_with(char::is_uppercase) {
                    continue;
                }
                let because = if name == "dcim" {
                    "card_import"
                } else {
                    "name"
                };
                found.push((id, volume, role, because));
            }
        }
    }

    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (id, volume, role, because) in found {
        if dismissed.contains(&id) || !seen.insert(id) {
            continue;
        }
        let path = locator.locate(volume, &resolver.dir(id)?).path;
        // Already decided: the folder or one around it has a role.
        if existing
            .iter()
            .any(|r| r.volume_id == volume && crate::plan::within(&path, &r.path))
        {
            continue;
        }
        // Skip what lives inside hidden folders (caches, application data,
        // trash, quarantines): not the user's own folders.
        // Same for system and application folders (`/usr/share/…/desktop`,
        // `/etc/lvm/backup`, a Windows profile under Wine…).
        if is_system_path(&path) {
            continue;
        }
        // The other side: a folder with the same content elsewhere.
        let peer = if role.has_peer() {
            twin_of(index, id)?
                .map(|(p, v)| roles::PeerView {
                    entry_id: p,
                    path: resolver
                        .dir(p)
                        .map(|rel| locator.locate(v, &rel).path)
                        .unwrap_or_default(),
                    volume_id: v,
                })
                // A folder whose only content is a subfolder is its twin.
                .filter(|p| {
                    !crate::plan::within(&p.path, &path) && !crate::plan::within(&path, &p.path)
                })
        } else {
            None
        };
        out.push(Suggestion {
            entry_id: id,
            path,
            role,
            peer,
            because,
        });
    }
    // Only the topmost of nested suggestions (a synced tree has a marker in
    // every folder), sync markers first (most reliable), then names.
    out.sort_by_key(|s| s.path.len());
    let mut top: Vec<Suggestion> = Vec::new();
    for s in out {
        if !top.iter().any(|t| crate::plan::within(&s.path, &t.path)) {
            top.push(s);
        }
    }
    top.sort_by_key(|s| (s.because == "name", s.path.len()));
    top.truncate(MAX_SUGGESTIONS);
    Ok(top)
}

/// A folder with the same content as `id`, elsewhere.
fn twin_of(index: &Index, id: i64) -> Result<Option<(i64, i64)>, IndexError> {
    use rusqlite::OptionalExtension;
    Ok(index
        .conn
        .query_row(
            "SELECT d2.entry_id, e.volume_id FROM dir_digests d1
             JOIN dir_digests d2 ON d2.content_h = d1.content_h AND d2.entry_id != d1.entry_id
             JOIN entries e ON e.id = d2.entry_id
             JOIN entries me ON me.id = d1.entry_id
             WHERE d1.entry_id = ?1 AND d1.file_count > 0 AND d1.total_bytes > 0
             ORDER BY e.volume_id = me.volume_id LIMIT 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Hides a suggestion for good.
pub fn dismiss(index: &Index, entry_id: i64) -> Result<(), IndexError> {
    let mut v: Vec<i64> = settings::get(index, DISMISSED)?.unwrap_or_default();
    if !v.contains(&entry_id) {
        v.push(entry_id);
        settings::set(index, DISMISSED, &v)?;
    }
    Ok(())
}
