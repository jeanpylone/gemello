//! Contents the user deleted on purpose (every copy of them, see
//! [`crate::cart::Addition::Purge`]): remembered by their digest, so that a
//! copy found later (an old backup, a disk plugged in again) is pointed out.
//! The hashing funnel hashes every file of a remembered size, even alone.

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::util::{hex, now_secs};

/// Remembers a content deleted by `plan_id`.
pub(crate) fn remember(
    index: &Index,
    full_h: &[u8],
    size: u64,
    name: &str,
    plan_id: i64,
) -> Result<(), IndexError> {
    index.conn.execute(
        "INSERT INTO deleted (full_h, size, name, plan_id, added) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (full_h) DO UPDATE SET plan_id = excluded.plan_id, added = excluded.added",
        params![full_h, size as i64, name, plan_id, now_secs()],
    )?;
    Ok(())
}

/// A plan was undone: what it deleted is back.
pub(crate) fn undone(index: &Index, plan_id: i64) -> Result<(), IndexError> {
    index
        .conn
        .execute("DELETE FROM deleted WHERE plan_id = ?1", [plan_id])?;
    Ok(())
}

/// Forgets a deleted content (it is no longer pointed out).
pub fn forget(index: &Index, hash: &str) -> Result<(), IndexError> {
    if let Some(h) = crate::util::from_hex(hash) {
        index
            .conn
            .execute("DELETE FROM deleted WHERE full_h = ?1", [h])?;
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Back {
    pub entry_id: i64,
    pub path: String,
    pub online: bool,
    pub remote: bool,
    pub size: u64,
    pub hash: String,
    /// When its content was deleted (seconds).
    pub deleted: i64,
}

#[derive(Debug, Serialize)]
pub struct Remembered {
    pub hash: String,
    pub size: u64,
    pub name: String,
    pub added: i64,
    /// Copies indexed now.
    pub copies: u64,
}

#[derive(Debug, Serialize)]
pub struct DeletedView {
    /// Copies of deleted contents found again.
    pub back: Vec<Back>,
    pub back_bytes: u64,
    pub remembered: Vec<Remembered>,
    pub total: u64,
}

pub fn view(index: &Index, limit: usize) -> Result<DeletedView, IndexError> {
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    type Row = (i64, i64, i64, Vec<u8>, i64, Vec<u8>, i64);
    let rows: Vec<Row> = index
        .conn
        .prepare(
            "SELECT e.id, e.volume_id, e.parent_id, e.name, e.size, d.full_h, d.added
             FROM deleted d JOIN entries e ON e.full_h = d.full_h AND e.kind = 0
             ORDER BY e.size DESC, e.id LIMIT ?1",
        )?
        .query_map([limit as i64], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut back = Vec::new();
    for (id, vol, parent, name, size, h, added) in rows {
        let loc = locator.locate(vol, &resolver.child(parent, &name)?);
        back.push(Back {
            entry_id: id,
            path: loc.path,
            online: loc.online,
            remote: loc.remote,
            size: size.max(0) as u64,
            hash: hex(&h),
            deleted: added,
        });
    }
    let back_bytes: i64 = index.conn.query_row(
        "SELECT coalesce(sum(e.size), 0) FROM deleted d
         JOIN entries e ON e.full_h = d.full_h AND e.kind = 0",
        [],
        |r| r.get(0),
    )?;
    let remembered = index
        .conn
        .prepare(
            "SELECT d.full_h, d.size, d.name, d.added,
                    (SELECT count(*) FROM entries e WHERE e.full_h = d.full_h AND e.kind = 0)
             FROM deleted d ORDER BY d.added DESC LIMIT ?1",
        )?
        .query_map([limit as i64], |r| {
            Ok(Remembered {
                hash: hex(&r.get::<_, Vec<u8>>(0)?),
                size: r.get::<_, i64>(1)?.max(0) as u64,
                name: r.get(2)?,
                added: r.get(3)?,
                copies: r.get::<_, i64>(4)?.max(0) as u64,
            })
        })?
        .collect::<Result<_, _>>()?;
    let total: i64 = index
        .conn
        .query_row("SELECT count(*) FROM deleted", [], |r| r.get(0))?;
    Ok(DeletedView {
        back,
        back_bytes: back_bytes.max(0) as u64,
        remembered,
        total: total as u64,
    })
}

/// How many copies of deleted contents are indexed again.
pub fn back_count(index: &Index) -> Result<u64, IndexError> {
    let n: Option<i64> = index
        .conn
        .query_row(
            "SELECT count(*) FROM deleted d JOIN entries e ON e.full_h = d.full_h AND e.kind = 0",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(n.unwrap_or(0).max(0) as u64)
}
