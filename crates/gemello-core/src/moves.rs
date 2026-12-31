//! Files and folders that change place while being scanned.
//!
//! A scan sees a move as something gone here and something new there, in
//! either order, sometimes in two scans (the folders a watcher reported).
//! What was known of it (fingerprints, picture data, a folder's role and
//! tags) is kept a few minutes in memory and given to the newcomer that has
//! the same inode, size and date: nothing is read again.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};

use crate::index::Kind;

/// How long something gone may come back elsewhere.
const KEEP: Duration = Duration::from_secs(600);
/// Items remembered at most, on each side.
const MAX: usize = 100_000;
/// The same for a whole disk that changes names, once.
const MAX_DISK: usize = 2_000_000;

/// What tells a file is the same one: inode numbers are used again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Same {
    pub volume: i64,
    pub inode: i64,
    pub kind: i64,
    pub size: i64,
    pub mtime: i64,
}

#[derive(Debug, Default)]
struct Known {
    partial: Option<Vec<u8>>,
    full: Option<Vec<u8>>,
    checked: Option<i64>,
    /// Columns of `phashes`, then of `meta`, after `entry_id`.
    picture: Option<Vec<Value>>,
    meta: Option<Vec<Value>>,
    /// Folders: `(role, peer, added)` and `(tag, added)`.
    role: Option<(String, Option<i64>, i64)>,
    tags: Vec<(i64, i64)>,
}

impl Known {
    fn is_empty(&self) -> bool {
        self.partial.is_none() && self.full.is_none() && self.role.is_none() && self.tags.is_empty()
    }
}

#[derive(Debug, Default)]
struct Inner {
    gone: HashMap<Same, (Instant, Known)>,
    new: HashMap<Same, (Instant, i64)>,
}

/// Shared by scans that follow each other.
#[derive(Debug, Default)]
pub struct Moves(Mutex<Inner>);

impl Moves {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Forgets what is too old to matter.
    pub(crate) fn expire(&self) {
        let mut m = self.inner();
        m.gone.retain(|_, (t, _)| t.elapsed() < KEEP);
        m.new.retain(|_, (t, _)| t.elapsed() < KEEP);
        if m.gone.is_empty() {
            m.gone.shrink_to_fit();
        }
        if m.new.is_empty() {
            m.new.shrink_to_fit();
        }
    }

    /// Entry `id` is new to the index: is it something that just left?
    pub(crate) fn came(&self, conn: &Connection, s: Same, id: i64) -> rusqlite::Result<()> {
        if s.mtime == 0 {
            return Ok(());
        }
        let mut m = self.inner();
        if let Some((_, known)) = m.gone.get(&s) {
            return give(conn, &s, id, known);
        }
        if m.new.len() < MAX {
            m.new.insert(s, (Instant::now(), id));
        }
        Ok(())
    }

    /// Entry `id` and all it holds are about to leave the index.
    pub(crate) fn leaves(&self, conn: &Connection, id: i64) -> rusqlite::Result<()> {
        self.remember(conn, id, None, MAX)
    }

    /// The same; it will come back as volume `to`.
    pub(crate) fn hand_over(&self, conn: &Connection, id: i64, to: i64) -> rusqlite::Result<()> {
        self.remember(conn, id, Some(to), MAX_DISK)
    }

    fn remember(
        &self,
        conn: &Connection,
        id: i64,
        to: Option<i64>,
        max: usize,
    ) -> rusqlite::Result<()> {
        type Row = (i64, Same, Option<Vec<u8>>, Option<Vec<u8>>, Option<i64>);
        let mut m = self.inner();
        let room = max.saturating_sub(m.gone.len());
        if room == 0 {
            return Ok(());
        }
        let rows: Vec<Row> = conn
            .prepare_cached(
                "WITH RECURSIVE sub(id) AS (
                   SELECT ?1 UNION ALL SELECT e.id FROM entries e JOIN sub ON e.parent_id = sub.id)
                 SELECT e.id, e.volume_id, e.inode, e.kind, e.size, e.mtime, e.partial_h, e.full_h, e.checked
                 FROM sub JOIN entries e ON e.id = sub.id
                 WHERE e.inode IS NOT NULL AND e.mtime != 0
                   AND (e.partial_h IS NOT NULL OR e.full_h IS NOT NULL
                        OR (e.kind = 1 AND (e.id IN (SELECT entry_id FROM roles)
                                            OR e.id IN (SELECT entry_id FROM dir_tags))))
                 LIMIT ?2",
            )?
            .query_map(params![id, room as i64], |r| {
                Ok((
                    r.get(0)?,
                    Same {
                        volume: to.map_or_else(|| r.get(1), Ok)?,
                        inode: r.get(2)?,
                        kind: r.get(3)?,
                        size: r.get(4)?,
                        mtime: r.get(5)?,
                    },
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        for (id, s, partial, full, checked) in rows {
            let mut known = Known {
                partial,
                full,
                checked,
                ..Known::default()
            };
            if s.kind == Kind::Dir as i64 {
                known.role = conn
                    .prepare_cached("SELECT role, peer, added FROM roles WHERE entry_id = ?1")?
                    .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .optional()?;
                known.tags = conn
                    .prepare_cached("SELECT tag_id, added FROM dir_tags WHERE entry_id = ?1")?
                    .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<_, _>>()?;
            } else {
                known.picture = columns(
                    conn,
                    "SELECT size, mtime, phash, width, height FROM phashes
                     WHERE entry_id = ?1 AND phash IS NOT NULL",
                    id,
                )?;
                known.meta = columns(
                    conn,
                    "SELECT mtime, kind, taken, camera, width, height, duration, artist, album,
                            title, year, track, lat, lon, sign
                     FROM meta WHERE entry_id = ?1 AND kind > 0",
                    id,
                )?;
            }
            if known.is_empty() {
                continue;
            }
            if let Some((_, new)) = m.new.get(&s) {
                give(conn, &s, *new, &known)?;
            }
            m.gone.insert(s, (Instant::now(), known));
        }
        Ok(())
    }
}

fn columns(conn: &Connection, sql: &str, id: i64) -> rusqlite::Result<Option<Vec<Value>>> {
    conn.prepare_cached(sql)?
        .query_row([id], |r| {
            (0..r.as_ref().column_count()).map(|i| r.get(i)).collect()
        })
        .optional()
}

/// Entry `id` takes over what was known, if it still is that file.
fn give(conn: &Connection, s: &Same, id: i64, k: &Known) -> rusqlite::Result<()> {
    let there: bool = conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM entries WHERE id = ?1 AND volume_id = ?2 AND inode = ?3
               AND kind = ?4 AND size = ?5 AND mtime = ?6 AND full_h IS NULL)",
        )?
        .query_row(
            params![id, s.volume, s.inode, s.kind, s.size, s.mtime],
            |r| r.get(0),
        )?;
    if !there {
        return Ok(());
    }
    if k.partial.is_some() || k.full.is_some() {
        conn.prepare_cached(
            "UPDATE entries SET partial_h = ?2, full_h = ?3, checked = ?4 WHERE id = ?1",
        )?
        .execute(params![id, k.partial, k.full, k.checked])?;
    }
    let with_id = |row: &[Value]| {
        params_from_iter(
            std::iter::once(Value::Integer(id))
                .chain(row.iter().cloned())
                .collect::<Vec<_>>(),
        )
    };
    if let Some(p) = &k.picture {
        conn.prepare_cached(
            "INSERT OR IGNORE INTO phashes (entry_id, size, mtime, phash, width, height)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?
        .execute(with_id(p))?;
    }
    if let Some(m) = &k.meta {
        conn.prepare_cached(
            "INSERT OR IGNORE INTO meta (entry_id, mtime, kind, taken, camera, width, height,
               duration, artist, album, title, year, track, lat, lon, sign)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        )?
        .execute(with_id(m))?;
    }
    if let Some((role, peer, added)) = &k.role {
        conn.prepare_cached(
            "INSERT OR IGNORE INTO roles (entry_id, role, peer, added)
             VALUES (?1, ?2, (SELECT id FROM entries WHERE id = ?3), ?4)",
        )?
        .execute(params![id, role, peer, added])?;
    }
    for (tag, added) in &k.tags {
        conn.prepare_cached(
            "INSERT OR IGNORE INTO dir_tags (entry_id, tag_id, added)
             SELECT ?1, id, ?3 FROM tags WHERE id = ?2",
        )?
        .execute(params![id, tag, added])?;
    }
    Ok(())
}
