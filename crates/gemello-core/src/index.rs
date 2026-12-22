//! Persistent SQLite index (see SPEC §5).

use std::path::Path;

use rusqlite::Connection;

/// Current schema version, stored in `PRAGMA user_version`.
pub const SCHEMA_VERSION: i32 = 1;

const SCHEMA: &str = include_str!("schema.sql");

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("index schema version {found} is newer than supported version {SCHEMA_VERSION}")]
    TooNew { found: i32 },
}

/// Handle on a Gemello index database.
pub struct Index {
    conn: Connection,
}

impl Index {
    /// Opens (or creates) the index at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, IndexError> {
        Self::init(Connection::open(path)?)
    }

    /// Opens a throw-away in-memory index (tests, dry runs).
    pub fn open_in_memory() -> Result<Self, IndexError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, IndexError> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;

        let found: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        match found {
            0 => {
                conn.execute_batch(SCHEMA)?;
                conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            v if v > SCHEMA_VERSION => return Err(IndexError::TooNew { found: v }),
            _ => {} // future migrations go here
        }
        Ok(Self { conn })
    }

    pub fn schema_version(&self) -> Result<i32, IndexError> {
        Ok(self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?)
    }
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
        assert_eq!(tables, 7);
    }

    #[test]
    fn reopening_is_idempotent() {
        let dir = std::env::temp_dir().join(format!("gemello-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("index.db");
        drop(Index::open(&path).unwrap());
        let idx = Index::open(&path).unwrap();
        assert_eq!(idx.schema_version().unwrap(), SCHEMA_VERSION);
        drop(idx);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
