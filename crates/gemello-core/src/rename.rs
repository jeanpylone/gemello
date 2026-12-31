//! Renaming many files at once: names made from a pattern (`{date} {name}`),
//! shown before anything happens, then run as one operation that can be
//! undone (see [`crate::ops`]).
//!
//! Extensions never change. Files of one folder that differ only by their
//! extension (a RAW, its JPEG and its sidecar) are one item: they keep a
//! common name.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{OsStr, OsString};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::index::Index;
use crate::media::{self, Meta};
use crate::ops::{OpError, valid_name};
use crate::util::{civil, local_time, now_secs};

/// Files renamed by one operation, at most.
pub const MAX: usize = 5000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    #[default]
    Name,
    /// Date taken, or of the file.
    Date,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Case {
    #[default]
    Keep,
    Lower,
    Upper,
}

/// What to rename, and how.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Request {
    /// These files…
    #[serde(default)]
    pub entries: Vec<i64>,
    /// … or every file right inside this folder,
    #[serde(default)]
    pub folder: Option<i64>,
    /// except these.
    #[serde(default)]
    pub except: Vec<i64>,
    /// `{name}` when empty.
    #[serde(default)]
    pub pattern: String,
    /// Replaced in the current name, before the pattern.
    #[serde(default)]
    pub find: String,
    #[serde(default)]
    pub replace: String,
    /// The first `{n}`.
    #[serde(default = "one")]
    pub start: u32,
    #[serde(default)]
    pub order: Order,
    #[serde(default)]
    pub case: Case,
}

fn one() -> u32 {
    1
}

/// A file and the name it would get.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Line {
    pub entry_id: i64,
    pub from: String,
    /// The same as `from`: nothing to do.
    pub to: String,
    /// The name cannot be used.
    pub invalid: bool,
}

/// One renaming, as queued.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub entry: i64,
    pub from: String,
    pub to: String,
}

#[derive(Debug, PartialEq)]
enum Part {
    Text(String),
    /// `{n:3}`: at least that many digits (0: as many as needed).
    Count(usize),
    Field(Field),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Field {
    Name,
    Date,
    Time,
    Year,
    Month,
    Day,
    Folder,
    Camera,
    Artist,
    Album,
    Title,
    Track,
}

fn parse(pattern: &str) -> Result<Vec<Part>, String> {
    let mut out = Vec::new();
    let mut rest = pattern;
    while let Some(i) = rest.find('{') {
        if i > 0 {
            out.push(Part::Text(rest[..i].into()));
        }
        let Some(j) = rest[i..].find('}') else {
            return Err("a { without its }".into());
        };
        let word = rest[i + 1..i + j].trim().to_lowercase();
        out.push(match word.as_str() {
            "n" => Part::Count(0),
            "name" => Part::Field(Field::Name),
            "date" => Part::Field(Field::Date),
            "time" => Part::Field(Field::Time),
            "year" => Part::Field(Field::Year),
            "month" => Part::Field(Field::Month),
            "day" => Part::Field(Field::Day),
            "folder" => Part::Field(Field::Folder),
            "camera" => Part::Field(Field::Camera),
            "artist" => Part::Field(Field::Artist),
            "album" => Part::Field(Field::Album),
            "title" => Part::Field(Field::Title),
            "track" => Part::Field(Field::Track),
            w => match w.strip_prefix("n:").and_then(|d| d.parse().ok()) {
                Some(d @ 1..=9) => Part::Count(d),
                _ => return Err(format!("unknown field {{{word}}}")),
            },
        });
        rest = &rest[i + j + 1..];
    }
    if !rest.is_empty() {
        out.push(Part::Text(rest.into()));
    }
    Ok(out)
}

/// A value written by a tag or a camera, fit for a file name on any system.
fn clean(v: &str) -> String {
    v.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// "photo.jpg" is "photo" and ".jpg"; ".profile" has no extension.
fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

struct File {
    id: i64,
    parent: i64,
    name: String,
    mtime: i64,
}

fn files(index: &Index, r: &Request) -> Result<Vec<File>, OpError> {
    let except: HashSet<i64> = r.except.iter().copied().collect();
    let mut out: Vec<File> = Vec::new();
    // A name that is not UTF-8 could not be put back: left alone.
    let mut push = |row: Option<(i64, Option<i64>, Vec<u8>, i64)>| {
        if let Some((id, Some(parent), name, mtime)) = row
            && !except.contains(&id)
            && let Ok(name) = String::from_utf8(name)
        {
            out.push(File {
                id,
                parent,
                name,
                mtime,
            });
        }
    };
    let get = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?));
    match r.folder {
        Some(dir) => {
            let mut stmt = index.conn.prepare(
                "SELECT id, parent_id, name, mtime FROM entries WHERE parent_id = ?1 AND kind = 0
                 LIMIT ?2",
            )?;
            for row in stmt.query_map(params![dir, MAX as i64 + 1], get)? {
                push(Some(row?));
            }
        }
        None => {
            let mut stmt = index.conn.prepare(
                "SELECT id, parent_id, name, mtime FROM entries WHERE id = ?1 AND kind = 0",
            )?;
            let mut seen = HashSet::new();
            for id in r.entries.iter().take(MAX + 1) {
                if seen.insert(id) {
                    push(stmt.query_row([id], get).optional()?);
                }
            }
        }
    }
    if out.len() > MAX {
        return Err(OpError::Invalid(format!(
            "too many files at once ({MAX} at most)"
        )));
    }
    Ok(out)
}

/// Digits compared as numbers: `img2` before `img10`.
fn natural(name: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let mut chars = name.chars().flat_map(char::to_lowercase).peekable();
    while chars.peek().is_some() {
        let mut text = String::new();
        while let Some(c) = chars.next_if(|c| !c.is_ascii_digit()) {
            text.push(c);
        }
        let mut n = 0u64;
        while let Some(c) = chars.next_if(char::is_ascii_digit) {
            n = n
                .saturating_mul(10)
                .saturating_add(u64::from(c as u8 - b'0'));
        }
        out.push((text, n));
    }
    out
}

/// Files with one name but for their extension, renamed together.
struct Group {
    files: Vec<File>,
    meta: Meta,
    /// Civil time.
    when: i64,
}

/// The names the files would get, in order. Nothing is changed.
pub fn preview(index: &Index, r: &Request) -> Result<Vec<Line>, OpError> {
    let parts = parse(if r.pattern.trim().is_empty() {
        "{name}"
    } else {
        r.pattern.trim()
    })
    .map_err(OpError::Invalid)?;
    let mut groups: Vec<Group> = Vec::new();
    let mut by_stem: HashMap<(i64, String), usize> = HashMap::new();
    for f in files(index, r)? {
        let key = (f.parent, split(&f.name).0.to_string());
        let g = *by_stem.entry(key).or_insert_with(|| {
            groups.push(Group {
                files: Vec::new(),
                meta: Meta::default(),
                when: 0,
            });
            groups.len() - 1
        });
        groups[g].files.push(f);
    }
    for g in &mut groups {
        g.files.sort_by(|a, b| a.name.cmp(&b.name));
        for f in &g.files {
            let Some(m) = media::of(index, f.id)? else {
                continue;
            };
            // The first that knows says it for all.
            let t = &mut g.meta;
            t.taken = t.taken.or(m.taken);
            t.camera = t.camera.take().or(m.camera);
            t.artist = t.artist.take().or(m.artist);
            t.album = t.album.take().or(m.album);
            t.title = t.title.take().or(m.title);
            t.track = t.track.or(m.track);
        }
        let file = g.files.iter().map(|f| f.mtime).min().unwrap_or(0);
        g.when = g
            .meta
            .taken
            .unwrap_or_else(|| local_time(file.div_euclid(1_000_000_000)));
    }
    groups.sort_by_cached_key(|g| {
        (
            if r.order == Order::Date { g.when } else { 0 },
            natural(&g.files[0].name),
            g.files[0].id,
        )
    });

    let last = r.start as usize + groups.len().saturating_sub(1);
    let digits = last.to_string().len();
    let moving: HashSet<i64> = groups.iter().flat_map(|g| &g.files).map(|f| f.id).collect();
    // Names in use in each folder, whatever their case: disks may ignore it.
    let mut taken: HashMap<i64, HashSet<String>> = HashMap::new();
    let mut folder_names: HashMap<i64, String> = HashMap::new();
    for g in &groups {
        let dir = g.files[0].parent;
        if taken.contains_key(&dir) {
            continue;
        }
        let mut stmt = index
            .conn
            .prepare_cached("SELECT id, name FROM entries WHERE parent_id = ?1")?;
        let mut names = HashSet::new();
        for row in stmt.query_map([dir], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))
        })? {
            let (id, name) = row?;
            if !moving.contains(&id) {
                names.insert(String::from_utf8_lossy(&name).to_lowercase());
            }
        }
        taken.insert(dir, names);
        let name: Vec<u8> =
            index
                .conn
                .query_row("SELECT name FROM entries WHERE id = ?1", [dir], |r| {
                    r.get(0)
                })?;
        folder_names.insert(dir, String::from_utf8_lossy(&name).into_owned());
    }

    let mut out = Vec::new();
    for (i, g) in groups.iter().enumerate() {
        let dir = g.files[0].parent;
        let old = split(&g.files[0].name).0;
        let current = if r.find.is_empty() {
            old.to_string()
        } else {
            old.replace(&r.find, &r.replace)
        };
        let (y, m, d) = civil(g.when);
        let secs = g.when.rem_euclid(86_400);
        let mut stem = String::new();
        for p in &parts {
            match p {
                Part::Text(t) => stem.push_str(t),
                Part::Count(w) => {
                    let w = if *w == 0 { digits } else { *w };
                    stem.push_str(&format!("{:0w$}", r.start as usize + i));
                }
                Part::Field(f) => {
                    let text = |v: &Option<String>| clean(v.as_deref().unwrap_or_default());
                    stem.push_str(&match f {
                        Field::Name => current.clone(),
                        Field::Date => format!("{y:04}-{m:02}-{d:02}"),
                        Field::Time => {
                            format!("{:02}-{:02}-{:02}", secs / 3600, secs / 60 % 60, secs % 60)
                        }
                        Field::Year => format!("{y:04}"),
                        Field::Month => format!("{m:02}"),
                        Field::Day => format!("{d:02}"),
                        Field::Folder => clean(&folder_names[&dir]),
                        Field::Camera => text(&g.meta.camera),
                        Field::Artist => text(&g.meta.artist),
                        Field::Album => text(&g.meta.album),
                        Field::Title => text(&g.meta.title),
                        Field::Track => g.meta.track.map(|t| format!("{t:02}")).unwrap_or_default(),
                    });
                }
            }
        }
        // A missing field leaves its separators behind.
        let stem = match r.case {
            _ if stem == old => stem,
            Case::Keep => tidy(&stem),
            Case::Lower => tidy(&stem).to_lowercase(),
            Case::Upper => tidy(&stem).to_uppercase(),
        };
        let invalid = stem.is_empty() || g.files.iter().any(|f| !valid_name(&named(&stem, 1, f)));
        let names = taken.entry(dir).or_default();
        // Already used: `name_2`, the same for every file of the group.
        let nth = (1..)
            .find(|&n| {
                g.files
                    .iter()
                    .all(|f| !names.contains(&named(&stem, n, f).to_lowercase()))
            })
            .unwrap_or(1);
        for f in &g.files {
            let to = if invalid {
                f.name.clone()
            } else {
                named(&stem, nth, f)
            };
            names.insert(to.to_lowercase());
            out.push(Line {
                entry_id: f.id,
                from: f.name.clone(),
                to,
                invalid,
            });
        }
    }
    Ok(out)
}

fn named(stem: &str, n: u32, f: &File) -> String {
    let ext = split(&f.name).1;
    if n < 2 {
        format!("{stem}{ext}")
    } else {
        format!("{stem}_{n}{ext}")
    }
}

/// No separator left at either end, no double space.
fn tidy(s: &str) -> String {
    let s = s.trim_matches([' ', '-', '_']);
    s.split(' ')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Queues the renaming of every file whose name changes, as one operation.
pub fn queue(index: &Index, r: &Request) -> Result<i64, OpError> {
    let items: Vec<Item> = preview(index, r)?
        .into_iter()
        .filter(|l| !l.invalid && l.from != l.to)
        .map(|l| Item {
            entry: l.entry_id,
            from: l.from,
            to: l.to,
        })
        .collect();
    if items.is_empty() {
        return Err(OpError::Invalid("no name changes".into()));
    }
    let src = match r.folder {
        Some(f) => crate::browse::details(index, f)?.map(|d| d.path),
        None => crate::browse::details(index, items[0].entry)?.map(|d| d.path),
    };
    index.conn.execute(
        "INSERT INTO ops (kind, src, items, status, created) VALUES ('renames', ?1, ?2, 'queued', ?3)",
        params![
            src,
            serde_json::to_string(&items).unwrap_or_default(),
            now_secs()
        ],
    )?;
    Ok(index.conn.last_insert_rowid())
}

/// One renaming on the disk.
#[derive(Debug, PartialEq)]
pub(crate) struct Step {
    /// Which file.
    pub item: usize,
    pub to: OsString,
    /// It has its final name then (else a temporary one).
    pub last: bool,
}

/// The order in which files of one folder take their names, so that a name
/// is free when it is taken: `a → b` waits for `b → c`; in a circle
/// (`a → b`, `b → a`) one goes through a temporary name.
pub(crate) fn steps(names: &[(OsString, OsString)]) -> Vec<Step> {
    let mut holds: HashMap<&OsStr, usize> = names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.0.as_os_str(), i))
        .collect();
    let wants: HashMap<&OsStr, usize> = names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.1.as_os_str(), i))
        .collect();
    let mut done = vec![false; names.len()];
    let mut out = Vec::new();
    let mut ready: VecDeque<usize> = VecDeque::new();
    for (i, (from, to)) in names.iter().enumerate() {
        if from == to {
            done[i] = true; // stays, and keeps its name
        } else if !holds.contains_key(to.as_os_str()) {
            ready.push_back(i);
        }
    }
    let mut next = 0;
    loop {
        while let Some(i) = ready.pop_front() {
            if std::mem::replace(&mut done[i], true) {
                continue;
            }
            out.push(Step {
                item: i,
                to: names[i].1.clone(),
                last: true,
            });
            let from = names[i].0.as_os_str();
            if holds.get(from) == Some(&i) {
                holds.remove(from);
                ready.extend(wants.get(from));
            }
        }
        while next < names.len() && done[next] {
            next += 1;
        }
        if next == names.len() {
            return out;
        }
        // A circle: this one steps aside, whoever wants its name goes on.
        let mut tmp = OsString::from(".");
        tmp.push(&names[next].1);
        tmp.push(".gemello-part");
        out.push(Step {
            item: next,
            to: tmp,
            last: false,
        });
        let from = names[next].0.as_os_str();
        holds.remove(from);
        match wants.get(from) {
            Some(&w) => ready.push_back(w),
            // Nobody waits for it (a name wanted twice): not a circle.
            None => ready.push_back(next),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        assert_eq!(
            parse("{date} {n:3}").unwrap(),
            [
                Part::Field(Field::Date),
                Part::Text(" ".into()),
                Part::Count(3)
            ]
        );
        assert!(parse("{date").is_err());
        assert!(parse("{nope}").is_err());
        assert_eq!(clean("AC/DC: live"), "AC-DC- live");
        assert_eq!(tidy(" - a  b_"), "a b");
        assert_eq!(split(".profile"), (".profile", ""));
        assert!(natural("img2.jpg") < natural("IMG10.jpg"));
    }

    /// Runs the steps on a set of names, as a disk would.
    fn play(names: &[(&str, &str)]) -> Vec<Step> {
        let n: Vec<(OsString, OsString)> = names
            .iter()
            .map(|(a, b)| (OsString::from(a), OsString::from(b)))
            .collect();
        let steps = steps(&n);
        let mut disk: HashMap<OsString, usize> = n
            .iter()
            .enumerate()
            .map(|(i, x)| (x.0.clone(), i))
            .collect();
        let mut now: Vec<OsString> = n.iter().map(|x| x.0.clone()).collect();
        for s in &steps {
            assert!(!disk.contains_key(&s.to), "{:?} is in the way", s.to);
            assert_eq!(disk.remove(&now[s.item]), Some(s.item));
            disk.insert(s.to.clone(), s.item);
            now[s.item] = s.to.clone();
        }
        for (i, x) in n.iter().enumerate() {
            assert_eq!(now[i], x.1);
        }
        steps
    }

    #[test]
    fn names_that_wait_for_each_other() {
        assert_eq!(play(&[("a", "b"), ("b", "c"), ("c", "d")]).len(), 3);
        assert_eq!(play(&[("a", "b"), ("b", "a")]).len(), 3);
        let two_circles = [("a", "b"), ("b", "c"), ("c", "a"), ("x", "y"), ("y", "x")];
        assert_eq!(play(&two_circles).len(), 7);
        assert_eq!(play(&[("a", "a"), ("b", "c")]).len(), 1);
        assert!(play(&[]).is_empty());
    }
}
