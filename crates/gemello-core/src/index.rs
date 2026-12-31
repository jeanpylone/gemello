//! Persistent SQLite index (see SPEC §5).

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::util::now_secs;
use crate::volume::VolumeId;

/// Current schema version, stored in `PRAGMA user_version`.
pub const SCHEMA_VERSION: i32 = 22;

const SCHEMA: &str = include_str!("schema.sql");

/// Part of the schema between two `-- vN:` markers (for migrations).
fn section(from: &str, to: Option<&str>) -> &'static str {
    let start = SCHEMA.find(from).expect("schema section");
    let end = to.and_then(|t| SCHEMA.find(t)).unwrap_or(SCHEMA.len());
    &SCHEMA[start..end]
}

/// Device id of the local node until node identities arrive with the agent (M4).
pub(crate) const LOCAL_DEVICE_ID: &str = "local";

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("index schema version {found} is newer than supported version {SCHEMA_VERSION}")]
    TooNew { found: i32 },
}

/// Entry kinds stored in `entries.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum Kind {
    File = 0,
    Dir = 1,
    Symlink = 2,
}

impl Kind {
    pub fn from_i64(v: i64) -> Option<Self> {
        match v {
            0 => Some(Self::File),
            1 => Some(Self::Dir),
            2 => Some(Self::Symlink),
            _ => None,
        }
    }
}

/// A volume known to the index, with aggregate figures.
#[derive(Debug, Clone, Serialize)]
pub struct VolumeRecord {
    pub id: i64,
    pub fs_uuid: String,
    pub label: Option<String>,
    pub fs_type: Option<String>,
    pub total_bytes: Option<u64>,
    pub mount_hint: Option<String>,
    pub removable: bool,
    pub last_seen: Option<i64>,
    pub files: u64,
    pub bytes: u64,
    /// Bytes in files that have a copy elsewhere.
    pub dup_bytes: u64,
    /// Node holding the volume.
    pub node_id: i64,
    /// Name of the node holding the volume.
    pub node: String,
    /// On another machine (synchronised from an agent).
    pub remote: bool,
    /// Subtree of the file system exposed at `mount_hint` (remote volumes).
    pub fs_root: Option<String>,
}

impl VolumeRecord {
    /// Label if any, otherwise the last known mount point, otherwise the id;
    /// prefixed with the node name for remote volumes.
    pub fn display_name(&self) -> String {
        let name = self
            .label
            .clone()
            .or_else(|| self.mount_hint.clone())
            .unwrap_or_else(|| self.fs_uuid.clone());
        if self.remote {
            format!("{}:{name}", self.node)
        } else {
            name
        }
    }
}

/// Handle on a Gemello index database.
pub struct Index {
    pub(crate) conn: Connection,
}

impl Index {
    /// Opens (or creates) the index at `path`, creating parent directories.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, IndexError> {
        if let Some(dir) = path.as_ref().parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        Self::init(Connection::open(path)?)
    }

    /// Opens a throw-away in-memory index (tests, dry runs).
    pub fn open_in_memory() -> Result<Self, IndexError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, IndexError> {
        conn.busy_timeout(Duration::from_secs(10))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "cache_size", -65536)?; // 64 MiB
        // The journal keeps the largest size it ever had unless told so:
        // cut back once its contents are in the index.
        conn.query_row("PRAGMA journal_size_limit = 268435456", [], |_| Ok(()))?;
        crate::query::register(&conn)?;

        let found: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        match found {
            0 => {
                conn.execute_batch(SCHEMA)?;
                conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            v if v > SCHEMA_VERSION => return Err(IndexError::TooNew { found: v }),
            v => {
                if v < 2 {
                    conn.execute_batch(
                        "CREATE INDEX IF NOT EXISTS dir_digests_content ON dir_digests(content_h);",
                    )?;
                }
                if v < 3 {
                    conn.execute_batch(section("-- v3:", Some("-- v4:")))?;
                }
                if v < 4 {
                    conn.execute_batch(section("-- v4:", Some("-- v5:")))?;
                    // Fill it now: duplicates must not vanish until the next scan.
                    conn.execute_batch(crate::twins::DUP_GROUPS_SQL_V4)?;
                }
                if v < 5 {
                    conn.execute_batch(section("-- v5:", Some("-- v6:")))?;
                }
                if v < 6 {
                    conn.execute_batch(section("-- v6:", Some("-- v7:")))?;
                }
                if v < 7 {
                    conn.execute_batch(section("-- v7:", Some("-- v8:")))?;
                }
                if v < 8 {
                    conn.execute_batch(section("-- v8:", Some("-- v9:")))?;
                }
                if v < 9 {
                    conn.execute_batch(section("-- v9:", Some("-- v10:")))?;
                }
                if v < 10 {
                    conn.execute_batch(section("-- v10:", Some("-- v11:")))?;
                }
                if v < 11 {
                    conn.execute_batch(section("-- v11:", Some("-- v12:")))?;
                }
                if v < 12 {
                    conn.execute_batch(section("-- v12:", Some("-- v13:")))?;
                }
                if v < 13 {
                    conn.execute_batch(section("-- v13:", Some("-- v14:")))?;
                }
                if v < 14 {
                    conn.execute_batch(section("-- v14:", Some("-- v15:")))?;
                }
                if v < 15 {
                    conn.execute_batch(section("-- v15:", Some("-- v16:")))?;
                }
                if v < 16 {
                    conn.execute_batch(section("-- v16:", Some("-- v17:")))?;
                }
                if v < 17 {
                    conn.execute_batch(section("-- v17:", Some("-- v18:")))?;
                }
                if v < 18 {
                    conn.execute_batch(section("-- v18:", Some("-- v19:")))?;
                }
                if v < 19 {
                    conn.execute_batch(section("-- v19:", Some("-- v20:")))?;
                }
                if v < 20 {
                    conn.execute_batch(section("-- v20:", Some("-- v21:")))?;
                }
                if v < 21 {
                    conn.execute_batch(section("-- v21:", Some("-- v22:")))?;
                    // Documents seen before they were compared: looked at again.
                    conn.execute_batch(
                        "DELETE FROM meta WHERE kind = 0 AND entry_id IN (
                           SELECT id FROM entries WHERE kind = 0
                             AND (lower(substr(CAST(name AS TEXT), -5)) IN
                               ('.docx', '.docm', '.pptx', '.pptm', '.epub')
                              OR lower(substr(CAST(name AS TEXT), -4)) IN ('.pdf', '.odt', '.odp')))",
                    )?;
                }
                if v < 22 {
                    conn.execute_batch(section("-- v22:", None))?;
                }
                // Only when migrating: a write here would make every opening
                // wait for (and time out behind) long writers such as hashing.
                if v < SCHEMA_VERSION {
                    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
                }
            }
        }
        Ok(Self { conn })
    }

    /// How long a write waits for another writer (10 s by default). Small
    /// writes asked for by the user can afford to wait for an analysis.
    pub fn set_busy_timeout(&self, d: Duration) -> Result<(), IndexError> {
        Ok(self.conn.busy_timeout(d)?)
    }

    pub fn schema_version(&self) -> Result<i32, IndexError> {
        Ok(self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?)
    }

    /// Id of the node running this process.
    pub fn local_node_id(&self) -> Result<i64, IndexError> {
        self.conn.execute(
            "INSERT INTO nodes (device_id, name, last_seen) VALUES (?1, ?2, ?3)
             ON CONFLICT(device_id) DO UPDATE SET name = excluded.name, last_seen = excluded.last_seen",
            params![LOCAL_DEVICE_ID, hostname(), now_secs()],
        )?;
        Ok(self.conn.query_row(
            "SELECT id FROM nodes WHERE device_id = ?1",
            [LOCAL_DEVICE_ID],
            |r| r.get(0),
        )?)
    }

    /// Inserts or refreshes a volume and returns its id.
    pub fn upsert_volume(
        &self,
        node_id: i64,
        v: &VolumeId,
        mount_hint: &Path,
    ) -> Result<i64, IndexError> {
        Ok(self.conn.query_row(
            "INSERT INTO volumes (node_id, fs_uuid, label, fs_type, total_bytes, mount_hint, removable, last_seen)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(node_id, fs_uuid) DO UPDATE SET
               label = excluded.label, fs_type = excluded.fs_type,
               total_bytes = excluded.total_bytes, mount_hint = excluded.mount_hint,
               removable = excluded.removable, last_seen = excluded.last_seen
             RETURNING id",
            params![
                node_id,
                v.fs_uuid,
                v.label,
                v.fs_type,
                v.total_bytes.map(|b| b as i64),
                mount_hint.to_string_lossy(),
                v.removable,
                now_secs()
            ],
            |r| r.get(0),
        )?)
    }

    /// All volumes with their file count and total file size (as of the
    /// last analysis).
    pub fn volumes(&self) -> Result<Vec<VolumeRecord>, IndexError> {
        let mut stmt = self.conn.prepare(
            // Totals come from the analysis of each volume's root folder
            // (instant, instead of a full scan of `entries`). Roots are found
            // through `parent_id` (`+volume_id` keeps SQLite from walking a
            // whole volume through `entries_volume`: seconds on large ones).
            "SELECT v.id, v.fs_uuid, v.label, v.fs_type, v.total_bytes, v.mount_hint,
                    v.removable, v.last_seen,
                    coalesce(d.file_count, 0), coalesce(d.total_bytes, 0),
                    n.name, n.device_id != 'local', v.fs_root, v.node_id,
                    coalesce(d.dup_bytes, 0)
             FROM volumes v
             JOIN nodes n ON n.id = v.node_id
             LEFT JOIN entries r ON +r.volume_id = v.id AND r.parent_id IS NULL
             LEFT JOIN dir_digests d ON d.entry_id = r.id
             ORDER BY v.id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(VolumeRecord {
                id: r.get(0)?,
                fs_uuid: r.get(1)?,
                label: r.get(2)?,
                fs_type: r.get(3)?,
                total_bytes: r.get::<_, Option<i64>>(4)?.map(|b| b as u64),
                mount_hint: r.get(5)?,
                removable: r.get(6)?,
                last_seen: r.get(7)?,
                files: r.get::<_, i64>(8)? as u64,
                bytes: r.get::<_, i64>(9)? as u64,
                dup_bytes: r.get::<_, i64>(14)? as u64,
                node: r.get(10)?,
                remote: r.get(11)?,
                fs_root: r.get(12)?,
                node_id: r.get(13)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Records the start of a scan; returns `(scan_id, revision)`.
    pub(crate) fn begin_scan(&self, volume_id: i64) -> Result<(i64, i64), IndexError> {
        let rev: i64 = self.conn.query_row(
            "SELECT coalesce(max(rev), 0) + 1 FROM scans WHERE volume_id = ?1",
            [volume_id],
            |r| r.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO scans (volume_id, rev, started, status) VALUES (?1, ?2, ?3, 'running')",
            params![volume_id, rev, now_secs()],
        )?;
        Ok((self.conn.last_insert_rowid(), rev))
    }

    pub(crate) fn finish_scan(
        &self,
        scan_id: i64,
        status: &str,
        stats_json: &str,
    ) -> Result<(), IndexError> {
        self.conn.execute(
            "UPDATE scans SET finished = ?2, status = ?3, stats_json = ?4 WHERE id = ?1",
            params![scan_id, now_secs(), status, stats_json],
        )?;
        Ok(())
    }

    /// Id of the root entry of a volume, created if needed.
    pub(crate) fn volume_root(&self, volume_id: i64, rev: i64) -> Result<i64, IndexError> {
        let found = self
            .conn
            .query_row(
                "SELECT id FROM entries WHERE +volume_id = ?1 AND parent_id IS NULL",
                [volume_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = found {
            return Ok(id);
        }
        self.conn.execute(
            "INSERT INTO entries (volume_id, parent_id, name, kind, size, mtime, changed_rev)
             VALUES (?1, NULL, x'', 1, 0, 0, ?2)",
            params![volume_id, rev],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Id of the directory `name` under `parent`, created as a placeholder if
    /// missing (ancestors of a scan root that are not scanned themselves).
    pub(crate) fn ensure_dir(
        &self,
        volume_id: i64,
        parent: i64,
        name: &[u8],
        rev: i64,
    ) -> Result<i64, IndexError> {
        let found: Option<(i64, i64)> = self
            .conn
            .query_row(
                "SELECT id, kind FROM entries WHERE parent_id = ?1 AND name = ?2",
                params![parent, name],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match found {
            Some((id, k)) if k == Kind::Dir as i64 => return Ok(id),
            Some((id, _)) => crate::scan::delete_subtree(&self.conn, id)?,
            None => 0,
        };
        self.conn.execute(
            "INSERT INTO entries (volume_id, parent_id, name, kind, size, mtime, changed_rev)
             VALUES (?1, ?2, ?3, 1, 0, 0, ?4)",
            params![volume_id, parent, name, rev],
        )?;
        Ok(self.conn.last_insert_rowid())
    }
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "local".into())
}

impl Index {
    /// For a machine sharing its files: every change to its own `entries`
    /// gets a sequence number and deletions leave tombstones, so others can
    /// pull deltas. Entries received from other machines are not counted:
    /// they are never passed on. Costs a little write throughput, hence off
    /// when nothing is shared.
    pub fn enable_sync_tracking(&self) -> Result<(), IndexError> {
        if self.tracks_changes()? {
            return Ok(());
        }
        self.conn.execute_batch(
            // Dropped first: those created before 0.1.31 count every entry.
            "BEGIN IMMEDIATE;
             DROP TRIGGER IF EXISTS entries_seq_ins;
             DROP TRIGGER IF EXISTS entries_seq_upd;
             DROP TRIGGER IF EXISTS entries_seq_del;
             DROP TRIGGER IF EXISTS meta_seq;
             DROP TRIGGER IF EXISTS sign_seq;
             DROP TRIGGER IF EXISTS integrity_seq_ins;
             DROP TRIGGER IF EXISTS integrity_seq_del;
             CREATE TRIGGER entries_seq_ins AFTER INSERT ON entries WHEN NEW.remote_id IS NULL BEGIN
               UPDATE counters SET value = value + 1 WHERE name = 'seq';
               UPDATE entries SET seq = (SELECT value FROM counters WHERE name = 'seq') WHERE id = NEW.id;
             END;
             CREATE TRIGGER entries_seq_upd
             AFTER UPDATE OF parent_id, name, kind, size, mtime, inode, dev, nlink, partial_h, full_h, place ON entries
             WHEN NEW.remote_id IS NULL
             BEGIN
               UPDATE counters SET value = value + 1 WHERE name = 'seq';
               UPDATE entries SET seq = (SELECT value FROM counters WHERE name = 'seq') WHERE id = NEW.id;
             END;
             CREATE TRIGGER entries_seq_del AFTER DELETE ON entries WHEN OLD.remote_id IS NULL BEGIN
               UPDATE counters SET value = value + 1 WHERE name = 'seq';
               INSERT INTO tombstones (id, seq) VALUES (OLD.id, (SELECT value FROM counters WHERE name = 'seq'));
             END;
             -- Entries indexed before tracking was enabled.
             UPDATE entries SET seq = 1 WHERE seq = 0 AND remote_id IS NULL;
             UPDATE counters SET value = max(value, 1) WHERE name = 'seq';
             -- What a file says of itself, and damage, travel with the entry.
             CREATE TRIGGER meta_seq AFTER INSERT ON meta
             WHEN NEW.kind > 0 AND (SELECT remote_id IS NULL FROM entries WHERE id = NEW.entry_id) BEGIN
               UPDATE counters SET value = value + 1 WHERE name = 'seq';
               UPDATE entries SET seq = (SELECT value FROM counters WHERE name = 'seq') WHERE id = NEW.entry_id;
             END;
             CREATE TRIGGER sign_seq AFTER UPDATE OF sign ON meta
             WHEN length(NEW.sign) > 0 AND (SELECT remote_id IS NULL FROM entries WHERE id = NEW.entry_id) BEGIN
               UPDATE counters SET value = value + 1 WHERE name = 'seq';
               UPDATE entries SET seq = (SELECT value FROM counters WHERE name = 'seq') WHERE id = NEW.entry_id;
             END;
             CREATE TRIGGER integrity_seq_ins AFTER INSERT ON integrity
             WHEN (SELECT remote_id IS NULL FROM entries WHERE id = NEW.entry_id) BEGIN
               UPDATE counters SET value = value + 1 WHERE name = 'seq';
               UPDATE entries SET seq = (SELECT value FROM counters WHERE name = 'seq') WHERE id = NEW.entry_id;
             END;
             CREATE TRIGGER integrity_seq_del AFTER DELETE ON integrity
             WHEN (SELECT remote_id IS NULL FROM entries WHERE id = OLD.entry_id) BEGIN
               UPDATE counters SET value = value + 1 WHERE name = 'seq';
               UPDATE entries SET seq = (SELECT value FROM counters WHERE name = 'seq') WHERE id = OLD.entry_id;
             END;
             -- Read before these triggers existed (0.1.25): send them once.
             INSERT OR IGNORE INTO counters VALUES ('meta_sent', 0);
             COMMIT;",
        )?;
        let sent: i64 = self.conn.query_row(
            "SELECT value FROM counters WHERE name = 'meta_sent'",
            [],
            |r| r.get(0),
        )?;
        if sent == 0 {
            self.conn.execute_batch(
                "BEGIN;
                 UPDATE counters SET value = value + 1 WHERE name = 'seq';
                 UPDATE entries SET seq = (SELECT value FROM counters WHERE name = 'seq')
                  WHERE remote_id IS NULL
                    AND id IN (SELECT entry_id FROM meta WHERE kind > 0
                               UNION SELECT entry_id FROM integrity);
                 UPDATE counters SET value = 1 WHERE name = 'meta_sent';
                 COMMIT;",
            )?;
        }
        self.conn.execute(
            "INSERT OR REPLACE INTO counters (name, value) VALUES ('tracking', 4)",
            [],
        )?;
        Ok(())
    }

    /// [`Index::enable_sync_tracking`] was done (it stays in force).
    pub fn tracks_changes(&self) -> Result<bool, IndexError> {
        Ok(self.conn.query_row(
            "SELECT count(*) FROM counters WHERE name = 'tracking' AND value = 4",
            [],
            |r| r.get::<_, i64>(0),
        )? > 0)
    }

    /// Number of analyses run so far: results derived from the analysis
    /// (twins, inclusions, duplicates) only change when it does.
    pub fn analysis_generation(&self) -> Result<u64, IndexError> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM counters WHERE name = 'analysis'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .unwrap_or(0) as u64)
    }

    /// The disk an entry is on.
    pub fn volume_of(&self, entry_id: i64) -> Result<Option<i64>, IndexError> {
        Ok(self
            .conn
            .query_row(
                "SELECT volume_id FROM entries WHERE id = ?1",
                [entry_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Changes with folder roles and settings: results that depend on them
    /// (the reclaimable figure, recommendations) are stale after it moves.
    pub fn rules_generation(&self) -> Result<u64, IndexError> {
        Ok(self
            .conn
            .query_row("SELECT value FROM counters WHERE name = 'rules'", [], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
            .unwrap_or(0) as u64)
    }

    pub(crate) fn rules_changed(&self) -> Result<(), IndexError> {
        self.conn.execute(
            "INSERT INTO counters (name, value) VALUES ('rules', 1)
             ON CONFLICT (name) DO UPDATE SET value = value + 1",
            [],
        )?;
        Ok(())
    }

    /// Current change sequence (agent side).
    pub fn seq(&self) -> Result<u64, IndexError> {
        Ok(self
            .conn
            .query_row("SELECT value FROM counters WHERE name = 'seq'", [], |r| {
                r.get::<_, i64>(0)
            })? as u64)
    }

    /// Direct access for crates building on the index (sync, agent).
    pub fn connection(&self) -> &Connection {
        &self.conn
    }
}

/// Default location of the index: `$GEMELLO_DATA/index.db`, or the
/// platform's per-user data directory.
pub fn default_index_path() -> PathBuf {
    let base = if let Some(d) = std::env::var_os("GEMELLO_DATA") {
        PathBuf::from(d)
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("gemello")
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support/gemello")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/share"))
            .join("gemello")
    };
    base.join("index.db")
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_schema() {
        let idx = Index::open_in_memory().unwrap();
        assert_eq!(idx.schema_version().unwrap(), SCHEMA_VERSION);
        let tables: i64 = idx
            .conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 29);
    }

    #[test]
    fn migration_to_v4_fills_duplicate_groups() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.db");
        {
            // A genuine v3 index (schema up to the v4 section) with duplicates.
            let c = Connection::open(&path).unwrap();
            let v3 = &SCHEMA[..SCHEMA.find("-- v4:").unwrap()];
            c.execute_batch(v3).unwrap();
            c.execute_batch(
                "INSERT INTO nodes (id, device_id, name) VALUES (1, 'local', 'n');
                 INSERT INTO volumes (id, node_id, fs_uuid) VALUES (1, 1, 'u');
                 INSERT INTO entries (id, volume_id, parent_id, name, kind, size, mtime, inode, dev, changed_rev, full_h)
                 VALUES (1, 1, NULL, x'', 1, 0, 0, NULL, NULL, 1, NULL),
                        (2, 1, 1, x'61', 0, 10, 1, 11, 1, 1, x'aa'),
                        (3, 1, 1, x'62', 0, 10, 1, 12, 1, 1, x'aa');
                 PRAGMA user_version = 3;",
            )
            .unwrap();
        }
        let idx = Index::open(&path).unwrap();
        assert_eq!(idx.schema_version().unwrap(), SCHEMA_VERSION);
        let n: i64 = idx
            .conn
            .query_row("SELECT count(*) FROM dup_groups", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn reopening_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/index.db");
        drop(Index::open(&path).unwrap());
        let idx = Index::open(&path).unwrap();
        assert_eq!(idx.schema_version().unwrap(), SCHEMA_VERSION);
    }
}
