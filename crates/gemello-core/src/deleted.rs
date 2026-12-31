//! Contents the user deleted on purpose (every copy of them, see
//! [`crate::cart::Addition::Purge`]): remembered by their digest, so that a
//! copy found later (an old backup, a disk plugged in again) is pointed out.
//! The hashing funnel hashes every file of a remembered size, even alone.
//!
//! `CROSS JOIN` below: from the few remembered contents to their copies
//! (SQLite would read every fingerprint of the index instead).

use std::collections::HashMap;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::big::{BigCopy, BigFile, cart_entries, file_kind};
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
    /// Deleted contents found again, with their copies.
    pub back: Vec<BigFile>,
    /// Space these copies take.
    pub back_bytes: u64,
    pub remembered: Vec<Remembered>,
    pub total: u64,
}

pub fn view(index: &Index, limit: usize) -> Result<DeletedView, IndexError> {
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let names: HashMap<i64, String> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect();
    let in_cart = cart_entries(index)?;
    type Row = (i64, i64, i64, Vec<u8>, i64, i64, Vec<u8>, i64);
    let rows: Vec<Row> = index
        .conn
        .prepare(
            "SELECT e.id, e.volume_id, e.parent_id, e.name, e.size, e.mtime, d.full_h, d.added
             FROM deleted d CROSS JOIN entries e ON e.full_h = d.full_h AND e.kind = 0
             ORDER BY e.size DESC, d.full_h, e.id LIMIT ?1",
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
                r.get(7)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut back: Vec<BigFile> = Vec::new();
    for (id, vol, parent, name, size, mtime, h, added) in rows {
        let loc = locator.locate(vol, &resolver.child(parent, &name)?);
        let copy = BigCopy {
            entry_id: id,
            system: crate::alerts::is_system_path(&loc.path),
            path: loc.path,
            volume: names.get(&vol).cloned().unwrap_or_default(),
            online: loc.online,
            remote: loc.remote,
        };
        let (hash, cart) = (hex(&h), in_cart.get(&id).copied());
        // Copies of one content come together.
        match back.last_mut() {
            Some(g) if g.hash.as_deref() == Some(&hash) => {
                g.mtime = g.mtime.max(mtime);
                g.cart_grp = g.cart_grp.or(cart);
                g.system &= copy.system;
                g.copies.push(copy);
            }
            _ => {
                let name = String::from_utf8_lossy(&name).into_owned();
                back.push(BigFile {
                    key: format!("deleted:{hash}"),
                    kind: file_kind(&name),
                    name,
                    size: size.max(0) as u64,
                    mtime,
                    system: copy.system,
                    copies: vec![copy],
                    cart_grp: cart,
                    files: None,
                    elsewhere: None,
                    deleted: Some(added),
                    hash: Some(hash),
                });
            }
        }
    }
    let back_bytes: i64 = index.conn.query_row(
        "SELECT coalesce(sum(e.size), 0) FROM deleted d
         CROSS JOIN entries e ON e.full_h = d.full_h AND e.kind = 0",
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
            "SELECT count(*) FROM deleted d CROSS JOIN entries e ON e.full_h = d.full_h AND e.kind = 0",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(n.unwrap_or(0).max(0) as u64)
}
