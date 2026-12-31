//! Tags: on a file's content (every copy of it, wherever it is, by its
//! BLAKE3 digest) or on a folder (everything below it).
//!
//! Two tags are built in:
//!
//! | tag       | on a content                                   | on a folder                          |
//! |-----------|------------------------------------------------|--------------------------------------|
//! | protected | never lost: one copy at least always stays     | nothing below it is ever removed     |
//! | keep      | wanted: not proposed among the large files     | the same, for everything below it    |
//!
//! The others are the user's own (a name and a colour), to find files again.

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::dupes::RemoteHasher;
use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::plan::within;
use crate::util::now_secs;

pub const PROTECTED: &str = "protected";
pub const KEEP: &str = "keep";

#[derive(Debug, thiserror::Error)]
pub enum TagError {
    #[error(transparent)]
    Index(#[from] IndexError),
    #[error("{0}")]
    Invalid(String),
}

impl From<rusqlite::Error> for TagError {
    fn from(e: rusqlite::Error) -> Self {
        TagError::Index(e.into())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Tag {
    pub id: i64,
    /// The user's name; for built-in tags, their key (the pages translate it).
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub builtin: Option<String>,
    /// Contents (files, every copy counted once) and folders tagged.
    pub contents: u64,
    pub folders: u64,
}

pub fn list(index: &Index) -> Result<Vec<Tag>, IndexError> {
    let mut stmt = index.conn.prepare(
        "SELECT t.id, t.name, t.color, t.builtin,
                (SELECT count(*) FROM content_tags c WHERE c.tag_id = t.id),
                (SELECT count(*) FROM dir_tags d WHERE d.tag_id = t.id)
         FROM tags t ORDER BY t.builtin IS NULL, t.builtin = 'keep', lower(t.name)",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Tag {
            id: r.get(0)?,
            name: r.get(1)?,
            color: r.get(2)?,
            builtin: r.get(3)?,
            contents: r.get::<_, i64>(4)? as u64,
            folders: r.get::<_, i64>(5)? as u64,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(crate) fn clean_name(name: &str) -> Result<String, TagError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(TagError::Invalid(
            "a tag needs a name (60 characters at most)".into(),
        ));
    }
    Ok(name.to_string())
}

pub(crate) fn clean_color(color: Option<&str>) -> Result<Option<String>, TagError> {
    match color {
        None | Some("") => Ok(None),
        Some(c)
            if c.len() == 7
                && c.starts_with('#')
                && c[1..].chars().all(|x| x.is_ascii_hexdigit()) =>
        {
            Ok(Some(c.to_lowercase()))
        }
        Some(_) => Err(TagError::Invalid("colours are written #rrggbb".into())),
    }
}

pub fn create(index: &Index, name: &str, color: Option<&str>) -> Result<i64, TagError> {
    let name = clean_name(name)?;
    let color = clean_color(color)?;
    let taken: bool = index.conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM tags WHERE lower(name) = lower(?1))",
        [&name],
        |r| r.get(0),
    )?;
    if taken {
        return Err(TagError::Invalid(format!("a tag is already named {name}")));
    }
    index.conn.execute(
        "INSERT INTO tags (name, color) VALUES (?1, ?2)",
        params![name, color],
    )?;
    Ok(index.conn.last_insert_rowid())
}

fn builtin_of(index: &Index, id: i64) -> Result<Option<Option<String>>, TagError> {
    Ok(index
        .conn
        .query_row("SELECT builtin FROM tags WHERE id = ?1", [id], |r| r.get(0))
        .optional()?)
}

/// Renames or recolours a tag (built-in tags keep their name).
pub fn update(index: &Index, id: i64, name: &str, color: Option<&str>) -> Result<(), TagError> {
    let Some(builtin) = builtin_of(index, id)? else {
        return Err(TagError::Invalid("no such tag".into()));
    };
    let color = clean_color(color)?;
    if builtin.is_some() {
        index.conn.execute(
            "UPDATE tags SET color = ?2 WHERE id = ?1",
            params![id, color],
        )?;
        return Ok(());
    }
    let name = clean_name(name)?;
    let taken: bool = index.conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM tags WHERE lower(name) = lower(?1) AND id <> ?2)",
        params![name, id],
        |r| r.get(0),
    )?;
    if taken {
        return Err(TagError::Invalid(format!("a tag is already named {name}")));
    }
    index.conn.execute(
        "UPDATE tags SET name = ?2, color = ?3 WHERE id = ?1",
        params![id, name, color],
    )?;
    Ok(())
}

/// Deletes one of the user's tags (and takes it off everything).
pub fn delete(index: &Index, id: i64) -> Result<(), TagError> {
    match builtin_of(index, id)? {
        None => Err(TagError::Invalid("no such tag".into())),
        Some(Some(_)) => Err(TagError::Invalid("built-in tags cannot be deleted".into())),
        Some(None) => {
            index.conn.execute("DELETE FROM tags WHERE id = ?1", [id])?;
            Ok(())
        }
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Applied {
    /// Files (contents) and folders changed.
    pub files: u64,
    pub folders: u64,
    /// Files whose content could not be read (no digest yet, out of reach).
    pub unreadable: u64,
}

/// Puts `tag` on (or takes it off) `entries`: folders directly, files by
/// their content. A file never hashed (its size is unique) is hashed now,
/// here or by its agent.
pub fn apply(
    index: &Index,
    entries: &[i64],
    tag: i64,
    on: bool,
    remote: Option<&dyn RemoteHasher>,
) -> Result<Applied, TagError> {
    let Some(builtin) = builtin_of(index, tag)? else {
        return Err(TagError::Invalid("no such tag".into()));
    };
    let mut out = Applied::default();
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    for &id in entries {
        type Row = (
            i64,
            i64,
            Option<i64>,
            Vec<u8>,
            i64,
            Option<Vec<u8>>,
            Option<i64>,
        );
        let row: Option<Row> = index
            .conn
            .query_row(
                "SELECT kind, volume_id, parent_id, name, size, full_h, remote_id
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
                    ))
                },
            )
            .optional()?;
        let Some((kind, volume, parent, name, size, full_h, remote_id)) = row else {
            continue;
        };
        match kind {
            1 => {
                if on {
                    index.conn.execute(
                        "INSERT OR IGNORE INTO dir_tags (entry_id, tag_id, added) VALUES (?1, ?2, ?3)",
                        params![id, tag, now_secs()],
                    )?;
                } else {
                    index.conn.execute(
                        "DELETE FROM dir_tags WHERE entry_id = ?1 AND tag_id = ?2",
                        params![id, tag],
                    )?;
                }
                out.folders += 1;
            }
            0 => {
                let digest = match full_h {
                    Some(h) => Some(h),
                    None if !on => None,
                    None => {
                        let fresh = match (parent, remote_id) {
                            (Some(parent), None) => {
                                let rel = resolver.child(parent, &name)?;
                                locator
                                    .resolve(volume, &rel)
                                    .and_then(|p| crate::hash::full(&p).ok())
                            }
                            (_, Some(rid)) => remote
                                .and_then(|r| r.hash(volume, &[rid], true).ok())
                                .and_then(|mut d| d.pop())
                                .and_then(|d| d.full),
                            _ => None,
                        };
                        if let Some(h) = fresh {
                            index.conn.execute(
                                "UPDATE entries SET full_h = ?2 WHERE id = ?1 AND full_h IS NULL",
                                params![id, h.as_slice()],
                            )?;
                        }
                        fresh.map(|h| h.to_vec())
                    }
                };
                let Some(h) = digest else {
                    if on {
                        out.unreadable += 1;
                    }
                    continue;
                };
                if on {
                    index.conn.execute(
                        "INSERT OR IGNORE INTO content_tags (full_h, tag_id, size, added)
                         VALUES (?1, ?2, ?3, ?4)",
                        params![h, tag, size, now_secs()],
                    )?;
                } else {
                    index.conn.execute(
                        "DELETE FROM content_tags WHERE full_h = ?1 AND tag_id = ?2",
                        params![h, tag],
                    )?;
                }
                out.files += 1;
            }
            _ => {}
        }
    }
    if builtin.is_some() {
        // Plans and figures depend on what is protected or wanted.
        index.rules_changed()?;
    }
    Ok(out)
}

/// A tag as it applies to an entry.
#[derive(Debug, Clone, Serialize)]
pub struct On {
    pub tag: i64,
    /// From a folder above (not the entry's own).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub inherited: bool,
}

/// The tags of `entries`: their own (a file's content, a folder's) and those
/// of the folders above them.
pub fn of(index: &Index, entries: &[i64]) -> Result<HashMap<i64, Vec<On>>, IndexError> {
    let mut dir_tags: HashMap<i64, Vec<i64>> = HashMap::new();
    {
        let mut stmt = index
            .conn
            .prepare("SELECT entry_id, tag_id FROM dir_tags")?;
        for r in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            let (e, t) = r?;
            dir_tags.entry(e).or_default().push(t);
        }
    }
    let mut parents: HashMap<i64, Option<i64>> = HashMap::new();
    let mut content = index.conn.prepare(
        "SELECT c.tag_id FROM entries e JOIN content_tags c ON c.full_h = e.full_h
         WHERE e.id = ?1",
    )?;
    let mut parent_of = index
        .conn
        .prepare("SELECT parent_id FROM entries WHERE id = ?1")?;
    let mut out = HashMap::new();
    for &id in entries {
        let mut tags: Vec<On> = content
            .query_map([id], |r| r.get::<_, i64>(0))?
            .map(|t| {
                t.map(|tag| On {
                    tag,
                    inherited: false,
                })
            })
            .collect::<Result<_, _>>()?;
        for t in dir_tags.get(&id).into_iter().flatten() {
            tags.push(On {
                tag: *t,
                inherited: false,
            });
        }
        // Up the folders (few have tags: stop early when none do).
        if !dir_tags.is_empty() {
            let mut cur = id;
            for _ in 0..256 {
                let p = match parents.get(&cur) {
                    Some(p) => *p,
                    None => {
                        let p: Option<i64> = parent_of
                            .query_row([cur], |r| r.get(0))
                            .optional()?
                            .flatten();
                        parents.insert(cur, p);
                        p
                    }
                };
                let Some(p) = p else { break };
                for t in dir_tags.get(&p).into_iter().flatten() {
                    if !tags.iter().any(|o| o.tag == *t) {
                        tags.push(On {
                            tag: *t,
                            inherited: true,
                        });
                    }
                }
                cur = p;
            }
        }
        if !tags.is_empty() {
            out.insert(id, tags);
        }
    }
    Ok(out)
}

/// Every folder's own tags: (folder, tag).
pub fn folder_tags(index: &Index) -> Result<Vec<(i64, i64)>, IndexError> {
    Ok(index
        .conn
        .prepare("SELECT entry_id, tag_id FROM dir_tags")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

/// What a tag is on, for its page.
#[derive(Debug, Serialize)]
pub struct Tagged {
    pub folders: Vec<TaggedFolder>,
    pub files: Vec<TaggedFile>,
    /// More contents than listed.
    pub more: u64,
}

#[derive(Debug, Serialize)]
pub struct TaggedFolder {
    pub entry_id: i64,
    pub path: String,
    pub online: bool,
}

#[derive(Debug, Serialize)]
pub struct TaggedFile {
    /// One of its copies (none: no copy is indexed any more).
    pub entry_id: Option<i64>,
    pub path: Option<String>,
    pub size: u64,
    pub copies: u64,
    pub hash: String,
}

pub fn tagged(index: &Index, tag: i64, limit: usize) -> Result<Tagged, IndexError> {
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut folders = Vec::new();
    let rows: Vec<(i64, i64)> = index
        .conn
        .prepare(
            "SELECT d.entry_id, e.volume_id FROM dir_tags d JOIN entries e ON e.id = d.entry_id
             WHERE d.tag_id = ?1 ORDER BY d.added DESC",
        )?
        .query_map([tag], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, vol) in rows {
        let loc = locator.locate(vol, &resolver.dir(id)?);
        folders.push(TaggedFolder {
            entry_id: id,
            path: loc.path,
            online: loc.online || loc.remote,
        });
    }
    let total: i64 = index.conn.query_row(
        "SELECT count(*) FROM content_tags WHERE tag_id = ?1",
        [tag],
        |r| r.get(0),
    )?;
    let rows: Vec<(Vec<u8>, i64)> = index
        .conn
        .prepare(
            "SELECT full_h, size FROM content_tags WHERE tag_id = ?1
             ORDER BY size DESC LIMIT ?2",
        )?
        .query_map(params![tag, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut copy = index.conn.prepare(
        "SELECT id, volume_id, parent_id, name, (SELECT count(*) FROM entries x
                 WHERE x.full_h = ?1 AND x.kind = 0)
         FROM entries WHERE full_h = ?1 AND kind = 0 LIMIT 1",
    )?;
    let mut files = Vec::new();
    for (h, size) in rows {
        let found: Option<(i64, i64, i64, Vec<u8>, i64)> = copy
            .query_row([&h], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .optional()?;
        let (entry_id, path, copies) = match found {
            Some((id, vol, parent, name, n)) => {
                let loc = locator.locate(vol, &resolver.child(parent, &name)?);
                (Some(id), Some(loc.path), n as u64)
            }
            None => (None, None, 0),
        };
        files.push(TaggedFile {
            entry_id,
            path,
            size: size.max(0) as u64,
            copies,
            hash: crate::util::hex(&h),
        });
    }
    Ok(Tagged {
        folders,
        more: (total as u64).saturating_sub(files.len() as u64),
        files,
    })
}

/// Takes a tag off a content no copy of which is indexed any more.
pub fn untag_content(index: &Index, tag: i64, hash: &str) -> Result<(), TagError> {
    let h = crate::util::from_hex(hash).ok_or_else(|| TagError::Invalid("bad digest".into()))?;
    index.conn.execute(
        "DELETE FROM content_tags WHERE full_h = ?1 AND tag_id = ?2",
        params![h, tag],
    )?;
    index.rules_changed()?;
    Ok(())
}

/// What the protected tag shields, for plans and their execution.
#[derive(Debug, Clone, Default)]
pub struct Protection {
    /// Contents that must never be lost.
    contents: HashSet<Vec<u8>>,
    /// (volume, folder path): nothing below is removed.
    folders: Vec<(i64, String)>,
    /// See [`crate::roles::SOURCE`].
    read_only: HashSet<i64>,
}

impl Protection {
    pub fn load(index: &Index) -> Result<Self, IndexError> {
        let contents = index
            .conn
            .prepare(
                "SELECT c.full_h FROM content_tags c JOIN tags t ON t.id = c.tag_id
                 WHERE t.builtin = 'protected'",
            )?
            .query_map([], |r| r.get::<_, Vec<u8>>(0))?
            .collect::<Result<_, _>>()?;
        Ok(Self {
            contents,
            folders: tagged_folders(index, PROTECTED)?,
            read_only: crate::roles::read_only(index)?,
        })
    }

    /// The content of `entry_id` must never be lost.
    pub fn content(&self, index: &Index, entry_id: i64) -> Result<bool, IndexError> {
        if self.contents.is_empty() {
            return Ok(false);
        }
        let h: Option<Vec<u8>> = index
            .conn
            .query_row(
                "SELECT full_h FROM entries WHERE id = ?1",
                [entry_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok(h.is_some_and(|h| self.contents.contains(&h)))
    }

    /// Removing `path` would take something in a protected folder.
    pub fn shields(&self, volume_id: i64, path: &str) -> bool {
        self.read_only.contains(&volume_id)
            || self
                .folders
                .iter()
                .any(|(v, p)| *v == volume_id && (within(p, path) || within(path, p)))
    }
}

/// (volume, path) of the folders carrying the built-in tag `builtin`.
pub fn tagged_folders(index: &Index, builtin: &str) -> Result<Vec<(i64, String)>, IndexError> {
    let rows: Vec<(i64, i64)> = index
        .conn
        .prepare(
            "SELECT d.entry_id, e.volume_id FROM dir_tags d
             JOIN tags t ON t.id = d.tag_id JOIN entries e ON e.id = d.entry_id
             WHERE t.builtin = ?1",
        )?
        .query_map([builtin], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut out = Vec::new();
    for (id, vol) in rows {
        out.push((vol, locator.locate(vol, &resolver.dir(id)?).path));
    }
    Ok(out)
}

/// The id of a built-in tag.
pub fn builtin(index: &Index, key: &str) -> Result<i64, IndexError> {
    Ok(index
        .conn
        .query_row("SELECT id FROM tags WHERE builtin = ?1", [key], |r| {
            r.get(0)
        })?)
}
