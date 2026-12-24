//! User settings, stored as JSON values in the index.
//!
//! Every setting has a scope; only `global` exists for now (machine, disk
//! and folder scopes come with the per-folder rules).

use rusqlite::{OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};

use crate::index::{Index, IndexError};
use crate::plan::Rules;

pub const GLOBAL: &str = "global";

/// Days a plan's quarantine is kept before being purged automatically.
pub const QUARANTINE_DAYS: &str = "quarantine_days";
pub const DEFAULT_QUARANTINE_DAYS: u32 = 30;
/// How to choose the copy to keep ([`Rules`]).
pub const KEEP_RULES: &str = "keep_rules";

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

/// 0 keeps quarantines until they are purged by hand.
pub fn quarantine_days(index: &Index) -> Result<u32, IndexError> {
    Ok(get(index, QUARANTINE_DAYS)?.unwrap_or(DEFAULT_QUARANTINE_DAYS))
}

pub fn keep_rules(index: &Index) -> Result<Rules, IndexError> {
    Ok(match get(index, KEEP_RULES)? {
        Some(r) => r,
        // The serde defaults (copy names avoided), not `Rules::default()`.
        None => serde_json::from_str("{}").unwrap_or_default(),
    })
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
}
