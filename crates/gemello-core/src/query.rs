//! Searching the index with criteria: `vacances type:vidéo taille>1G
//! doublon:oui sur:nas modifié<2022 étiquette:famille est:fichier`.
//!
//! Words without a key look in the names (all of them, `-mot` for none).
//! Keys are accepted in French and English, with or without accents.

use rusqlite::{ToSql, params_from_iter};
use serde::Serialize;

use crate::browse::{Copies, volume_names};
use crate::index::{Index, IndexError};
use crate::paths::{PathResolver, VolumeLocator};

/// Extensions of each kind of file (also in the web UI's `kinds.ts`).
pub const KINDS: &[(&str, &str)] = &[
    (
        "video",
        "mkv mp4 m4v mov avi wmv webm mpg mpeg ts m2ts mts flv 3gp vob ogv",
    ),
    (
        "image",
        "jpg jpeg png gif webp heic heif avif tif tiff bmp svg raw nef nrw cr2 cr3 arw srf sr2 dng orf rw2 raf pef srw x3f psd xcf",
    ),
    (
        "audio",
        "mp3 flac wav ogg opus m4a aac wma aiff aif alac ape mid midi",
    ),
    (
        "archive",
        "zip rar 7z tar gz tgz bz2 xz zst lz4 cab deb rpm apk jar",
    ),
    (
        "disk",
        "iso img dmg vhd vhdx vmdk qcow2 vdi cue msi exe appimage",
    ),
    (
        "doc",
        "pdf doc docx odt rtf txt md xls xlsx ods csv ppt pptx odp epub mobi pages numbers key",
    ),
    (
        "code",
        "rs ts js mjs py go java c h cpp hpp cs rb php sh json toml yaml yml xml html css svelte sql",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    #[default]
    Size,
    Name,
    Date,
}

/// One criterion as understood, for the interface to show (and to flag the
/// ones it could not use).
#[derive(Debug, Clone, Serialize)]
pub struct Term {
    pub text: String,
    /// name, type, size, date, dup, copies, on, tag, is.
    pub key: &'static str,
    /// Why it was not used: unknown_key, bad_value, no_disk, no_tag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub entry_id: i64,
    pub name: String,
    pub dir: bool,
    pub path: String,
    pub volume: String,
    pub size: u64,
    pub mtime: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copies: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub elsewhere: Vec<String>,
    pub online: bool,
    pub remote: bool,
    /// The folder it is in, to open it in the explorer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub terms: Vec<Term>,
    pub hits: Vec<Hit>,
    /// More matched than `limit`.
    pub more: bool,
}

/// Lower case, without accents (é → e), for keys and values.
pub(crate) fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'À' | 'Â' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            c => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// Splits on spaces, keeping "quoted words" together (quotes removed).
fn tokens(q: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in q.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn key_of(k: &str) -> Option<&'static str> {
    Some(match fold(k).as_str() {
        "type" | "kind" | "genre" => "type",
        "taille" | "size" | "poids" => "size",
        "modifie" | "modified" | "date" | "mtime" => "date",
        "doublon" | "doublons" | "dup" | "duplicate" | "double" => "dup",
        "copies" | "copie" | "copy" => "copies",
        "sur" | "on" | "disque" | "disk" | "machine" => "on",
        "etiquette" | "tag" | "label" => "tag",
        "est" | "is" => "is",
        "sauvegarde" | "sauvegardes" | "backup" | "backed" => "backup",
        "pris" | "prise" | "taken" | "shot" | "photographie" => "taken",
        "appareil" | "camera" | "device" => "camera",
        "artiste" | "artist" | "interprete" => "artist",
        "album" => "album",
        "duree" | "duration" | "length" | "longueur" => "duration",
        "lieu" | "gps" | "place" | "localise" | "located" => "place",
        _ => return None,
    })
}

/// `key<value`, `key:>=value`, `key:value`: the key, the comparison and the
/// value.
fn split(tok: &str) -> Option<(&str, &'static str, &str)> {
    let at = tok.find([':', '<', '>', '='])?;
    if at == 0 {
        return None;
    }
    let (k, rest) = tok.split_at(at);
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    for op in ["<=", ">=", "<", ">", "="] {
        if let Some(v) = rest.strip_prefix(op) {
            return Some((k, op, v));
        }
    }
    Some((k, "=", rest))
}

/// `1G`, `500M`, `2,5Go`, `100k`: bytes (powers of 1024).
fn size_of(v: &str) -> Option<i64> {
    let v = fold(v).replace(',', ".");
    let digits: String = v
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let n: f64 = digits.parse().ok()?;
    let unit = v[digits.len()..].trim_end_matches(['o', 'b', 'i']);
    let mult = match unit {
        "" => 1.0,
        "k" => 1024.0,
        "m" => 1024f64.powi(2),
        "g" => 1024f64.powi(3),
        "t" => 1024f64.powi(4),
        _ => return None,
    };
    Some((n * mult) as i64)
}

/// Days from 1970-01-01 to a civil date (proleptic Gregorian), Howard
/// Hinnant's algorithm.
pub(crate) fn civil_days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Seconds at the start of a year, month or day, and at the start of the
/// next one (`2022`, `2022-06`, `2022-06-15`), in UTC.
pub(crate) fn period(v: &str) -> Option<(i64, i64)> {
    let parts: Vec<i64> = v
        .split(['-', '/'])
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let days = civil_days;
    let (start, end) = match parts.as_slice() {
        [y] if (1900..3000).contains(y) => (days(*y, 1, 1), days(y + 1, 1, 1)),
        [y, m] if (1..=12).contains(m) => {
            let (ny, nm) = if *m == 12 { (y + 1, 1) } else { (*y, m + 1) };
            (days(*y, *m, 1), days(ny, nm, 1))
        }
        [y, m, d] if (1..=12).contains(m) && (1..=31).contains(d) => {
            let s = days(*y, *m, *d);
            (s, s + 1)
        }
        _ => return None,
    };
    Some((start * 86_400, end * 86_400))
}

fn kind_of(v: &str) -> Option<&'static str> {
    Some(match fold(v).trim_end_matches('s') {
        "video" | "film" => "video",
        "image" | "photo" | "picture" | "img" => "image",
        "audio" | "son" | "musique" | "music" | "sound" => "audio",
        "archive" | "zip" => "archive",
        "disque" | "disk" | "iso" | "installeur" | "installer" => "disk",
        "doc" | "document" | "texte" | "text" | "pdf" => "doc",
        "code" | "donnee" | "data" => "code",
        _ => return None,
    })
}

fn like_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

struct Sql {
    cond: Vec<String>,
    args: Vec<Box<dyn ToSql>>,
    ctes: Vec<String>,
}

impl Sql {
    fn arg(&mut self, v: impl ToSql + 'static) -> String {
        self.args.push(Box::new(v));
        format!("?{}", self.args.len())
    }
}

fn compare(op: &str) -> &'static str {
    match op {
        "<" => "<",
        "<=" => "<=",
        ">" => ">",
        ">=" => ">=",
        _ => "=",
    }
}

/// The conditions for `q` (and folder `under`); `None` when nothing in it
/// can be searched.
fn build(
    index: &Index,
    q: &str,
    under: Option<i64>,
) -> Result<(Option<Sql>, Vec<Term>), IndexError> {
    let mut sql = Sql {
        cond: Vec::new(),
        args: Vec::new(),
        ctes: Vec::new(),
    };
    let mut terms = Vec::new();
    let mut tagged_folders = false;
    for tok in tokens(q) {
        let mut term = Term {
            text: tok.clone(),
            key: "name",
            error: None,
        };
        match split(&tok).and_then(|(k, op, v)| key_of(k).map(|k| (k, op, v))) {
            None if tok.contains(':') && !tok.starts_with(':') => {
                term.error = Some("unknown_key");
            }
            None => {
                let (neg, word) = match tok.strip_prefix('-') {
                    Some(w) if !w.is_empty() => (true, w),
                    _ => (false, tok.as_str()),
                };
                let p = sql.arg(format!("%{}%", like_escape(word)));
                sql.cond.push(format!(
                    "{}CAST(e.name AS TEXT) LIKE {p} ESCAPE '\\'",
                    if neg { "NOT " } else { "" }
                ));
            }
            Some((key, op, v)) => {
                term.key = key;
                let ok = match key {
                    "type" => {
                        let kinds: Option<Vec<&str>> = v.split(',').map(kind_of).collect();
                        match kinds {
                            Some(kinds) if !kinds.is_empty() => {
                                let mut ors = Vec::new();
                                for k in kinds {
                                    let exts = KINDS.iter().find(|(n, _)| *n == k).map(|x| x.1);
                                    for ext in exts.unwrap_or("").split(' ') {
                                        let p = sql.arg(format!("%.{ext}"));
                                        ors.push(format!("lower(CAST(e.name AS TEXT)) LIKE {p}"));
                                    }
                                }
                                sql.cond
                                    .push(format!("(e.kind = 0 AND ({}))", ors.join(" OR ")));
                                true
                            }
                            _ => false,
                        }
                    }
                    "size" => match size_of(v) {
                        Some(n) => {
                            let p = sql.arg(n);
                            let op = if op == "=" { ">=" } else { compare(op) };
                            sql.cond
                                .push(format!("coalesce(d.total_bytes, e.size) {op} {p}"));
                            true
                        }
                        None => false,
                    },
                    "date" => match period(v) {
                        Some((start, end)) => {
                            let (s, e) = (start * 1_000_000_000, end * 1_000_000_000);
                            let c = match op {
                                "<" => format!("e.mtime < {}", sql.arg(s)),
                                "<=" => format!("e.mtime < {}", sql.arg(e)),
                                ">" => format!("e.mtime >= {}", sql.arg(e)),
                                ">=" => format!("e.mtime >= {}", sql.arg(s)),
                                _ => {
                                    let a = sql.arg(s);
                                    let b = sql.arg(e);
                                    format!("e.mtime >= {a} AND e.mtime < {b}")
                                }
                            };
                            sql.cond.push(format!("({c})"));
                            true
                        }
                        None => false,
                    },
                    "dup" => match fold(v).as_str() {
                        "oui" | "yes" | "o" | "y" | "1" | "vrai" | "true" => {
                            sql.cond.push("(e.kind = 0 AND g.phys > 1)".into());
                            true
                        }
                        "non" | "no" | "n" | "0" | "faux" | "false" => {
                            sql.cond
                                .push("(e.kind = 0 AND coalesce(g.phys, 1) <= 1)".into());
                            true
                        }
                        _ => false,
                    },
                    "copies" => match v.parse::<i64>() {
                        Ok(n) if n >= 1 => {
                            let p = sql.arg(n);
                            sql.cond.push(format!(
                                "(e.kind = 0 AND e.size > 0 AND coalesce(g.phys, 1) {} {p})",
                                compare(op)
                            ));
                            true
                        }
                        _ => false,
                    },
                    "on" => {
                        let want = fold(v);
                        let mut ids: Vec<i64> = Vec::new();
                        for vol in index.volumes()? {
                            let hay = fold(&format!(
                                "{} {} {}",
                                vol.display_name(),
                                vol.node,
                                vol.mount_hint.clone().unwrap_or_default()
                            ));
                            if hay.contains(&want) {
                                ids.push(vol.id);
                            }
                        }
                        if ids.is_empty() {
                            term.error = Some("no_disk");
                            sql.cond.push("0".into());
                        } else {
                            let list: Vec<String> = ids.into_iter().map(|i| sql.arg(i)).collect();
                            sql.cond
                                .push(format!("e.volume_id IN ({})", list.join(", ")));
                        }
                        true
                    }
                    "tag" => {
                        let want = fold(v);
                        let builtin = match want.as_str() {
                            "protege" | "protected" => Some("protected"),
                            "garder" | "a garder" | "keep" => Some("keep"),
                            _ => None,
                        };
                        let id: Option<i64> = index
                            .conn
                            .prepare("SELECT id, name, builtin FROM tags")?
                            .query_map([], |r| {
                                Ok((
                                    r.get::<_, i64>(0)?,
                                    r.get::<_, String>(1)?,
                                    r.get::<_, Option<String>>(2)?,
                                ))
                            })?
                            .filter_map(Result::ok)
                            .find(|(_, n, b)| {
                                fold(n) == want || (builtin.is_some() && b.as_deref() == builtin)
                            })
                            .map(|(id, _, _)| id);
                        match id {
                            Some(id) => {
                                let p = sql.arg(id);
                                let mut c = format!(
                                    "e.full_h IN (SELECT full_h FROM content_tags WHERE tag_id = {p})"
                                );
                                // Folders tagged, and all they hold (the first
                                // tag only: one recursive walk).
                                if !tagged_folders {
                                    tagged_folders = true;
                                    sql.ctes.push(format!(
                                        "tagged(id) AS (SELECT entry_id FROM dir_tags WHERE tag_id = {p}
                                         UNION SELECT x.id FROM entries x JOIN tagged ON x.parent_id = tagged.id)"
                                    ));
                                    c.push_str(" OR e.id IN (SELECT id FROM tagged)");
                                }
                                sql.cond.push(format!("({c})"));
                            }
                            None => {
                                term.error = Some("no_tag");
                                sql.cond.push("0".into());
                            }
                        }
                        true
                    }
                    "is" => match fold(v).as_str() {
                        "dossier" | "dir" | "folder" | "repertoire" => {
                            sql.cond.push("e.kind = 1".into());
                            true
                        }
                        "fichier" | "file" => {
                            sql.cond.push("e.kind = 0".into());
                            true
                        }
                        "abime" | "endommage" | "damaged" | "corrupt" | "corrompu" => {
                            sql.cond.push(
                                "EXISTS (SELECT 1 FROM integrity i WHERE i.entry_id = e.id AND i.expected = e.full_h)"
                                    .into(),
                            );
                            true
                        }
                        _ => false,
                    },
                    "taken" => match period(v) {
                        Some((start, end)) => {
                            let c = match op {
                                "<" => format!("m.taken < {}", sql.arg(start)),
                                "<=" => format!("m.taken < {}", sql.arg(end)),
                                ">" => format!("m.taken >= {}", sql.arg(end)),
                                ">=" => format!("m.taken >= {}", sql.arg(start)),
                                _ => {
                                    let a = sql.arg(start);
                                    let b = sql.arg(end);
                                    format!("m.taken >= {a} AND m.taken < {b}")
                                }
                            };
                            sql.cond.push(format!(
                                "EXISTS (SELECT 1 FROM meta m WHERE m.entry_id = e.id AND {c})"
                            ));
                            true
                        }
                        None => false,
                    },
                    "camera" | "artist" | "album" => {
                        let p = sql.arg(format!("%{}%", like_escape(v)));
                        sql.cond.push(format!(
                            "EXISTS (SELECT 1 FROM meta m WHERE m.entry_id = e.id
                               AND m.{key} LIKE {p} ESCAPE '\\')"
                        ));
                        true
                    }
                    "duration" => match crate::media::duration_of(v) {
                        Some(secs) => {
                            let p = sql.arg(secs);
                            let op = if op == "=" { ">=" } else { compare(op) };
                            sql.cond.push(format!(
                                "EXISTS (SELECT 1 FROM meta m WHERE m.entry_id = e.id
                                   AND m.duration {op} {p})"
                            ));
                            true
                        }
                        None => false,
                    },
                    "place" => match fold(v).as_str() {
                        "oui" | "yes" | "o" | "y" | "1" | "vrai" | "true" => {
                            sql.cond.push(
                                "EXISTS (SELECT 1 FROM meta m WHERE m.entry_id = e.id AND m.lat IS NOT NULL)"
                                    .into(),
                            );
                            true
                        }
                        "non" | "no" | "n" | "0" | "faux" | "false" => {
                            sql.cond.push(
                                "NOT EXISTS (SELECT 1 FROM meta m WHERE m.entry_id = e.id AND m.lat IS NOT NULL)"
                                    .into(),
                            );
                            true
                        }
                        _ => false,
                    },
                    // A copy on another disk (not just another folder).
                    "backup" => match fold(v).as_str() {
                        "oui" | "yes" | "o" | "y" | "1" | "vrai" | "true" => {
                            sql.cond.push(
                                "(e.kind = 0 AND e.full_h IS NOT NULL AND EXISTS (SELECT 1 FROM entries o
                                   WHERE o.full_h = e.full_h AND o.kind = 0 AND o.volume_id <> e.volume_id))"
                                    .into(),
                            );
                            true
                        }
                        // Sure only: a file of that size elsewhere, not
                        // fingerprinted yet, may be a copy.
                        "non" | "no" | "n" | "0" | "faux" | "false" => {
                            sql.cond.push(
                                "(e.kind = 0 AND e.size > 0 AND NOT EXISTS (SELECT 1 FROM entries o
                                   WHERE o.kind = 0 AND o.size = e.size AND o.volume_id <> e.volume_id
                                     AND (e.full_h IS NULL OR o.full_h IS NULL OR o.full_h = e.full_h)))"
                                    .into(),
                            );
                            true
                        }
                        _ => false,
                    },
                    _ => false,
                };
                if !ok {
                    term.error = Some("bad_value");
                }
            }
        }
        terms.push(term);
    }
    let usable = terms.iter().any(|t| t.error.is_none());
    if !usable && under.is_none() {
        return Ok((None, terms));
    }
    if let Some(dir) = under {
        let p = sql.arg(dir);
        sql.ctes.push(format!(
            "inside(id) AS (SELECT {p} UNION ALL SELECT x.id FROM entries x JOIN inside ON x.parent_id = inside.id WHERE x.kind = 1)"
        ));
        sql.cond
            .push("e.parent_id IN (SELECT id FROM inside)".into());
    }
    Ok((Some(sql), terms))
}

fn from_where(sql: &Sql) -> String {
    format!(
        " FROM entries e
         LEFT JOIN dir_digests d ON d.entry_id = e.id
         LEFT JOIN dup_groups g ON g.full_h = e.full_h
         WHERE e.parent_id IS NOT NULL AND e.kind IN (0, 1){}",
        sql.cond
            .iter()
            .map(|c| format!(" AND {c}"))
            .collect::<String>()
    )
}

fn with(sql: &Sql) -> String {
    if sql.ctes.is_empty() {
        String::new()
    } else {
        format!("WITH RECURSIVE {} ", sql.ctes.join(", "))
    }
}

/// How many entries match `q`, and their size.
pub fn count(index: &Index, q: &str, under: Option<i64>) -> Result<(u64, u64), IndexError> {
    let (Some(sql), _) = build(index, q, under)? else {
        return Ok((0, 0));
    };
    let text = format!(
        "{}SELECT COUNT(*), coalesce(SUM(coalesce(d.total_bytes, e.size)), 0){}",
        with(&sql),
        from_where(&sql)
    );
    Ok(index
        .conn
        .query_row(&text, params_from_iter(sql.args.iter()), |r| {
            Ok((
                r.get::<_, i64>(0)?.max(0) as u64,
                r.get::<_, i64>(1)?.max(0) as u64,
            ))
        })?)
}

/// Entries matching `q`, inside folder `under` if given.
pub fn find(
    index: &Index,
    q: &str,
    under: Option<i64>,
    order: Order,
    limit: usize,
) -> Result<Found, IndexError> {
    let (sql, terms) = build(index, q, under)?;
    let Some(mut sql) = sql else {
        return Ok(Found {
            terms,
            hits: Vec::new(),
            more: false,
        });
    };
    let names = volume_names(index)?;
    let order_by = match order {
        Order::Size => "coalesce(d.total_bytes, e.size) DESC",
        Order::Name => "lower(CAST(e.name AS TEXT))",
        Order::Date => "e.mtime DESC",
    };
    let lim = sql.arg(limit as i64 + 1);
    let text = format!(
        "{}SELECT e.id, e.volume_id, e.parent_id, e.name, e.kind,
                coalesce(d.total_bytes, e.size), e.mtime, e.partial_h, e.full_h{}
         ORDER BY {order_by}, e.id
         LIMIT {lim}",
        with(&sql),
        from_where(&sql),
    );
    type Row = (
        i64,
        i64,
        i64,
        Vec<u8>,
        i64,
        i64,
        i64,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
    );
    let mut rows: Vec<Row> = index
        .conn
        .prepare(&text)?
        .query_map(params_from_iter(sql.args.iter()), |r| {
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
        })?
        .collect::<Result<_, _>>()?;
    let more = rows.len() > limit;
    rows.truncate(limit);

    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let counter = Copies {
        index,
        names: &names,
    };
    let mut hits = Vec::with_capacity(rows.len());
    for (id, vol, parent, name, kind, size, mtime, partial, full) in rows {
        let loc = locator.locate(vol, &resolver.child(parent, &name)?);
        let (copies, elsewhere) = if kind == 0 {
            counter.of(vol, size, partial.as_deref(), full.as_deref())?
        } else {
            (None, Vec::new())
        };
        hits.push(Hit {
            entry_id: id,
            name: String::from_utf8_lossy(&name).into_owned(),
            dir: kind == 1,
            path: loc.path,
            volume: names.get(&vol).cloned().unwrap_or_default(),
            size: size.max(0) as u64,
            mtime,
            copies,
            elsewhere,
            online: loc.online,
            remote: loc.remote,
            parent: Some(parent),
        });
    }
    Ok(Found { terms, hits, more })
}

/// A search kept under a name (the explorer's side bar).
#[derive(Debug, Clone, Serialize, serde::Deserialize, PartialEq)]
pub struct Saved {
    pub name: String,
    pub query: String,
}

const SAVED: &str = "saved_searches";

pub fn saved(index: &Index) -> Result<Vec<Saved>, IndexError> {
    Ok(crate::settings::get(index, SAVED)?.unwrap_or_default())
}

pub fn set_saved(index: &Index, list: &[Saved]) -> Result<(), IndexError> {
    crate::settings::set(index, SAVED, &list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn criteria_are_read() {
        assert_eq!(split("taille>1G"), Some(("taille", ">", "1G")));
        assert_eq!(split("taille:>=2,5Go"), Some(("taille", ">=", "2,5Go")));
        assert_eq!(split("doublon:oui"), Some(("doublon", "=", "oui")));
        assert_eq!(key_of("Modifié"), Some("date"));
        assert_eq!(size_of("1G"), Some(1 << 30));
        assert_eq!(size_of("2,5Mo"), Some(2_621_440));
        assert_eq!(size_of("12"), Some(12));
        assert_eq!(size_of("3x"), None);
        assert_eq!(period("1970"), Some((0, 365 * 86_400)));
        assert_eq!(period("2024-02").map(|(a, b)| (b - a) / 86_400), Some(29));
        assert_eq!(kind_of("Vidéos"), Some("video"));
        assert_eq!(
            tokens(r#"type:photo "mes vacances" -tmp"#),
            vec!["type:photo", "mes vacances", "-tmp"]
        );
    }
}
