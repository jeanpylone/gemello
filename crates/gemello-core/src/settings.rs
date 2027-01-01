//! User settings, stored as JSON values in the index.
//!
//! Every setting has a scope: `global`, a machine (`node:<id>`), a disk
//! (`volume:<id>`) or a folder (`dir:<entry id>`). Local settings
//! ([`LOCAL_KEYS`]) apply below their scope: the closest value wins
//! (Global › Machine › Disk › Folder › subfolder), and ignored patterns add
//! up along the way.

use std::collections::HashMap;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::index::{Index, IndexError};
use crate::plan::Rules;

pub const GLOBAL: &str = "global";

/// How the hub works, set from the web UI (`GLOBAL`, key [`HUB`]).
pub const HUB: &str = "hub";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HubOptions {
    /// Files may be changed: plans executed, files renamed, moved, copied.
    pub actions: bool,
    /// Watch folders for changes (otherwise they are rescanned every hour).
    pub watch: bool,
}

impl Default for HubOptions {
    fn default() -> Self {
        Self {
            actions: false,
            watch: true,
        }
    }
}

/// 0.1.31 only had the switch of file actions.
fn yes() -> bool {
    true
}

/// Sharing this machine's files with others (`GLOBAL`, key [`SHARE`]); absent
/// until shared a first time.
pub const SHARE: &str = "share";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareOptions {
    /// Name shown to other machines.
    pub name: String,
    /// Shared, when not already decided by `gemello serve --share`.
    #[serde(default)]
    pub on: bool,
    /// Those machines may change files, while file actions are on.
    #[serde(default = "yes")]
    pub changes: bool,
}

/// Updates of a supervised hub (`gemello daemon`), key [`UPDATES`]. When
/// absent, the daemon's flags apply.
pub const UPDATES: &str = "updates";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum UpdatePolicy {
    /// Announce updates, install on request.
    #[default]
    Notify,
    /// Install as soon as found.
    Auto,
    /// Never look for updates.
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Updates {
    pub policy: UpdatePolicy,
    /// How often to look for updates.
    pub check_minutes: u32,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            policy: UpdatePolicy::Notify,
            check_minutes: 60,
        }
    }
}

/// The update settings, read without opening the index (no migration):
/// for the daemon, which may be another version than the hub.
pub fn read_updates(index_path: &std::path::Path) -> Option<Updates> {
    let conn = rusqlite::Connection::open_with_flags(
        index_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let v: String = conn
        .query_row(
            "SELECT value FROM settings WHERE scope = ?1 AND key = ?2",
            params![GLOBAL, UPDATES],
            |r| r.get(0),
        )
        .ok()?;
    serde_json::from_str(&v).ok()
}

/// The hub's options, and whether they were ever saved.
pub fn hub_options(index: &Index) -> Result<(HubOptions, bool), IndexError> {
    Ok(match get::<HubOptions>(index, HUB)? {
        Some(o) => (o, true),
        None => (HubOptions::default(), false),
    })
}

/// A notification on the desktop once a week (`GLOBAL`, key [`WEEKLY`]);
/// absent: none.
pub const WEEKLY: &str = "weekly";
/// The day of the last one (days since 1970).
pub const WEEKLY_LAST: &str = "weekly_last";

/// Its words, in the language of who asked for it: `{size}` is what can be
/// freed, `{change}` how much more or less than a week before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Weekly {
    pub title: String,
    pub text: String,
}

/// Places without Gemello copies may be removed from: their device IDs.
pub const WRITABLE_SOURCES: &str = "writable_sources";

/// Days a plan's quarantine is kept before being purged automatically.
pub const QUARANTINE_DAYS: &str = "quarantine_days";
pub const DEFAULT_QUARANTINE_DAYS: u32 = 30;
/// How to choose the copy to keep ([`Rules`]).
pub const KEEP_RULES: &str = "keep_rules";

/// Files smaller than this are left out of duplicates (bytes).
pub const MIN_FILE_SIZE: &str = "min_file_size";
/// Name patterns (`node_modules`, `*.tmp`) left out of duplicates: files,
/// and folders with everything in them.
pub const IGNORE: &str = "ignore";
/// Settings that can be set per machine, disk or folder.
pub const LOCAL_KEYS: [&str; 2] = [MIN_FILE_SIZE, IGNORE];

pub fn get<T: DeserializeOwned>(index: &Index, key: &str) -> Result<Option<T>, IndexError> {
    let v: Option<String> = index
        .conn
        .query_row(
            "SELECT value FROM settings WHERE scope = ?1 AND key = ?2",
            params![GLOBAL, key],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.and_then(|v| serde_json::from_str(&v).ok()))
}

pub fn set<T: Serialize>(index: &Index, key: &str, value: &T) -> Result<(), IndexError> {
    index.conn.execute(
        "INSERT INTO settings (scope, key, value) VALUES (?1, ?2, ?3)
         ON CONFLICT (scope, key) DO UPDATE SET value = excluded.value",
        params![
            GLOBAL,
            key,
            serde_json::to_string(value).unwrap_or_default()
        ],
    )?;
    index.rules_changed()?;
    Ok(())
}

/// Keeps something the program noted for itself: no rule changed.
pub(crate) fn note<T: Serialize>(index: &Index, key: &str, value: &T) -> Result<(), IndexError> {
    index.conn.execute(
        "INSERT OR REPLACE INTO settings (scope, key, value) VALUES (?1, ?2, ?3)",
        params![
            GLOBAL,
            key,
            serde_json::to_string(value).unwrap_or_default()
        ],
    )?;
    Ok(())
}

/// 0 keeps quarantines until they are purged by hand.
pub fn quarantine_days(index: &Index) -> Result<u32, IndexError> {
    Ok(get(index, QUARANTINE_DAYS)?.unwrap_or(DEFAULT_QUARANTINE_DAYS))
}

/// Copies go to the trash of this machine's desktop rather than to a
/// quarantine (those of other machines always go to a quarantine).
pub const TRASH: &str = "trash";

pub fn use_trash(index: &Index) -> Result<bool, IndexError> {
    Ok(crate::trash::available() && get(index, TRASH)?.unwrap_or(false))
}

pub fn keep_rules(index: &Index) -> Result<Rules, IndexError> {
    Ok(match get(index, KEEP_RULES)? {
        Some(r) => r,
        // The serde defaults (copy names avoided), not `Rules::default()`.
        None => serde_json::from_str("{}").unwrap_or_default(),
    })
}

// ---------------------------------------------------------------------------
// Local settings

/// Where a setting applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Scope {
    Global,
    Node(i64),
    Volume(i64),
    Dir(i64),
}

impl Scope {
    pub fn key(self) -> String {
        match self {
            Scope::Global => GLOBAL.into(),
            Scope::Node(id) => format!("node:{id}"),
            Scope::Volume(id) => format!("volume:{id}"),
            Scope::Dir(id) => format!("dir:{id}"),
        }
    }

    pub fn parse(s: &str) -> Option<Scope> {
        if s == GLOBAL {
            return Some(Scope::Global);
        }
        let (kind, id) = s.split_once(':')?;
        let id = id.parse().ok()?;
        match kind {
            "node" => Some(Scope::Node(id)),
            "volume" => Some(Scope::Volume(id)),
            "dir" => Some(Scope::Dir(id)),
            _ => None,
        }
    }
}

/// The local settings of one scope (unset: inherited).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Local {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_file_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore: Option<Vec<String>>,
}

impl Local {
    pub fn is_empty(&self) -> bool {
        self.min_file_size.is_none() && self.ignore.as_ref().is_none_or(|v| v.is_empty())
    }
}

/// Every scope with local settings.
pub fn locals(index: &Index) -> Result<HashMap<Scope, Local>, IndexError> {
    let mut out: HashMap<Scope, Local> = HashMap::new();
    let mut stmt = index
        .conn
        .prepare("SELECT scope, key, value FROM settings WHERE key IN (?1, ?2)")?;
    let mut rows = stmt.query(params![MIN_FILE_SIZE, IGNORE])?;
    while let Some(r) = rows.next()? {
        let (scope, key, value): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let Some(scope) = Scope::parse(&scope) else {
            continue;
        };
        let l = out.entry(scope).or_default();
        match key.as_str() {
            MIN_FILE_SIZE => l.min_file_size = serde_json::from_str(&value).ok(),
            _ => l.ignore = serde_json::from_str(&value).ok(),
        }
    }
    out.retain(|_, l| !l.is_empty());
    Ok(out)
}

/// Replaces the local settings of a scope (empty: inherit everything).
pub fn set_local(index: &Index, scope: Scope, local: &Local) -> Result<(), IndexError> {
    let tx = index.conn.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM settings WHERE scope = ?1 AND key IN (?2, ?3)",
        params![scope.key(), MIN_FILE_SIZE, IGNORE],
    )?;
    let put = |key: &str, value: String| {
        tx.execute(
            "INSERT INTO settings (scope, key, value) VALUES (?1, ?2, ?3)",
            params![scope.key(), key, value],
        )
    };
    if let Some(m) = local.min_file_size {
        put(MIN_FILE_SIZE, m.to_string())?;
    }
    if let Some(v) = local.ignore.as_ref().filter(|v| !v.is_empty()) {
        put(IGNORE, serde_json::to_string(v).unwrap_or_default())?;
    }
    tx.commit()?;
    index.rules_changed()?;
    Ok(())
}

/// Files left out by the settings somewhere (written by the analysis).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct IgnoredCount {
    /// Under the minimum size.
    pub small_files: u64,
    pub small_bytes: u64,
    /// By an ignored name (theirs or a folder's).
    pub named_files: u64,
    pub named_bytes: u64,
}

impl IgnoredCount {
    pub fn add(&mut self, small: bool, size: u64) {
        if small {
            self.small_files += 1;
            self.small_bytes += size;
        } else {
            self.named_files += 1;
            self.named_bytes += size;
        }
    }
}

/// Ignored files by disk, and under each folder with settings of its own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct IgnoredStats {
    pub volumes: HashMap<i64, IgnoredCount>,
    pub dirs: HashMap<i64, IgnoredCount>,
}

pub const IGNORED_STATS: &str = "ignored_stats";

/// As counted by the last analysis.
pub fn ignored_stats(index: &Index) -> Result<IgnoredStats, IndexError> {
    Ok(get(index, IGNORED_STATS)?.unwrap_or_default())
}

/// Settings in effect somewhere: the closest minimum size, and every
/// ignored pattern from the global scope down.
#[derive(Debug, Clone, Default)]
pub struct Effective {
    pub min_file_size: u64,
    pub ignore: Vec<String>,
    matcher: Option<std::sync::Arc<globset::GlobSet>>,
}

impl Effective {
    fn with(&self, l: &Local) -> Effective {
        let mut e = Effective {
            min_file_size: l.min_file_size.unwrap_or(self.min_file_size),
            ignore: self.ignore.clone(),
            matcher: self.matcher.clone(),
        };
        if let Some(more) = l.ignore.as_ref().filter(|v| !v.is_empty()) {
            for p in more {
                if !e.ignore.contains(p) {
                    e.ignore.push(p.clone());
                }
            }
            let mut b = globset::GlobSetBuilder::new();
            for p in &e.ignore {
                if let Ok(g) = globset::Glob::new(p) {
                    b.add(g);
                }
            }
            e.matcher = b.build().ok().map(std::sync::Arc::new);
        }
        e
    }

    /// A name left out here.
    pub fn ignores(&self, name: &[u8]) -> bool {
        self.matcher
            .as_ref()
            .is_some_and(|m| m.is_match(String::from_utf8_lossy(name).as_ref()))
    }

    /// Anything to apply at all (the fast path of the analysis).
    pub fn is_default(&self) -> bool {
        self.min_file_size == 0 && self.ignore.is_empty()
    }
}

/// Resolves effective settings for folders, given their chain of scopes.
pub struct Resolver {
    locals: HashMap<Scope, Local>,
    global: Effective,
}

impl Resolver {
    pub fn load(index: &Index) -> Result<Self, IndexError> {
        let locals = locals(index)?;
        let global =
            Effective::default().with(&locals.get(&Scope::Global).cloned().unwrap_or_default());
        Ok(Self { locals, global })
    }

    /// No local setting anywhere.
    pub fn is_default(&self) -> bool {
        self.locals.is_empty()
    }

    /// At the root of a disk.
    pub fn volume(&self, node: i64, volume: i64) -> Effective {
        let mut e = self.global.clone();
        for s in [Scope::Node(node), Scope::Volume(volume)] {
            if let Some(l) = self.locals.get(&s) {
                e = e.with(l);
            }
        }
        e
    }

    /// Inside a folder, given the settings of its parent.
    pub fn dir(&self, parent: &Effective, dir: i64) -> Option<Effective> {
        self.locals.get(&Scope::Dir(dir)).map(|l| parent.with(l))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_updates() {
        let idx = Index::open_in_memory().unwrap();
        assert_eq!(quarantine_days(&idx).unwrap(), 30);
        assert!(keep_rules(&idx).unwrap().avoid_copy_names);
        set(&idx, QUARANTINE_DAYS, &7u32).unwrap();
        set(&idx, QUARANTINE_DAYS, &14u32).unwrap();
        assert_eq!(quarantine_days(&idx).unwrap(), 14);
    }

    #[test]
    fn local_settings_inherit() {
        let idx = Index::open_in_memory().unwrap();
        let ignore = |v: &[&str]| Some(v.iter().map(|s| s.to_string()).collect());
        set_local(
            &idx,
            Scope::Global,
            &Local {
                min_file_size: Some(10),
                ignore: ignore(&["*.tmp"]),
            },
        )
        .unwrap();
        set_local(
            &idx,
            Scope::Volume(2),
            &Local {
                min_file_size: Some(1000),
                ignore: None,
            },
        )
        .unwrap();
        set_local(
            &idx,
            Scope::Dir(7),
            &Local {
                min_file_size: None,
                ignore: ignore(&["node_modules"]),
            },
        )
        .unwrap();
        let r = Resolver::load(&idx).unwrap();
        let other = r.volume(1, 1);
        assert_eq!(other.min_file_size, 10);
        let disk = r.volume(1, 2);
        assert_eq!(disk.min_file_size, 1000, "the closest value wins");
        assert!(disk.ignores(b"x.tmp") && !disk.ignores(b"node_modules"));
        let dir = r.dir(&disk, 7).unwrap();
        assert_eq!(dir.min_file_size, 1000);
        assert!(
            dir.ignores(b"x.tmp") && dir.ignores(b"node_modules"),
            "patterns add up"
        );
        assert!(r.dir(&disk, 8).is_none());
        // What the box for hidden files and folders writes.
        let hidden = Local {
            min_file_size: None,
            ignore: ignore(&[".*"]),
        };
        let h = Effective::default().with(&hidden);
        assert!(h.ignores(b".config") && h.ignores(b".bashrc"));
        assert!(!h.ignores(b"a.txt") && !h.ignores(b"Documents"));
        // Back to inherited.
        set_local(&idx, Scope::Dir(7), &Local::default()).unwrap();
        assert!(Resolver::load(&idx).unwrap().dir(&disk, 7).is_none());
    }
}
