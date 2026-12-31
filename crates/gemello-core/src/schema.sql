-- Gemello index schema v1 (see SPEC §5)

CREATE TABLE nodes (
  id          INTEGER PRIMARY KEY,
  device_id   TEXT UNIQUE NOT NULL,
  name        BLOB NOT NULL,                    -- raw OS bytes
  last_seen   INTEGER
);

CREATE TABLE volumes (
  id          INTEGER PRIMARY KEY,
  node_id     INTEGER NOT NULL REFERENCES nodes(id),
  fs_uuid     TEXT NOT NULL,
  label       TEXT,
  fs_type     TEXT,
  total_bytes INTEGER,
  mount_hint  TEXT,
  removable   INTEGER NOT NULL DEFAULT 0,
  last_seen   INTEGER,
  UNIQUE (node_id, fs_uuid)
);

CREATE TABLE entries (
  id          INTEGER PRIMARY KEY,
  volume_id   INTEGER NOT NULL REFERENCES volumes(id),
  parent_id   INTEGER REFERENCES entries(id),   -- NULL for the volume root
  name        BLOB NOT NULL,                    -- raw OS bytes
  kind        INTEGER NOT NULL,          -- 0 file, 1 dir, 2 symlink
  size        INTEGER NOT NULL,
  mtime       INTEGER NOT NULL,          -- nanoseconds since epoch
  inode       INTEGER,
  dev         INTEGER,
  nlink       INTEGER,
  partial_h   BLOB,                      -- 16 bytes
  full_h      BLOB,                      -- 32 bytes
  changed_rev INTEGER NOT NULL,                 -- scan revision of last change
  UNIQUE (parent_id, name)
);
CREATE INDEX entries_volume ON entries(volume_id);
CREATE INDEX entries_size   ON entries(size)   WHERE kind = 0;
CREATE INDEX entries_full_h ON entries(full_h) WHERE full_h IS NOT NULL;

CREATE TABLE dir_digests (
  entry_id     INTEGER PRIMARY KEY REFERENCES entries(id) ON DELETE CASCADE,
  strict_h     BLOB NOT NULL,
  content_h    BLOB NOT NULL,
  total_bytes  INTEGER NOT NULL,
  file_count   INTEGER NOT NULL,
  dup_bytes    INTEGER NOT NULL,
  analysis_rev INTEGER NOT NULL
);

CREATE TABLE scans (
  id         INTEGER PRIMARY KEY,
  volume_id  INTEGER NOT NULL REFERENCES volumes(id),
  rev        INTEGER NOT NULL,
  started    INTEGER NOT NULL,
  finished   INTEGER,
  status     TEXT NOT NULL,
  stats_json TEXT
);

CREATE TABLE plans (
  id         INTEGER PRIMARY KEY,
  created    INTEGER NOT NULL,
  status     TEXT NOT NULL,
  rules_json TEXT
);

CREATE TABLE journal (
  id        INTEGER PRIMARY KEY,
  plan_id   INTEGER NOT NULL REFERENCES plans(id),
  op        TEXT NOT NULL,
  src       TEXT NOT NULL,
  dst       TEXT,
  status    TEXT NOT NULL,
  ts        INTEGER NOT NULL,
  undo_json TEXT
);

CREATE INDEX dir_digests_content ON dir_digests(content_h);

-- v3: action plans
CREATE TABLE plan_items (
  id        INTEGER PRIMARY KEY,
  plan_id   INTEGER NOT NULL REFERENCES plans(id) ON DELETE CASCADE,
  grp       INTEGER NOT NULL,          -- group number within the plan
  kind      TEXT NOT NULL,             -- 'twin' | 'dupe'
  op        TEXT NOT NULL,             -- 'keep' | 'quarantine' | 'hardlink'
  entry_id  INTEGER NOT NULL,
  volume_id INTEGER NOT NULL,
  path      TEXT NOT NULL,             -- absolute path at planning time
  is_dir    INTEGER NOT NULL,
  bytes     INTEGER NOT NULL,
  mtime     INTEGER NOT NULL,
  excluded  INTEGER NOT NULL DEFAULT 0,
  status    TEXT NOT NULL DEFAULT 'planned', -- planned|done|skipped|failed|undone|purged
  message   TEXT,
  dst       TEXT,                      -- quarantine location
  undo_json TEXT,
  ts        INTEGER
);
CREATE INDEX plan_items_plan ON plan_items(plan_id, grp);
-- Unique suffix of the plan's quarantine folders.
ALTER TABLE plans ADD COLUMN token TEXT;

-- v4: duplicate groups, materialised by analysis (fast paging at any size)
CREATE TABLE dup_groups (
  full_h  BLOB PRIMARY KEY,
  size    INTEGER NOT NULL,
  phys    INTEGER NOT NULL,          -- distinct physical files (hard links count once)
  reclaim INTEGER NOT NULL           -- size * (phys - 1)
) WITHOUT ROWID;
CREATE INDEX dup_groups_reclaim ON dup_groups(reclaim DESC, full_h);

-- v5: remote nodes and incremental sync
ALTER TABLE entries ADD COLUMN remote_id INTEGER;   -- id on the agent (hub side)
ALTER TABLE entries ADD COLUMN seq INTEGER NOT NULL DEFAULT 0; -- change sequence (agent side)
CREATE UNIQUE INDEX entries_remote ON entries(volume_id, remote_id) WHERE remote_id IS NOT NULL;
CREATE INDEX entries_seq ON entries(seq) WHERE seq > 0;
ALTER TABLE volumes ADD COLUMN fs_root TEXT;
ALTER TABLE volumes ADD COLUMN remote_id INTEGER;
ALTER TABLE nodes ADD COLUMN address TEXT;
ALTER TABLE nodes ADD COLUMN sync_seq INTEGER NOT NULL DEFAULT 0;
ALTER TABLE nodes ADD COLUMN last_sync INTEGER;
ALTER TABLE nodes ADD COLUMN last_error TEXT;
CREATE TABLE counters (name TEXT PRIMARY KEY, value INTEGER NOT NULL);
INSERT INTO counters VALUES ('seq', 0);
CREATE TABLE tombstones (id INTEGER NOT NULL, seq INTEGER NOT NULL);
CREATE INDEX tombstones_seq ON tombstones(seq);

-- v6: perceptual fingerprints of pictures (similar photos)
CREATE TABLE phashes (
  entry_id INTEGER PRIMARY KEY REFERENCES entries(id) ON DELETE CASCADE,
  size     INTEGER NOT NULL,         -- size and mtime when computed (staleness)
  mtime    INTEGER NOT NULL,
  phash    INTEGER,                  -- 64-bit DCT hash; NULL: not decodable
  width    INTEGER,
  height   INTEGER
);

-- v7: folders kept up to date automatically (watched or rescanned)
CREATE TABLE folders (
  id         INTEGER PRIMARY KEY,
  path       BLOB NOT NULL UNIQUE,     -- canonical, raw OS bytes
  fs_uuid    TEXT NOT NULL,            -- volume it lives on (offline detection)
  added      INTEGER NOT NULL,
  last_scan  INTEGER,
  last_error TEXT
);

-- v8: folders left out of the followed ones (scans and watches skip them)
CREATE TABLE exclusions (
  path   BLOB PRIMARY KEY,          -- canonical, raw OS bytes
  added  INTEGER NOT NULL
);

-- v9: the cart (a draft plan filled from any page) and settings
ALTER TABLE plans ADD COLUMN cart INTEGER NOT NULL DEFAULT 0;
-- When the plan was executed (quarantine kept for a while after).
ALTER TABLE plans ADD COLUMN executed INTEGER;
CREATE TABLE settings (
  scope  TEXT NOT NULL,             -- 'global' (more scopes later)
  key    TEXT NOT NULL,
  value  TEXT NOT NULL,             -- JSON
  PRIMARY KEY (scope, key)
) WITHOUT ROWID;

-- v10: folder roles (wanted duplicates, alerts) and why a copy is kept
CREATE TABLE roles (
  entry_id INTEGER PRIMARY KEY REFERENCES entries(id) ON DELETE CASCADE,
  role     TEXT NOT NULL,            -- sync, backup, reference, important, transit, archive
  peer     INTEGER REFERENCES entries(id) ON DELETE SET NULL, -- other side (sync, backup)
  added    INTEGER NOT NULL
);
ALTER TABLE plan_items ADD COLUMN reason TEXT;  -- kept copy: why this one
-- Bytes of a folder's files that have other hard links (not freed by removing it).
ALTER TABLE dir_digests ADD COLUMN linked_bytes INTEGER NOT NULL DEFAULT 0;
-- v11: entries left out by the settings (minimum size, ignored patterns), set by the analysis
ALTER TABLE entries ADD COLUMN ignored INTEGER NOT NULL DEFAULT 0;
CREATE INDEX entries_ignored ON entries(id) WHERE ignored = 1;
-- v12: groups the user said are not duplicates (triage), by content: files:<digest>, folders:<content digest>
CREATE TABLE dismissed (key TEXT PRIMARY KEY, added INTEGER NOT NULL);
-- v13: tags, on contents (every copy of a file, by its digest) and on folders (all they hold)
CREATE TABLE tags (
  id      INTEGER PRIMARY KEY,
  name    TEXT NOT NULL UNIQUE,
  color   TEXT,
  builtin TEXT UNIQUE                -- 'protected' | 'keep' | NULL (the user's own)
);
INSERT INTO tags (name, builtin) VALUES ('protected', 'protected'), ('keep', 'keep');
CREATE TABLE content_tags (
  full_h  BLOB NOT NULL,
  tag_id  INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  size    INTEGER NOT NULL,
  added   INTEGER NOT NULL,
  PRIMARY KEY (full_h, tag_id)
) WITHOUT ROWID;
CREATE INDEX content_tags_tag ON content_tags(tag_id);
CREATE TABLE dir_tags (
  entry_id INTEGER NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
  tag_id   INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  added    INTEGER NOT NULL,
  PRIMARY KEY (entry_id, tag_id)
) WITHOUT ROWID;
CREATE INDEX dir_tags_tag ON dir_tags(tag_id);
-- v14: contents the user deleted on purpose (every copy), to spot them when they come back
CREATE TABLE deleted (
  full_h  BLOB PRIMARY KEY,
  size    INTEGER NOT NULL,
  name    TEXT NOT NULL,             -- a name it had (display)
  plan_id INTEGER,                   -- the plan that deleted it (undo forgets it)
  added   INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX deleted_size ON deleted(size);
-- v15: every file fingerprinted in the background and checked again from time to time
-- When the file was last read whole (fingerprinted or verified), unix seconds.
ALTER TABLE entries ADD COLUMN checked INTEGER;
CREATE INDEX entries_unhashed ON entries(volume_id, checked) WHERE kind = 0 AND full_h IS NULL;
CREATE INDEX entries_checked ON entries(volume_id, checked) WHERE kind = 0 AND full_h IS NOT NULL;
-- Files whose contents changed although their size and date did not (damage).
CREATE TABLE integrity (
  entry_id INTEGER PRIMARY KEY REFERENCES entries(id) ON DELETE CASCADE,
  expected BLOB NOT NULL,
  found    BLOB NOT NULL,
  seen     INTEGER NOT NULL
);
-- Where contents used to be: a file removed, or its contents replaced.
CREATE TABLE gone (
  full_h    BLOB NOT NULL,
  volume_id INTEGER NOT NULL,
  parent_id INTEGER NOT NULL,
  name      BLOB NOT NULL,
  size      INTEGER NOT NULL,
  mtime     INTEGER NOT NULL,
  until     INTEGER NOT NULL,
  PRIMARY KEY (full_h, volume_id, parent_id, name)
) WITHOUT ROWID;
CREATE INDEX gone_size ON gone(size);
CREATE TRIGGER gone_del AFTER DELETE ON entries
WHEN OLD.kind = 0 AND OLD.full_h IS NOT NULL AND OLD.parent_id IS NOT NULL BEGIN
  INSERT OR REPLACE INTO gone VALUES (OLD.full_h, OLD.volume_id, OLD.parent_id, OLD.name,
    OLD.size, OLD.mtime, CAST(strftime('%s', 'now') AS INTEGER));
END;
CREATE TRIGGER gone_upd AFTER UPDATE OF full_h ON entries
WHEN OLD.kind = 0 AND OLD.full_h IS NOT NULL AND OLD.parent_id IS NOT NULL
  AND (NEW.full_h IS NULL OR NEW.full_h != OLD.full_h) BEGIN
  INSERT OR REPLACE INTO gone VALUES (OLD.full_h, OLD.volume_id, OLD.parent_id, OLD.name,
    OLD.size, OLD.mtime, CAST(strftime('%s', 'now') AS INTEGER));
END;
-- v16: file operations (rename, new folder, move, copy, undo) and rules that queue them
CREATE TABLE rules (
  id       INTEGER PRIMARY KEY,
  json     TEXT NOT NULL,
  last_run INTEGER
);
CREATE TABLE ops (
  id        INTEGER PRIMARY KEY,
  kind      TEXT NOT NULL,           -- rename | mkdir | move | copy | undo
  entry_id  INTEGER,                 -- the item (rename, move, copy)
  dest_id   INTEGER,                 -- the folder it goes into (move, copy, mkdir)
  name      TEXT,                    -- new name (rename, mkdir)
  subdir    TEXT,                    -- sub-folders made under dest (rules)
  src       TEXT,                    -- display paths when queued
  dest      TEXT,
  result    TEXT,                    -- where it ended up
  bytes     INTEGER NOT NULL DEFAULT 0,
  status    TEXT NOT NULL,           -- proposed|queued|running|done|failed|cancelled|undone
  message   TEXT,
  undo_json TEXT,
  undo_of   INTEGER,                 -- the operation an undo undoes
  rule_id   INTEGER,
  created   INTEGER NOT NULL,
  finished  INTEGER
);
CREATE INDEX ops_status ON ops(status);
CREATE TABLE rule_seen (
  rule_id  INTEGER NOT NULL,
  entry_id INTEGER NOT NULL,
  PRIMARY KEY (rule_id, entry_id)
) WITHOUT ROWID;

-- v17: what media files say of themselves (EXIF, tags, ffprobe); kind 0: not media
CREATE TABLE meta (
  entry_id INTEGER PRIMARY KEY REFERENCES entries(id) ON DELETE CASCADE,
  mtime    INTEGER NOT NULL,       -- the file's mtime when read
  kind     INTEGER NOT NULL,       -- 0 other, 1 photo, 2 audio, 3 video
  taken    INTEGER,                -- civil time written by the camera (seconds)
  camera   TEXT,
  width    INTEGER,
  height   INTEGER,
  duration REAL,                   -- seconds
  artist   TEXT,
  album    TEXT,
  title    TEXT,
  year     INTEGER,
  track    INTEGER,
  lat      REAL,
  lon      REAL
);
CREATE INDEX meta_kind ON meta(kind) WHERE kind > 0;
CREATE INDEX meta_artist ON meta(lower(artist), lower(album)) WHERE kind = 2;

-- v18: tags, folder roles and triage decisions, as shared between machines (decisions.rs)
CREATE TABLE decisions (
  key    TEXT PRIMARY KEY,          -- JSON: what it is about, the same on every machine
  value  TEXT,                      -- JSON; NULL: taken back
  stamp  INTEGER NOT NULL,          -- when it was decided (ms); the latest wins
  seq    INTEGER NOT NULL,          -- order of arrival here (what others ask for)
  target INTEGER,                   -- the folder or tag it is applied to here (NULL: not yet)
  part   INTEGER NOT NULL DEFAULT 0 -- a role whose other folder is not known here
) WITHOUT ROWID;
CREATE INDEX decisions_seq ON decisions(seq);
INSERT INTO counters VALUES ('choices', 0);
-- Counts changes, so that looking for new decisions costs nothing when there are none.
CREATE TRIGGER choices_tags_insert AFTER INSERT ON tags BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_tags_update AFTER UPDATE ON tags BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_tags_delete AFTER DELETE ON tags BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_content_tags_insert AFTER INSERT ON content_tags BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_content_tags_delete AFTER DELETE ON content_tags BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_dir_tags_insert AFTER INSERT ON dir_tags BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_dir_tags_delete AFTER DELETE ON dir_tags BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_roles_insert AFTER INSERT ON roles BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_roles_update AFTER UPDATE ON roles BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_roles_delete AFTER DELETE ON roles BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_dismissed_insert AFTER INSERT ON dismissed BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_dismissed_delete AFTER DELETE ON dismissed BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_deleted_insert AFTER INSERT ON deleted BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;
CREATE TRIGGER choices_deleted_delete AFTER DELETE ON deleted BEGIN UPDATE counters SET value = value + 1 WHERE name = 'choices'; END;

-- v19: many files renamed at once; the space used day after day
ALTER TABLE ops ADD COLUMN items TEXT;   -- JSON: the files and their new names
CREATE TABLE usage (
  day       INTEGER NOT NULL,            -- days since 1970, on this machine's clock
  volume_id INTEGER NOT NULL REFERENCES volumes(id) ON DELETE CASCADE,
  files     INTEGER NOT NULL,
  bytes     INTEGER NOT NULL,            -- of the indexed files
  dup_bytes INTEGER NOT NULL,
  used      INTEGER,                     -- of the whole disk, when it is reachable
  total     INTEGER,
  PRIMARY KEY (volume_id, day)
) WITHOUT ROWID;
-- v20: files with several hard links, counted once in each folder
-- Bytes met more than once inside the folder (size on disk: total_bytes - shared_bytes).
ALTER TABLE dir_digests ADD COLUMN shared_bytes INTEGER NOT NULL DEFAULT 0;
-- Of the size on disk, bytes also linked from outside: not freed by removing the folder.
ALTER TABLE dir_digests ADD COLUMN held_bytes INTEGER NOT NULL DEFAULT 0;
-- Size of the file, as checked before acting; `bytes`: what removing it frees.
ALTER TABLE plan_items ADD COLUMN size INTEGER;

-- v21: other versions of a video, sound or document (alike.rs); meta.kind 4: a document
-- What it shows, sounds like or says, to compare it with others. Empty: nothing to compare.
ALTER TABLE meta ADD COLUMN sign BLOB;
CREATE INDEX meta_unsigned ON meta(kind) WHERE kind > 1 AND sign IS NULL;
CREATE INDEX meta_signed ON meta(kind) WHERE kind > 1 AND length(sign) > 0;

-- v22: copies sharing their data without being hard links (extents.rs)
-- Where the data lies: the same number, one copy on disk. 0: its own; NULL: not looked at.
ALTER TABLE entries ADD COLUMN place INTEGER;
CREATE INDEX entries_place ON entries(place) WHERE place > 0;
