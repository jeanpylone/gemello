//! The triage queue: one decision at a time, biggest gain first, folders
//! before files.
//!
//! Each item comes with what the cart would do (the copy kept and why, the
//! copies removed); accepting it adds it to the cart as proposed or with
//! another copy kept. "Not a duplicate" is remembered by content
//! ([`dismiss`]): the group leaves the queue, the recommendations and the
//! reclaimable figure (its copies count as wanted).

use std::collections::HashSet;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::cart::{Added, Addition, Proposer};
use crate::dupes;
use crate::index::{Index, IndexError};
use crate::plan::EditError;
use crate::similar::{SimilarGroup, SimilarPhoto};
use crate::twins::{TwinGroup, TwinKind};
use crate::util::{hex, now_secs};

/// Groups scanned per call at most (most are skipped when the cart already
/// covers them).
const MAX_SCANNED: usize = 5_000;

/// The key of a group of identical files.
pub fn files_key(hash: &str) -> String {
    format!("files:{hash}")
}

/// The key of a group of twin folders: their content digest.
pub fn folders_key(index: &Index, entry: i64) -> Result<Option<String>, IndexError> {
    Ok(index
        .conn
        .query_row(
            "SELECT content_h FROM dir_digests WHERE entry_id = ?1",
            [entry],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .optional()?
        .map(|h| format!("folders:{}", hex(&h))))
}

/// "Not a duplicate": the group leaves the queue, the recommendations and
/// the reclaimable figure.
pub fn dismiss(index: &Index, key: &str) -> Result<(), IndexError> {
    index.conn.execute(
        "INSERT OR REPLACE INTO dismissed (key, added) VALUES (?1, ?2)",
        params![key, now_secs()],
    )?;
    index.rules_changed()?;
    Ok(())
}

/// Undoes [`dismiss`] (`*`: for every group).
pub fn undismiss(index: &Index, key: &str) -> Result<(), IndexError> {
    if key == "*" {
        index.conn.execute("DELETE FROM dismissed", [])?;
    } else {
        index
            .conn
            .execute("DELETE FROM dismissed WHERE key = ?1", [key])?;
    }
    index.rules_changed()?;
    Ok(())
}

pub fn dismissed(index: &Index) -> Result<HashSet<String>, IndexError> {
    Ok(index
        .conn
        .prepare("SELECT key FROM dismissed")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

/// What the queue holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    /// Folders, then files.
    All,
    Folders,
    Files,
    /// Similar pictures (asked for on their own: they are compared by eye).
    Photos,
    /// Copies of contents deleted on purpose, found again.
    Deleted,
    /// Big files, duplicated or not: keep them, or delete every copy.
    Big,
}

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

/// Big files, biggest first, one item per content: those kept on purpose
/// (tags Keep or Protected, on the content or a folder above) are left out.
fn big(
    index: &Index,
    proposer: &mut Proposer,
    o: &QueueOptions,
    wanted: &dyn Fn(&str) -> bool,
    items: &mut Vec<Item>,
    total: &mut usize,
) -> Result<(), EditError> {
    let keep = crate::tags::builtin(index, crate::tags::KEEP)?;
    let protected = crate::tags::builtin(index, crate::tags::PROTECTED)?;
    let min = o.min_size.max(1) as i64;
    let before = o.older_than.map(|s| s.saturating_mul(1_000_000_000));
    type Row = (i64, Vec<u8>, i64, i64, Option<Vec<u8>>);
    let rows: Vec<Row> = index
        .conn
        .prepare(
            "SELECT id, name, size, mtime, full_h FROM entries
             WHERE kind = 0 AND size >= ?1 AND NOT ignored
               AND (?2 IS NULL OR mtime < ?2)
             ORDER BY size DESC, id LIMIT ?3",
        )?
        .query_map(params![min, before, MAX_SCANNED as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for (id, name, size, _, h) in rows {
        let name = String::from_utf8_lossy(&name).into_owned();
        if o.file_kind
            .as_deref()
            .is_some_and(|k| k != file_kind(&name))
        {
            continue;
        }
        let key = big_key(h.as_deref(), id);
        if !seen.insert(key.clone()) {
            continue;
        }
        *total += 1;
        if wanted(&key) {
            candidates.push((id, size, key));
        }
    }
    for chunk in candidates.chunks(50) {
        if items.len() >= o.limit {
            break;
        }
        let ids: Vec<i64> = chunk.iter().map(|c| c.0).collect();
        let tags = crate::tags::of(index, &ids)?;
        for (id, size, key) in chunk {
            if items.len() >= o.limit {
                break;
            }
            let kept = tags
                .get(id)
                .is_some_and(|t| t.iter().any(|t| t.tag == keep || t.tag == protected));
            if kept {
                continue;
            }
            let addition = Addition::Purge { entry: *id };
            let proposal = proposer.propose(index, &addition)?;
            if proposal.added && (o.system || !all_system(&proposal)) {
                items.push(Item {
                    id: key.clone(),
                    kind: "big",
                    addition,
                    size: (*size).max(0) as u64,
                    files: 1,
                    identical: true,
                    proposal,
                    photos: Vec::new(),
                    deleted: None,
                });
            }
        }
    }
    Ok(())
}

/// The key of a group of similar pictures: its first picture.
pub fn photos_key(g: &SimilarGroup) -> Option<String> {
    g.photos
        .iter()
        .map(|p| p.entry_id)
        .min()
        .map(|id| format!("photos:{id}"))
}

#[derive(Debug, Clone)]
pub struct QueueOptions {
    pub which: Which,
    /// Smallest copy considered (bytes).
    pub min_size: u64,
    pub limit: usize,
    /// Items put off for later ("S"), by id.
    pub skip: HashSet<String>,
    /// Also groups whose copies are all inside applications or hidden
    /// folders (game runtimes, caches: rarely worth a decision).
    pub system: bool,
    /// Big files: only this kind ([`file_kind`]).
    pub file_kind: Option<String>,
    /// Big files: only those not modified since (seconds).
    pub older_than: Option<i64>,
}

/// Every copy inside an application or a hidden folder.
fn all_system(a: &Added) -> bool {
    a.keep
        .iter()
        .chain(&a.remove)
        .chain(&a.others)
        .all(|c| crate::alerts::is_system_path(&c.path))
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    /// [`files_key`] or [`folders_key`].
    pub id: String,
    /// `folders` or `files`.
    pub kind: &'static str,
    /// What to send to the cart (with `keep` to keep another copy).
    pub addition: Addition,
    /// Size of one copy.
    pub size: u64,
    /// Files in one copy (1 for a file).
    pub files: u64,
    /// Folders only: same names and layout (otherwise the same files,
    /// organised differently).
    pub identical: bool,
    /// What the cart would do.
    pub proposal: Added,
    /// Pictures: resolution, size and how far each is from the best one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub photos: Vec<SimilarPhoto>,
    /// Contents deleted on purpose: when (seconds).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Queue {
    pub items: Vec<Item>,
    /// Groups still to look at, roughly (before the cart and skips).
    pub total: usize,
    /// Groups said not to be duplicates.
    pub dismissed: usize,
}

/// The next items, biggest gain first: twin folders (`twins`, from the
/// analysis), then identical files; or similar pictures (`photos`).
pub fn queue(
    index: &Index,
    twins: &[TwinGroup],
    photos: &[SimilarGroup],
    o: &QueueOptions,
) -> Result<Queue, EditError> {
    let dismissed = dismissed(index)?;
    let mut proposer = Proposer::new(index)?;
    let mut items = Vec::new();
    let mut total = 0;
    let mut scanned = 0;
    let wanted = |id: &str| !dismissed.contains(id) && !o.skip.contains(id);

    if o.which == Which::Photos {
        let mut groups: Vec<&SimilarGroup> = photos.iter().collect();
        groups.sort_by_key(|g| std::cmp::Reverse(g.reclaimable));
        total += groups.len();
        for g in groups {
            if items.len() >= o.limit || scanned >= MAX_SCANNED {
                break;
            }
            let Some(id) = photos_key(g) else { continue };
            let Some(best) = g.photos.iter().find(|p| p.best).or(g.photos.first()) else {
                continue;
            };
            if !wanted(&id) || g.photos.iter().any(|p| !(p.online || p.remote)) {
                continue;
            }
            scanned += 1;
            let addition = Addition::Photos {
                keep: best.entry_id,
                remove: g
                    .photos
                    .iter()
                    .map(|p| p.entry_id)
                    .filter(|&e| e != best.entry_id)
                    .collect(),
            };
            let proposal = proposer.propose(index, &addition)?;
            if proposal.added && (o.system || !all_system(&proposal)) {
                items.push(Item {
                    id,
                    kind: "photos",
                    addition,
                    size: best.size,
                    files: g.photos.len() as u64,
                    identical: false,
                    proposal,
                    photos: g.photos.clone(),
                    deleted: None,
                });
            }
        }
    }

    if o.which == Which::Deleted {
        let found: Vec<(Vec<u8>, i64, i64, i64)> = index
            .conn
            .prepare(
                "SELECT d.full_h, d.size, min(e.id), d.added FROM deleted d
                 JOIN entries e ON e.full_h = d.full_h AND e.kind = 0
                 GROUP BY d.full_h ORDER BY d.size DESC",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<_, _>>()?;
        total += found.len();
        for (h, size, entry, deleted) in found {
            if items.len() >= o.limit || scanned >= MAX_SCANNED {
                break;
            }
            let id = format!("deleted:{}", crate::util::hex(&h));
            if !wanted(&id) {
                continue;
            }
            scanned += 1;
            let addition = Addition::Purge { entry };
            let proposal = proposer.propose(index, &addition)?;
            if proposal.added {
                items.push(Item {
                    id,
                    kind: "deleted",
                    addition,
                    size: size.max(0) as u64,
                    files: 1,
                    identical: true,
                    proposal,
                    photos: Vec::new(),
                    deleted: Some(deleted),
                });
            }
        }
    }

    if o.which == Which::Big {
        big(index, &mut proposer, o, &wanted, &mut items, &mut total)?;
    }

    if matches!(o.which, Which::All | Which::Folders) {
        let mut groups: Vec<&TwinGroup> = twins.iter().filter(|g| g.bytes >= o.min_size).collect();
        groups.sort_by_key(|g| std::cmp::Reverse(g.reclaimable));
        total += groups.len();
        for g in groups {
            if items.len() >= o.limit || scanned >= MAX_SCANNED {
                break;
            }
            let Some(first) = g.dirs.first() else {
                continue;
            };
            let Some(id) = folders_key(index, first.entry_id)? else {
                continue;
            };
            if !wanted(&id) {
                continue;
            }
            scanned += 1;
            let addition = Addition::Folders {
                entries: g.dirs.iter().map(|d| d.entry_id).collect(),
                keep: None,
            };
            let proposal = proposer.propose(index, &addition)?;
            if proposal.added && (o.system || !all_system(&proposal)) {
                items.push(Item {
                    id,
                    kind: "folders",
                    addition,
                    size: g.bytes,
                    files: g.files,
                    identical: g.kind == TwinKind::Identical,
                    proposal,
                    photos: Vec::new(),
                    deleted: None,
                });
            }
        }
    }

    if matches!(o.which, Which::All | Which::Files) {
        let mut offset = 0;
        loop {
            let page = dupes::duplicates_page(index, o.min_size, offset, 200)?;
            if offset == 0 {
                total += page.total;
            }
            if page.items.is_empty() || items.len() >= o.limit || scanned >= MAX_SCANNED {
                break;
            }
            offset += page.items.len();
            for g in page.items {
                if items.len() >= o.limit || scanned >= MAX_SCANNED {
                    break;
                }
                let id = files_key(&g.hash);
                if !wanted(&id) {
                    continue;
                }
                scanned += 1;
                let addition = Addition::Files {
                    hash: g.hash.clone(),
                    keep: None,
                };
                let proposal = proposer.propose(index, &addition)?;
                if proposal.added && (o.system || !all_system(&proposal)) {
                    items.push(Item {
                        id,
                        kind: "files",
                        addition,
                        size: g.size,
                        files: 1,
                        identical: true,
                        proposal,
                        photos: Vec::new(),
                        deleted: None,
                    });
                }
            }
        }
    }
    // Disk names, for the comparison.
    let names: std::collections::HashMap<i64, String> = index
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.display_name()))
        .collect();
    for i in &mut items {
        let p = &mut i.proposal;
        for c in p.keep.iter_mut().chain(&mut p.remove).chain(&mut p.others) {
            c.volume = names.get(&c.volume_id).cloned().unwrap_or_default();
        }
    }
    Ok(Queue {
        items,
        total: total.saturating_sub(dismissed.len()),
        dismissed: dismissed.len(),
    })
}
