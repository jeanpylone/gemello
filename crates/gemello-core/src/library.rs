//! The media library as people look for things: photos by year and by
//! camera, bursts shown as one, places on a map, and songs kept in several
//! qualities. Built from what files say of themselves ([`crate::media`]).
//!
//! The dates, cameras and places of all the photos fit in memory: they are
//! read once ([`timeline`]), then every filter and page is answered from it.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use rusqlite::OptionalExtension;
use serde::Serialize;

use crate::index::{Index, IndexError};
use crate::media::{self, Criteria, DiskCount, FormatCount, Month, Shot};
use crate::paths::{PathResolver, VolumeLocator};
use crate::query::fold;

/// Photos of a burst follow each other within this many seconds…
const BURST_GAP: i64 = 2;
/// …and are at least this many.
const BURST_MIN: usize = 3;
/// Pictures without a date taken under this many pixels are icons, buttons,
/// textures: not shown unless asked for.
const SMALL: i64 = 500_000;
/// Versions of a song last the same time, give or take (seconds).
const SAME_LENGTH: f64 = 3.0;

#[derive(Debug, Clone, Copy)]
struct Point {
    id: i64,
    when: i64,
    /// Index in [`Timeline::cameras`]; 0: unknown.
    camera: u32,
    place: Option<(f64, f64)>,
    small: bool,
    /// In a hidden folder or one of the system or of an application.
    system: bool,
    /// 1 + index in [`Timeline::bursts`]; 0: none.
    burst: u32,
    taken: bool,
    /// Has other copies.
    dup: bool,
    /// Index in [`Timeline::formats`].
    format: u16,
    volume: i64,
    size: i64,
    /// Width and height; 0: unknown.
    sides: (u32, u32),
    /// 0: unknown.
    seconds: f32,
}

/// Every photo (or video), newest first.
#[derive(Debug, Default)]
pub struct Timeline {
    points: Vec<Point>,
    cameras: Vec<String>,
    formats: Vec<String>,
    /// Entries of each burst, oldest first.
    bursts: Vec<Vec<i64>>,
}

/// What to show of a timeline.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub year: Option<i64>,
    /// `Some("")`: those that do not say.
    pub camera: Option<String>,
    /// West, south, east, north (degrees).
    pub area: Option<[f64; 4]>,
    /// Small pictures without a date too.
    pub small: bool,
    /// Those of hidden, system and application folders too.
    pub system: bool,
    /// Width times height.
    pub min_pixels: Option<u64>,
    pub max_pixels: Option<u64>,
    /// The longest side.
    pub min_side: Option<u32>,
    pub max_side: Option<u32>,
    /// With the date it was taken, or without.
    pub dated: Option<bool>,
    pub file: Criteria,
}

#[derive(Debug, Serialize)]
pub struct YearCount {
    pub year: i64,
    pub count: u64,
}

#[derive(Debug, Serialize)]
pub struct CameraCount {
    /// Empty: unknown.
    pub camera: String,
    pub count: u64,
}

#[derive(Debug, Serialize)]
pub struct Item {
    #[serde(flatten)]
    pub shot: Shot,
    /// Photos of the burst it stands for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub burst: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct Page {
    pub years: Vec<YearCount>,
    pub cameras: Vec<CameraCount>,
    pub formats: Vec<FormatCount>,
    pub disks: Vec<DiskCount>,
    pub months: Vec<Month>,
    pub items: Vec<Item>,
    /// Those that match (each photo of a burst counts).
    pub total: u64,
    /// Where the next page starts; absent on the last one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<(i64, i64)>,
    /// Small pictures left out.
    pub small: u64,
    /// Those of hidden, system and application folders left out.
    pub system: u64,
    /// Those that match and have a place.
    pub located: u64,
}

/// Photos taken close to each other, on the map.
#[derive(Debug, Serialize)]
pub struct Place {
    pub lat: f64,
    pub lon: f64,
    pub count: u64,
    /// The newest one, to show.
    pub entry_id: i64,
    /// West, south, east, north.
    pub area: [f64; 4],
}

/// The civil year and month of `secs`.
fn year_month(secs: i64) -> (i64, u32) {
    let (y, m, _) = crate::util::civil(secs);
    (y, m)
}

/// Reads the dates, cameras and places of every photo (or video).
pub fn timeline(index: &Index, video: bool) -> Result<Timeline, IndexError> {
    struct Raw {
        p: Point,
        parent: i64,
        /// The name without its extension: a RAW and its JPEG are one photo.
        stem: u64,
    }
    let mut cameras = vec![String::new()];
    let mut by_name: HashMap<String, u32> = HashMap::new();
    let mut formats: Vec<String> = Vec::new();
    let mut by_ext: HashMap<String, u16> = HashMap::new();
    let mut raw: Vec<Raw> = Vec::new();
    {
        let mut stmt = index.conn.prepare(
            "SELECT e.id, e.parent_id, e.name, m.taken, e.mtime / 1000000000, m.camera,
                    m.lat, m.lon, m.width, m.height, m.duration, e.size, e.volume_id,
                    EXISTS (SELECT 1 FROM dup_groups d WHERE d.full_h = e.full_h)
             FROM meta m JOIN entries e ON e.id = m.entry_id
             WHERE m.kind = ?1 AND NOT e.ignored",
        )?;
        let mut rows = stmt.query([if video { 3 } else { 1 }])?;
        while let Some(r) = rows.next()? {
            let taken: Option<i64> = r.get(3)?;
            let camera = match r.get::<_, Option<String>>(5)? {
                None => 0,
                Some(c) => *by_name.entry(c.clone()).or_insert_with(|| {
                    cameras.push(c);
                    cameras.len() as u32 - 1
                }),
            };
            let (w, h): (Option<i64>, Option<i64>) = (r.get(8)?, r.get(9)?);
            let name = r.get_ref(2)?.as_blob().unwrap_or_default();
            let ext = crate::query::format_of(name);
            let format = match by_ext.get(&ext) {
                Some(&i) => i,
                None => {
                    // More than 65,535 formats: nonsense names, all as one.
                    let i = u16::try_from(formats.len()).unwrap_or(u16::MAX);
                    if i < u16::MAX {
                        formats.push(ext.clone());
                        by_ext.insert(ext, i);
                    }
                    i.min(formats.len() as u16 - 1)
                }
            };
            let side = |v: Option<i64>| v.and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
            let end = name.iter().rposition(|&b| b == b'.').unwrap_or(name.len());
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            name[..end].to_ascii_lowercase().hash(&mut hash);
            raw.push(Raw {
                parent: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                stem: hash.finish(),
                p: Point {
                    id: r.get(0)?,
                    when: taken.map_or_else(|| r.get(4), Ok)?,
                    camera,
                    place: r.get::<_, Option<f64>>(6)?.zip(r.get::<_, Option<f64>>(7)?),
                    small: !video
                        && taken.is_none()
                        && w.zip(h).is_some_and(|(w, h)| w * h < SMALL),
                    system: false,
                    burst: 0,
                    taken: taken.is_some(),
                    dup: r.get(13)?,
                    format,
                    volume: r.get(12)?,
                    size: r.get(11)?,
                    sides: (side(w), side(h)),
                    seconds: r.get::<_, Option<f64>>(10)?.unwrap_or(0.0) as f32,
                },
            });
        }
    }
    let mut systems = Systems::new(index)?;
    for r in &mut raw {
        r.p.system = systems.of(r.parent)?;
    }
    raw.sort_unstable_by_key(|r| std::cmp::Reverse((r.p.when, r.p.id)));

    let mut bursts = Vec::new();
    if !video {
        // Same folder, same camera, one right after the other.
        let mut runs: HashMap<(i64, u32), Vec<usize>> = HashMap::new();
        let mut done: Vec<Vec<usize>> = Vec::new();
        for (i, r) in raw.iter().enumerate() {
            if !r.p.taken || r.p.camera == 0 {
                continue;
            }
            let run = runs.entry((r.parent, r.p.camera)).or_default();
            if run
                .last()
                .is_some_and(|&l| raw[l].p.when - r.p.when > BURST_GAP)
            {
                done.push(std::mem::take(run));
            }
            run.push(i);
        }
        done.extend(runs.into_values());
        for run in done {
            let mut stems: Vec<u64> = run.iter().map(|&i| raw[i].stem).collect();
            stems.sort_unstable();
            stems.dedup();
            if stems.len() < BURST_MIN {
                continue;
            }
            bursts.push(run.iter().rev().map(|&i| raw[i].p.id).collect());
            for &i in &run {
                raw[i].p.burst = bursts.len() as u32;
            }
        }
    }
    Ok(Timeline {
        points: raw.into_iter().map(|r| r.p).collect(),
        cameras,
        formats,
        bursts,
    })
}

/// Which folders are, or are inside, a hidden folder or one of the system or
/// of an application.
struct Systems<'a> {
    known: HashMap<i64, bool>,
    get: rusqlite::Statement<'a>,
}

impl<'a> Systems<'a> {
    fn new(index: &'a Index) -> Result<Self, IndexError> {
        Ok(Self {
            known: HashMap::new(),
            get: index
                .conn
                .prepare("SELECT parent_id, name FROM entries WHERE id = ?1")?,
        })
    }

    fn of(&mut self, dir: i64) -> Result<bool, IndexError> {
        let (mut at, mut below) = (dir, Vec::new());
        let found = loop {
            if let Some(&k) = self.known.get(&at) {
                break k;
            }
            below.push(at);
            let row = self
                .get
                .query_row([at], |r| {
                    let name = r.get_ref(1)?.as_blob().unwrap_or_default();
                    let system = crate::alerts::is_system_name(&String::from_utf8_lossy(name));
                    Ok((r.get::<_, Option<i64>>(0)?, system))
                })
                .optional()?;
            match row {
                Some((_, true)) => break true,
                Some((Some(parent), false)) => at = parent,
                _ => break false,
            }
        };
        // Up to the one that decided, all are alike.
        self.known.extend(below.into_iter().map(|d| (d, found)));
        Ok(found)
    }
}

fn inside(place: Option<(f64, f64)>, area: &[f64; 4]) -> bool {
    place.is_some_and(|(lat, lon)| {
        (area[0]..=area[2]).contains(&lon) && (area[1]..=area[3]).contains(&lat)
    })
}

/// What a photo does not match among the criteria with a list of their own.
const YEAR: u8 = 1;
const CAMERA: u8 = 2;
const FORMAT: u8 = 4;
const DISK: u8 = 8;

/// A filter, its names looked up once.
struct Wanted<'a> {
    f: &'a Filter,
    /// `Some(None)`: a name nothing has.
    camera: Option<Option<u32>>,
    format: Option<Option<u16>>,
}

impl Wanted<'_> {
    /// Which of the lists leave `p` out; `None`: something else does.
    fn misses(&self, p: &Point, year: i64) -> Option<u8> {
        let (f, c) = (self.f, &self.f.file);
        let (w, h) = p.sides;
        let (pixels, side) = (u64::from(w) * u64::from(h), w.max(h));
        let secs = f64::from(p.seconds);
        let fits = f.area.as_ref().is_none_or(|a| inside(p.place, a))
            && f.min_pixels.is_none_or(|v| pixels >= v)
            && f.max_pixels.is_none_or(|v| pixels > 0 && pixels <= v)
            && f.min_side.is_none_or(|v| side >= v)
            && f.max_side.is_none_or(|v| side > 0 && side <= v)
            && f.dated.is_none_or(|v| p.taken == v)
            && c.min_size.is_none_or(|v| p.size >= v)
            && c.max_size.is_none_or(|v| p.size <= v)
            && c.min_seconds.is_none_or(|v| secs >= v)
            && c.max_seconds.is_none_or(|v| secs > 0.0 && secs <= v)
            && c.dup.is_none_or(|v| p.dup == v);
        fits.then(|| {
            let bit = |misses: bool, b: u8| if misses { b } else { 0 };
            bit(f.year.is_some_and(|y| y != year), YEAR)
                | bit(self.camera.is_some_and(|c| c != Some(p.camera)), CAMERA)
                | bit(self.format.is_some_and(|x| x != Some(p.format)), FORMAT)
                | bit(c.volume.is_some_and(|v| v != p.volume), DISK)
        })
    }
}

impl Timeline {
    fn wanted<'a>(&self, f: &'a Filter) -> Wanted<'a> {
        let at = |list: &[String], x: &String| list.iter().position(|y| y == x);
        Wanted {
            f,
            camera: f
                .camera
                .as_ref()
                .map(|c| at(&self.cameras, c).map(|i| i as u32)),
            format: f
                .file
                .format
                .as_ref()
                .map(|x| at(&self.formats, x).map(|i| i as u16)),
        }
    }

    /// Those that match, newest first, after `after` (date and entry of the
    /// last one shown).
    pub fn page(
        &self,
        index: &Index,
        f: &Filter,
        after: Option<(i64, i64)>,
        limit: usize,
    ) -> Result<Page, IndexError> {
        let wanted = self.wanted(f);
        let mut years: Vec<YearCount> = Vec::new();
        let mut months: Vec<((i64, u32), u64)> = Vec::new();
        let mut cameras = vec![0u64; self.cameras.len()];
        let mut formats = vec![0u64; self.formats.len()];
        let mut disks: HashMap<i64, u64> = HashMap::new();
        let (mut total, mut small, mut system, mut located) = (0, 0, 0, 0);
        let mut seen = vec![false; self.bursts.len()];
        let mut shown: Vec<Point> = Vec::new();
        let mut next = None;
        for p in &self.points {
            let ym = year_month(p.when);
            let Some(misses) = wanted.misses(p, ym.0) else {
                continue;
            };
            if p.system && !f.system {
                system += u64::from(misses == 0);
                continue;
            }
            if p.small && !f.small {
                small += u64::from(misses == 0);
                continue;
            }
            // Each list says what choosing another line would show.
            let only = |list: u8| misses & !list == 0;
            if only(YEAR) {
                match years.last_mut() {
                    Some(y) if y.year == ym.0 => y.count += 1,
                    _ => years.push(YearCount {
                        year: ym.0,
                        count: 1,
                    }),
                }
            }
            if only(CAMERA) {
                cameras[p.camera as usize] += 1;
            }
            if only(FORMAT) {
                formats[p.format as usize] += 1;
            }
            if only(DISK) {
                *disks.entry(p.volume).or_default() += 1;
            }
            if misses != 0 {
                continue;
            }
            total += 1;
            located += u64::from(p.place.is_some());
            match months.last_mut() {
                Some((m, n)) if *m == ym => *n += 1,
                _ => months.push((ym, 1)),
            }
            // A burst shows as the first of its photos that match.
            if p.burst > 0 && std::mem::replace(&mut seen[p.burst as usize - 1], true) {
                continue;
            }
            if after.is_some_and(|a| (p.when, p.id) >= a) {
                continue;
            }
            if shown.len() < limit {
                shown.push(*p);
            } else if next.is_none() {
                next = shown.last().map(|l| (l.when, l.id));
            }
        }
        let mut items = Vec::with_capacity(shown.len());
        for p in shown {
            if let Some(shot) = shot(index, p.id, p.when)? {
                items.push(Item {
                    shot,
                    burst: (p.burst > 0).then(|| self.bursts[p.burst as usize - 1].len() as u64),
                });
            }
        }
        let mut cameras: Vec<CameraCount> = self
            .cameras
            .iter()
            .zip(cameras)
            .filter(|(_, n)| *n > 0)
            .map(|(c, count)| CameraCount {
                camera: c.clone(),
                count,
            })
            .collect();
        cameras.sort_by(|a, b| {
            (a.camera.is_empty(), std::cmp::Reverse(a.count), &a.camera).cmp(&(
                b.camera.is_empty(),
                std::cmp::Reverse(b.count),
                &b.camera,
            ))
        });
        Ok(Page {
            years,
            cameras,
            formats: media::formats(self.formats.iter().cloned().zip(formats)),
            disks: media::disks(index, disks)?,
            months: months
                .into_iter()
                .map(|((y, m), count)| Month {
                    month: format!("{y:04}-{m:02}"),
                    count,
                })
                .collect(),
            items,
            total,
            next,
            small,
            system,
            located,
        })
    }

    /// The photos of the burst `entry` is in, oldest first.
    pub fn burst(&self, index: &Index, entry: i64) -> Result<Vec<Shot>, IndexError> {
        let Some(b) = self.points.iter().find(|p| p.id == entry && p.burst > 0) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for &id in &self.bursts[b.burst as usize - 1] {
            out.extend(shot(index, id, 0)?);
        }
        Ok(out)
    }

    /// Those that match and have a place, gathered by squares of `cell`
    /// degrees.
    pub fn places(&self, f: &Filter, cell: f64) -> Vec<Place> {
        let wanted = self.wanted(f);
        let cell = cell.clamp(1e-5, 90.0);
        let mut by: HashMap<(i64, i64), Place> = HashMap::new();
        for p in &self.points {
            let Some((lat, lon)) = p.place else { continue };
            if (p.system && !f.system) || wanted.misses(p, year_month(p.when).0) != Some(0) {
                continue;
            }
            let at = ((lon / cell).floor() as i64, (lat / cell).floor() as i64);
            let c = by.entry(at).or_insert(Place {
                lat: 0.0,
                lon: 0.0,
                count: 0,
                entry_id: p.id,
                area: [lon, lat, lon, lat],
            });
            c.count += 1;
            c.lat += lat;
            c.lon += lon;
            c.area = [
                c.area[0].min(lon),
                c.area[1].min(lat),
                c.area[2].max(lon),
                c.area[3].max(lat),
            ];
        }
        let mut out: Vec<Place> = by
            .into_values()
            .map(|mut c| {
                c.lat /= c.count as f64;
                c.lon /= c.count as f64;
                c
            })
            .collect();
        out.sort_by_key(|c| (std::cmp::Reverse(c.count), c.entry_id));
        out.truncate(1000);
        out
    }
}

/// One photo or video; `when`: used if it has no date taken.
fn shot(index: &Index, id: i64, when: i64) -> Result<Option<Shot>, IndexError> {
    Ok(index
        .conn
        .prepare_cached(
            "SELECT e.name, e.size, m.taken, m.width, m.height, m.duration, m.camera,
                    CASE WHEN e.full_h IS NULL THEN 1 ELSE
                      (SELECT count(DISTINCT coalesce('p' || nullif(o.place, 0), o.inode || ':' || o.dev, o.id))
                       FROM entries o WHERE o.full_h = e.full_h AND o.kind = 0) END
             FROM entries e JOIN meta m ON m.entry_id = e.id WHERE e.id = ?1",
        )?
        .query_row([id], |r| {
            let taken: Option<i64> = r.get(2)?;
            Ok(Shot {
                entry_id: id,
                name: String::from_utf8_lossy(r.get_ref(0)?.as_blob().unwrap_or_default())
                    .into_owned(),
                size: r.get(1)?,
                when: taken.unwrap_or(when),
                taken: taken.is_some(),
                width: r.get(3)?,
                height: r.get(4)?,
                duration: r.get(5)?,
                camera: r.get(6)?,
                copies: r.get(7)?,
            })
        })
        .optional()?)
}

/// One of the versions of a song.
#[derive(Debug, Clone, Serialize)]
pub struct Version {
    /// Its copies: they go together.
    pub entries: Vec<i64>,
    pub name: String,
    pub path: String,
    pub album: Option<String>,
    pub seconds: f64,
    pub size: u64,
    /// "FLAC", "MP3"…
    pub format: String,
    pub kbps: u32,
    /// Nothing was lost when it was encoded.
    pub lossless: bool,
}

/// A song there are several versions of, best first.
#[derive(Debug, Serialize)]
pub struct Song {
    pub artist: String,
    pub title: String,
    pub versions: Vec<Version>,
    /// Freed by keeping only the best.
    pub bytes: u64,
}

/// The same words, whatever the case, accents and punctuation.
fn words(s: &str) -> String {
    fold(s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Artist and title that name a song, when both say something.
pub(crate) fn song_key(artist: Option<&str>, title: Option<&str>) -> Option<(String, String)> {
    let (a, t) = (words(artist?), words(title?));
    (!a.is_empty() && !t.is_empty()).then_some((a, t))
}

/// The songs present in several versions (MP3 and FLAC, 128 and 320 kbit/s):
/// same artist, same title, same length, different contents.
pub fn songs(index: &Index) -> Result<Vec<Song>, IndexError> {
    struct Row {
        id: i64,
        volume: i64,
        parent: i64,
        name: Vec<u8>,
        size: u64,
        hash: Option<Vec<u8>>,
        artist: String,
        title: String,
        album: Option<String>,
        seconds: f64,
    }
    let mut by: HashMap<(String, String), Vec<Row>> = HashMap::new();
    {
        let mut stmt = index.conn.prepare(
            "SELECT e.id, e.volume_id, e.parent_id, e.name, e.size, e.full_h,
                    m.artist, m.title, m.album, m.duration
             FROM meta m JOIN entries e ON e.id = m.entry_id
             WHERE m.kind = 2 AND m.artist IS NOT NULL AND m.title IS NOT NULL
               AND m.duration > 0 AND e.parent_id IS NOT NULL AND NOT e.ignored",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let (artist, title): (String, String) = (r.get(6)?, r.get(7)?);
            let Some(key) = song_key(Some(&artist), Some(&title)) else {
                continue;
            };
            by.entry(key).or_default().push(Row {
                id: r.get(0)?,
                volume: r.get(1)?,
                parent: r.get(2)?,
                name: r.get(3)?,
                size: r.get::<_, i64>(4)?.max(0) as u64,
                hash: r.get(5)?,
                artist,
                title,
                album: r.get(8)?,
                seconds: r.get(9)?,
            });
        }
    }
    let locator = VolumeLocator::new(index)?;
    let mut resolver = PathResolver::new(index);
    let mut out = Vec::new();
    for mut rows in by.into_values().filter(|v| v.len() > 1) {
        rows.sort_by(|a, b| a.seconds.total_cmp(&b.seconds).then(a.id.cmp(&b.id)));
        // Measured from the shortest: lengths do not drift apart.
        let mut start = 0;
        while start < rows.len() {
            let end = start
                + rows[start..]
                    .iter()
                    .take_while(|r| r.seconds - rows[start].seconds <= SAME_LENGTH)
                    .count();
            let group = &rows[start..end];
            start = end;
            let mut versions: Vec<Version> = Vec::new();
            let mut seen: HashMap<&[u8], usize> = HashMap::new();
            for r in group {
                if let Some(h) = &r.hash {
                    if let Some(&at) = seen.get(h.as_slice()) {
                        versions[at].entries.push(r.id);
                        continue;
                    }
                    seen.insert(h, versions.len());
                }
                let name = String::from_utf8_lossy(&r.name).into_owned();
                let format = name
                    .rsplit_once('.')
                    .map(|(_, e)| e.to_ascii_uppercase())
                    .unwrap_or_default();
                let kbps = (r.size as f64 * 8.0 / r.seconds / 1000.0).round() as u32;
                let lossless = matches!(
                    format.as_str(),
                    "FLAC" | "WAV" | "AIFF" | "AIF" | "APE" | "WV" | "ALAC"
                ) || (format == "M4A" && kbps > 500);
                versions.push(Version {
                    entries: vec![r.id],
                    path: locator
                        .locate(r.volume, &resolver.child(r.parent, &r.name)?)
                        .path,
                    name,
                    album: r.album.clone(),
                    seconds: r.seconds,
                    size: r.size,
                    format,
                    kbps,
                    lossless,
                });
            }
            if versions.len() < 2 {
                continue;
            }
            versions.sort_by_key(|v| {
                std::cmp::Reverse((v.lossless, v.kbps, std::cmp::Reverse(v.entries[0])))
            });
            out.push(Song {
                artist: group[0].artist.clone(),
                title: group[0].title.clone(),
                bytes: versions[1..]
                    .iter()
                    .map(|v| v.size * v.entries.len() as u64)
                    .sum(),
                versions,
            });
        }
    }
    out.sort_by(|a, b| {
        b.bytes
            .cmp(&a.bytes)
            .then_with(|| (&a.artist, &a.title).cmp(&(&b.artist, &b.title)))
    });
    Ok(out)
}

/// `other` may leave when the user keeps `keep`: a photo of the same burst,
/// or another version of the same song, video or document.
pub(crate) fn same_moment_or_song(
    index: &Index,
    keep: i64,
    other: i64,
) -> Result<bool, IndexError> {
    type Row = (
        i64,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<f64>,
        Option<i64>,
    );
    let load = |id: i64| -> Result<Option<Row>, IndexError> {
        Ok(index
            .conn
            .query_row(
                "SELECT m.kind, m.taken, m.camera, m.artist, m.title, m.duration, e.parent_id
                 FROM meta m JOIN entries e ON e.id = m.entry_id WHERE e.id = ?1",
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
            .optional()?)
    };
    let (Some(a), Some(b)) = (load(keep)?, load(other)?) else {
        return Ok(false);
    };
    let near = match (a.0, b.0) {
        // A long burst: minutes at most.
        (1, 1) => {
            a.6 == b.6
                && a.2.is_some()
                && a.2 == b.2
                && matches!((a.1, b.1), (Some(x), Some(y)) if (x - y).abs() <= 600)
        }
        (2, 2) => {
            let key = song_key(a.3.as_deref(), a.4.as_deref());
            key.is_some()
                && key == song_key(b.3.as_deref(), b.4.as_deref())
                && matches!((a.5, b.5), (Some(x), Some(y)) if (x - y).abs() <= SAME_LENGTH)
        }
        _ => false,
    };
    Ok(near || crate::alike::versions_of_one(index, keep, other)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    #[test]
    fn dates() {
        assert_eq!(year_month(0), (1970, 1));
        assert_eq!(year_month(-1), (1969, 12));
        assert_eq!(year_month(951_782_400), (2000, 2)); // 29 February
        assert_eq!(year_month(1_704_067_199), (2023, 12));
        assert_eq!(year_month(1_704_067_200), (2024, 1));
    }

    fn library() -> Index {
        let idx = Index::open_in_memory().unwrap();
        let c = &idx.conn;
        let node = idx.local_node_id().unwrap();
        c.execute_batch(&format!(
            "INSERT INTO volumes (id, node_id, fs_uuid) VALUES (1, {node}, 'u');
             INSERT INTO entries (id, volume_id, parent_id, name, kind, size, mtime, changed_rev)
             VALUES (1, 1, NULL, x'', 1, 0, 1, 1), (2, 1, 1, CAST('other' AS BLOB), 1, 0, 1, 1);"
        ))
        .unwrap();
        idx
    }

    #[allow(clippy::too_many_arguments)]
    fn photo(
        idx: &Index,
        id: i64,
        parent: i64,
        name: &str,
        taken: Option<i64>,
        camera: Option<&str>,
        place: Option<(f64, f64)>,
        side: i64,
    ) {
        idx.conn
            .execute(
                "INSERT INTO entries (id, volume_id, parent_id, name, kind, size, mtime, changed_rev)
                 VALUES (?1, 1, ?2, ?3, 0, 1000, 1000000000000000000, 1)",
                params![id, parent, name.as_bytes()],
            )
            .unwrap();
        idx.conn
            .execute(
                "INSERT INTO meta (entry_id, mtime, kind, taken, camera, lat, lon, width, height)
                 VALUES (?1, 1, 1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![
                    id,
                    taken,
                    camera,
                    place.map(|p| p.0),
                    place.map(|p| p.1),
                    side
                ],
            )
            .unwrap();
    }

    #[test]
    fn bursts_filters_pages_and_places() {
        let idx = library();
        let t0 = 1_700_000_000; // 2023-11-14
        let paris = Some((48.85, 2.35));
        // A burst of three, one of them also in RAW.
        photo(&idx, 10, 1, "a1.jpg", Some(t0), Some("X"), paris, 4000);
        photo(&idx, 11, 1, "a1.nef", Some(t0), Some("X"), paris, 4000);
        photo(&idx, 12, 1, "a2.jpg", Some(t0 + 1), Some("X"), paris, 4000);
        photo(&idx, 13, 1, "a3.jpg", Some(t0 + 3), Some("X"), paris, 4000);
        // Same second: another folder, another camera.
        photo(&idx, 14, 2, "a1.jpg", Some(t0), Some("X"), None, 4000);
        photo(&idx, 15, 1, "b1.jpg", Some(t0 + 1), Some("Y"), None, 4000);
        // Two in a row (and a RAW with its JPEG) are not a burst.
        photo(&idx, 16, 1, "c1.jpg", Some(t0 + 100), Some("X"), None, 4000);
        photo(&idx, 17, 1, "c1.nef", Some(t0 + 100), Some("X"), None, 4000);
        photo(&idx, 18, 1, "c2.jpg", Some(t0 + 101), Some("X"), None, 4000);
        // Another year; no date and small; no date and big.
        let sydney = Some((-33.87, 151.2));
        photo(
            &idx,
            19,
            1,
            "d.jpg",
            Some(t0 - 40_000_000),
            Some("Y"),
            sydney,
            4000,
        );
        photo(&idx, 20, 1, "icon.png", None, None, None, 64);
        photo(&idx, 21, 1, "scan.png", None, None, None, 2000);

        let t = timeline(&idx, false).unwrap();
        let ids = |f: &Filter| -> Vec<i64> {
            // Two at a time: nothing lost or repeated between pages.
            let (mut out, mut after) = (Vec::new(), None);
            loop {
                let p = t.page(&idx, f, after, 2).unwrap();
                out.extend(p.items.iter().map(|i| i.shot.entry_id));
                after = p.next;
                if after.is_none() {
                    return out;
                }
            }
        };
        assert_eq!(ids(&Filter::default()), [18, 17, 16, 13, 15, 14, 19, 21]);
        let p = t.page(&idx, &Filter::default(), None, 100).unwrap();
        assert_eq!((p.total, p.small, p.located), (11, 1, 5));
        assert_eq!(p.items[3].burst, Some(4));
        assert_eq!(p.items.iter().filter(|i| i.burst.is_some()).count(), 1);
        assert_eq!(
            p.years
                .iter()
                .map(|y| (y.year, y.count))
                .collect::<Vec<_>>(),
            [(2023, 9), (2022, 1), (2001, 1)]
        );
        assert_eq!(
            p.cameras
                .iter()
                .map(|c| (c.camera.as_str(), c.count))
                .collect::<Vec<_>>(),
            [("X", 8), ("Y", 2), ("", 1)]
        );
        let burst: Vec<i64> = t
            .burst(&idx, 12)
            .unwrap()
            .iter()
            .map(|s| s.entry_id)
            .collect();
        assert_eq!(burst, [10, 11, 12, 13]);
        assert!(t.burst(&idx, 16).unwrap().is_empty());

        let only = |f: Filter| ids(&f);
        let y = |c: &str| Some(c.to_string());
        assert_eq!(
            only(Filter {
                camera: y("Y"),
                ..Default::default()
            }),
            [15, 19]
        );
        assert_eq!(
            only(Filter {
                camera: y(""),
                small: true,
                ..Default::default()
            }),
            [21, 20]
        );
        assert_eq!(
            only(Filter {
                camera: y("none"),
                ..Default::default()
            }),
            [0i64; 0]
        );
        assert_eq!(
            only(Filter {
                year: Some(2022),
                ..Default::default()
            }),
            [19]
        );
        assert_eq!(
            only(Filter {
                area: Some([2.0, 48.0, 3.0, 49.0]),
                ..Default::default()
            }),
            [13]
        );

        let places = t.places(&Filter::default(), 10.0);
        assert_eq!(places.iter().map(|p| p.count).collect::<Vec<_>>(), [4, 1]);
        assert!((places[1].lat + 33.87).abs() < 1e-9);

        // Only photos of the same burst may leave for another one.
        assert!(same_moment_or_song(&idx, 10, 13).unwrap());
        assert!(!same_moment_or_song(&idx, 10, 14).unwrap());
        assert!(!same_moment_or_song(&idx, 10, 15).unwrap());
        assert!(!same_moment_or_song(&idx, 10, 19).unwrap());
        assert!(!same_moment_or_song(&idx, 20, 21).unwrap());
    }

    #[test]
    fn hidden_and_application_folders_are_left_out() {
        let idx = library();
        idx.conn
            .execute_batch(
                "INSERT INTO entries (id, volume_id, parent_id, name, kind, size, mtime, changed_rev)
                 VALUES (3, 1, 2, CAST('.config' AS BLOB), 1, 0, 1, 1),
                        (4, 1, 3, CAST('icons' AS BLOB), 1, 0, 1, 1),
                        (5, 1, 1, CAST('usr' AS BLOB), 1, 0, 1, 1);",
            )
            .unwrap();
        let here = Some((48.85, 2.35));
        photo(
            &idx,
            10,
            2,
            "mine.jpg",
            Some(1_700_000_000),
            None,
            here,
            4000,
        );
        photo(&idx, 11, 4, "a.png", Some(1_700_000_001), None, here, 4000);
        photo(&idx, 12, 3, "b.png", None, None, None, 64);
        photo(&idx, 13, 5, "c.png", None, None, None, 4000);
        photo(&idx, 14, 2, ".d.png", None, None, None, 4000);
        let t = timeline(&idx, false).unwrap();
        let p = t.page(&idx, &Filter::default(), None, 10).unwrap();
        assert_eq!((p.total, p.system, p.small), (2, 3, 0));
        let all = Filter {
            system: true,
            ..Filter::default()
        };
        let p = t.page(&idx, &all, None, 10).unwrap();
        assert_eq!((p.total, p.system, p.small), (4, 0, 1));
        assert_eq!(t.places(&Filter::default(), 1.0)[0].count, 1);
        assert_eq!(t.places(&all, 1.0)[0].count, 2);
    }

    #[test]
    fn criteria_add_up() {
        let idx = library();
        let t0 = 1_700_000_000;
        // A burst in JPEG and RAW, the newest one in JPEG only.
        for (i, n) in ["a.nef", "a.jpg", "b.NEF", "b.jpg", "c.nef", "c.JPEG"]
            .iter()
            .enumerate()
        {
            let i = i as i64;
            photo(&idx, 10 + i, 1, n, Some(t0 + i / 2), Some("X"), None, 4000);
        }
        photo(
            &idx,
            20,
            2,
            "old.jpg",
            Some(t0 - 40_000_000),
            None,
            None,
            1000,
        );
        photo(&idx, 21, 2, "scan.tiff", None, None, None, 3000);
        idx.conn
            .execute_batch(
                "UPDATE entries SET size = id * 1000;
                 UPDATE entries SET full_h = zeroblob(32) WHERE id = 20;
                 INSERT INTO dup_groups VALUES (zeroblob(32), 20000, 2, 20000);
                 UPDATE meta SET width = NULL, height = NULL WHERE entry_id = 21;",
            )
            .unwrap();
        let t = timeline(&idx, false).unwrap();
        let page = |f: &Filter| t.page(&idx, f, None, 100).unwrap();
        let ids =
            |f: &Filter| -> Vec<i64> { page(f).items.iter().map(|i| i.shot.entry_id).collect() };
        let file = |file: Criteria| Filter {
            file,
            ..Filter::default()
        };
        let format = |f: &str| Criteria {
            format: Some(f.into()),
            ..Criteria::default()
        };
        // The burst stays when the one shown for it does not match.
        assert_eq!(ids(&Filter::default()), [15, 20, 21]);
        assert_eq!(ids(&file(format("nef"))), [14]);
        assert_eq!(page(&file(format("nef"))).total, 3);
        assert_eq!(ids(&file(format("gif"))), [0i64; 0]);
        // The lists count what another choice would show.
        let p = page(&Filter {
            year: Some(2023),
            ..file(format("nef"))
        });
        let formats: Vec<_> = p.formats.iter().map(|x| (&*x.format, x.count)).collect();
        assert_eq!(formats, [("jpg", 3), ("nef", 3)]);
        assert_eq!(p.years.iter().map(|y| y.count).sum::<u64>(), 3);
        assert_eq!((p.disks.len(), p.disks[0].count), (1, 3));
        // Sizes, definitions; what is unknown does not match.
        let at_most = |max_pixels| Filter {
            max_pixels: Some(max_pixels),
            ..Filter::default()
        };
        assert_eq!(ids(&at_most(1_000_000)), [20]);
        assert_eq!(ids(&at_most(99_000_000)), [15, 20]);
        let sides = Filter {
            min_side: Some(1000),
            max_side: Some(1000),
            ..Filter::default()
        };
        assert_eq!(ids(&sides), [20]);
        let size = Criteria {
            min_size: Some(15_000),
            max_size: Some(20_000),
            ..Criteria::default()
        };
        assert_eq!(ids(&file(size.clone())), [15, 20]);
        assert_eq!(
            ids(&file(Criteria {
                dup: Some(false),
                ..size
            })),
            [15]
        );
        let undated = Filter {
            dated: Some(false),
            ..Filter::default()
        };
        assert_eq!(ids(&undated), [21]);
        let long = Criteria {
            max_seconds: Some(60.0),
            ..Criteria::default()
        };
        assert_eq!(ids(&file(long)), [0i64; 0]);
    }

    #[test]
    fn music_is_filtered_too() {
        let idx = library();
        idx.conn
            .execute_batch(
                "INSERT INTO entries (id, volume_id, parent_id, name, kind, size, mtime, changed_rev)
                 VALUES (10, 1, 1, CAST('a.MP3' AS BLOB), 0, 100, 1, 1),
                        (11, 1, 1, CAST('b.flac' AS BLOB), 0, 900, 1, 1),
                        (12, 1, 1, CAST('c.mp3' AS BLOB), 0, 300, 1, 1);
                 INSERT INTO meta (entry_id, mtime, kind, artist, album, duration)
                 VALUES (10, 1, 2, 'A', 'One', 20), (11, 1, 2, 'A', 'Two', 200),
                        (12, 1, 2, 'B', NULL, NULL);",
            )
            .unwrap();
        let all = Criteria::default();
        let mp3 = Criteria {
            format: Some("mp3".into()),
            ..Criteria::default()
        };
        let long = Criteria {
            min_seconds: Some(60.0),
            ..Criteria::default()
        };
        let names = |c: &Criteria| -> Vec<String> {
            media::artists(&idx, c)
                .unwrap()
                .into_iter()
                .filter_map(|a| a.name)
                .collect()
        };
        assert_eq!(names(&all), ["A", "B"]);
        assert_eq!(names(&long), ["A"]);
        assert_eq!(media::albums(&idx, Some("a"), &mp3).unwrap().len(), 1);
        assert_eq!(
            media::tracks(&idx, Some("a"), Some("two"), &mp3)
                .unwrap()
                .len(),
            0
        );
        assert_eq!(
            media::tracks(&idx, Some("a"), Some("two"), &long)
                .unwrap()
                .len(),
            1
        );
        let m = media::music(&idx, &mp3).unwrap();
        assert_eq!((m.total, m.formats.len(), m.disks[0].count), (2, 2, 2));
        // A quote in a name is only a name.
        let odd = Criteria {
            format: Some("x' OR '1".into()),
            ..Criteria::default()
        };
        assert!(names(&odd).is_empty());
        idx.conn
            .execute("UPDATE entries SET ignored = 1 WHERE id = 12", [])
            .unwrap();
        assert_eq!(names(&all), ["A"]);
    }

    #[test]
    fn songs_in_several_versions() {
        let idx = library();
        let song = |id: i64,
                    name: &str,
                    size: i64,
                    hash: u8,
                    artist: &str,
                    title: &str,
                    secs: f64| {
            idx.conn
                .execute(
                    "INSERT INTO entries (id, volume_id, parent_id, name, kind, size, mtime, full_h, changed_rev)
                     VALUES (?1, 1, 1, ?2, 0, ?3, 1, ?4, 1)",
                    params![id, name.as_bytes(), size, vec![hash; 32]],
                )
                .unwrap();
            idx.conn
                .execute(
                    "INSERT INTO meta (entry_id, mtime, kind, artist, title, duration)
                     VALUES (?1, 1, 2, ?2, ?3, ?4)",
                    params![id, artist, title, secs],
                )
                .unwrap();
        };
        song(10, "a.mp3", 4_800_000, 1, "Beyoncé", "Halo", 240.0);
        song(11, "copy of a.mp3", 4_800_000, 1, "Beyoncé", "Halo", 240.0);
        song(12, "a.flac", 30_000_000, 2, "beyonce", "Halo!", 241.0);
        song(13, "a320.mp3", 9_600_000, 3, "Beyoncé", "HALO", 240.5);
        // A live version lasts longer; another song; two copies of the same.
        song(14, "live.mp3", 9_000_000, 4, "Beyoncé", "Halo", 300.0);
        song(15, "b.mp3", 5_000_000, 5, "Beyoncé", "Hello", 240.0);
        song(16, "c.mp3", 5_000_000, 6, "Z", "Same", 100.0);
        song(17, "c2.mp3", 5_000_000, 6, "Z", "Same", 100.0);
        let s = songs(&idx).unwrap();
        assert_eq!(s.len(), 1);
        let v: Vec<(&str, bool, Vec<i64>)> = s[0]
            .versions
            .iter()
            .map(|v| (v.format.as_str(), v.lossless, v.entries.clone()))
            .collect();
        assert_eq!(
            v,
            [
                ("FLAC", true, vec![12]),
                ("MP3", false, vec![13]),
                ("MP3", false, vec![10, 11])
            ]
        );
        assert_eq!(s[0].versions[1].kbps, 319);
        assert_eq!(s[0].bytes, 9_600_000 + 2 * 4_800_000);
        assert!(same_moment_or_song(&idx, 12, 11).unwrap());
        assert!(!same_moment_or_song(&idx, 12, 14).unwrap());
        assert!(!same_moment_or_song(&idx, 12, 15).unwrap());
    }
}
