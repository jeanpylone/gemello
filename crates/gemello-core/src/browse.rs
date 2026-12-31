//! The file explorer: a folder's contents with, for each file, how many
//! copies of it exist anywhere in the index, and one entry's details.

use std::collections::HashMap;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};

/// Files of one folder looked at, at most (copies are counted for each).
const MAX_FILES: usize = 50_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Name,
    Size,
    Date,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    /// Files with a copy elsewhere, folders holding some.
    Duplicated,
    /// Files whose content exists nowhere else.
    Unique,
}

#[derive(Debug, Clone, Serialize)]
pub struct Crumb {
    pub entry_id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub entry_id: i64,
    pub name: String,
    pub dir: bool,
    /// A file's size, a folder's total (from the last analysis).
    pub size: u64,
    /// Nanoseconds.
    pub mtime: i64,
    /// Folders: files inside, all levels, and the size of those in double.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dup_bytes: Option<u64>,
    /// Files: copies of the content in the index, this one included; `None`
    /// when not known yet (not analysed) or for an empty file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copies: Option<u32>,
    /// Files: the other disks holding a copy (display names).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub elsewhere: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Listing {
    pub entry_id: i64,
    pub volume_id: i64,
    pub volume: String,
    pub path: String,
    pub online: bool,
    pub remote: bool,
    /// From the disk's top folder down to this one (excluded).
    pub crumbs: Vec<Crumb>,
    pub items: Vec<Item>,
    /// Items matching the filter, before `offset` and `limit`.
    pub total: usize,
    /// The folder holds more files than were looked at.
    pub truncated: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub sort: Sort,
    pub desc: bool,
    pub filter: Filter,
    pub offset: usize,
    pub limit: usize,
}

/// Counts copies by content, remembering the answers.
pub(crate) struct Copies<'a> {
    pub(crate) index: &'a Index,
    pub(crate) names: &'a HashMap<i64, String>,
}

impl Copies<'_> {
    /// Copies of a file's content and the other disks holding one.
    pub(crate) fn of(
        &self,
        volume: i64,
        size: i64,
        partial: Option<&[u8]>,
        full: Option<&[u8]>,
    ) -> Result<(Option<u32>, Vec<String>), IndexError> {
        if size == 0 {
            return Ok((None, Vec::new()));
        }
        let conn = &self.index.conn;
        if let Some(h) = full {
            let mut stmt = conn.prepare_cached(
                "SELECT volume_id, COUNT(*) FROM entries
                 WHERE full_h = ?1 AND kind = 0 GROUP BY volume_id",
            )?;
            let mut n = 0u32;
            let mut others = Vec::new();
            for r in stmt.query_map([h], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
                let (v, c) = r?;
                n += c as u32;
                if v != volume {
                    others.push(self.names.get(&v).cloned().unwrap_or_default());
                }
            }
            others.sort();
            return Ok((Some(n.max(1)), others));
        }
        // Never fully hashed: alone with its size, or with its first bytes,
        // it has no copy; otherwise the next analysis will tell.
        let same_size: i64 = conn
            .prepare_cached("SELECT COUNT(*) FROM entries WHERE size = ?1 AND kind = 0")?
            .query_row([size], |r| r.get(0))?;
        if same_size <= 1 {
            return Ok((Some(1), Vec::new()));
        }
        if let Some(p) = partial {
            let same: i64 = conn
                .prepare_cached(
                    "SELECT COUNT(*) FROM entries WHERE size = ?1 AND kind = 0 AND partial_h = ?2",
                )?
                .query_row(params![size, p], |r| r.get(0))?;
            if same <= 1 {
                return Ok((Some(1), Vec::new()));
            }
        }
        Ok((None, Vec::new()))
    }
}

fn display(name: &[u8]) -> String {
    String::from_utf8_lossy(name).into_owned()
}

pub(crate) fn volume_names(index: &Index) -> Result<HashMap<i64, String>, IndexError> {
    Ok(index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect())
}

/// The contents of folder `dir`, folders first; `None` if it is unknown.
pub fn list(index: &Index, dir: i64, o: &Options) -> Result<Option<Listing>, IndexError> {
    let conn = &index.conn;
    let Some(volume_id) = conn
        .query_row(
            "SELECT volume_id FROM entries WHERE id = ?1 AND kind = 1",
            [dir],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let names = volume_names(index)?;

    // Folders, with their totals when analysed.
    let mut dirs: Vec<Item> = conn
        .prepare_cached(
            "SELECT e.id, e.name, e.mtime, d.total_bytes - d.shared_bytes, d.file_count, d.dup_bytes
             FROM entries e LEFT JOIN dir_digests d ON d.entry_id = e.id
             WHERE e.parent_id = ?1 AND e.kind = 1",
        )?
        .query_map([dir], |r| {
            Ok(Item {
                entry_id: r.get(0)?,
                name: display(&r.get::<_, Vec<u8>>(1)?),
                dir: true,
                mtime: r.get(2)?,
                size: r.get::<_, Option<i64>>(3)?.unwrap_or(0).max(0) as u64,
                files: Some(r.get::<_, Option<i64>>(4)?.unwrap_or(0).max(0) as u64),
                dup_bytes: Some(r.get::<_, Option<i64>>(5)?.unwrap_or(0).max(0) as u64),
                copies: None,
                elsewhere: Vec::new(),
            })
        })?
        .collect::<Result<_, _>>()?;
    if o.filter == Filter::Duplicated {
        dirs.retain(|d| d.dup_bytes.unwrap_or(0) > 0);
    }

    type Hashes = (i64, Option<Vec<u8>>, Option<Vec<u8>>);
    type FileRow = (Item, i64, Option<Vec<u8>>, Option<Vec<u8>>);
    let mut files: Vec<FileRow> = conn
        .prepare_cached(
            "SELECT id, name, size, mtime, partial_h, full_h FROM entries
             WHERE parent_id = ?1 AND kind = 0 LIMIT ?2",
        )?
        .query_map(params![dir, MAX_FILES as i64 + 1], |r| {
            let size: i64 = r.get(2)?;
            Ok((
                Item {
                    entry_id: r.get(0)?,
                    name: display(&r.get::<_, Vec<u8>>(1)?),
                    dir: false,
                    size: size.max(0) as u64,
                    mtime: r.get(3)?,
                    files: None,
                    dup_bytes: None,
                    copies: None,
                    elsewhere: Vec::new(),
                },
                size,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let truncated = files.len() > MAX_FILES;
    files.truncate(MAX_FILES);

    let sort = |items: &mut Vec<Item>| {
        match o.sort {
            Sort::Name => items.sort_by(|a, b| {
                a.name
                    .to_lowercase()
                    .cmp(&b.name.to_lowercase())
                    .then_with(|| a.name.cmp(&b.name))
            }),
            Sort::Size => items.sort_by_key(|i| std::cmp::Reverse(i.size)),
            Sort::Date => items.sort_by_key(|i| std::cmp::Reverse(i.mtime)),
        }
        if o.desc {
            items.reverse();
        }
    };
    sort(&mut dirs);

    let copies = Copies {
        index,
        names: &names,
    };
    let limit = o.limit.max(1);
    let mut items: Vec<Item>;
    let total;
    if o.filter == Filter::All {
        // Copies counted for the page shown only.
        let mut plain: Vec<Item> = Vec::with_capacity(files.len());
        let mut hashes: HashMap<i64, Hashes> = HashMap::new();
        for (it, size, p, f) in files {
            hashes.insert(it.entry_id, (size, p, f));
            plain.push(it);
        }
        sort(&mut plain);
        total = dirs.len() + plain.len();
        items = dirs
            .into_iter()
            .chain(plain)
            .skip(o.offset)
            .take(limit)
            .collect();
        for it in items.iter_mut().filter(|i| !i.dir) {
            let (size, p, f) = &hashes[&it.entry_id];
            (it.copies, it.elsewhere) = copies.of(volume_id, *size, p.as_deref(), f.as_deref())?;
        }
    } else {
        let mut kept = Vec::new();
        for (mut it, size, p, f) in files {
            (it.copies, it.elsewhere) = copies.of(volume_id, size, p.as_deref(), f.as_deref())?;
            let keep = match o.filter {
                Filter::Duplicated => it.copies.is_some_and(|n| n > 1),
                Filter::Unique => it.copies == Some(1),
                Filter::All => true,
            };
            if keep {
                kept.push(it);
            }
        }
        sort(&mut kept);
        total = dirs.len() + kept.len();
        items = dirs
            .into_iter()
            .chain(kept)
            .skip(o.offset)
            .take(limit)
            .collect();
    }

    // Where it is, and the way down to it.
    let mut crumbs = Vec::new();
    let mut at = conn
        .query_row("SELECT parent_id FROM entries WHERE id = ?1", [dir], |r| {
            r.get::<_, Option<i64>>(0)
        })
        .optional()?
        .flatten();
    let mut parent = conn.prepare_cached("SELECT parent_id, name FROM entries WHERE id = ?1")?;
    while let Some(id) = at {
        let (up, name): (Option<i64>, Vec<u8>) =
            parent.query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        crumbs.push(Crumb {
            entry_id: id,
            name: display(&name),
        });
        at = up;
        if crumbs.len() > 256 {
            break;
        }
    }
    crumbs.reverse();
    let locator = VolumeLocator::new(index)?;
    let loc = locator.locate(volume_id, &PathResolver::new(index).dir(dir)?);
    Ok(Some(Listing {
        entry_id: dir,
        volume_id,
        volume: names.get(&volume_id).cloned().unwrap_or_default(),
        path: loc.path,
        online: loc.online,
        remote: loc.remote,
        crumbs,
        items,
        total,
        truncated,
    }))
}

#[derive(Debug, Clone, Serialize)]
pub struct Copy {
    pub entry_id: i64,
    pub path: String,
    pub volume: String,
    pub online: bool,
    pub remote: bool,
    pub mtime: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Details {
    pub entry_id: i64,
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub mtime: i64,
    pub path: String,
    pub volume: String,
    pub online: bool,
    pub remote: bool,
    /// Content fingerprint (BLAKE3, hex), when computed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    /// Copies of the content in the index, this one included (files).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copies: Option<u32>,
    /// The other copies, those reachable first.
    pub others: Vec<Copy>,
    /// When a scan last saw it change (seconds).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_seen: Option<i64>,
    /// Folders: files inside and the size of those in double.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dup_bytes: Option<u64>,
    /// Folders with files that have several hard links: the sum of the sizes
    /// (`size` counts them once), and what removing the folder frees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apparent: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freed: Option<u64>,
    /// What happened to it and to its contents, latest first (files).
    pub history: Vec<Event>,
    /// What a photo, song or video says of itself, once read.
    pub meta: Option<crate::media::Meta>,
}

/// Something that happened to a file or its contents.
#[derive(Debug, Clone, Serialize)]
pub struct Event {
    /// `checked`: read whole and found intact; `damaged`: its contents
    /// changed although its size and date did not; `replaced`: earlier
    /// contents of this file; `was_at`: these contents used to be there too;
    /// `deleted`: deleted on purpose through Gemello.
    pub kind: &'static str,
    pub at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// Every copy of contents `full_h` but entry `except`, reachable ones first.
pub fn copies_of(index: &Index, full_h: &[u8], except: i64) -> Result<Vec<Copy>, IndexError> {
    let names = volume_names(index)?;
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let rows: Vec<(i64, i64, i64, Vec<u8>, i64)> = index
        .conn
        .prepare_cached(
            "SELECT id, volume_id, parent_id, name, mtime FROM entries
             WHERE full_h = ?1 AND kind = 0 AND id <> ?2 LIMIT 200",
        )?
        .query_map(params![full_h, except], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (oid, ovol, opar, oname, omtime) in rows {
        let l = locator.locate(ovol, &resolver.child(opar, &oname)?);
        out.push(Copy {
            entry_id: oid,
            path: l.path,
            volume: names.get(&ovol).cloned().unwrap_or_default(),
            online: l.online,
            remote: l.remote,
            mtime: omtime,
        });
    }
    out.sort_by_key(|c| (!c.online, c.remote));
    Ok(out)
}

/// Where contents `full_h` used to be (a file removed, or replaced), with
/// the date it left; the folder is shown if it still exists.
pub(crate) fn past_places(
    index: &Index,
    full_h: &[u8],
    limit: usize,
) -> Result<Vec<(String, i64)>, IndexError> {
    let names = volume_names(index)?;
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let rows: Vec<(i64, i64, Vec<u8>, i64)> = index
        .conn
        .prepare_cached(
            "SELECT volume_id, parent_id, name, until FROM gone WHERE full_h = ?1
             ORDER BY until DESC LIMIT ?2",
        )?
        .query_map(params![full_h, limit as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (vol, parent, name, until) in rows {
        let still: bool = index
            .conn
            .prepare_cached("SELECT 1 FROM entries WHERE id = ?1 AND kind = 1 AND volume_id = ?2")?
            .exists(params![parent, vol])?;
        let path = if still {
            locator.locate(vol, &resolver.child(parent, &name)?).path
        } else {
            format!(
                "{} · {}",
                names.get(&vol).cloned().unwrap_or_default(),
                display(&name)
            )
        };
        out.push((path, until));
    }
    Ok(out)
}

/// One entry, with every other copy of its content.
pub fn details(index: &Index, id: i64) -> Result<Option<Details>, IndexError> {
    let conn = &index.conn;
    type Row = (
        i64,
        Option<i64>,
        Vec<u8>,
        i64,
        i64,
        i64,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
        i64,
    );
    let row: Option<Row> = conn
        .query_row(
            "SELECT volume_id, parent_id, name, kind, size, mtime, partial_h, full_h, changed_rev
             FROM entries WHERE id = ?1",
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
                    r.get(7)?,
                    r.get(8)?,
                ))
            },
        )
        .optional()?;
    let Some((vol, parent, name, kind, size, mtime, partial, full, rev)) = row else {
        return Ok(None);
    };
    let names = volume_names(index)?;
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let rel = match parent {
        Some(p) => resolver.child(p, &name)?,
        None => std::path::PathBuf::new(),
    };
    let loc = locator.locate(vol, &rel);
    let dir = kind == 1;
    let changed_seen = conn
        .query_row(
            "SELECT started FROM scans WHERE volume_id = ?1 AND rev = ?2",
            params![vol, rev],
            |r| r.get::<_, i64>(0),
        )
        .optional()?;
    let mut d = Details {
        entry_id: id,
        name: if parent.is_none() {
            names.get(&vol).cloned().unwrap_or_default()
        } else {
            display(&name)
        },
        dir,
        size: size.max(0) as u64,
        mtime,
        path: loc.path,
        volume: names.get(&vol).cloned().unwrap_or_default(),
        online: loc.online,
        remote: loc.remote,
        hash: full
            .as_ref()
            .map(|h| h.iter().map(|b| format!("{b:02x}")).collect()),
        copies: None,
        others: Vec::new(),
        changed_seen,
        files: None,
        dup_bytes: None,
        apparent: None,
        freed: None,
        history: Vec::new(),
        meta: None,
    };
    if dir {
        if let Some((bytes, files, dup, shared, held)) = conn
            .query_row(
                "SELECT total_bytes - shared_bytes, file_count, dup_bytes, shared_bytes, held_bytes FROM dir_digests WHERE entry_id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                    ))
                },
            )
            .optional()?
        {
            d.apparent = (shared > 0).then_some((bytes + shared).max(0) as u64);
            d.freed = (held > 0).then_some((bytes - held).max(0) as u64);
            d.size = bytes.max(0) as u64;
            d.files = Some(files.max(0) as u64);
            d.dup_bytes = Some(dup.max(0) as u64);
        }
        return Ok(Some(d));
    }
    d.meta = crate::media::of(index, id)?;
    let counter = Copies {
        index,
        names: &names,
    };
    d.copies = counter
        .of(vol, size, partial.as_deref(), full.as_deref())?
        .0;
    if let Some(h) = &full {
        d.others = copies_of(index, h, id)?;
        for (path, at) in past_places(index, h, 20)? {
            if path == d.path {
                continue;
            }
            d.history.push(Event {
                kind: "was_at",
                at,
                path: Some(path),
                size: None,
            });
        }
        if let Some(at) = conn
            .query_row("SELECT added FROM deleted WHERE full_h = ?1", [h], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
        {
            d.history.push(Event {
                kind: "deleted",
                at,
                path: None,
                size: None,
            });
        }
    }
    // Earlier contents of this very file.
    if let Some(p) = parent {
        let mut q = conn.prepare_cached(
            "SELECT size, until FROM gone WHERE volume_id = ?1 AND parent_id = ?2 AND name = ?3
               AND full_h IS NOT ?4
             ORDER BY until DESC LIMIT 20",
        )?;
        let rows = q.query_map(params![vol, p, name, full], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (sz, at) = row?;
            d.history.push(Event {
                kind: "replaced",
                at,
                path: None,
                size: Some(sz.max(0) as u64),
            });
        }
    }
    let (checked, damaged): (Option<i64>, Option<i64>) = conn.query_row(
        "SELECT e.checked, (SELECT i.seen FROM integrity i WHERE i.entry_id = e.id AND i.expected = e.full_h)
         FROM entries e WHERE e.id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if let Some(at) = damaged {
        d.history.push(Event {
            kind: "damaged",
            at,
            path: None,
            size: None,
        });
    } else if let (Some(at), Some(_)) = (checked, &full) {
        d.history.push(Event {
            kind: "checked",
            at,
            path: None,
            size: None,
        });
    }
    d.history.sort_by_key(|e| std::cmp::Reverse(e.at));
    Ok(Some(d))
}
