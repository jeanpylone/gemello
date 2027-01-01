//! Hub side: pairing with agents and pulling their index.

use std::path::Path;
use std::time::Duration;

use crate::sources;
use anyhow::{Context, Result, bail};
use gemello_core::Index;
use gemello_core::media::Meta;
use gemello_core::sync::{self, ApplyStats, Damage, RemoteVolume, SyncEntry};
use gemello_proto::tls::{self, DeviceId, Identity};
use gemello_proto::v1::{self, agent_client::AgentClient};
use serde::Serialize;

/// `gemello://<addr>?id=<device-id>&token=<token>`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingLine {
    pub addr: String,
    pub device_id: DeviceId,
    pub token: String,
}

impl PairingLine {
    pub fn parse(line: &str) -> Result<Self> {
        let rest = line
            .trim()
            .strip_prefix("gemello://")
            .context("a pairing line starts with gemello://")?;
        let (addr, query) = rest.split_once('?').context("missing ?id=…&token=…")?;
        let (mut id, mut token) = (None, None);
        for kv in query.split('&') {
            match kv.split_once('=') {
                Some(("id", v)) => id = Some(DeviceId::parse(v)?),
                Some(("token", v)) => token = Some(crate::server::normalize_token(v)),
                _ => {}
            }
        }
        if addr.is_empty() {
            bail!("missing agent address");
        }
        Ok(Self {
            addr: addr.to_string(),
            device_id: id.context("missing id=")?,
            token: token.filter(|t| !t.is_empty()).context("missing token=")?,
        })
    }
}

/// This node's identity, stored next to the index.
/// What an agent said of itself at the last sync (in memory).
#[derive(Debug, Clone, Serialize)]
pub struct AgentInfo {
    pub version: String,
    pub os: String,
    pub arch: String,
    /// Release target; empty before 0.1.12 (no updates from the hub).
    pub target: String,
    /// Run by `gemello daemon`: updates sent by the hub can be installed.
    pub supervised: bool,
    /// Started with `--allow-actions`: hubs may change its files.
    pub actions: bool,
    /// "full", "limited", "missing"; empty before 0.1.52.
    pub ffmpeg: String,
    /// In bytes, now and at most; 0 when not known.
    pub memory: u64,
    pub memory_peak: u64,
}

static AGENTS: std::sync::Mutex<Option<std::collections::HashMap<i64, AgentInfo>>> =
    std::sync::Mutex::new(None);

fn remember(node_id: i64, info: &v1::NodeInfo) {
    AGENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default()
        .insert(
            node_id,
            AgentInfo {
                version: info.version.clone(),
                os: info.os.clone(),
                arch: info.arch.clone(),
                target: info.target.clone(),
                supervised: info.supervised,
                actions: info.actions_allowed,
                ffmpeg: info.ffmpeg.clone(),
                memory: info.memory,
                memory_peak: info.memory_peak,
            },
        );
}

/// What each agent said of itself at its last sync.
pub fn agents() -> std::collections::HashMap<i64, AgentInfo> {
    AGENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

/// How fast an agent fingerprints pictures, as seen from here.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Speed {
    pub pictures: u64,
    pub seconds: f64,
}

/// By address, since this hub started.
static SPEEDS: std::sync::Mutex<Option<std::collections::HashMap<String, Speed>>> =
    std::sync::Mutex::new(None);

pub fn speeds() -> std::collections::HashMap<String, Speed> {
    SPEEDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

fn timed(addr: &str, pictures: usize, took: std::time::Duration) {
    let mut all = SPEEDS.lock().unwrap_or_else(|e| e.into_inner());
    let s = all
        .get_or_insert_default()
        .entry(addr.to_string())
        .or_default();
    s.pictures += pictures as u64;
    s.seconds += took.as_secs_f64();
}

/// Where the hub looks for releases to send to agents:
/// `GEMELLO_UPDATE_SOURCE` (comma-separated), or the official feed.
pub fn update_sources() -> Vec<String> {
    std::env::var("GEMELLO_UPDATE_SOURCE")
        .ok()
        .map(|v| {
            v.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec![gemello_supervisor::source::DEFAULT_FEED.to_string()])
}

/// Sends the newest signed release for node `node_id` (newer than what it
/// runs) to its agent, whose daemon installs it. Returns the version sent.
pub async fn push_update(index_path: &Path, node_id: i64, sources: &[String]) -> Result<String> {
    let id = identity(index_path)?;
    let node = {
        let idx = Index::open(index_path)?;
        sync::node(&idx, node_id)?.context("unknown node")?
    };
    let addr = node.address.clone().context("node has no address")?;
    let device = DeviceId::parse(&node.device_id)?;
    let mut c = client(&id, &addr, &device).await?;
    let info = c
        .hello(v1::HelloRequest {
            hub_name: hub_name(index_path),
            hub_version: gemello_core::VERSION.into(),
            share_port: crate::server::share_port(),
        })
        .await
        .map_err(|s| anyhow::anyhow!("{}", s.message()))?
        .into_inner();
    remember(node_id, &info);
    if info.target.is_empty() {
        bail!(
            "{} runs Gemello {}, too old to be updated from the hub: update it by hand once",
            info.name,
            info.version
        );
    }
    if !info.supervised {
        bail!(
            "{} is not run by `gemello daemon`: update it by hand",
            info.name
        );
    }
    let (target, current) = (info.target.clone(), info.version.clone());
    let sources = sources.to_vec();
    let (cand, archive) = tokio::task::spawn_blocking(move || -> Result<_> {
        use gemello_supervisor::source::from_spec;
        let mut problems = Vec::new();
        for spec in &sources {
            let src = from_spec(spec);
            let mut cands = match src.candidates(&target, false) {
                Ok((c, p)) => {
                    problems.extend(p);
                    c
                }
                Err(e) => {
                    problems.push(format!("{spec}: {e:#}"));
                    continue;
                }
            };
            cands.retain(|c| {
                gemello_supervisor::store::cmp_versions(&c.manifest.version, &current).is_gt()
            });
            cands.sort_by(|a, b| {
                gemello_supervisor::store::cmp_versions(&b.manifest.version, &a.manifest.version)
            });
            if let Some(c) = cands.into_iter().next() {
                let bytes = src.fetch(&c)?;
                return Ok((c, bytes));
            }
        }
        if problems.is_empty() {
            bail!("no release newer than {current} for {target}")
        }
        bail!(
            "no release newer than {current} for {target} ({})",
            problems.join("; ")
        )
    })
    .await??;
    let reply = c
        .update(v1::UpdateRequest {
            manifest: cand.signed.clone(),
            signature: cand.signature.clone().unwrap_or_default(),
            archive,
        })
        .await
        .map_err(|s| anyhow::anyhow!("{}", s.message()))?
        .into_inner();
    Ok(reply.version)
}

pub fn identity(index_path: &Path) -> Result<Identity> {
    let dir = index_path.parent().context("index path has no parent")?;
    Identity::load_or_create(&dir.join("identity"))
}

/// How this machine introduces itself: the name it shares its files under,
/// if it does, or the host name.
pub fn hub_name(index_path: &Path) -> String {
    use gemello_core::settings::{self, SHARE, ShareOptions};
    if let Ok(Some(o)) =
        Index::open(index_path).and_then(|i| settings::get::<ShareOptions>(&i, SHARE))
    {
        return o.name;
    }
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .unwrap_or_else(|| "hub".into())
}

async fn client(
    id: &Identity,
    addr: &str,
    device: &DeviceId,
) -> Result<AgentClient<tonic::transport::Channel>> {
    let ch = tls::connect(addr, device, id).await?;
    Ok(AgentClient::new(ch).max_decoding_message_size(64 << 20))
}

/// Pairs with the agent described by `line` and records it; returns the node id.
pub async fn pair(index_path: &Path, line: &str) -> Result<(i64, v1::NodeInfo)> {
    let p = PairingLine::parse(line)?;
    let id = identity(index_path)?;
    let mut c = client(&id, &p.addr, &p.device_id).await?;
    let info = c
        .pair(v1::PairRequest {
            token: p.token,
            hub_name: hub_name(index_path),
        })
        .await
        .map_err(|s| anyhow::anyhow!("pairing refused: {}", s.message()))?
        .into_inner();
    let idx = Index::open(index_path)?;
    let node = sync::upsert_node(&idx, &info.device_id, &info.name, &p.addr)?;
    Ok((node, info))
}

/// Where a pairing without a code stands (see [`ask_pairing`]).
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Asked {
    /// This agent needs its code: older than 0.1.30, or without a page.
    Code,
    /// To be accepted on the agent's page.
    Waiting {
        page_port: u32,
    },
    Accepted {
        id: i64,
        name: String,
    },
    Refused,
    Expired,
}

/// Asks the agent at `addr` to pair (`start`), or what became of it.
pub async fn ask_pairing(
    index_path: &Path,
    addr: &str,
    device: &str,
    start: bool,
) -> Result<Asked> {
    use v1::ask_pairing_reply::State;
    let device = DeviceId::parse(device)?;
    let id = identity(index_path)?;
    let mut c = client(&id, addr, &device).await?;
    let r = match c
        .ask_pairing(v1::AskPairingRequest {
            hub_name: hub_name(index_path),
            start,
            share_port: crate::server::share_port(),
        })
        .await
    {
        Ok(r) => r.into_inner(),
        Err(s) if s.code() == tonic::Code::Unimplemented => return Ok(Asked::Code),
        Err(s) => bail!("{}", s.message()),
    };
    Ok(match r.state() {
        State::Code => Asked::Code,
        State::Waiting => Asked::Waiting {
            page_port: r.page_port,
        },
        State::Refused => Asked::Refused,
        State::None => Asked::Expired,
        State::Accepted => {
            let info = r.info.context("incomplete answer")?;
            let idx = Index::open(index_path)?;
            Asked::Accepted {
                id: sync::upsert_node(&idx, device.as_str(), &info.name, addr)?,
                name: info.name,
            }
        }
    })
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SyncReport {
    pub node: String,
    pub volumes: usize,
    pub from_seq: u64,
    pub to_seq: u64,
    pub stats: ApplyStats,
}

fn from_proto(e: v1::Entry) -> SyncEntry {
    SyncEntry {
        id: e.id,
        volume_id: e.volume_id,
        parent_id: (e.parent_id != 0).then_some(e.parent_id),
        name: e.name,
        kind: e.kind as i64,
        size: e.size,
        mtime: e.mtime,
        inode: e.inode,
        dev: e.dev,
        nlink: e.nlink,
        place: e.place,
        partial: (!e.partial.is_empty()).then_some(e.partial),
        full: (!e.full.is_empty()).then_some(e.full),
        sign: e
            .media
            .as_ref()
            .map(|m| m.sign.clone())
            .filter(|s| !s.is_empty()),
        media: e.media.map(|m| {
            (
                m.kind as i64,
                Meta {
                    taken: m.taken,
                    camera: m.camera,
                    width: m.width,
                    height: m.height,
                    duration: m.duration,
                    artist: m.artist,
                    album: m.album,
                    title: m.title,
                    year: m.year,
                    track: m.track,
                    lat: m.lat,
                    lon: m.lon,
                },
            )
        }),
        damage: e.damage.map(|d| Damage {
            expected: d.expected,
            found: d.found,
            seen: d.seen,
        }),
    }
}

/// The node, if it is a place without Gemello.
async fn source_of(index_path: &Path, node_id: i64) -> Result<Option<sync::NodeRecord>> {
    let path = index_path.to_path_buf();
    let node = tokio::task::spawn_blocking(move || {
        Index::open(&path).and_then(|i| sync::node(&i, node_id))
    })
    .await??;
    Ok(node.filter(|n| sources::is_source(&n.device_id)))
}

/// Pulls what changed on node `node_id` into the index at `index_path`.
pub async fn sync_node(index_path: &Path, node_id: i64) -> Result<SyncReport> {
    if let Some(node) = source_of(index_path, node_id).await? {
        let path = index_path.to_path_buf();
        let stats =
            tokio::task::spawn_blocking(move || sources::sync(&path, &node, &mut |_| ())).await??;
        return Ok(SyncReport {
            volumes: 1,
            stats,
            ..Default::default()
        });
    }
    let id = identity(index_path)?;
    // Locked only around each database call, never across an await, so the
    // future stays `Send`.
    let db = std::sync::Mutex::new(Index::open(index_path)?);
    let with = |f: &dyn Fn(&Index) -> Result<()>| -> Result<()> {
        f(&db.lock().unwrap_or_else(|e| e.into_inner()))
    };
    let node = sync::node(&db.lock().unwrap_or_else(|e| e.into_inner()), node_id)?
        .context("unknown node")?;
    let addr = node.address.clone().context("node has no address")?;
    let device = DeviceId::parse(&node.device_id)?;
    let result = async {
        let mut c = client(&id, &addr, &device).await?;
        let info = c
            .hello(v1::HelloRequest {
                hub_name: hub_name(index_path),
                hub_version: gemello_core::VERSION.into(),
                share_port: crate::server::share_port(),
            })
            .await
            .map_err(|s| anyhow::anyhow!("{}", s.message()))?
            .into_inner();
        // A fresh agent index (reinstalled agent) restarts from zero.
        let since = if info.seq < node.sync_seq {
            0
        } else {
            node.sync_seq
        };
        with(&|idx| {
            sync::upsert_node(idx, &info.device_id, &info.name, &addr)?;
            Ok(())
        })?;
        remember(node_id, &info);

        let vols: Vec<RemoteVolume> = c
            .list_volumes(v1::ListVolumesRequest {})
            .await
            .map_err(|s| anyhow::anyhow!("{}", s.message()))?
            .into_inner()
            .volumes
            .into_iter()
            .map(|v| RemoteVolume {
                remote_id: v.id,
                fs_uuid: v.fs_uuid,
                label: (!v.label.is_empty()).then_some(v.label),
                fs_type: v.fs_type,
                total_bytes: (v.total_bytes > 0).then_some(v.total_bytes),
                mount_point: v.mount_point,
                fs_root: v.fs_root,
                removable: v.removable,
            })
            .collect();
        let map = sync::apply_volumes(
            &db.lock().unwrap_or_else(|e| e.into_inner()),
            node_id,
            &vols,
        )?;

        let mut stream = c
            .pull(v1::PullRequest { since })
            .await
            .map_err(|s| anyhow::anyhow!("{}", s.message()))?
            .into_inner();
        let mut report = SyncReport {
            node: info.name.clone(),
            volumes: vols.len(),
            from_seq: since,
            to_seq: since,
            ..Default::default()
        };
        while let Some(batch) = stream
            .message()
            .await
            .map_err(|s| anyhow::anyhow!("{}", s.message()))?
        {
            if batch.seq > 0 {
                report.to_seq = batch.seq;
            }
            let entries: Vec<SyncEntry> = batch.entries.into_iter().map(from_proto).collect();
            let idx = db.lock().unwrap_or_else(|e| e.into_inner());
            sync::apply_changes(&idx, &map, &batch.tombstones, &entries, &mut report.stats)?;
        }
        sync::set_sync_state(
            &db.lock().unwrap_or_else(|e| e.into_inner()),
            node_id,
            Some(report.to_seq),
            None,
        )?;
        Ok::<_, anyhow::Error>(report)
    }
    .await;
    if let Err(e) = &result {
        let idx = db.lock().unwrap_or_else(|e| e.into_inner());
        let _ = sync::set_sync_state(&idx, node_id, None, Some(&format!("{e:#}")));
    }
    result
}

/// Asks node `node_id` to rescan (all its roots when `roots` is empty),
/// calling `on_event` with progress.
pub async fn scan_node(
    index_path: &Path,
    node_id: i64,
    roots: Vec<String>,
    mut on_event: impl FnMut(&v1::ScanEvent),
) -> Result<()> {
    if source_of(index_path, node_id).await?.is_some() {
        return Ok(()); // listed again by each sync
    }
    let id = identity(index_path)?;
    let node = {
        let idx = Index::open(index_path)?;
        sync::node(&idx, node_id)?.context("unknown node")?
    };
    let addr = node.address.context("node has no address")?;
    let mut c = client(&id, &addr, &DeviceId::parse(&node.device_id)?).await?;
    let mut stream = c
        .scan(v1::ScanRequest { roots })
        .await
        .map_err(|s| anyhow::anyhow!("{}", s.message()))?
        .into_inner();
    while let Some(ev) = stream
        .message()
        .await
        .map_err(|s| anyhow::anyhow!("{}", s.message()))?
    {
        on_event(&ev);
        if ev.finished {
            if !ev.error.is_empty() {
                bail!("{}", ev.error);
            }
            break;
        }
    }
    Ok(())
}

/// Asks agents for digests during the hub's hashing funnel. Built and used
/// from a blocking thread: it owns a small runtime for the gRPC calls.
pub struct RemoteHashers {
    rt: tokio::runtime::Runtime,
    id: Identity,
    /// hub volume id → (address, device id) of its node.
    volumes: std::collections::HashMap<i64, (String, DeviceId)>,
    /// Hub volumes that are places without Gemello.
    sources: std::collections::HashMap<i64, sources::Config>,
    /// The same, to act on.
    actors: std::collections::HashMap<i64, std::sync::Mutex<sources::Actor>>,
    index_path: std::path::PathBuf,
    clients:
        std::sync::Mutex<std::collections::HashMap<String, AgentClient<tonic::transport::Channel>>>,
}

impl RemoteHashers {
    /// `None` when no node is paired.
    pub fn new(index_path: &Path) -> Result<Option<Self>> {
        let idx = Index::open(index_path)?;
        let nodes = sync::nodes(&idx)?;
        if nodes.is_empty() {
            return Ok(None);
        }
        let mut volumes = std::collections::HashMap::new();
        let mut sources = std::collections::HashMap::new();
        let mut actors = std::collections::HashMap::new();
        let writable = gemello_core::roles::writable_sources(&idx)?;
        for v in idx.volumes()? {
            if sources::is_source(&v.fs_uuid)
                && let Ok(Some(c)) = sources::of_volume(index_path, v.id)
            {
                let a = sources::Actor::new(c.clone(), writable.contains(&v.fs_uuid));
                actors.insert(v.id, std::sync::Mutex::new(a));
                sources.insert(v.id, c);
            }
        }
        for n in nodes {
            let (Some(addr), Ok(dev)) = (n.address.clone(), DeviceId::parse(&n.device_id)) else {
                continue;
            };
            for v in idx
                .volumes()?
                .into_iter()
                .filter(|v| v.remote && v.node_id == n.id)
            {
                volumes.insert(v.id, (addr.clone(), dev.clone()));
            }
        }
        Ok(Some(Self {
            rt: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?,
            id: identity(index_path)?,
            volumes,
            sources,
            actors,
            index_path: index_path.to_path_buf(),
            clients: Default::default(),
        }))
    }
}

impl RemoteHashers {
    fn client_for(
        &self,
        volume_id: i64,
    ) -> std::result::Result<AgentClient<tonic::transport::Channel>, String> {
        let (addr, dev) = self
            .volumes
            .get(&volume_id)
            .ok_or_else(|| "volume of an unknown node".to_string())?;
        let cached = self
            .clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(addr)
            .cloned();
        if let Some(c) = cached {
            return Ok(c);
        }
        let c = self
            .rt
            .block_on(client(&self.id, addr, dev))
            .map_err(|e| format!("{e:#}"))?;
        self.clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(addr.clone(), c.clone());
        Ok(c)
    }
}

/// Plan operations on remote files go to their agent.
impl gemello_core::actions::RemoteActor for RemoteHashers {
    fn act(
        &self,
        volume_id: i64,
        req: &gemello_core::actions::ActRequest,
    ) -> std::result::Result<gemello_core::actions::Outcome, String> {
        if let Some(a) = self.actors.get(&volume_id) {
            return Ok(a.lock().unwrap_or_else(|e| e.into_inner()).act(req));
        }
        let mut c = self.client_for(volume_id)?;
        let json = serde_json::to_string(req).map_err(|e| e.to_string())?;
        let resp = self
            .rt
            .block_on(c.act(v1::ActMessage { json }))
            .map_err(|s| s.message().to_string())?
            .into_inner();
        serde_json::from_str(&resp.json).map_err(|e| format!("bad answer: {e}"))
    }
}

impl gemello_core::dupes::RemoteHasher for RemoteHashers {
    fn hash(
        &self,
        volume_id: i64,
        remote_ids: &[i64],
        full: bool,
    ) -> std::result::Result<Vec<gemello_core::dupes::RemoteDigest>, String> {
        if self.sources.contains_key(&volume_id) {
            // Read apart, at their pace (see `sources::digest`).
            let later = |&remote_id| gemello_core::dupes::RemoteDigest {
                remote_id,
                partial: None,
                full: None,
                error: Some("later".into()),
            };
            return Ok(remote_ids.iter().map(later).collect());
        }
        let (addr, dev) = self
            .volumes
            .get(&volume_id)
            .ok_or_else(|| "volume of an unknown node".to_string())?;
        self.rt.block_on(async {
            let mut c = {
                let cached = self
                    .clients
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(addr)
                    .cloned();
                match cached {
                    Some(c) => c,
                    None => {
                        let c = client(&self.id, addr, dev)
                            .await
                            .map_err(|e| format!("{e:#}"))?;
                        self.clients
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(addr.clone(), c.clone());
                        c
                    }
                }
            };
            let resp = c
                .hash(v1::HashRequest {
                    ids: remote_ids.to_vec(),
                    full,
                })
                .await
                .map_err(|s| s.message().to_string())?
                .into_inner();
            Ok(resp
                .results
                .into_iter()
                .map(|r| gemello_core::dupes::RemoteDigest {
                    remote_id: r.id,
                    partial: r.partial.try_into().ok(),
                    full: r.full.try_into().ok(),
                    error: (!r.error.is_empty()).then_some(r.error),
                })
                .collect())
        })
    }
}

impl gemello_core::similar::RemotePictures for RemoteHashers {
    fn pictures(
        &self,
        volume_id: i64,
        remote_ids: &[i64],
        thumbnail: u32,
    ) -> std::result::Result<Vec<gemello_core::similar::RemotePicture>, String> {
        if let Some(c) = self.sources.get(&volume_id) {
            if thumbnail == 0 {
                return Err("not fetched".into());
            }
            let one = |&remote_id| {
                let look = |p: &Path| gemello_core::similar::thumbnail(p, thumbnail);
                let r = sources::with_file(&self.index_path, c, volume_id, remote_id, look);
                gemello_core::similar::RemotePicture {
                    remote_id,
                    fingerprint: None,
                    error: r.as_ref().err().map(|e| format!("{e:#}")),
                    thumbnail: r.ok().flatten(),
                }
            };
            return Ok(remote_ids.iter().map(one).collect());
        }
        let mut c = self.client_for(volume_id)?;
        self.rt.block_on(async {
            let start = std::time::Instant::now();
            let resp = c
                .pictures(v1::PicturesRequest {
                    ids: remote_ids.to_vec(),
                    thumbnail,
                })
                .await
                .map_err(|s| s.message().to_string())?
                .into_inner();
            if thumbnail == 0
                && let Some((addr, _)) = self.volumes.get(&volume_id)
            {
                let read = resp.results.iter().filter(|r| r.error.is_empty()).count();
                timed(addr, read, start.elapsed());
            }
            Ok(resp
                .results
                .into_iter()
                .map(|r| {
                    let ok = r.error.is_empty();
                    gemello_core::similar::RemotePicture {
                        remote_id: r.id,
                        fingerprint: (ok && thumbnail == 0).then_some(
                            gemello_core::similar::Fingerprint {
                                phash: r.phash,
                                width: r.width,
                                height: r.height,
                            },
                        ),
                        thumbnail: (ok && !r.thumbnail.is_empty()).then_some(r.thumbnail),
                        error: (!ok).then_some(r.error),
                    }
                })
                .collect())
        })
    }
}

/// The last comparison did not finish, or missed fingerprints (a machine
/// was off): to be done again even if nothing changed.
static UNFINISHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Comparing again after this sync may find something new.
pub fn worth_comparing(r: &SyncReport) -> bool {
    r.stats.upserted + r.stats.deleted + r.stats.orphans > 0
        || UNFINISHED.load(std::sync::atomic::Ordering::SeqCst)
}

/// How long other machines read before what they found is shown, and the
/// index left to others.
const TURN: Duration = Duration::from_secs(5 * 60);

/// Hashing funnel over local and remote volumes, then analysis: run after
/// syncing nodes so duplicates across machines are found. Blocking, to the end.
pub fn hash_and_analyze(index_path: &Path) -> Result<gemello_core::dupes::HashReport> {
    compare(index_path, &Default::default(), None)
}

/// The same for a while: some may be `postponed`.
pub fn hash_and_analyze_some(
    index_path: &Path,
    progress: &gemello_core::dupes::HashProgress,
) -> Result<gemello_core::dupes::HashReport> {
    compare(index_path, progress, Some(TURN))
}

fn compare(
    index_path: &Path,
    progress: &gemello_core::dupes::HashProgress,
    remote_for: Option<Duration>,
) -> Result<gemello_core::dupes::HashReport> {
    use gemello_core::dupes::{HashOptions, RemoteHasher};
    UNFINISHED.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut idx = Index::open(index_path)?;
    let remote = RemoteHashers::new(index_path)?;
    let opts = HashOptions {
        remote_for,
        ..HashOptions::default()
    };
    let remote = remote.as_ref().map(|r| r as &dyn RemoteHasher);
    let report = gemello_core::twins::compare(&mut idx, &opts, progress, remote)?;
    UNFINISHED.store(
        report.errors + report.postponed > 0,
        std::sync::atomic::Ordering::SeqCst,
    );
    Ok(report)
}

/// The agent holding a disk indexed from another machine, on a connection
/// of its own: a paused player must not hold up the others.
async fn agent_of(
    index_path: &Path,
    volume_id: i64,
) -> Result<AgentClient<tonic::transport::Channel>> {
    let path = index_path.to_path_buf();
    let node = tokio::task::spawn_blocking(move || {
        let idx = Index::open(&path)?;
        let volume = idx.volumes()?.into_iter().find(|v| v.id == volume_id);
        volume.map_or(Ok(None), |v| sync::node(&idx, v.node_id))
    })
    .await??
    .context("unknown machine")?;
    let addr = node.address.context("node has no address")?;
    let id = identity(index_path)?;
    client(&id, &addr, &DeviceId::parse(&node.device_id)?).await
}

/// A file being read from another machine.
pub struct Reading {
    pub size: u64,
    from: From,
}

enum From {
    Agent(Box<tonic::Streaming<v1::ReadChunk>>),
    Source(tokio::sync::mpsc::Receiver<Result<Vec<u8>>>),
}

impl Reading {
    /// The next bytes; None at the end.
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>> {
        match &mut self.from {
            From::Agent(stream) => match stream.message().await {
                Ok(m) => Ok(m.map(|c| c.data)),
                Err(s) => anyhow::bail!("{}", s.message()),
            },
            From::Source(rx) => rx.recv().await.transpose(),
        }
    }
}

/// Reads `length` bytes from `offset`. When the file is not of the size
/// expected any more, only [`Reading::size`] comes.
pub async fn read_file(
    index_path: &Path,
    volume_id: i64,
    id: i64,
    size: u64,
    offset: u64,
    length: u64,
) -> Result<Reading> {
    if let Some(c) = source_volume(index_path, volume_id).await? {
        let path = index_path.to_path_buf();
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        tokio::task::spawn_blocking(move || {
            let r = sources::read(&path, &c, volume_id, id, (offset, length), &mut |b| {
                tx.blocking_send(Ok(b.to_vec())).is_ok()
            });
            if let Err(e) = r {
                let _ = tx.blocking_send(Err(e));
            }
        });
        return Ok(Reading {
            size,
            from: From::Source(rx),
        });
    }
    let mut c = agent_of(index_path, volume_id).await?;
    let mut stream = c
        .read(v1::ReadRequest {
            id,
            offset,
            length,
            size,
        })
        .await
        .map_err(|s| anyhow::anyhow!("{}", s.message()))?
        .into_inner();
    let head = stream
        .message()
        .await
        .map_err(|s| anyhow::anyhow!("{}", s.message()))?
        .context("no answer")?;
    Ok(Reading {
        size: head.size,
        from: From::Agent(Box::new(stream)),
    })
}

async fn source_volume(index_path: &Path, volume_id: i64) -> Result<Option<sources::Config>> {
    let path = index_path.to_path_buf();
    tokio::task::spawn_blocking(move || sources::of_volume(&path, volume_id)).await?
}

/// What is inside a file of another machine.
pub async fn peek(index_path: &Path, volume_id: i64, id: i64) -> Result<gemello_core::peek::Peek> {
    if let Some(c) = source_volume(index_path, volume_id).await? {
        let path = index_path.to_path_buf();
        return tokio::task::spawn_blocking(move || {
            sources::with_file(&path, &c, volume_id, id, gemello_core::peek::look)
        })
        .await?;
    }
    let mut c = agent_of(index_path, volume_id).await?;
    let reply = c
        .peek(v1::PeekRequest { id })
        .await
        .map_err(|s| anyhow::anyhow!("{}", s.message()))?
        .into_inner();
    Ok(serde_json::from_str(&reply.json)?)
}

/// Tells the machine holding a file reported damaged that its contents are
/// right. An agent older than 0.1.35 cannot be told.
pub async fn accept_damage(
    index_path: &Path,
    volume_id: i64,
    id: i64,
    found: Vec<u8>,
) -> Result<()> {
    let mut c = agent_of(index_path, volume_id).await?;
    match c.accept_damage(v1::AcceptDamageRequest { id, found }).await {
        Err(s) if s.code() != tonic::Code::Unimplemented => anyhow::bail!("{}", s.message()),
        _ => Ok(()),
    }
}

/// Takes in what was decided on node `node_id` (tags, roles, triage) since
/// last time. Returns how many decisions changed something here; an agent
/// that does not share them (older, or turned off) has none.
pub async fn sync_decisions(index_path: &Path, node_id: i64) -> Result<usize> {
    if source_of(index_path, node_id).await?.is_some() {
        return Ok(0);
    }
    use gemello_core::decisions;
    let id = identity(index_path)?;
    let path = index_path.to_path_buf();
    let node = tokio::task::spawn_blocking(move || {
        Index::open(&path).and_then(|idx| sync::node(&idx, node_id))
    })
    .await??
    .context("unknown node")?;
    let addr = node.address.context("node has no address")?;
    let device = DeviceId::parse(&node.device_id)?;
    let mut c = client(&id, &addr, &device).await?;
    let mut changed = 0;
    loop {
        let (path, peer) = (index_path.to_path_buf(), node.device_id.clone());
        let (epoch, since) = tokio::task::spawn_blocking(move || {
            Index::open(&path).and_then(|idx| decisions::position(&idx, &peer))
        })
        .await??;
        let reply = match c.decisions(v1::DecisionsRequest { epoch, since }).await {
            Ok(r) => r.into_inner(),
            Err(s) if s.code() == tonic::Code::Unimplemented => return Ok(changed),
            Err(s) => anyhow::bail!("{}", s.message()),
        };
        let page: decisions::Page = serde_json::from_str(&reply.json)?;
        let more = page.more;
        let (path, peer, me) = (
            index_path.to_path_buf(),
            node.device_id.clone(),
            id.device_id.to_string(),
        );
        changed += tokio::task::spawn_blocking(move || {
            Index::open(&path).and_then(|idx| decisions::merge(&idx, &me, &peer, &page))
        })
        .await??;
        if !more {
            return Ok(changed);
        }
    }
}

/// After plan operations on other machines: ask each agent to rescan the
/// touched folders, sync it, then compare across machines again.
pub async fn refresh_remote(
    index_path: &Path,
    touched: &[(i64, std::path::PathBuf)],
) -> Result<()> {
    use std::collections::{BTreeSet, HashMap};
    if touched.is_empty() {
        return Ok(());
    }
    let node_of: HashMap<i64, i64> = Index::open(index_path)?
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.node_id))
        .collect();
    let mut by_node: HashMap<i64, BTreeSet<String>> = HashMap::new();
    for (vol, path) in touched {
        if let (Some(node), Some(parent)) = (node_of.get(vol), path.parent()) {
            by_node
                .entry(*node)
                .or_default()
                .insert(parent.display().to_string());
        }
    }
    for (node, dirs) in by_node {
        scan_node(index_path, node, dirs.into_iter().collect(), |_| {}).await?;
        sync_node(index_path, node).await?;
    }
    let p = index_path.to_path_buf();
    tokio::task::spawn_blocking(move || hash_and_analyze(&p)).await??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pairing_lines() {
        let id = "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567";
        let p = PairingLine::parse(&format!("gemello://192.168.1.20:7461?id={id}&token=abc123"))
            .unwrap();
        assert_eq!(p.addr, "192.168.1.20:7461");
        assert_eq!(p.device_id.as_str(), id);
        assert_eq!(p.token, "abc123");
        assert!(PairingLine::parse("http://x").is_err());
        assert!(PairingLine::parse("gemello://x:1?id=bad&token=t").is_err());
        assert!(PairingLine::parse(&format!("gemello://x:1?id={id}")).is_err());
    }
}
