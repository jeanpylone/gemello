//! The space used, day after day: one line per disk and per day, the last
//! known that day.

use std::collections::HashMap;

use rusqlite::params;
use serde::Serialize;

use crate::index::{Index, IndexError};
use crate::util::{local_time, now_secs};
use crate::volume;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Point {
    /// Days since 1970.
    pub day: i64,
    pub files: u64,
    /// Of the indexed files.
    pub bytes: u64,
    pub dup_bytes: u64,
    /// Of the whole disk, when it could be reached.
    pub used: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct History {
    pub volume_id: i64,
    /// Oldest first.
    pub points: Vec<Point>,
}

pub fn today() -> i64 {
    local_time(now_secs()).div_euclid(86_400)
}

/// Notes what every disk holds now; replaces what was noted earlier on `day`.
pub fn record(index: &Index, day: i64) -> Result<(), IndexError> {
    let mounted: HashMap<String, (u64, u64)> = volume::disks()
        .into_iter()
        .filter_map(|d| {
            let total = d.total_bytes?;
            Some((d.fs_uuid, (total.saturating_sub(d.free_bytes?), total)))
        })
        .collect();
    let volumes = index.volumes()?;
    let tx = index.conn.unchecked_transaction()?;
    // Not analysed yet: nothing to say of it.
    for v in volumes.iter().filter(|v| v.files > 0) {
        let disk = mounted.get(&v.fs_uuid).filter(|_| !v.remote);
        tx.execute(
            "INSERT INTO usage (day, volume_id, files, bytes, dup_bytes, used, total)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (volume_id, day) DO UPDATE SET files = excluded.files,
               bytes = excluded.bytes, dup_bytes = excluded.dup_bytes,
               used = coalesce(excluded.used, used), total = coalesce(excluded.total, total)",
            params![
                day,
                v.id,
                v.files as i64,
                v.bytes as i64,
                v.dup_bytes as i64,
                disk.map(|d| d.0 as i64),
                disk.map(|d| d.1 as i64),
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// What changed on the disks since a week ago.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Week {
    /// The day compared with (days since 1970).
    pub since: i64,
    pub files: i64,
    pub bytes: i64,
    pub dup_bytes: i64,
    /// Taken away by Gemello meanwhile.
    pub freed: u64,
}

/// `None`: nothing was noted a week before `today`. Disks indexed since then
/// are left out: they are not growth.
pub fn week(index: &Index, today: i64) -> Result<Option<Week>, IndexError> {
    let mut w = Week::default();
    let mut found = false;
    for h in history(index)? {
        let before = h.points.iter().rev().find(|p| p.day <= today - 7);
        let (Some(a), Some(b)) = (before, h.points.last()) else {
            continue;
        };
        found = true;
        w.files += b.files as i64 - a.files as i64;
        w.bytes += b.bytes as i64 - a.bytes as i64;
        w.dup_bytes += b.dup_bytes as i64 - a.dup_bytes as i64;
    }
    if !found {
        return Ok(None);
    }
    w.since = today - 7;
    w.freed = index.conn.query_row(
        "SELECT coalesce(sum(i.bytes), 0) FROM plan_items i JOIN plans p ON p.id = i.plan_id
         WHERE p.executed >= ?1 AND i.status IN ('done', 'purged') AND i.op != 'keep'",
        [now_secs() - 7 * 86_400],
        |r| r.get::<_, i64>(0),
    )? as u64;
    Ok(Some(w))
}

/// Every disk's history.
pub fn history(index: &Index) -> Result<Vec<History>, IndexError> {
    let mut stmt = index.conn.prepare(
        "SELECT volume_id, day, files, bytes, dup_bytes, used FROM usage ORDER BY volume_id, day",
    )?;
    let mut rows = stmt.query([])?;
    let mut out: Vec<History> = Vec::new();
    while let Some(r) = rows.next()? {
        let volume_id = r.get(0)?;
        let p = Point {
            day: r.get(1)?,
            files: r.get::<_, i64>(2)? as u64,
            bytes: r.get::<_, i64>(3)? as u64,
            dup_bytes: r.get::<_, i64>(4)? as u64,
            used: r.get::<_, Option<i64>>(5)?.map(|b| b as u64),
        };
        match out.last_mut() {
            Some(h) if h.volume_id == volume_id => h.points.push(p),
            _ => out.push(History {
                volume_id,
                points: vec![p],
            }),
        }
    }
    Ok(out)
}
