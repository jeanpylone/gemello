//! Tags, folder roles and triage decisions shared between machines.
//!
//! Each machine keeps a register of its decisions: a key that means the same
//! everywhere (a content digest, or a folder as machine + disk + path), a
//! value, and when it was decided. Machines read each other's registers; for
//! each key the latest decision wins, so the order in which they arrive does
//! not matter and nothing is sent back and forth for ever.
//!
//! The tables of tags, roles and so on stay the reference on each machine:
//! [`capture`] compares them with the register to find what the user changed.
//! What vanished because its folder did (disk forgotten, machine removed) is
//! not a decision: it stays in the register and is applied again if the
//! folder comes back.

use std::collections::HashMap;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::index::{Index, IndexError, LOCAL_DEVICE_ID};
use crate::paths::PathResolver;
use crate::roles::Role;
use crate::settings;
use crate::util::{from_hex, hex};

/// Setting: decisions are shared (on unless turned off).
pub const SHARED: &str = "share_decisions";
/// Identifies this register: another one starts its numbering again.
const EPOCH: &str = "decisions_epoch";
/// Setting prefix: how far a machine's register was read.
const READ: &str = "decisions_from:";

/// A folder, the same on every machine: its machine, disk and path there.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FolderRef(String, String, String);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Tag(String),
    Content(String, String),
    Folder(String, FolderRef),
    Role(FolderRef),
    /// "Not a duplicate", "seen": by content.
    Dismissed(String),
    Deleted(String),
}

impl Key {
    fn text(&self) -> String {
        match self {
            Key::Tag(t) => json!(["tag", t]),
            Key::Content(t, h) => json!(["content", t, h]),
            Key::Folder(t, f) => json!(["folder", t, f.0, f.1, f.2]),
            Key::Role(f) => json!(["role", f.0, f.1, f.2]),
            Key::Dismissed(k) => json!(["dismissed", k]),
            Key::Deleted(h) => json!(["deleted", h]),
        }
        .to_string()
    }

    fn parse(s: &str) -> Option<Key> {
        let v: Vec<String> = serde_json::from_str(s).ok()?;
        let v: Vec<&str> = v.iter().map(String::as_str).collect();
        let f = |a: &str, b: &str, c: &str| FolderRef(a.into(), b.into(), c.into());
        let digest = |h: &str| from_hex(h).is_some_and(|b| b.len() == 32);
        let key = match v[..] {
            ["tag", t] => Key::Tag(t.into()),
            ["content", t, h] if digest(h) => Key::Content(t.into(), h.into()),
            ["folder", t, a, b, c] => Key::Folder(t.into(), f(a, b, c)),
            ["role", a, b, c] => Key::Role(f(a, b, c)),
            ["dismissed", k] if by_content(k) => Key::Dismissed(k.into()),
            ["deleted", h] if digest(h) => Key::Deleted(h.into()),
            _ => return None,
        };
        // One spelling per key.
        (key.text() == s).then_some(key)
    }

    /// The folder it is about, if any.
    fn folder(&self) -> Option<&FolderRef> {
        match self {
            Key::Folder(_, f) | Key::Role(f) => Some(f),
            _ => None,
        }
    }

    /// The tag it needs.
    fn tag(&self) -> Option<&str> {
        match self {
            Key::Content(t, _) | Key::Folder(t, _) => Some(t),
            _ => None,
        }
    }
}

/// Keys of the triage that name a content (others use this index's ids).
fn by_content(key: &str) -> bool {
    key.split_once(':').is_some_and(|(kind, h)| {
        matches!(kind, "files" | "folders" | "big" | "near" | "alike")
            && from_hex(h).is_some_and(|b| !b.is_empty())
    })
}

/// SQLite's `lower` (tag names are unique up to it).
fn tag_key(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// One decision, as it travels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub key: String,
    pub value: Option<String>,
    pub stamp: i64,
}

struct Row {
    value: Option<String>,
    stamp: i64,
    target: Option<i64>,
    part: bool,
}

struct Now {
    value: String,
    /// The folder or the tag.
    target: Option<i64>,
    /// When it was decided, if the tables know (ms).
    added: i64,
}

/// Later wins; at the same instant, any rule will do if all follow it.
fn wins(a: (&Option<String>, i64), b: (&Option<String>, i64)) -> bool {
    (a.1, a.0) > (b.1, b.0)
}

struct Register<'a> {
    index: &'a Index,
    paths: PathResolver<'a>,
    /// Disk → (machine, disk identifier).
    volumes: HashMap<i64, (String, String)>,
    now: i64,
}

impl<'a> Register<'a> {
    fn new(index: &'a Index, me: &str, now: i64) -> Result<Self, IndexError> {
        let volumes = index
            .conn
            .prepare("SELECT v.id, n.device_id, v.fs_uuid FROM volumes v JOIN nodes n ON n.id = v.node_id")?
            .query_map([], |r| {
                let d: String = r.get(1)?;
                let d = if d == LOCAL_DEVICE_ID { me.to_string() } else { d };
                Ok((r.get(0)?, (d, r.get(2)?)))
            })?
            .collect::<Result<_, _>>()?;
        Ok(Self {
            index,
            paths: PathResolver::new(index),
            volumes,
            now,
        })
    }

    /// None: a name that is not text (not shared).
    fn folder_ref(&mut self, id: i64) -> Result<Option<FolderRef>, IndexError> {
        let volume: Option<i64> = self
            .index
            .conn
            .query_row(
                "SELECT volume_id FROM entries WHERE id = ?1 AND kind = 1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        let Some((device, disk)) = volume.and_then(|v| self.volumes.get(&v)).cloned() else {
            return Ok(None);
        };
        let path = self.paths.dir(id)?;
        let names: Option<Vec<&str>> = path.iter().map(|c| c.to_str()).collect();
        Ok(names.map(|n| FolderRef(device, disk, n.join("/"))))
    }

    fn find_folder(&self, f: &FolderRef) -> Result<Option<i64>, IndexError> {
        let Some(volume) = self
            .volumes
            .iter()
            .find(|(_, (d, u))| *d == f.0 && *u == f.1)
            .map(|(id, _)| *id)
        else {
            return Ok(None);
        };
        let conn = &self.index.conn;
        let mut at: Option<i64> = conn
            .prepare_cached("SELECT id FROM entries WHERE +volume_id = ?1 AND parent_id IS NULL")?
            .query_row([volume], |r| r.get(0))
            .optional()?;
        for name in f.2.split('/').filter(|n| !n.is_empty()) {
            let Some(parent) = at else { return Ok(None) };
            at = conn
                .prepare_cached(
                    "SELECT id FROM entries WHERE parent_id = ?1 AND name = ?2 AND kind = 1",
                )?
                .query_row(params![parent, name.as_bytes()], |r| r.get(0))
                .optional()?;
        }
        Ok(at)
    }

    fn tag_id(&self, key: &str) -> Result<Option<i64>, IndexError> {
        Ok(self
            .index
            .conn
            .prepare_cached("SELECT id FROM tags WHERE lower(name) = ?1")?
            .query_row([key], |r| r.get(0))
            .optional()?)
    }

    /// What the tables say now.
    fn current(&mut self) -> Result<HashMap<Key, Now>, IndexError> {
        let conn = &self.index.conn;
        let mut out = HashMap::new();
        let mut tags: HashMap<i64, String> = HashMap::new();
        let rows: Vec<(i64, String, Option<String>)> = conn
            .prepare("SELECT id, name, color FROM tags")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        for (id, name, color) in rows {
            let k = tag_key(&name);
            tags.insert(id, k.clone());
            out.insert(
                Key::Tag(k),
                Now {
                    value: json!({"name": name, "color": color}).to_string(),
                    target: Some(id),
                    added: 0,
                },
            );
        }
        let mut stmt = conn.prepare("SELECT tag_id, full_h, size, added FROM content_tags")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let tag: i64 = r.get(0)?;
            let h: Vec<u8> = r.get(1)?;
            let size: i64 = r.get(2)?;
            out.insert(
                Key::Content(tags[&tag].clone(), hex(&h)),
                Now {
                    value: json!({ "size": size }).to_string(),
                    target: Some(tag),
                    added: r.get::<_, i64>(3)? * 1000,
                },
            );
        }
        let mut stmt = conn.prepare("SELECT key, added FROM dismissed")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let key: String = r.get(0)?;
            if by_content(&key) {
                out.insert(
                    Key::Dismissed(key),
                    Now {
                        value: "{}".into(),
                        target: None,
                        added: r.get::<_, i64>(1)? * 1000,
                    },
                );
            }
        }
        let mut stmt = conn.prepare("SELECT full_h, size, name, added FROM deleted")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let h: Vec<u8> = r.get(0)?;
            let (size, name): (i64, String) = (r.get(1)?, r.get(2)?);
            out.insert(
                Key::Deleted(hex(&h)),
                Now {
                    value: json!({"size": size, "name": name}).to_string(),
                    target: None,
                    added: r.get::<_, i64>(3)? * 1000,
                },
            );
        }
        let dirs: Vec<(i64, i64, i64)> = conn
            .prepare("SELECT entry_id, tag_id, added FROM dir_tags")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        for (entry, tag, added) in dirs {
            if let Some(f) = self.folder_ref(entry)? {
                out.insert(
                    Key::Folder(tags[&tag].clone(), f),
                    Now {
                        value: "{}".into(),
                        target: Some(entry),
                        added: added * 1000,
                    },
                );
            }
        }
        let roles: Vec<(i64, String, Option<i64>, i64)> = conn
            .prepare("SELECT entry_id, role, peer, added FROM roles")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<_, _>>()?;
        for (entry, role, peer, added) in roles {
            let peer = match peer {
                Some(p) => self.folder_ref(p)?,
                None => None,
            };
            if let Some(f) = self.folder_ref(entry)? {
                out.insert(
                    Key::Role(f),
                    Now {
                        value: json!({"role": role, "peer": peer}).to_string(),
                        target: Some(entry),
                        added: added * 1000,
                    },
                );
            }
        }
        Ok(out)
    }

    fn rows(&self) -> Result<HashMap<Key, Row>, IndexError> {
        let mut out = HashMap::new();
        let mut stmt = self
            .index
            .conn
            .prepare("SELECT key, value, stamp, target, part FROM decisions")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            if let Some(k) = Key::parse(&r.get::<_, String>(0)?) {
                out.insert(
                    k,
                    Row {
                        value: r.get(1)?,
                        stamp: r.get(2)?,
                        target: r.get(3)?,
                        part: r.get(4)?,
                    },
                );
            }
        }
        Ok(out)
    }

    fn row(&self, key: &Key) -> Result<Option<Row>, IndexError> {
        Ok(self
            .index
            .conn
            .prepare_cached("SELECT value, stamp, target, part FROM decisions WHERE key = ?1")?
            .query_row([key.text()], |r| {
                Ok(Row {
                    value: r.get(0)?,
                    stamp: r.get(1)?,
                    target: r.get(2)?,
                    part: r.get(3)?,
                })
            })
            .optional()?)
    }

    fn write(&self, key: &Key, row: &Row) -> Result<(), IndexError> {
        self.index
            .conn
            .prepare_cached(
                "INSERT INTO decisions (key, value, stamp, seq, target, part)
                 VALUES (?1, ?2, ?3, (SELECT coalesce(max(seq), 0) + 1 FROM decisions), ?4, ?5)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value, stamp = excluded.stamp,
                   seq = excluded.seq, target = excluded.target, part = excluded.part",
            )?
            .execute(params![
                key.text(),
                row.value,
                row.stamp,
                row.target,
                row.part
            ])?;
        Ok(())
    }

    /// Where it is applied here (nothing for the others to know).
    fn place(&self, key: &Key, target: Option<i64>, part: bool) -> Result<(), IndexError> {
        self.index
            .conn
            .prepare_cached("UPDATE decisions SET target = ?2, part = ?3 WHERE key = ?1")?
            .execute(params![key.text(), target, part])?;
        Ok(())
    }

    fn take_back(&self, key: &Key, stamp: i64) -> Result<(), IndexError> {
        self.write(
            key,
            &Row {
                value: None,
                stamp,
                target: None,
                part: false,
            },
        )
    }

    /// Records what the user changed since last time, and applies what was
    /// waiting for its folder. Returns (recorded, applied).
    fn capture(&mut self) -> Result<(usize, usize), IndexError> {
        let first = settings::get::<String>(self.index, EPOCH)?.is_none();
        if first {
            let epoch: String =
                self.index
                    .conn
                    .query_row("SELECT lower(hex(randomblob(12)))", [], |r| r.get(0))?;
            // Not `settings::set`: results do not depend on it.
            self.index.conn.execute(
                "INSERT INTO settings (scope, key, value) VALUES ('global', ?1, ?2)",
                params![EPOCH, json!(epoch).to_string()],
            )?;
        }
        let now = self.current()?;
        let old = self.rows()?;
        let (mut recorded, mut applied) = (0, 0);
        for (k, c) in &now {
            let stamp = match old.get(k) {
                Some(o) if o.value.as_ref() == Some(&c.value) => {
                    if o.target != c.target || o.part {
                        self.place(k, c.target, false)?;
                    }
                    continue;
                }
                Some(o) => {
                    if let Some(peer) = missing_peer(o.value.as_deref(), &c.value) {
                        match (self.find_folder(&peer)?, o.part) {
                            // The other folder is not known here (any more).
                            (None, _) => {
                                if !o.part || o.target != c.target {
                                    self.place(k, c.target, true)?;
                                }
                                continue;
                            }
                            // It is now.
                            (Some(p), true) => {
                                self.index.conn.execute(
                                    "UPDATE roles SET peer = ?2 WHERE entry_id = ?1",
                                    params![c.target, p],
                                )?;
                                self.place(k, c.target, false)?;
                                applied += 1;
                                continue;
                            }
                            // The user took it off.
                            (Some(_), false) => {}
                        }
                    }
                    self.now.max(o.stamp + 1)
                }
                // The first time, tables say when; then, just now.
                None if first => c.added.clamp(1, self.now),
                None => self.now,
            };
            self.write(
                k,
                &Row {
                    value: Some(c.value.clone()),
                    stamp,
                    target: c.target,
                    part: false,
                },
            )?;
            recorded += 1;
        }
        // Folder → what is on it now: tells a folder that moved.
        let moved = |k: &Key, target: i64| {
            now.iter().any(|(n, c)| {
                c.target == Some(target) && n.folder().is_some() && n.tag() == k.tag()
            })
        };
        let gone = |k: &Key| {
            old.get(k)
                .filter(|o| o.value.is_some() && !now.contains_key(k))
        };
        // Tags first: what they were on goes with them.
        let mut lost: Vec<&Key> = old.keys().filter(|k| gone(k).is_some()).collect();
        lost.sort_by_key(|k| !matches!(k, Key::Tag(_)));
        let mut dead: HashMap<&str, i64> = HashMap::new();
        for k in lost {
            let o = &old[k];
            let stamp = self.now.max(o.stamp + 1);
            if let Some(t) = k.tag()
                && let Some(at) = dead.get(t)
            {
                self.take_back(k, stamp.max(*at))?;
                continue;
            }
            let removed = match (k, o.target) {
                (Key::Tag(t), _) => {
                    dead.insert(t, stamp);
                    true
                }
                (Key::Dismissed(_) | Key::Deleted(_), _) => true,
                (Key::Content(..), Some(_)) => true,
                (Key::Folder(_, f) | Key::Role(f), Some(id)) => {
                    let f = f.clone();
                    match self.folder_ref(id)? {
                        Some(here) if here == f => true,
                        Some(_) => moved(k, id),
                        None => false,
                    }
                }
                (_, None) => false,
            };
            if removed {
                self.take_back(k, stamp)?;
                recorded += 1;
            } else {
                // Its folder is gone, or was never here: when it comes.
                let value = o.value.clone().unwrap_or_default();
                let (target, part) = self.put(k, &value)?;
                if target.is_some() {
                    applied += 1;
                }
                if target != o.target || part != o.part {
                    self.place(k, target, part)?;
                }
            }
        }
        Ok((recorded, applied))
    }

    /// Applies a decision to the tables; returns where (None: nothing to
    /// apply it to yet), and whether the other folder of a role is missing.
    fn put(&self, key: &Key, value: &str) -> Result<(Option<i64>, bool), IndexError> {
        let conn = &self.index.conn;
        let v: Value = serde_json::from_str(value).unwrap_or_default();
        let secs = self.now / 1000;
        let text = |k: &str| v.get(k).and_then(Value::as_str);
        Ok(match key {
            Key::Tag(t) => {
                let (name, color) = (text("name").unwrap_or(t), text("color"));
                match self.tag_id(t)? {
                    Some(id) => {
                        conn.execute(
                            "UPDATE tags SET color = ?2, name = CASE WHEN builtin IS NULL THEN ?3 ELSE name END
                             WHERE id = ?1",
                            params![id, color, name],
                        )?;
                        (Some(id), false)
                    }
                    None => {
                        conn.execute(
                            "INSERT INTO tags (name, color) VALUES (?1, ?2)",
                            params![name, color],
                        )?;
                        (Some(conn.last_insert_rowid()), false)
                    }
                }
            }
            Key::Content(t, h) => {
                let id = self.tag_id(t)?;
                if let Some(id) = id {
                    conn.prepare_cached(
                        "INSERT OR IGNORE INTO content_tags (full_h, tag_id, size, added)
                         VALUES (?1, ?2, ?3, ?4)",
                    )?
                    .execute(params![
                        from_hex(h),
                        id,
                        v.get("size").and_then(Value::as_i64).unwrap_or(0),
                        secs
                    ])?;
                }
                (id, false)
            }
            Key::Folder(t, f) => match (self.tag_id(t)?, self.find_folder(f)?) {
                (Some(tag), Some(id)) => {
                    conn.execute(
                        "INSERT OR IGNORE INTO dir_tags (entry_id, tag_id, added) VALUES (?1, ?2, ?3)",
                        params![id, tag, secs],
                    )?;
                    (Some(id), false)
                }
                _ => (None, false),
            },
            Key::Role(f) => {
                let Some(id) = self.find_folder(f)? else {
                    return Ok((None, false));
                };
                let peer = peer_of(&v);
                let there = match &peer {
                    Some(p) => self.find_folder(p)?.filter(|p| *p != id),
                    None => None,
                };
                conn.execute(
                    "INSERT INTO roles (entry_id, role, peer, added) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT (entry_id) DO UPDATE SET role = excluded.role, peer = excluded.peer",
                    params![id, text("role"), there, secs],
                )?;
                (Some(id), peer.is_some() && there.is_none())
            }
            Key::Dismissed(k) => {
                conn.execute(
                    "INSERT OR IGNORE INTO dismissed (key, added) VALUES (?1, ?2)",
                    params![k, secs],
                )?;
                (None, false)
            }
            Key::Deleted(h) => {
                conn.execute(
                    "INSERT OR IGNORE INTO deleted (full_h, size, name, added) VALUES (?1, ?2, ?3, ?4)",
                    params![
                        from_hex(h),
                        v.get("size").and_then(Value::as_i64).unwrap_or(0),
                        text("name").unwrap_or_default(),
                        secs
                    ],
                )?;
                (None, false)
            }
        })
    }

    fn undo(&self, key: &Key, stamp: i64) -> Result<(), IndexError> {
        let conn = &self.index.conn;
        match key {
            Key::Tag(t) => {
                conn.execute("DELETE FROM tags WHERE lower(name) = ?1", [t])?;
                // Older uses of it go too: a tag made again starts empty.
                for (k, o) in self.rows()? {
                    if k.tag() == Some(t) && o.value.is_some() && o.stamp <= stamp {
                        self.take_back(&k, stamp)?;
                    }
                }
            }
            Key::Content(t, h) => {
                conn.execute(
                    "DELETE FROM content_tags WHERE full_h = ?1 AND tag_id IN
                       (SELECT id FROM tags WHERE lower(name) = ?2)",
                    params![from_hex(h), t],
                )?;
            }
            Key::Folder(t, f) => {
                conn.execute(
                    "DELETE FROM dir_tags WHERE entry_id = ?1 AND tag_id IN
                       (SELECT id FROM tags WHERE lower(name) = ?2)",
                    params![self.find_folder(f)?, t],
                )?;
            }
            Key::Role(f) => {
                conn.execute(
                    "DELETE FROM roles WHERE entry_id = ?1",
                    [self.find_folder(f)?],
                )?;
            }
            Key::Dismissed(k) => {
                conn.execute("DELETE FROM dismissed WHERE key = ?1", [k])?;
            }
            Key::Deleted(h) => {
                conn.execute("DELETE FROM deleted WHERE full_h = ?1", [from_hex(h)])?;
            }
        }
        Ok(())
    }

    /// A decision this version understands.
    fn acceptable(&self, key: &Key, value: Option<&str>) -> Result<bool, IndexError> {
        let v: Option<Value> = value.and_then(|v| serde_json::from_str(v).ok());
        if value.is_some() && !v.as_ref().is_some_and(Value::is_object) {
            return Ok(false);
        }
        Ok(match (key, &v) {
            (Key::Tag(t), Some(v)) => {
                let name = v.get("name").and_then(Value::as_str).unwrap_or_default();
                let color = v.get("color").and_then(Value::as_str);
                tag_key(name) == *t
                    && crate::tags::clean_name(name).is_ok_and(|n| n == name)
                    && crate::tags::clean_color(color).is_ok_and(|c| c.as_deref() == color)
            }
            // The built-in tags are always there.
            (Key::Tag(t), None) => t != crate::tags::PROTECTED && t != crate::tags::KEEP,
            (Key::Role(_), Some(v)) => v
                .get("role")
                .and_then(Value::as_str)
                .is_some_and(|r| Role::parse(r).is_some()),
            _ => true,
        })
    }

    fn merge(&mut self, records: &[Decision]) -> Result<usize, IndexError> {
        let mut all: Vec<(Key, &Decision)> = records
            .iter()
            .filter(|r| (0..1i64 << 52).contains(&r.stamp))
            .filter_map(|r| Some((Key::parse(&r.key)?, r)))
            .collect();
        all.sort_by_key(|(k, _)| !matches!(k, Key::Tag(_)));
        let mut changed = 0;
        for (k, r) in all {
            if !self.acceptable(&k, r.value.as_deref())? {
                continue;
            }
            if let Some(o) = self.row(&k)?
                && !wins((&r.value, r.stamp), (&o.value, o.stamp))
            {
                continue;
            }
            let (target, part) = match &r.value {
                Some(v) => self.put(&k, v)?,
                None => {
                    self.undo(&k, r.stamp)?;
                    (None, false)
                }
            };
            self.write(
                &k,
                &Row {
                    value: r.value.clone(),
                    stamp: r.stamp,
                    target,
                    part,
                },
            )?;
            changed += 1;
        }
        Ok(changed)
    }
}

fn peer_of(v: &Value) -> Option<FolderRef> {
    serde_json::from_value(v.get("peer")?.clone()).ok()?
}

/// The same role, but its other folder is missing from the tables.
fn missing_peer(old: Option<&str>, new: &str) -> Option<FolderRef> {
    let old: Value = serde_json::from_str(old?).ok()?;
    let new: Value = serde_json::from_str(new).ok()?;
    let role = |v: &Value| v.get("role").and_then(Value::as_str).map(str::to_string);
    if role(&old).is_none() || role(&old) != role(&new) || peer_of(&new).is_some() {
        return None;
    }
    peer_of(&old)
}

/// Runs `f` in one transaction that can write.
fn writing<T>(index: &Index, f: impl FnOnce() -> Result<T, IndexError>) -> Result<T, IndexError> {
    index.conn.execute_batch("BEGIN IMMEDIATE")?;
    let r = f();
    let end = if r.is_ok() { "COMMIT" } else { "ROLLBACK" };
    index.conn.execute_batch(end)?;
    r
}

fn now_ms() -> i64 {
    crate::util::to_nanos(Ok(std::time::SystemTime::now())) / 1_000_000
}

pub fn enabled(index: &Index) -> Result<bool, IndexError> {
    Ok(settings::get(index, SHARED)?.unwrap_or(true))
}

/// Tags, roles or triage decisions changed since they were last recorded.
pub fn pending(index: &Index) -> Result<bool, IndexError> {
    Ok(index.conn.query_row(
        "SELECT (SELECT value FROM counters WHERE name = 'choices')
           IS NOT (SELECT value FROM counters WHERE name = 'choices_recorded')",
        [],
        |r| r.get(0),
    )?)
}

/// The register says what the tables do (in the same transaction).
fn recorded(index: &Index) -> Result<(), IndexError> {
    index.conn.execute(
        "INSERT OR REPLACE INTO counters (name, value)
         SELECT 'choices_recorded', value FROM counters WHERE name = 'choices'",
        [],
    )?;
    Ok(())
}

/// Records what changed here. Returns how many decisions did.
pub fn capture(index: &Index, me: &str) -> Result<usize, IndexError> {
    capture_at(index, me, now_ms())
}

fn capture_at(index: &Index, me: &str, now: i64) -> Result<usize, IndexError> {
    writing(index, || {
        let (found, applied) = Register::new(index, me, now)?.capture()?;
        if applied > 0 {
            index.rules_changed()?;
        }
        recorded(index)?;
        Ok(found)
    })
}

/// Part of a register, for another machine.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Page {
    pub epoch: String,
    /// Ask again from here.
    pub seq: i64,
    pub more: bool,
    pub decisions: Vec<Decision>,
}

const PAGE: usize = 2000;

/// The decisions recorded after `since` (of the register `epoch`), for the
/// machine `peer`: not those about the folders of third machines, whose
/// names it may not be allowed to see.
pub fn read(
    index: &Index,
    me: &str,
    peer: &str,
    epoch: &str,
    since: i64,
) -> Result<Page, IndexError> {
    let mine = settings::get::<String>(index, EPOCH)?.unwrap_or_default();
    let since = if epoch == mine { since } else { 0 };
    let rows: Vec<(i64, Decision)> = index
        .conn
        .prepare(
            "SELECT seq, key, value, stamp FROM decisions WHERE seq > ?1 ORDER BY seq LIMIT ?2",
        )?
        .query_map(params![since, PAGE as i64], |r| {
            Ok((
                r.get(0)?,
                Decision {
                    key: r.get(1)?,
                    value: r.get(2)?,
                    stamp: r.get(3)?,
                },
            ))
        })?
        .collect::<Result<_, _>>()?;
    let known = |f: &FolderRef| f.0 == me || f.0 == peer;
    Ok(Page {
        epoch: mine,
        seq: rows.last().map_or(since, |r| r.0),
        more: rows.len() == PAGE,
        decisions: rows
            .into_iter()
            .map(|(_, d)| d)
            .filter(|d| {
                let of = Key::parse(&d.key).is_some_and(|k| k.folder().is_none_or(known));
                let with = d
                    .value
                    .as_deref()
                    .and_then(|v| serde_json::from_str(v).ok())
                    .and_then(|v: Value| peer_of(&v));
                of && with.as_ref().is_none_or(known)
            })
            .collect(),
    })
}

/// How far the register of `peer` was read: (epoch, seq).
pub fn position(index: &Index, peer: &str) -> Result<(String, i64), IndexError> {
    Ok(settings::get(index, &format!("{READ}{peer}"))?.unwrap_or_default())
}

/// Takes in a page of another machine's register. Returns how many
/// decisions changed something here.
pub fn merge(index: &Index, me: &str, peer: &str, page: &Page) -> Result<usize, IndexError> {
    merge_at(index, me, peer, page, now_ms())
}

fn merge_at(
    index: &Index,
    me: &str,
    peer: &str,
    page: &Page,
    now: i64,
) -> Result<usize, IndexError> {
    let at = (page.epoch.clone(), page.seq);
    if page.decisions.is_empty() && position(index, peer)? == at {
        return Ok(0);
    }
    writing(index, || {
        let mut r = Register::new(index, me, now)?;
        // What the user just changed here must not be overwritten unseen.
        let applied = if pending(index)? { r.capture()?.1 } else { 0 };
        let changed = r.merge(&page.decisions)?;
        if changed + applied > 0 {
            index.rules_changed()?;
        }
        recorded(index)?;
        index.conn.execute(
            "INSERT INTO settings (scope, key, value) VALUES ('global', ?1, ?2)
             ON CONFLICT (scope, key) DO UPDATE SET value = excluded.value",
            params![format!("{READ}{peer}"), json!(at).to_string()],
        )?;
        Ok(changed)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{roles, sync, tags, triage};

    /// A machine with a disk holding `a/b` and `c`, and the same folders as
    /// indexed from the machine `peer`.
    struct Machine {
        idx: Index,
        id: &'static str,
    }

    fn disk(idx: &Index, node: i64, uuid: &str) {
        let c = &idx.conn;
        c.execute(
            "INSERT INTO volumes (node_id, fs_uuid) VALUES (?1, ?2)",
            params![node, uuid],
        )
        .unwrap();
        let v = c.last_insert_rowid();
        let dir = |parent: Option<i64>, name: &str| {
            c.execute(
                "INSERT INTO entries (volume_id, parent_id, name, kind, size, mtime, changed_rev)
                 VALUES (?1, ?2, ?3, 1, 0, 0, 1)",
                params![v, parent, name.as_bytes()],
            )
            .unwrap();
            c.last_insert_rowid()
        };
        let root = dir(None, "");
        let a = dir(Some(root), "a");
        dir(Some(a), "b");
        dir(Some(root), "c");
    }

    impl Machine {
        fn new(id: &'static str) -> Self {
            let idx = Index::open_in_memory().unwrap();
            let node = idx.local_node_id().unwrap();
            disk(&idx, node, &format!("disk-{id}"));
            Self { idx, id }
        }
        fn sees(&self, other: &str) {
            let n = sync::upsert_node(&self.idx, other, other, "x:1").unwrap();
            disk(&self.idx, n, &format!("disk-{other}"));
        }
        fn dir(&self, of: &str, path: &str) -> i64 {
            let r = Register::new(&self.idx, self.id, 0).unwrap();
            r.find_folder(&FolderRef(of.into(), format!("disk-{of}"), path.into()))
                .unwrap()
                .unwrap()
        }
        fn pull(&self, from: &Machine, now: i64) -> usize {
            capture_at(&from.idx, from.id, now).unwrap();
            let (e, s) = position(&self.idx, from.id).unwrap();
            let p = read(&from.idx, from.id, self.id, &e, s).unwrap();
            merge_at(&self.idx, self.id, from.id, &p, now).unwrap()
        }
        fn tag(&self, dir: i64, name: &str, on: bool) {
            let id = self.tag_id(name).unwrap();
            tags::apply(&self.idx, &[dir], id, on, None).unwrap();
        }
        fn tag_id(&self, name: &str) -> Option<i64> {
            tags::list(&self.idx)
                .unwrap()
                .into_iter()
                .find(|t| t.name == name)
                .map(|t| t.id)
        }
        fn tagged(&self) -> usize {
            tags::folder_tags(&self.idx).unwrap().len()
        }
        fn content(&self, tag: &str) {
            self.idx
                .conn
                .execute(
                    "INSERT INTO content_tags VALUES (?1, ?2, 5, 1)",
                    params![[7u8; 32], self.tag_id(tag)],
                )
                .unwrap();
        }
        fn contents(&self) -> u64 {
            tags::list(&self.idx)
                .unwrap()
                .iter()
                .map(|t| t.contents)
                .sum()
        }
        fn dismissed(&self) -> usize {
            triage::dismissed(&self.idx).unwrap().len()
        }
    }

    fn pair() -> (Machine, Machine) {
        let (pc, nas) = (Machine::new("PC"), Machine::new("NAS"));
        pc.sees("NAS");
        nas.sees("PC");
        (pc, nas)
    }

    const T: i64 = 1_800_000_000_000;

    #[test]
    fn everything_travels_and_settles() {
        let (pc, nas) = pair();
        tags::create(&pc.idx, "Été", Some("#aabbcc")).unwrap();
        pc.tag(pc.dir("NAS", "a/b"), "Été", true);
        pc.tag(pc.dir("PC", "c"), "protected", true);
        pc.content("Été");
        roles::set(
            &nas.idx,
            nas.dir("NAS", "c"),
            Role::Backup,
            Some(nas.dir("PC", "a")),
        )
        .unwrap();
        triage::dismiss(&nas.idx, &triage::files_key(&"ab".repeat(32))).unwrap();
        triage::dismiss(&nas.idx, "photos:12").unwrap();
        assert!(nas.pull(&pc, T) > 0);
        assert!(pc.pull(&nas, T) > 0);
        assert_eq!((nas.tagged(), nas.contents()), (2, 1));
        let r = &roles::list(&pc.idx).unwrap()[0];
        assert_eq!(r.entry_id, pc.dir("NAS", "c"));
        assert_eq!(r.peer.as_ref().unwrap().entry_id, pc.dir("PC", "a"));
        assert_eq!(pc.dismissed(), 1, "ids of another index mean nothing");
        // Nothing left to say, however often they talk.
        for i in 1..4 {
            assert_eq!(nas.pull(&pc, T + i), 0);
            assert_eq!(pc.pull(&nas, T + i), 0);
        }
        // Taken back on the other machine.
        nas.tag(nas.dir("PC", "c"), "protected", false);
        triage::undismiss(&nas.idx, "*").unwrap();
        pc.pull(&nas, T + 10);
        assert_eq!((pc.tagged(), pc.dismissed()), (1, 0));
        // A deleted tag goes with its uses; made again, it is empty.
        tags::delete(&pc.idx, pc.tag_id("Été").unwrap()).unwrap();
        nas.pull(&pc, T + 20);
        assert_eq!(
            (nas.tag_id("Été"), nas.contents(), nas.tagged()),
            (None, 0, 0)
        );
        tags::create(&nas.idx, "Été", None).unwrap();
        pc.pull(&nas, T + 30);
        nas.pull(&pc, T + 31);
        assert!(pc.tag_id("Été").is_some());
        assert_eq!((pc.contents(), pc.tagged(), nas.tagged()), (0, 0, 0));
    }

    #[test]
    fn changes_are_noticed() {
        let (pc, _) = pair();
        let moved = |what: &str| {
            assert!(pending(&pc.idx).unwrap(), "{what}");
            capture_at(&pc.idx, "PC", T).unwrap();
            assert!(!pending(&pc.idx).unwrap(), "recording is not a change");
        };
        moved("never recorded");
        let c = pc.dir("PC", "c");
        pc.tag(c, "keep", true);
        moved("folder tagged");
        pc.tag(c, "keep", false);
        moved("untagged");
        roles::set(&pc.idx, c, Role::Archive, None).unwrap();
        moved("role");
        pc.idx
            .conn
            .execute("DELETE FROM entries WHERE id = ?1", [c])
            .unwrap();
        moved("its folder is gone");
        triage::dismiss(&pc.idx, &triage::files_key("abcd")).unwrap();
        moved("dismissed");
    }

    /// `cargo test --release -p gemello-core decisions::tests::speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed() {
        let (pc, nas) = pair();
        pc.idx
            .conn
            .execute_batch(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 100000)
                 INSERT INTO content_tags SELECT randomblob(32), 1, i, 1 FROM n;",
            )
            .unwrap();
        for what in ["first", "nothing new"] {
            let t = std::time::Instant::now();
            capture_at(&pc.idx, "PC", T).unwrap();
            println!("capture, {what}: {:?}", t.elapsed());
        }
        let t = std::time::Instant::now();
        let mut n = 0;
        loop {
            let (e, s) = position(&nas.idx, "PC").unwrap();
            let p = read(&pc.idx, "PC", "NAS", &e, s).unwrap();
            merge_at(&nas.idx, "NAS", "PC", &p, T).unwrap();
            n += p.decisions.len();
            if !p.more {
                break;
            }
        }
        println!("{n} decisions merged: {:?}", t.elapsed());
        assert_eq!(nas.contents(), 100_000);
    }

    #[test]
    fn the_latest_wins_both_ways() {
        let (pc, nas) = pair();
        let set = |m: &Machine, r| roles::set(&m.idx, m.dir("PC", "a"), r, None).unwrap();
        set(&pc, Role::Archive);
        capture_at(&pc.idx, "PC", T).unwrap();
        capture_at(&nas.idx, "NAS", T).unwrap();
        set(&nas, Role::Transit);
        capture_at(&nas.idx, "NAS", T + 5).unwrap();
        pc.pull(&nas, T + 9);
        nas.pull(&pc, T + 9);
        for m in [&pc, &nas] {
            assert_eq!(roles::list(&m.idx).unwrap()[0].role, Role::Transit);
        }
        // Even over a machine whose clock was ahead.
        roles::clear(&nas.idx, nas.dir("PC", "a")).unwrap();
        pc.pull(&nas, T + 1_000_000);
        set(&pc, Role::Important);
        nas.pull(&pc, T + 20);
        assert_eq!(roles::list(&nas.idx).unwrap()[0].role, Role::Important);
    }

    #[test]
    fn losing_a_machine_is_not_a_decision() {
        let (pc, nas) = pair();
        nas.tag(nas.dir("NAS", "a"), "keep", true);
        roles::set(
            &nas.idx,
            nas.dir("NAS", "c"),
            Role::Backup,
            Some(nas.dir("PC", "c")),
        )
        .unwrap();
        pc.pull(&nas, T);
        assert_eq!(pc.tagged(), 1);
        let node = sync::nodes(&pc.idx)
            .unwrap()
            .into_iter()
            .find(|n| n.device_id == "NAS")
            .unwrap();
        sync::remove_node(&pc.idx, node.id).unwrap();
        assert_eq!(pc.tagged(), 0);
        nas.pull(&pc, T + 5);
        assert_eq!(nas.tagged(), 1, "still there on its own machine");
        assert!(roles::list(&nas.idx).unwrap()[0].peer.is_some());
        // Back: applied again without asking anyone.
        pc.sees("NAS");
        capture_at(&pc.idx, "PC", T + 10).unwrap();
        assert_eq!(pc.tagged(), 1);
        assert!(roles::list(&pc.idx).unwrap()[0].peer.is_some());
        assert_eq!(nas.pull(&pc, T + 11), 0);
    }

    #[test]
    fn a_role_waits_for_its_other_folder() {
        let (pc, nas) = (Machine::new("PC"), Machine::new("NAS"));
        nas.sees("PC");
        roles::set(
            &nas.idx,
            nas.dir("PC", "a"),
            Role::Sync,
            Some(nas.dir("NAS", "a")),
        )
        .unwrap();
        pc.pull(&nas, T);
        assert!(roles::list(&pc.idx).unwrap()[0].peer.is_none());
        capture_at(&pc.idx, "PC", T + 1).unwrap();
        assert_eq!(nas.pull(&pc, T + 2), 0, "not a change of mind");
        pc.sees("NAS");
        capture_at(&pc.idx, "PC", T + 3).unwrap();
        assert!(roles::list(&pc.idx).unwrap()[0].peer.is_some());
        // Taking it off is one.
        roles::set(&pc.idx, pc.dir("PC", "a"), Role::Sync, None).unwrap();
        assert_eq!(nas.pull(&pc, T + 4), 1);
        assert!(roles::list(&nas.idx).unwrap()[0].peer.is_none());
    }

    #[test]
    fn a_renamed_folder_keeps_its_tag() {
        let (pc, nas) = pair();
        pc.tag(pc.dir("PC", "c"), "keep", true);
        nas.pull(&pc, T);
        for m in [&pc, &nas] {
            m.idx
                .conn
                .execute(
                    "UPDATE entries SET name = CAST('d' AS BLOB) WHERE id = ?1",
                    [m.dir("PC", "c")],
                )
                .unwrap();
        }
        nas.pull(&pc, T + 5);
        pc.pull(&nas, T + 6);
        assert_eq!((pc.tagged(), nas.tagged()), (1, 1));
        let live: i64 = pc
            .idx
            .conn
            .query_row(
                "SELECT count(*) FROM decisions WHERE value IS NOT NULL AND key LIKE '[\"folder%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(live, 1);
    }

    #[test]
    fn third_machines_stay_private_and_nonsense_is_ignored() {
        let (pc, nas) = pair();
        pc.sees("LAPTOP");
        pc.tag(pc.dir("LAPTOP", "a"), "keep", true);
        roles::set(
            &pc.idx,
            pc.dir("PC", "a"),
            Role::Backup,
            Some(pc.dir("LAPTOP", "a")),
        )
        .unwrap();
        capture_at(&pc.idx, "PC", T).unwrap();
        let p = read(&pc.idx, "PC", "NAS", "", 0).unwrap();
        assert!(!format!("{p:?}").contains("LAPTOP"));
        let bad = |key: &str, value: Option<&str>| Decision {
            key: key.into(),
            value: value.map(Into::into),
            stamp: T,
        };
        let page = Page {
            epoch: "e".into(),
            seq: 9,
            more: false,
            decisions: vec![
                bad(r#"["tag","protected"]"#, None),
                bad(r#"["tag","x"]"#, Some(r#"{"name":"other"}"#)),
                bad(r#"["role","PC","disk-PC","a"]"#, Some(r#"{"role":"boss"}"#)),
                bad(r#"["dismissed","photos:3"]"#, Some("{}")),
                bad(r#"["future","thing"]"#, Some("{}")),
                bad("garbage", None),
            ],
        };
        assert_eq!(merge_at(&nas.idx, "NAS", "PC", &page, T).unwrap(), 0);
        assert!(nas.tag_id("protected").is_some());
        assert_eq!(position(&nas.idx, "PC").unwrap(), ("e".into(), 9));
    }
}
