//! The agent service (`gemello agent`).

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use gemello_core::Index;
use gemello_core::autoscan;
use gemello_core::dupes::{self, HashOptions, HashProgress};
use gemello_core::scan::{self, ScanOptions, ScanProgress};
use gemello_core::sync;
use gemello_core::util::now_secs;
use gemello_proto::tls::{self, DeviceId, Identity, Peer};
use gemello_proto::v1::{self, agent_server};
use serde::{Deserialize, Serialize};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status};

#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub name: String,
    pub bind: SocketAddr,
    /// Folders this agent indexes and may scan on request.
    pub roots: Vec<PathBuf>,
    /// Holds `index.db`, `identity/` and `agent/` (trust and pairing).
    pub index: PathBuf,
    /// Rescan the roots this often (0 = only on request); watched roots
    /// are rescanned this often only as a safety net.
    pub rescan: Duration,
    /// Watch the roots for changes (inotify…) between rescans.
    pub watch: bool,
    /// Address to advertise in the pairing line (defaults to `bind`).
    pub advertise: Option<String>,
    /// Plain-HTTP liveness endpoint for `gemello daemon` (keep it on loopback).
    pub health: Option<SocketAddr>,
    /// Status and pairing page for a browser (see [`crate::web`]).
    pub web: Option<SocketAddr>,
    /// QTS's web server: its signed-in administrators see the whole page.
    pub qts_auth: Option<String>,
    /// Paired hubs may execute plans on this machine (M4c).
    pub allow_actions: bool,
    /// Announce this agent on the local network (mDNS).
    pub discovery: bool,
}

/// Hubs allowed to talk to this agent.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Trust {
    #[serde(default)]
    peers: BTreeMap<String, TrustedPeer>,
    #[serde(default)]
    token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TrustedPeer {
    name: String,
    paired_at: i64,
    /// Highest sequence this hub confirmed having (its last `Pull.since`).
    #[serde(default)]
    synced_seq: u64,
}

impl Trust {
    fn path(dir: &Path) -> PathBuf {
        dir.join("agent").join("trust.json")
    }

    fn load(dir: &Path) -> Result<Self> {
        let mut t: Trust = std::fs::read(Self::path(dir))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if t.token.is_empty() {
            t.token = new_token()?;
            t.save(dir)?;
        }
        Ok(t)
    }

    fn save(&self, dir: &Path) -> Result<()> {
        let p = Self::path(dir);
        std::fs::create_dir_all(p.parent().expect("parent"))?;
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(tmp, p)?;
        Ok(())
    }
}

fn new_token() -> Result<String> {
    let mut b = [0u8; 10];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("randomness: {e}"))?;
    Ok(data_encoding::BASE32_NOPAD.encode(&b).to_lowercase())
}

/// Constant-time comparison (the token is a secret).
fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// What a hub pastes to pair with this agent.
/// Checks a release sent by a hub (signed by the release keys, for this
/// machine, newer than this version), drops it in the daemon's inbox and
/// asks the daemon to install it. Returns its version.
fn receive_update(manifest: &[u8], signature: &str, archive: &[u8]) -> Result<String> {
    use gemello_supervisor::{release, source};
    let dir = std::env::var_os("GEMELLO_DAEMON_DIR")
        .map(PathBuf::from)
        .context("this agent is not run by `gemello daemon`: update it by hand")?;
    let sig = (!signature.is_empty()).then_some(signature);
    let m = release::verify(manifest, sig, false)?;
    anyhow::ensure!(
        m.target == release::TARGET,
        "release for {}, this agent is {}",
        m.target,
        release::TARGET
    );
    anyhow::ensure!(
        gemello_supervisor::store::cmp_versions(&m.version, gemello_core::VERSION).is_gt(),
        "{} is not newer than {}",
        m.version,
        gemello_core::VERSION
    );
    release::check_archive(&m, archive)?;
    anyhow::ensure!(
        !m.archive.contains('/') && !m.archive.contains('\\') && !m.archive.contains(".."),
        "invalid archive name"
    );
    let inbox = dir.join(source::INBOX);
    // One release at a time: older ones are not needed any more.
    if let Ok(rd) = std::fs::read_dir(&inbox) {
        for e in rd.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }
    std::fs::create_dir_all(&inbox)?;
    let stem = release::Manifest::stem(&m.version, &m.target);
    gemello_supervisor::store::write_atomic(&inbox.join(&m.archive), archive)?;
    if let Some(s) = sig {
        gemello_supervisor::store::write_atomic(
            &inbox.join(format!("{stem}.json.sig")),
            s.as_bytes(),
        )?;
    }
    // The manifest last: the daemon sees complete releases only.
    gemello_supervisor::store::write_atomic(&inbox.join(format!("{stem}.json")), manifest)?;
    let req = serde_json::json!({ "action": "install", "version": m.version });
    gemello_supervisor::store::write_atomic(
        &dir.join("requests")
            .join(format!("{}-update.json", now_secs())),
        req.to_string().as_bytes(),
    )?;
    Ok(m.version)
}

pub fn pairing_line(addr: &str, id: &DeviceId, token: &str) -> String {
    format!("gemello://{addr}?id={id}&token={token}")
}

/// The token as a code to type: `ABCD-EFGH-IJKL-MNOP`.
pub fn pairing_code(token: &str) -> String {
    token
        .to_uppercase()
        .as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

/// Accepts a pairing code as typed (case, dashes and spaces ignored).
pub fn normalize_token(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

#[derive(Clone)]
struct Service {
    cfg: Arc<AgentConfig>,
    data: PathBuf,
    identity: Identity,
    trust: Arc<Mutex<Trust>>,
    /// One scan at a time (requested or periodic).
    scanning: Arc<tokio::sync::Mutex<()>>,
}

impl Service {
    fn peer(req: &Request<impl Sized>) -> Result<Peer, Status> {
        req.extensions()
            .get::<Peer>()
            .cloned()
            .ok_or_else(|| Status::unauthenticated("no peer identity"))
    }

    fn authorize<T>(&self, req: &Request<T>) -> Result<Peer, Status> {
        let peer = Self::peer(req)?;
        let trust = self.trust.lock().unwrap_or_else(|e| e.into_inner());
        if trust.peers.contains_key(peer.device_id.as_str()) {
            Ok(peer)
        } else {
            Err(Status::permission_denied(format!(
                "device {} is not paired with this agent",
                peer.device_id
            )))
        }
    }

    fn open(&self) -> Result<Index, Status> {
        Index::open(&self.cfg.index).map_err(|e| Status::internal(e.to_string()))
    }

    fn info(&self) -> Result<v1::NodeInfo, Status> {
        let seq = self
            .open()?
            .seq()
            .map_err(|e| Status::internal(e.to_string()))?;
        Ok(v1::NodeInfo {
            device_id: self.identity.device_id.to_string(),
            name: self.cfg.name.clone(),
            version: gemello_core::VERSION.into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            actions_allowed: self.cfg.allow_actions,
            seq,
            roots: self
                .cfg
                .roots
                .iter()
                .map(|r| r.display().to_string())
                .collect(),
            target: gemello_supervisor::release::TARGET.into(),
            supervised: std::env::var_os("GEMELLO_DAEMON_DIR").is_some(),
        })
    }
}

#[tonic::async_trait]
impl agent_server::Agent for Service {
    async fn hello(
        &self,
        req: Request<v1::HelloRequest>,
    ) -> Result<Response<v1::NodeInfo>, Status> {
        let peer = self.authorize(&req)?;
        tracing::debug!("hello from {} ({})", req.get_ref().hub_name, peer.device_id);
        Ok(Response::new(self.info()?))
    }

    async fn pair(&self, req: Request<v1::PairRequest>) -> Result<Response<v1::NodeInfo>, Status> {
        let peer = Self::peer(&req)?;
        // Slow down guessing.
        tokio::time::sleep(Duration::from_millis(300)).await;
        {
            let mut trust = self.trust.lock().unwrap_or_else(|e| e.into_inner());
            if !same_secret(&normalize_token(&req.get_ref().token), &trust.token) {
                tracing::warn!(
                    "pairing refused for {} ({}): bad token",
                    peer.device_id,
                    peer.addr
                );
                return Err(Status::permission_denied("wrong pairing token"));
            }
            trust.peers.insert(
                peer.device_id.to_string(),
                TrustedPeer {
                    name: req.get_ref().hub_name.clone(),
                    paired_at: now_secs(),
                    synced_seq: 0,
                },
            );
            trust
                .save(&self.data)
                .map_err(|e| Status::internal(e.to_string()))?;
        }
        tracing::info!(
            "paired with {} ({})",
            req.get_ref().hub_name,
            peer.device_id
        );
        Ok(Response::new(self.info()?))
    }

    async fn list_volumes(
        &self,
        req: Request<v1::ListVolumesRequest>,
    ) -> Result<Response<v1::VolumeList>, Status> {
        self.authorize(&req)?;
        let idx = self.open()?;
        let mounted = gemello_core::volume::mounted().unwrap_or_default();
        let volumes = idx
            .volumes()
            .map_err(|e| Status::internal(e.to_string()))?
            .into_iter()
            .map(|v| {
                // Where the volume is mounted here, and which subtree it shows.
                let m = mounted
                    .iter()
                    .find(|(id, _)| id.fs_uuid == v.fs_uuid)
                    .map(|(_, m)| m);
                v1::Volume {
                    id: v.id,
                    fs_uuid: v.fs_uuid,
                    label: v.label.unwrap_or_default(),
                    fs_type: v.fs_type.unwrap_or_default(),
                    total_bytes: v.total_bytes.unwrap_or(0),
                    mount_point: m
                        .map(|m| m.mount_point.display().to_string())
                        .or(v.mount_hint)
                        .unwrap_or_default(),
                    fs_root: m
                        .map(|m| m.fs_root.display().to_string())
                        .unwrap_or_default(),
                    removable: v.removable,
                }
            })
            .collect();
        Ok(Response::new(v1::VolumeList { volumes }))
    }

    type ScanStream = ReceiverStream<Result<v1::ScanEvent, Status>>;

    async fn scan(
        &self,
        req: Request<v1::ScanRequest>,
    ) -> Result<Response<Self::ScanStream>, Status> {
        self.authorize(&req)?;
        let wanted: Vec<PathBuf> = req
            .into_inner()
            .roots
            .into_iter()
            .map(PathBuf::from)
            .collect();
        let roots = if wanted.is_empty() {
            self.cfg.roots.clone()
        } else {
            // Only folders inside the configured roots.
            for w in &wanted {
                if !self.cfg.roots.iter().any(|r| w.starts_with(r)) {
                    return Err(Status::permission_denied(format!(
                        "{} is outside this agent's roots",
                        w.display()
                    )));
                }
            }
            wanted
        };
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        let svc = self.clone();
        tokio::spawn(async move {
            let _guard = svc.scanning.lock().await;
            let cfg = svc.cfg.clone();
            let _ = tokio::task::spawn_blocking(move || run_scans(&cfg, &roots, Some(&tx))).await;
        });
        Ok(Response::new(ReceiverStream::new(rx)))
    }

    async fn hash(
        &self,
        req: Request<v1::HashRequest>,
    ) -> Result<Response<v1::HashResponse>, Status> {
        self.authorize(&req)?;
        let v1::HashRequest { ids, full } = req.into_inner();
        if ids.len() > 5000 {
            return Err(Status::invalid_argument("at most 5000 ids per request"));
        }
        let path = self.cfg.index.clone();
        let results = tokio::task::spawn_blocking(move || {
            let idx = Index::open(&path)?;
            dupes::hash_entries(&idx, &ids, full)
        })
        .await
        .map_err(|e| Status::internal(e.to_string()))?
        .map_err(|e| Status::internal(e.to_string()))?;
        Ok(Response::new(v1::HashResponse {
            results: results
                .into_iter()
                .map(|r| v1::HashResult {
                    id: r.remote_id,
                    partial: r.partial.map(|p| p.to_vec()).unwrap_or_default(),
                    full: r.full.map(|f| f.to_vec()).unwrap_or_default(),
                    error: r.error.unwrap_or_default(),
                })
                .collect(),
        }))
    }

    async fn pictures(
        &self,
        req: Request<v1::PicturesRequest>,
    ) -> Result<Response<v1::PicturesResponse>, Status> {
        self.authorize(&req)?;
        let v1::PicturesRequest { ids, thumbnail } = req.into_inner();
        let most = if thumbnail > 0 { 8 } else { 1000 };
        if ids.len() > most {
            return Err(Status::invalid_argument(format!(
                "at most {most} ids per request"
            )));
        }
        let path = self.cfg.index.clone();
        let results = tokio::task::spawn_blocking(move || {
            let idx = Index::open(&path)?;
            gemello_core::similar::pictures_of(&idx, &ids, thumbnail.min(2048))
        })
        .await
        .map_err(|e| Status::internal(e.to_string()))?
        .map_err(|e| Status::internal(e.to_string()))?;
        Ok(Response::new(v1::PicturesResponse {
            results: results
                .into_iter()
                .map(|r| v1::Picture {
                    id: r.remote_id,
                    phash: r.fingerprint.and_then(|f| f.phash),
                    width: r.fingerprint.map_or(0, |f| f.width),
                    height: r.fingerprint.map_or(0, |f| f.height),
                    thumbnail: r.thumbnail.unwrap_or_default(),
                    error: r.error.unwrap_or_default(),
                })
                .collect(),
        }))
    }

    async fn update(
        &self,
        req: Request<v1::UpdateRequest>,
    ) -> Result<Response<v1::UpdateReply>, Status> {
        let peer = self.authorize(&req)?;
        let v1::UpdateRequest {
            manifest,
            signature,
            archive,
        } = req.into_inner();
        let version =
            tokio::task::spawn_blocking(move || receive_update(&manifest, &signature, &archive))
                .await
                .map_err(|e| Status::internal(e.to_string()))?
                .map_err(|e| Status::failed_precondition(format!("{e:#}")))?;
        tracing::info!("update to {version} received from {}", peer.device_id);
        Ok(Response::new(v1::UpdateReply { version }))
    }

    async fn act(&self, req: Request<v1::ActMessage>) -> Result<Response<v1::ActMessage>, Status> {
        let peer = self.authorize(&req)?;
        if !self.cfg.allow_actions {
            return Err(Status::permission_denied(
                "this agent is read-only (start it with --allow-actions)",
            ));
        }
        let act: gemello_core::actions::ActRequest = serde_json::from_str(&req.get_ref().json)
            .map_err(|e| Status::invalid_argument(format!("bad request: {e}")))?;
        // Every path must sit inside one of this agent's roots.
        let mut limit: Option<PathBuf> = None;
        for p in act.paths() {
            if p.components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
                || !p.is_absolute()
            {
                return Err(Status::permission_denied(format!(
                    "refused path {}",
                    p.display()
                )));
            }
            let Some(root) = self.cfg.roots.iter().find(|r| p.starts_with(r)) else {
                return Err(Status::permission_denied(format!(
                    "{} is outside this agent's roots",
                    p.display()
                )));
            };
            limit.get_or_insert_with(|| root.clone());
        }
        tracing::info!(
            "{} asks: {}",
            peer.device_id.short(),
            req.get_ref().json.chars().take(200).collect::<String>()
        );
        let outcome = tokio::task::spawn_blocking(move || {
            gemello_core::actions::perform(&act, limit.as_deref())
        })
        .await
        .map_err(|e| Status::internal(e.to_string()))?;
        let json = serde_json::to_string(&outcome).map_err(|e| Status::internal(e.to_string()))?;
        Ok(Response::new(v1::ActMessage { json }))
    }

    type PullStream = ReceiverStream<Result<v1::PullBatch, Status>>;

    async fn pull(
        &self,
        req: Request<v1::PullRequest>,
    ) -> Result<Response<Self::PullStream>, Status> {
        let peer = self.authorize(&req)?;
        let since = req.get_ref().since;
        // A hub asking for changes after `since` has everything up to it:
        // tombstones every paired hub has seen can go.
        let prune_below = {
            let mut trust = self.trust.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(p) = trust.peers.get_mut(peer.device_id.as_str())
                && since > p.synced_seq
            {
                p.synced_seq = since;
                let _ = trust.save(&self.data);
            }
            trust
                .peers
                .values()
                .map(|p| p.synced_seq)
                .min()
                .unwrap_or(0)
        };
        let path = self.cfg.index.clone();
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        tokio::task::spawn_blocking(move || {
            let res = Index::open(&path)
                .map_err(|e| e.to_string())
                .and_then(|idx| {
                    if prune_below > 0 {
                        let _ = idx.connection().execute(
                            "DELETE FROM tombstones WHERE seq <= ?1",
                            [prune_below as i64],
                        );
                    }
                    let seq = idx.seq().map_err(|e| e.to_string())?;
                    let mut first = true;
                    sync::read_changes(&idx, since, 5000, |tomb, entries| {
                        let batch = v1::PullBatch {
                            seq: if std::mem::take(&mut first) { seq } else { 0 },
                            tombstones: tomb,
                            entries: entries.into_iter().map(to_proto).collect(),
                        };
                        tx.blocking_send(Ok(batch)).is_ok()
                    })
                    .map_err(|e| e.to_string())?;
                    if first {
                        // Nothing changed: still report the sequence.
                        let _ = tx.blocking_send(Ok(v1::PullBatch {
                            seq,
                            ..Default::default()
                        }));
                    }
                    Ok(())
                });
            if let Err(e) = res {
                let _ = tx.blocking_send(Err(Status::internal(e)));
            }
        });
        Ok(Response::new(ReceiverStream::new(rx)))
    }
}

fn to_proto(e: sync::SyncEntry) -> v1::Entry {
    v1::Entry {
        id: e.id,
        volume_id: e.volume_id,
        parent_id: e.parent_id.unwrap_or(0),
        name: e.name,
        kind: e.kind as u32,
        size: e.size,
        mtime: e.mtime,
        inode: e.inode,
        dev: e.dev,
        nlink: e.nlink,
        partial: e.partial.unwrap_or_default(),
        full: e.full.unwrap_or_default(),
        media: e.media.map(|(kind, m)| v1::Media {
            kind: kind as u32,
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
        }),
        damage: e.damage.map(|d| v1::Damage {
            expected: d.expected,
            found: d.found,
            seen: d.seen,
        }),
    }
}

/// Scans `roots`, then hashes local candidates. Progress goes to `tx`.
fn run_scans(
    cfg: &AgentConfig,
    roots: &[PathBuf],
    tx: Option<&tokio::sync::mpsc::Sender<Result<v1::ScanEvent, Status>>>,
) {
    let send = |ev: v1::ScanEvent| {
        if let Some(tx) = tx {
            let _ = tx.blocking_send(Ok(ev));
        }
    };
    let mut idx = match Index::open(&cfg.index) {
        Ok(i) => i,
        Err(e) => {
            send(v1::ScanEvent {
                error: e.to_string(),
                finished: true,
                ..Default::default()
            });
            return;
        }
    };
    for root in roots {
        let progress = ScanProgress::default();
        let done = std::sync::atomic::AtomicBool::new(false);
        let r = std::thread::scope(|s| {
            s.spawn(|| {
                while !done.load(std::sync::atomic::Ordering::Relaxed) {
                    let st = progress.snapshot();
                    send(v1::ScanEvent {
                        root: root.display().to_string(),
                        dirs: st.dirs,
                        files: st.files,
                        bytes: st.bytes,
                        ..Default::default()
                    });
                    std::thread::sleep(Duration::from_millis(500));
                }
            });
            let r = scan::scan(&mut idx, root, &ScanOptions::default(), &progress);
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            r
        });
        let st = progress.snapshot();
        send(v1::ScanEvent {
            root: root.display().to_string(),
            dirs: st.dirs,
            files: st.files,
            bytes: st.bytes,
            error: r.err().map(|e| e.to_string()).unwrap_or_default(),
            finished: false,
        });
    }
    let r = dupes::hash_candidates(&mut idx, &HashOptions::default(), &HashProgress::default());
    send(v1::ScanEvent {
        finished: true,
        error: r.err().map(|e| e.to_string()).unwrap_or_default(),
        ..Default::default()
    });
}

/// Autoscan hooks: the agent's roots, scans serialised with hub requests.
struct AgentHooks {
    roots: Vec<PathBuf>,
    index: PathBuf,
    scanning: Arc<tokio::sync::Mutex<()>>,
}

impl autoscan::Hooks for AgentHooks {
    fn roots(&self) -> Vec<autoscan::Root> {
        self.roots
            .iter()
            .enumerate()
            .map(|(i, p)| autoscan::Root {
                key: i as i64,
                path: p.clone(),
                fs_uuid: None,
                excludes: Vec::new(),
            })
            .collect()
    }

    fn exclusive(&self, f: &mut dyn FnMut()) {
        let _guard = self.scanning.blocking_lock();
        f();
    }

    fn scanned(&self, key: i64, result: Result<&scan::ScanStats, &str>) {
        let root = self
            .roots
            .get(key as usize)
            .map(|p| p.display().to_string());
        match result {
            Ok(s) => tracing::info!(
                "scanned {}: {} files, {} changes",
                root.unwrap_or_default(),
                s.files,
                s.added + s.changed + s.removed
            ),
            Err(e) => tracing::warn!("scan of {} failed: {e}", root.unwrap_or_default()),
        }
    }

    fn after_changes(&self, progress: &HashProgress) -> Result<(), String> {
        let mut idx = Index::open(&self.index).map_err(|e| e.to_string())?;
        dupes::hash_candidates(&mut idx, &HashOptions::default(), progress)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// Runs the agent until Ctrl-C.
pub async fn run(cfg: AgentConfig) -> Result<()> {
    let data = cfg
        .index
        .parent()
        .context("index path has no parent directory")?
        .to_path_buf();
    let identity = Identity::load_or_create(&data.join("identity"))?;
    let trust = Trust::load(&data)?;
    {
        let idx = Index::open(&cfg.index)?;
        idx.enable_sync_tracking()?;
    }

    let advertise = cfg
        .advertise
        .clone()
        .unwrap_or_else(|| advertised_addr(cfg.bind));
    println!(
        "Gemello agent {} — device ID {}",
        cfg.name, identity.device_id
    );
    println!("Paired hubs: {}", trust.peers.len());
    println!(
        "Pair a hub with:\n  {}",
        pairing_line(&advertise, &identity.device_id, &trust.token)
    );
    println!("Pairing code: {}", pairing_code(&trust.token));
    // Hubs on the local network list this agent; they still need the code.
    let _announcement = if cfg.discovery {
        let explicit = cfg.advertise.as_deref();
        match gemello_proto::discovery::announce(
            &cfg.name,
            &identity.device_id.to_string(),
            cfg.bind.port(),
            explicit,
            gemello_core::VERSION,
        ) {
            Ok(a) => Some(a),
            Err(e) => {
                tracing::warn!("not announced on the local network: {e:#}");
                None
            }
        }
    } else {
        None
    };

    let svc = Service {
        cfg: Arc::new(cfg.clone()),
        data,
        identity: identity.clone(),
        trust: Arc::new(Mutex::new(trust)),
        scanning: Arc::new(tokio::sync::Mutex::new(())),
    };

    // A scan right away, then changes as they happen (or periodic rescans).
    let _autoscan = if cfg.roots.is_empty() {
        tracing::warn!("no folder to index: start the agent with --root <folder>");
        None
    } else {
        let mut settings = autoscan::Settings::new(cfg.index.clone());
        settings.ignore.push(svc.data.clone());
        settings.watch = cfg.watch;
        let every = (!cfg.rescan.is_zero()).then_some(cfg.rescan);
        settings.poll_every = every;
        settings.full_every = every;
        let hooks = Arc::new(AgentHooks {
            roots: cfg.roots.clone(),
            index: cfg.index.clone(),
            scanning: svc.scanning.clone(),
        });
        Some(Arc::new(
            autoscan::AutoScan::start(settings, hooks).context("starting automatic scans")?,
        ))
    };
    // Every file fingerprinted (and checked) while the agent is idle; the
    // hubs get the fingerprints with the next sync.
    let _fingerprints = {
        let auto = _autoscan.clone();
        let scanning = svc.scanning.clone();
        gemello_core::background::Worker::start(
            cfg.index.clone(),
            Box::new(move || {
                scanning.try_lock().is_ok()
                    && auto.as_ref().is_none_or(|a| {
                        let s = a.status();
                        !s.analysing && s.activity.is_none()
                    })
            }),
        )
    };

    if let Some(addr) = cfg.web {
        // Only a convenience: hubs are served even when its port is taken.
        match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => {
                tracing::info!("status page on {addr}");
                let page = crate::web::Page::new(
                    cfg.qts_auth.as_deref(),
                    status_source(&svc, &advertise, _autoscan.clone()),
                );
                tokio::spawn(crate::web::serve(l, page));
            }
            Err(e) => tracing::warn!("no status page on {addr}: {e}"),
        }
    }

    if let Some(addr) = cfg.health {
        let scanning = svc.scanning.clone();
        let l = tokio::net::TcpListener::bind(addr)
            .await
            .with_context(|| format!("binding health endpoint {addr}"))?;
        tokio::spawn(serve_health(l, scanning));
    }

    let listener = tokio::net::TcpListener::bind(cfg.bind)
        .await
        .with_context(|| format!("binding {}", cfg.bind))?;
    tracing::info!("agent listening on {}", listener.local_addr()?);
    let incoming = tls::incoming(listener, &identity)?;
    tonic::transport::Server::builder()
        // Releases (`Update`) are some ten megabytes.
        .add_service(agent_server::AgentServer::new(svc).max_decoding_message_size(256 << 20))
        .serve_with_incoming_shutdown(incoming, shutdown_signal())
        .await?;
    Ok(())
}

/// What the status page shows, read at each request.
fn status_source(
    svc: &Service,
    advertise: &str,
    auto: Option<Arc<autoscan::AutoScan>>,
) -> Box<dyn Fn() -> crate::web::Status + Send + Sync> {
    let (cfg, trust) = (svc.cfg.clone(), svc.trust.clone());
    let (id, advertise) = (svc.identity.device_id.clone(), advertise.to_string());
    Box::new(move || {
        let t = trust.lock().unwrap_or_else(|e| e.into_inner());
        let auto = auto.as_ref().map(|a| a.status()).unwrap_or_default();
        crate::web::Status {
            name: cfg.name.clone(),
            allow_actions: cfg.allow_actions,
            code: pairing_code(&t.token),
            line: pairing_line(&advertise, &id, &t.token),
            hubs: t.peers.values().map(|p| p.name.clone()).collect(),
            busy: auto.activity.is_some() || auto.analysing,
            roots: cfg
                .roots
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let s = auto.roots.iter().find(|r| r.key == i as i64);
                    crate::web::Root {
                        path: p.display().to_string(),
                        mode: s.map_or(autoscan::Mode::Pending, |s| s.mode),
                        scanned: s.and_then(|s| s.last_change_scan),
                        error: s.and_then(|s| s.last_error.clone()),
                    }
                })
                .collect(),
        }
    })
}

/// The address hubs should dial: `bind`, or when it is a wildcard, the LAN
/// address of the interface holding the default route (a connected UDP
/// socket reveals it without sending anything).
fn advertised_addr(bind: SocketAddr) -> String {
    if !bind.ip().is_unspecified() {
        return bind.to_string();
    }
    let probe = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("192.0.2.1:9").map(|_| s))
        .and_then(|s| s.local_addr());
    match probe {
        Ok(local) if !local.ip().is_unspecified() => {
            SocketAddr::new(local.ip(), bind.port()).to_string()
        }
        _ => bind.to_string(),
    }
}

/// Minimal HTTP/1.1 liveness answer, same shape as the hub's `/api/health`.
async fn serve_health(listener: tokio::net::TcpListener, scanning: Arc<tokio::sync::Mutex<()>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let started = std::time::Instant::now();
    loop {
        let Ok((mut sock, _)) = listener.accept().await else {
            continue;
        };
        let busy = scanning.try_lock().is_err();
        tokio::spawn(async move {
            let mut buf = [0u8; 1024];
            let _ = tokio::time::timeout(Duration::from_secs(2), sock.read(&mut buf)).await;
            let body = format!(
                r#"{{"status":"ok","version":"{}","pid":{},"uptime_s":{},"busy":{busy},"role":"agent"}}"#,
                gemello_core::VERSION,
                std::process::id(),
                started.elapsed().as_secs()
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        });
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
    tracing::info!("agent shutting down");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_and_lines() {
        assert!(same_secret("abc", "abc"));
        assert!(!same_secret("abc", "abd"));
        assert!(!same_secret("abc", "abcd"));
        let t = new_token().unwrap();
        assert_eq!(t.len(), 16);
        assert_ne!(t, new_token().unwrap());
    }
}
