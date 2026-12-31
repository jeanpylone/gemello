//! Big files, as a list: one row per content (its copies together), biggest
//! first, to tick and act on several at once (delete every copy, or keep).
//!
//! Left out: contents kept on purpose (tags Keep or Protected, on the
//! content or a folder above), those put aside from the triage queue, and,
//! unless asked, those whose copies are all inside applications or hidden
//! folders (removing them breaks the software).

use std::collections::{HashMap, HashSet};

use rusqlite::params;
use serde::Serialize;

use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};
use crate::plan::within;
use crate::tags::{KEEP, PROTECTED, tagged_folders};
use crate::triage::dismissed;

/// Files looked at, at most (biggest first).
const MAX_ROWS: usize = 20_000;

/// What kind of file, by its extension (the big files filter).
pub fn file_kind(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some(
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "m4v" | "mpg" | "mpeg" | "ts" | "m2ts" | "webm"
            | "flv" | "vob" | "3gp",
        ) => "video",
        Some(
            "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "cab" | "lz"
            | "lzma",
        ) => "archive",
        Some(
            "iso" | "img" | "dmg" | "vhd" | "vhdx" | "vmdk" | "qcow2" | "vdi" | "bin" | "nrg"
            | "wim",
        ) => "image",
        Some("wav" | "flac" | "mp3" | "aac" | "ogg" | "m4a" | "aiff" | "aif" | "wma" | "opus") => {
            "audio"
        }
        _ => "other",
    }
}

/// The key of a big file: its content, or the file when it has no digest.
pub fn big_key(hash: Option<&[u8]>, entry: i64) -> String {
    match hash {
        Some(h) => format!("big:{}", crate::util::hex(h)),
        None => format!("big:#{entry}"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Size,
    /// Untouched for longest first.
    Oldest,
}

#[derive(Debug, Clone, Default)]
pub struct BigOptions {
    pub min_size: u64,
    /// [`file_kind`]: video, archive, image, audio or other.
    pub file_kind: Option<String>,
    /// Only those not modified since (seconds).
    pub older_than: Option<i64>,
    /// Also contents whose copies are all inside applications or hidden
    /// folders.
    pub system: bool,
    pub sort: Sort,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct BigCopy {
    pub entry_id: i64,
    pub path: String,
    pub volume: String,
    pub online: bool,
    pub remote: bool,
    /// Inside an application or a hidden folder.
    pub system: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct BigFile {
    /// [`big_key`].
    pub key: String,
    pub name: String,
    /// video, archive, image, audio, other or folder.
    pub kind: &'static str,
    /// Size of one copy.
    pub size: u64,
    /// Latest modification of a copy (nanoseconds).
    pub mtime: i64,
    /// Every copy, those outside applications first.
    pub copies: Vec<BigCopy>,
    /// Every copy is inside an application or a hidden folder.
    pub system: bool,
    /// The cart already removes it: its group there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cart_grp: Option<i64>,
    /// Folders ([`crate::bigdirs`]): how many files they hold, and the bytes
    /// of those that have a copy somewhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<u64>,
    /// Contents deleted on purpose ([`crate::deleted`]): when (seconds), and
    /// their digest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BigList {
    pub files: Vec<BigFile>,
    /// Contents matching the filters.
    pub total: usize,
    /// Space they take, every copy counted.
    pub total_bytes: u64,
    /// Left out because every copy is inside an application (shown with
    /// `system`).
    pub hidden_system: usize,
}

type Row = (i64, i64, i64, Vec<u8>, i64, i64, Option<Vec<u8>>);

pub fn list(index: &Index, o: &BigOptions) -> Result<BigList, IndexError> {
    let min = o.min_size.max(1) as i64;
    let before = o.older_than.map(|s| s.saturating_mul(1_000_000_000));
    let rows: Vec<Row> = index
        .conn
        .prepare(
            "SELECT id, volume_id, parent_id, name, size, mtime, full_h FROM entries
             WHERE kind = 0 AND size >= ?1 AND NOT ignored
               AND (?2 IS NULL OR mtime < ?2)
             ORDER BY size DESC, id LIMIT ?3",
        )?
        .query_map(params![min, before, MAX_ROWS as i64], |r| {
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

    let put_aside = dismissed(index)?;
    let kept: HashSet<Vec<u8>> = index
        .conn
        .prepare(
            "SELECT c.full_h FROM content_tags c JOIN tags t ON t.id = c.tag_id
             WHERE t.builtin IN (?1, ?2)",
        )?
        .query_map([KEEP, PROTECTED], |r| r.get::<_, Vec<u8>>(0))?
        .collect::<Result<_, _>>()?;
    let mut kept_folders = tagged_folders(index, KEEP)?;
    kept_folders.extend(tagged_folders(index, PROTECTED)?);
    let in_cart = cart_entries(index)?;
    let names: HashMap<i64, String> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect();
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);

    // Copies of one content have the same size: they come together.
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, BigFile> = HashMap::new();
    let mut dropped: HashSet<String> = HashSet::new();
    for (id, vol, parent, name, size, mtime, h) in rows {
        let name = String::from_utf8_lossy(&name).into_owned();
        let kind = file_kind(&name);
        if o.file_kind.as_deref().is_some_and(|k| k != kind) {
            continue;
        }
        let key = big_key(h.as_deref(), id);
        if dropped.contains(&key) {
            continue;
        }
        if put_aside.contains(&key) || h.as_ref().is_some_and(|h| kept.contains(h)) {
            dropped.insert(key);
            continue;
        }
        let loc = locator.locate(vol, &resolver.child(parent, name.as_bytes())?);
        if kept_folders
            .iter()
            .any(|(v, p)| *v == vol && within(&loc.path, p))
        {
            // One copy kept on purpose: the content is wanted.
            groups.remove(&key);
            dropped.insert(key);
            continue;
        }
        let copy = BigCopy {
            entry_id: id,
            system: crate::alerts::is_system_path(&loc.path),
            path: loc.path,
            volume: names.get(&vol).cloned().unwrap_or_default(),
            online: loc.online,
            remote: loc.remote,
        };
        let cart = in_cart.get(&id).copied();
        match groups.get_mut(&key) {
            Some(g) => {
                g.mtime = g.mtime.max(mtime);
                g.cart_grp = g.cart_grp.or(cart);
                g.copies.push(copy);
            }
            None => {
                order.push(key.clone());
                groups.insert(
                    key.clone(),
                    BigFile {
                        key,
                        name,
                        kind,
                        size: size.max(0) as u64,
                        mtime,
                        copies: vec![copy],
                        system: false,
                        cart_grp: cart,
                        files: None,
                        elsewhere: None,
                        deleted: None,
                        hash: None,
                    },
                );
            }
        }
    }

    let mut files = Vec::new();
    let mut hidden_system = 0;
    for key in order {
        let Some(mut g) = groups.remove(&key) else {
            continue;
        };
        g.copies.sort_by_key(|c| c.system);
        g.system = g.copies.iter().all(|c| c.system);
        if g.system && !o.system {
            hidden_system += 1;
            continue;
        }
        if let Some(first) = g.copies.first() {
            g.name = first
                .path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(&g.name)
                .to_string();
        }
        files.push(g);
    }
    if o.sort == Sort::Oldest {
        files.sort_by_key(|f| f.mtime);
    }
    let total = files.len();
    let total_bytes = files.iter().map(|f| f.size * f.copies.len() as u64).sum();
    let files = files
        .into_iter()
        .skip(o.offset)
        .take(o.limit.max(1))
        .collect();
    Ok(BigList {
        files,
        total,
        total_bytes,
        hidden_system,
    })
}

/// Entries the cart removes, with their group.
pub(crate) fn cart_entries(index: &Index) -> Result<HashMap<i64, i64>, IndexError> {
    let Some(plan) = crate::cart::current(index)? else {
        return Ok(HashMap::new());
    };
    Ok(index
        .conn
        .prepare(
            "SELECT entry_id, grp FROM plan_items
             WHERE plan_id = ?1 AND op <> 'keep' AND NOT excluded",
        )?
        .query_map([plan], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?)
}
