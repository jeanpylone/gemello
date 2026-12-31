//! Index synchronisation between an agent and a hub (SPEC §6).
//!
//! Agent side, [`read_changes`] streams what changed since a sequence number
//! (requires [`Index::enable_sync_tracking`]): tombstones first, then entries
//! ordered by id, so parents always precede their children.
//!
//! Hub side, remote entries live in the hub's own index (one volume per
//! remote file system, `entries.remote_id` = id on the agent), so analysis,
//! twins and plans see every machine at once.

use std::collections::HashMap;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::index::{Index, IndexError};
use crate::media::Meta;
use crate::scan::delete_subtree;
use crate::util::now_secs;

/// One entry as transferred.
#[derive(Debug, Clone)]
pub struct SyncEntry {
    pub id: i64,
    pub volume_id: i64,
    pub parent_id: Option<i64>,
    pub name: Vec<u8>,
    pub kind: i64,
    pub size: i64,
    pub mtime: i64,
    pub inode: Option<i64>,
    pub dev: Option<i64>,
    pub nlink: Option<i64>,
    pub partial: Option<Vec<u8>>,
    pub full: Option<Vec<u8>>,
    /// What a photo, song or video says of itself (kind 1, 2 or 3), when read.
    pub media: Option<(i64, Meta)>,
    /// To compare it with other versions (see [`crate::alike`]).
    pub sign: Option<Vec<u8>>,
    /// Contents that changed although size and date did not.
    pub damage: Option<Damage>,
    /// Where its data lies (see [`crate::extents`]).
    pub place: Option<i64>,
}

/// A damaged file as the agent saw it.
#[derive(Debug, Clone, PartialEq)]
pub struct Damage {
    pub expected: Vec<u8>,
    pub found: Vec<u8>,
    pub seen: i64,
}

/// A remote file system as described by its agent.
#[derive(Debug, Clone)]
pub struct RemoteVolume {
    pub remote_id: i64,
    pub fs_uuid: String,
    pub label: Option<String>,
    pub fs_type: String,
    pub total_bytes: Option<u64>,
    pub mount_point: String,
    pub fs_root: String,
    pub removable: bool,
}

// ---------------------------------------------------------------------------
// Agent side

/// Calls `emit(tombstones, entries)` with batches of changes to this
/// machine's own files after `since` (never what other machines sent it),
/// all from one consistent snapshot; returns the snapshot's sequence.
/// Stops early when `emit` returns `false`.
pub fn read_changes(
    index: &Index,
    since: u64,
    batch: usize,
    mut emit: impl FnMut(Vec<i64>, Vec<SyncEntry>) -> bool,
) -> Result<u64, IndexError> {
    let conn = &index.conn;
    // A read transaction gives a stable snapshot in WAL mode.
    conn.execute_batch("BEGIN")?;
    let res = (|| {
        let seq = index.seq()?;
        let mut tomb = Vec::new();
        {
            let mut stmt = conn.prepare("SELECT id FROM tombstones WHERE seq > ?1 ORDER BY seq")?;
            let mut rows = stmt.query([since as i64])?;
            while let Some(r) = rows.next()? {
                tomb.push(r.get(0)?);
            }
        }
        for chunk in tomb.chunks(batch.max(1)) {
            if !emit(chunk.to_vec(), Vec::new()) {
                return Ok(seq);
            }
        }
        let mut stmt = conn.prepare(
            "SELECT e.id, e.volume_id, e.parent_id, e.name, e.kind, e.size, e.mtime, e.inode, e.dev,
                    e.nlink, e.partial_h, e.full_h,
                    m.kind, m.taken, m.camera, m.width, m.height, m.duration, m.artist, m.album,
                    m.title, m.year, m.track, m.lat, m.lon,
                    i.expected, i.found, i.seen, m.sign, e.place
             FROM entries e
             LEFT JOIN meta m ON m.entry_id = e.id AND m.kind > 0 AND m.mtime = e.mtime
             LEFT JOIN integrity i ON i.entry_id = e.id
             WHERE e.seq > ?1 AND e.remote_id IS NULL ORDER BY e.id",
        )?;
        let mut rows = stmt.query([since as i64])?;
        let mut buf = Vec::with_capacity(batch);
        while let Some(r) = rows.next()? {
            buf.push(SyncEntry {
                id: r.get(0)?,
                volume_id: r.get(1)?,
                parent_id: r.get(2)?,
                name: r.get(3)?,
                kind: r.get(4)?,
                size: r.get(5)?,
                mtime: r.get(6)?,
                inode: r.get(7)?,
                dev: r.get(8)?,
                nlink: r.get(9)?,
                partial: r.get(10)?,
                full: r.get(11)?,
                media: match r.get::<_, Option<i64>>(12)? {
                    None => None,
                    Some(k) => Some((
                        k,
                        Meta {
                            taken: r.get(13)?,
                            camera: r.get(14)?,
                            width: r.get(15)?,
                            height: r.get(16)?,
                            duration: r.get(17)?,
                            artist: r.get(18)?,
                            album: r.get(19)?,
                            title: r.get(20)?,
                            year: r.get(21)?,
                            track: r.get(22)?,
                            lat: r.get(23)?,
                            lon: r.get(24)?,
                        },
                    )),
                },
                sign: r.get(28)?,
                place: r.get(29)?,
                damage: match r.get::<_, Option<Vec<u8>>>(25)? {
                    None => None,
                    Some(expected) => Some(Damage {
                        expected,
                        found: r.get(26)?,
                        seen: r.get(27)?,
                    }),
                },
            });
            if buf.len() >= batch && !emit(Vec::new(), std::mem::take(&mut buf)) {
                return Ok(seq);
            }
        }
        if !buf.is_empty() {
            emit(Vec::new(), buf);
        }
        Ok(seq)
    })();
    let _ = conn.execute_batch("COMMIT");
    res
}

// ---------------------------------------------------------------------------
// Hub side

#[derive(Debug, Clone, Serialize)]
pub struct NodeRecord {
    pub id: i64,
    pub device_id: String,
    pub name: String,
    pub address: Option<String>,
    pub last_seen: Option<i64>,
    pub last_sync: Option<i64>,
    pub last_error: Option<String>,
    pub sync_seq: u64,
    pub volumes: u64,
    pub files: u64,
    pub bytes: u64,
}

/// Remote nodes known to this hub.
pub fn nodes(index: &Index) -> Result<Vec<NodeRecord>, IndexError> {
    let mut stmt = index.conn.prepare(
        "SELECT n.id, n.device_id, n.name, n.address, n.last_seen, n.last_sync, n.last_error, n.sync_seq,
                (SELECT count(*) FROM volumes v WHERE v.node_id = n.id),
                (SELECT coalesce(sum(d.file_count), 0) FROM volumes v
                   JOIN entries r ON +r.volume_id = v.id AND r.parent_id IS NULL
                   JOIN dir_digests d ON d.entry_id = r.id WHERE v.node_id = n.id),
                (SELECT coalesce(sum(d.total_bytes), 0) FROM volumes v
                   JOIN entries r ON +r.volume_id = v.id AND r.parent_id IS NULL
                   JOIN dir_digests d ON d.entry_id = r.id WHERE v.node_id = n.id)
         FROM nodes n WHERE n.device_id != 'local' ORDER BY n.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(NodeRecord {
            id: r.get(0)?,
            device_id: r.get(1)?,
            name: r.get(2)?,
            address: r.get(3)?,
            last_seen: r.get(4)?,
            last_sync: r.get(5)?,
            last_error: r.get(6)?,
            sync_seq: r.get::<_, i64>(7)? as u64,
            volumes: r.get::<_, i64>(8)? as u64,
            files: r.get::<_, i64>(9)? as u64,
            bytes: r.get::<_, i64>(10)? as u64,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn node(index: &Index, id: i64) -> Result<Option<NodeRecord>, IndexError> {
    Ok(nodes(index)?.into_iter().find(|n| n.id == id))
}

/// Records a paired node (or refreshes its name and address).
pub fn upsert_node(
    index: &Index,
    device_id: &str,
    name: &str,
    address: &str,
) -> Result<i64, IndexError> {
    Ok(index.conn.query_row(
        "INSERT INTO nodes (device_id, name, address, last_seen) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(device_id) DO UPDATE SET name = excluded.name, address = excluded.address,
           last_seen = excluded.last_seen
         RETURNING id",
        params![device_id, name, address, now_secs()],
        |r| r.get(0),
    )?)
}

/// Forgets a node and everything indexed from it.
pub fn remove_node(index: &Index, node_id: i64) -> Result<(), IndexError> {
    let tx = index.conn.unchecked_transaction()?;
    let vols: Vec<i64> = tx
        .prepare("SELECT id FROM volumes WHERE node_id = ?1")?
        .query_map([node_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for v in vols {
        let roots: Vec<i64> = tx
            .prepare("SELECT id FROM entries WHERE +volume_id = ?1 AND parent_id IS NULL")?
            .query_map([v], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        for r in roots {
            delete_subtree(&tx, r)?;
        }
        tx.execute("DELETE FROM volumes WHERE id = ?1", [v])?;
    }
    tx.execute("DELETE FROM nodes WHERE id = ?1", [node_id])?;
    tx.commit()?;
    Ok(())
}

pub fn set_sync_state(
    index: &Index,
    node_id: i64,
    seq: Option<u64>,
    error: Option<&str>,
) -> Result<(), IndexError> {
    match seq {
        Some(s) => index.conn.execute(
            "UPDATE nodes SET sync_seq = ?2, last_sync = ?3, last_seen = ?3, last_error = NULL WHERE id = ?1",
            params![node_id, s as i64, now_secs()],
        )?,
        None => index.conn.execute(
            "UPDATE nodes SET last_error = ?2 WHERE id = ?1",
            params![node_id, error],
        )?,
    };
    Ok(())
}

/// Creates or refreshes the hub-side volumes of a node; returns the map
/// agent volume id → hub volume id.
pub fn apply_volumes(
    index: &Index,
    node_id: i64,
    vols: &[RemoteVolume],
) -> Result<HashMap<i64, i64>, IndexError> {
    let mut map = HashMap::new();
    for v in vols {
        // The same disk, under a better name (see `adopt`).
        index.conn.execute(
            "UPDATE OR IGNORE volumes SET fs_uuid = ?3
             WHERE node_id = ?1 AND remote_id = ?2 AND fs_uuid != ?3 AND fs_uuid LIKE 'path:%'",
            params![node_id, v.remote_id, v.fs_uuid],
        )?;
        let id: i64 = index.conn.query_row(
            "INSERT INTO volumes (node_id, fs_uuid, label, fs_type, total_bytes, mount_hint, removable,
                                  last_seen, fs_root, remote_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(node_id, fs_uuid) DO UPDATE SET
               label = excluded.label, fs_type = excluded.fs_type, total_bytes = excluded.total_bytes,
               mount_hint = excluded.mount_hint, removable = excluded.removable,
               last_seen = excluded.last_seen, fs_root = excluded.fs_root, remote_id = excluded.remote_id
             RETURNING id",
            params![
                node_id,
                v.fs_uuid,
                v.label,
                v.fs_type,
                v.total_bytes.map(|b| b as i64),
                v.mount_point,
                v.removable,
                now_secs(),
                v.fs_root,
                v.remote_id
            ],
            |r| r.get(0),
        )?;
        map.insert(v.remote_id, id);
    }
    Ok(map)
}

/// Agent volume id → hub volume id, for volumes already known.
pub fn volume_map(index: &Index, node_id: i64) -> Result<HashMap<i64, i64>, IndexError> {
    let mut stmt = index.conn.prepare(
        "SELECT remote_id, id FROM volumes WHERE node_id = ?1 AND remote_id IS NOT NULL",
    )?;
    let rows = stmt.query_map([node_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ApplyStats {
    pub upserted: u64,
    pub deleted: u64,
    pub orphans: u64,
}

/// Applies one batch from [`read_changes`] to the hub index.
pub fn apply_changes(
    index: &Index,
    volumes: &HashMap<i64, i64>,
    tombstones: &[i64],
    entries: &[SyncEntry],
    stats: &mut ApplyStats,
) -> Result<(), IndexError> {
    let tx = index.conn.unchecked_transaction()?;
    let local_vols: Vec<i64> = volumes.values().copied().collect();
    {
        let mut find =
            tx.prepare_cached("SELECT id FROM entries WHERE volume_id = ?1 AND remote_id = ?2")?;
        for &rid in tombstones {
            for &v in &local_vols {
                if let Some(id) = find
                    .query_row(params![v, rid], |r| r.get::<_, i64>(0))
                    .optional()?
                {
                    stats.deleted += delete_subtree(&tx, id)? as u64;
                    break;
                }
            }
        }
    }
    for e in entries {
        let Some(&vol) = volumes.get(&e.volume_id) else {
            stats.orphans += 1;
            continue;
        };
        let parent = match e.parent_id {
            None => None,
            Some(p) => {
                let local: Option<i64> = tx
                    .prepare_cached(
                        "SELECT id FROM entries WHERE volume_id = ?1 AND remote_id = ?2",
                    )?
                    .query_row(params![vol, p], |r| r.get(0))
                    .optional()?;
                match local {
                    Some(l) => Some(l),
                    None => {
                        stats.orphans += 1; // parent unknown: skip (next full pull fixes it)
                        continue;
                    }
                }
            }
        };
        let upsert = |tx: &rusqlite::Transaction| {
            tx.prepare_cached(
                "INSERT INTO entries (volume_id, parent_id, name, kind, size, mtime, inode, dev, nlink,
                                      partial_h, full_h, changed_rev, remote_id, place)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, ?12, ?13)
                 ON CONFLICT(volume_id, remote_id) WHERE remote_id IS NOT NULL DO UPDATE SET
                   parent_id = excluded.parent_id, name = excluded.name, kind = excluded.kind,
                   size = excluded.size, mtime = excluded.mtime, inode = excluded.inode,
                   dev = excluded.dev, nlink = excluded.nlink,
                   partial_h = excluded.partial_h, full_h = excluded.full_h, place = excluded.place",
            )?
            .execute(params![
                vol, parent, e.name, e.kind, e.size, e.mtime, e.inode, e.dev, e.nlink, e.partial,
                e.full, e.id, e.place
            ])
        };
        if let Err(err) = upsert(&tx) {
            // A stale entry with the same name under the same parent: replace it.
            let stale: Option<i64> = tx
                .query_row(
                    "SELECT id FROM entries WHERE parent_id IS ?1 AND name = ?2 AND volume_id = ?3",
                    params![parent, e.name, vol],
                    |r| r.get(0),
                )
                .optional()?;
            match stale {
                Some(id) => {
                    delete_subtree(&tx, id)?;
                    upsert(&tx)?;
                }
                None => return Err(err.into()),
            }
        }
        let id: i64 = tx
            .prepare_cached("SELECT id FROM entries WHERE volume_id = ?1 AND remote_id = ?2")?
            .query_row(params![vol, e.id], |r| r.get(0))?;
        match &e.media {
            Some((kind, m)) => {
                tx.prepare_cached(
                    "INSERT OR REPLACE INTO meta
                       (entry_id, mtime, kind, taken, camera, width, height, duration,
                        artist, album, title, year, track, lat, lon, sign)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                )?
                .execute(params![
                    id, e.mtime, kind, m.taken, m.camera, m.width, m.height, m.duration, m.artist,
                    m.album, m.title, m.year, m.track, m.lat, m.lon, e.sign
                ])?;
            }
            None => {
                tx.prepare_cached("DELETE FROM meta WHERE entry_id = ?1")?
                    .execute([id])?;
            }
        }
        match &e.damage {
            Some(d) => {
                tx.prepare_cached(
                    "INSERT OR REPLACE INTO integrity (entry_id, expected, found, seen)
                     VALUES (?1, ?2, ?3, ?4)",
                )?
                .execute(params![id, d.expected, d.found, d.seen])?;
            }
            None => {
                tx.prepare_cached("DELETE FROM integrity WHERE entry_id = ?1")?
                    .execute([id])?;
            }
        }
        stats.upserted += 1;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{self, ScanOptions, ScanProgress};

    fn scan_dir(idx: &mut Index, dir: &std::path::Path) {
        scan::scan(idx, dir, &ScanOptions::default(), &ScanProgress::default()).unwrap();
    }

    /// Pulls everything since `since` from `agent` into `hub`.
    fn pull(agent: &Index, hub: &Index, node: i64, since: u64) -> (u64, ApplyStats) {
        let vols: Vec<RemoteVolume> = agent
            .volumes()
            .unwrap()
            .into_iter()
            .filter(|v| !v.remote)
            .map(|v| RemoteVolume {
                remote_id: v.id,
                fs_uuid: v.fs_uuid,
                label: v.label,
                fs_type: v.fs_type.unwrap_or_default(),
                total_bytes: v.total_bytes,
                mount_point: v.mount_hint.unwrap_or_default(),
                fs_root: String::new(),
                removable: v.removable,
            })
            .collect();
        let map = apply_volumes(hub, node, &vols).unwrap();
        let mut stats = ApplyStats::default();
        let seq = read_changes(agent, since, 3, |t, e| {
            apply_changes(hub, &map, &t, &e, &mut stats).unwrap();
            true
        })
        .unwrap();
        (seq, stats)
    }

    fn names(idx: &Index, vol: i64) -> Vec<String> {
        let mut v: Vec<String> = idx
            .conn
            .prepare("SELECT name FROM entries WHERE volume_id = ?1 AND kind = 0")
            .unwrap()
            .query_map([vol], |r| r.get::<_, Vec<u8>>(0))
            .unwrap()
            .map(|n| String::from_utf8(n.unwrap()).unwrap())
            .collect();
        v.sort();
        v
    }

    /// Two machines showing each other's files: each passes on its own only.
    #[test]
    fn mutual_pull_does_not_echo() {
        let tmp = tempfile::tempdir().unwrap();
        let mut idx = Vec::new();
        for n in ["a", "b"] {
            let data = tmp.path().join(n);
            std::fs::create_dir_all(&data).unwrap();
            std::fs::write(data.join(format!("of-{n}")), n).unwrap();
            let mut i = Index::open(tmp.path().join(format!("{n}.db"))).unwrap();
            i.enable_sync_tracking().unwrap();
            scan_dir(&mut i, &data);
            idx.push(i);
        }
        let (a, b) = (&idx[0], &idx[1]);
        let node_b = upsert_node(a, "BBBB", "b", "127.0.0.1:1").unwrap();
        let node_a = upsert_node(b, "AAAA", "a", "127.0.0.1:2").unwrap();
        let files = |i: &Index, since: u64| {
            let (mut out, mut gone) = (Vec::new(), 0);
            read_changes(i, since, 100, |t, e| {
                gone += t.len();
                out.extend(e.into_iter().filter(|e| e.kind == 0).map(|e| e.name));
                true
            })
            .unwrap();
            (out, gone)
        };

        let before = b.seq().unwrap();
        pull(a, b, node_a, 0);
        assert_eq!(b.seq().unwrap(), before, "received files are not changes");
        pull(b, a, node_b, 0);
        assert_eq!(files(a, 0), (vec![b"of-a".to_vec()], 0));
        assert_eq!(files(b, 0), (vec![b"of-b".to_vec()], 0));

        // Forgetting a machine tells the others nothing.
        remove_node(b, node_a).unwrap();
        assert_eq!(b.seq().unwrap(), before);
        assert_eq!(files(b, before), (Vec::new(), 0));
        // Restarting neither.
        b.enable_sync_tracking().unwrap();
        assert_eq!(files(b, before), (Vec::new(), 0));
    }

    #[test]
    fn incremental_pull() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        std::fs::create_dir_all(data.join("a/b")).unwrap();
        std::fs::write(data.join("a/x"), b"1").unwrap();
        std::fs::write(data.join("a/b/y"), b"2").unwrap();

        let mut agent = Index::open(tmp.path().join("agent.db")).unwrap();
        agent.enable_sync_tracking().unwrap();
        scan_dir(&mut agent, &data);
        let hub = Index::open(tmp.path().join("hub.db")).unwrap();
        let node = upsert_node(&hub, "AAAA-BBBB", "nas", "127.0.0.1:1").unwrap();

        let (seq1, s1) = pull(&agent, &hub, node, 0);
        assert_eq!(s1.orphans, 0);
        let vol = *volume_map(&hub, node).unwrap().values().next().unwrap();
        assert_eq!(names(&hub, vol), ["x", "y"]);

        // Nothing changed: empty delta.
        let (seq2, s2) = pull(&agent, &hub, node, seq1);
        assert_eq!((s2.upserted, s2.deleted), (0, 0));
        assert_eq!(seq2, seq1);

        // Delete a folder, add and modify files.
        std::fs::remove_dir_all(data.join("a/b")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(data.join("a/x"), b"22").unwrap();
        std::fs::write(data.join("a/z"), b"3").unwrap();
        scan_dir(&mut agent, &data);
        let (_, s3) = pull(&agent, &hub, node, seq2);
        assert!(s3.deleted >= 2, "{s3:?}");
        assert_eq!(s3.orphans, 0);
        assert_eq!(names(&hub, vol), ["x", "z"]);
        let size: i64 = hub
            .conn
            .query_row(
                "SELECT size FROM entries WHERE volume_id = ?1 AND name = x'78'",
                [vol],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(size, 2);

        remove_node(&hub, node).unwrap();
        assert!(nodes(&hub).unwrap().is_empty());
        let left: i64 = hub
            .conn
            .query_row(
                "SELECT count(*) FROM entries WHERE volume_id = ?1",
                [vol],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn media_and_damage_travel() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("song.mp3"), b"not really a song").unwrap();
        std::fs::write(data.join("notes.txt"), b"hello").unwrap();

        let mut agent = Index::open(tmp.path().join("agent.db")).unwrap();
        agent.enable_sync_tracking().unwrap();
        scan_dir(&mut agent, &data);
        let hub = Index::open(tmp.path().join("hub.db")).unwrap();
        let node = upsert_node(&hub, "AAAA-BBBB", "nas", "127.0.0.1:1").unwrap();
        let (seq1, _) = pull(&agent, &hub, node, 0);

        let id_of = |idx: &Index, name: &str| -> i64 {
            idx.conn
                .query_row(
                    "SELECT id FROM entries WHERE name = ?1",
                    [name.as_bytes()],
                    |r| r.get(0),
                )
                .unwrap()
        };
        let (song, notes) = (id_of(&agent, "song.mp3"), id_of(&agent, "notes.txt"));
        let mtime: i64 = agent
            .conn
            .query_row("SELECT mtime FROM entries WHERE id = ?1", [song], |r| {
                r.get(0)
            })
            .unwrap();
        // The agent reads the song's tags, finds nothing in the text file,
        // and sees the text file damaged.
        agent
            .conn
            .execute_batch(&format!(
                "INSERT INTO meta (entry_id, mtime, kind, artist, album, duration)
                   VALUES ({song}, {mtime}, 2, 'Miles Davis', 'Kind of Blue', 545.5);
                 INSERT INTO meta (entry_id, mtime, kind)
                   SELECT {notes}, mtime, 0 FROM entries WHERE id = {notes};
                 INSERT INTO integrity VALUES ({notes}, x'01', x'02', 42);
                 UPDATE meta SET sign = x'0a0b' WHERE entry_id = {song};
                 UPDATE entries SET place = 77 WHERE id = {song};"
            ))
            .unwrap();
        let (seq2, s2) = pull(&agent, &hub, node, seq1);
        assert_eq!(s2.upserted, 2, "only the song and the damaged file");

        let (hsong, hnotes) = (id_of(&hub, "song.mp3"), id_of(&hub, "notes.txt"));
        let row: (i64, String, f64) = hub
            .conn
            .query_row(
                "SELECT kind, artist, duration FROM meta WHERE entry_id = ?1",
                [hsong],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(row, (2, "Miles Davis".into(), 545.5));
        let sign = |h: &Index| -> Option<Vec<u8>> {
            h.conn
                .query_row("SELECT sign FROM meta WHERE entry_id = ?1", [hsong], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        assert_eq!(sign(&hub), Some(vec![10, 11]));
        let place: Option<i64> = hub
            .conn
            .query_row("SELECT place FROM entries WHERE id = ?1", [hsong], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(place, Some(77));
        let none: i64 = hub
            .conn
            .query_row(
                "SELECT count(*) FROM meta WHERE entry_id = ?1",
                [hnotes],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(none, 0, "files that are not media stay on the agent");
        let seen: i64 = hub
            .conn
            .query_row(
                "SELECT seen FROM integrity WHERE entry_id = ?1",
                [hnotes],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(seen, 42);

        // The damage is cleared on the agent: the hub follows.
        agent
            .conn
            .execute("DELETE FROM integrity WHERE entry_id = ?1", [notes])
            .unwrap();
        pull(&agent, &hub, node, seq2);
        let left: i64 = hub
            .conn
            .query_row("SELECT count(*) FROM integrity", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }
}
