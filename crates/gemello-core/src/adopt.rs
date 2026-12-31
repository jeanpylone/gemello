//! Until 0.1.46, macOS and Windows did not tell mounted disks from each
//! other: on a Mac all files were on the disk `/`, on Windows a disk was its
//! letter. What was known of a disk goes to it when it is scanned again.

use rusqlite::{OptionalExtension, params};

use crate::index::{Index, IndexError, LOCAL_DEVICE_ID};
use crate::moves::Moves;
use crate::util::{bytes_to_os, os_to_bytes};
use crate::volume::{self, Location};

/// To be called before `loc` is scanned.
pub(crate) fn adopt(index: &Index, loc: &Location, moves: &Moves) -> Result<(), IndexError> {
    let (id, mount) = (&loc.volume.fs_uuid, &loc.mount.mount_point);
    let former = volume::former_id(mount);
    if *id == former {
        return Ok(());
    }
    let known = |uuid: &str| -> rusqlite::Result<Option<i64>> {
        index
            .conn
            .prepare_cached(
                "SELECT v.id FROM volumes v JOIN nodes n ON n.id = v.node_id
                 WHERE n.device_id = ?1 AND v.fs_uuid = ?2",
            )?
            .query_row(params![LOCAL_DEVICE_ID, uuid], |r| r.get(0))
            .optional()
    };
    let Some(old) = known(&former)? else {
        return Ok(());
    };
    // Where this disk is in the former one.
    let below: Vec<_> = mount
        .components()
        .filter(|c| matches!(c, std::path::Component::Normal(_)))
        .map(|c| os_to_bytes(c.as_os_str()))
        .collect();
    if below.is_empty() {
        // The same disk, under a better name.
        if known(id)?.is_none() {
            index.conn.execute(
                "UPDATE volumes SET fs_uuid = ?2 WHERE id = ?1",
                params![old, id],
            )?;
        }
    } else {
        let mut entry = index
            .conn
            .query_row(
                "SELECT id FROM entries WHERE +volume_id = ?1 AND parent_id IS NULL",
                [old],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        for name in below {
            let Some(parent) = entry else { break };
            entry = index
                .conn
                .query_row(
                    "SELECT id FROM entries WHERE parent_id = ?1 AND name = ?2",
                    params![parent, name],
                    |r| r.get(0),
                )
                .optional()?;
        }
        if let Some(entry) = entry {
            let node = index.local_node_id()?;
            let new = index.upsert_volume(node, &loc.volume, mount)?;
            moves.hand_over(&index.conn, entry, new)?;
            crate::scan::delete_subtree_batched(&index.conn, entry)?;
        }
    }
    // The followed folders of that disk.
    let folders: Vec<(i64, Vec<u8>)> = index
        .conn
        .prepare("SELECT id, path FROM folders WHERE fs_uuid = ?1")?
        .query_map([&former], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (folder, path) in folders {
        let path = std::path::PathBuf::from(bytes_to_os(&path));
        if path.starts_with(mount) && volume::locate(&path).is_ok_and(|l| l.volume.fs_uuid == *id) {
            index.conn.execute(
                "UPDATE folders SET fs_uuid = ?2 WHERE id = ?1",
                params![folder, id],
            )?;
        }
    }
    Ok(())
}
