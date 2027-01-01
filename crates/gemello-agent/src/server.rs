//! The agent service: serves this machine's own files to paired machines.
//!
//! Run by `gemello agent` alone ([`run`]), or inside a hub that shares its
//! files too ([`share`]); [`Host`] is what differs between them.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use anyhow::{Context, Result};
use gemello_core::Index;
use gemello_core::autoscan;
use gemello_core::decisions;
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
    /// The token is replaced after each pairing (since 0.1.30; older ones
    /// never changed, and may have been seen).
    #[serde(default)]
    single_use: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TrustedPeer {
    name: String,
    paired_at: i64,
    /// Highest sequence this hub confirmed having (its last `Pull.since`).
    #[serde(default)]
    synced_seq: u64,
    /// Not wanted here in return, even if it shows its files.
    #[serde(default)]
    one_way: bool,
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
        if t.token.is_empty() || !t.single_use {
            t.token = new_token()?;
            t.single_use = true;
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

pub(crate) fn new_token() -> Result<String> {
    let mut b = [0u8; 10];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("randomness: {e}"))?;
    Ok(data_encoding::BASE32_NOPAD.encode(&b).to_lowercase())
}

/// Constant-time comparison (the token is a secret).
pub(crate) fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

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

/// What a hub pastes to pair with this agent.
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

/// What the agent's page can change (`<data>/agent/options.json`). Until
/// saved there, the command line applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Options {
    pub name: String,
    pub roots: Vec<PathBuf>,
    pub allow_actions: bool,
    pub watch: bool,
    pub rescan_hours: u64,
}

impl Options {
    fn path(data: &Path) -> PathBuf {
        data.join("agent").join("options.json")
    }

    /// What an agent working in `data` was told on its page.
    pub fn load(data: &Path) -> Option<Self> {
        let raw = std::fs::read(Self::path(data)).ok()?;
        serde_json::from_slice(&raw)
            .inspect_err(|e| tracing::warn!("options.json ignored: {e}"))
            .ok()
    }

    fn save(&self, data: &Path) -> Result<()> {
        let p = Self::path(data);
        std::fs::create_dir_all(p.parent().expect("parent"))?;
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, p)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Waiting,
    Accepted,
    Refused,
}

struct Ask {
    name: String,
    from: std::net::IpAddr,
    answer: Answer,
    /// Last time the hub showed up (Unix seconds).
    seen: i64,
    /// Where it shows its own files (0: it does not).
    share_port: u16,
}

/// Hubs asking to pair, by device ID (in memory).
#[derive(Default)]
struct Asking(BTreeMap<String, Ask>);

impl Asking {
    /// A hub that stopped polling is forgotten after this long.
    const TTL: i64 = 120;
    /// Anybody on the network may ask: bounded.
    const MAX: usize = 5;

    fn expire(&mut self, now: i64) {
        self.0.retain(|_, r| now - r.seen < Self::TTL);
    }

    /// `None`: too many hubs are waiting.
    fn ask(
        &mut self,
        id: &str,
        name: &str,
        from: std::net::IpAddr,
        share_port: u16,
        now: i64,
    ) -> Option<Answer> {
        self.expire(now);
        if self.0.len() >= Self::MAX && !self.0.contains_key(id) {
            return None;
        }
        let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
        self.0.insert(
            id.to_string(),
            Ask {
                name,
                from,
                answer: Answer::Waiting,
                seen: now,
                share_port,
            },
        );
        Some(Answer::Waiting)
    }

    fn poll(&mut self, id: &str, now: i64) -> Option<Answer> {
        self.expire(now);
        let r = self.0.get_mut(id)?;
        r.seen = now;
        Some(r.answer)
    }

    fn waiting(&mut self, now: i64) -> Vec<Machine> {
        self.expire(now);
        self.0
            .iter()
            .filter(|(_, r)| r.answer == Answer::Waiting)
            .map(|(id, r)| Machine {
                id: id.clone(),
                name: r.name.clone(),
                from: Some(r.from.to_string()),
            })
            .collect()
    }
}

/// The program around the service: the agent alone, or a hub. Its
/// [`autoscan::Hooks`] tell which folders are served and how to scan them.
pub trait Host: autoscan::Hooks {
    /// Name shown to other machines.
    fn name(&self) -> String;
    /// Paired machines may change files here.
    fn allow_actions(&self) -> bool;
    /// A machine paired with this one shows its own files too.
    fn offered(&self, _: Offer) {}
}

/// A machine that sees this one's files and shows its own.
#[derive(Debug, Clone)]
pub struct Offer {
    pub device_id: String,
    pub name: String,
    /// host:port to dial.
    pub addr: String,
}

/// Port this process shows its files on, told to the machines it calls.
static SHARE_PORT: AtomicU16 = AtomicU16::new(0);

pub(crate) fn share_port() -> u32 {
    SHARE_PORT.load(Ordering::Relaxed).into()
}

#[derive(Clone)]
struct Service {
    host: Arc<dyn Host>,
    index: PathBuf,
    data: PathBuf,
    bind: SocketAddr,
    /// Address to tell others, when given.
    given_address: Option<String>,
    discovery: bool,
    identity: Identity,
    trust: Arc<Mutex<Trust>>,
    /// Machines waiting for an answer on the page.
    asking: Arc<Mutex<Asking>>,
    /// Port of the page where pairings are approved (0 when it only opens on
    /// this machine); `None`: by code only.
    page_port: Option<u16>,
    /// Stopped: nobody is answered any more, open connections included.
    closed: Arc<AtomicBool>,
    advertise: String,
    announcement: Arc<Mutex<Option<gemello_proto::discovery::Announcement>>>,
}

/// The agent alone.
#[derive(Clone)]
struct Standalone {
    svc: Service,
    host: Arc<AgentHost>,
    auto: Arc<Mutex<Option<autoscan::AutoScan>>>,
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
        if self.closed.load(Ordering::Relaxed) {
            return Err(Status::unavailable("this machine shares nothing any more"));
        }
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

    /// The folders served.
    fn roots(&self) -> Vec<PathBuf> {
        self.host.roots().into_iter().map(|r| r.path).collect()
    }

    /// Where one of this machine's indexed files is.
    async fn own_file(&self, id: i64) -> Result<PathBuf, Status> {
        let path = self.index.clone();
        tokio::task::spawn_blocking(move || {
            Index::open(&path).and_then(|idx| gemello_core::report::own_file(&idx, id))
        })
        .await
        .map_err(|e| Status::internal(e.to_string()))?
        .map_err(|e| Status::internal(e.to_string()))?
        .ok_or_else(|| Status::not_found("not indexed, or its disk is away"))
    }

    fn open(&self) -> Result<Index, Status> {
        Index::open(&self.index).map_err(|e| Status::internal(e.to_string()))
    }

    fn info(&self) -> Result<v1::NodeInfo, Status> {
        let seq = self
            .open()?
            .seq()
            .map_err(|e| Status::internal(e.to_string()))?;
        let (memory, memory_peak) = gemello_core::tools::memory().unwrap_or_default();
        Ok(v1::NodeInfo {
            device_id: self.identity.device_id.to_string(),
            name: self.host.name(),
            version: gemello_core::VERSION.into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            actions_allowed: self.host.allow_actions(),
            seq,
            roots: self
                .roots()
                .iter()
                .map(|r| r.display().to_string())
                .collect(),
            target: gemello_supervisor::release::TARGET.into(),
            supervised: std::env::var_os("GEMELLO_DAEMON_DIR").is_some(),
            ffmpeg: gemello_core::tools::level().as_str().into(),
            memory,
            memory_peak,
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
        let r = req.get_ref();
        tracing::debug!("hello from {} ({})", r.hub_name, peer.device_id);
        self.offered(
            &peer.device_id.to_string(),
            &r.hub_name,
            peer.addr.ip(),
            r.share_port as u16,
        );
        Ok(Response::new(self.info()?))
    }

    async fn pair(&self, req: Request<v1::PairRequest>) -> Result<Response<v1::NodeInfo>, Status> {
        let peer = Self::peer(&req)?;
        if self.page_port.is_some() {
            return Err(Status::permission_denied(
                "this agent pairs without a code: ask from an up-to-date hub, then accept on the agent's page",
            ));
        }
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
                    one_way: false,
                },
            );
            // The code was used: the next hub needs another one.
            trust.token = new_token().map_err(|e| Status::internal(e.to_string()))?;
            trust
                .save(&self.data)
                .map_err(|e| Status::internal(e.to_string()))?;
            print_pairing(&self.advertise, &self.identity.device_id, &trust.token);
        }
        tracing::info!(
            "paired with {} ({})",
            req.get_ref().hub_name,
            peer.device_id
        );
        Ok(Response::new(self.info()?))
    }

    async fn ask_pairing(
        &self,
        req: Request<v1::AskPairingRequest>,
    ) -> Result<Response<v1::AskPairingReply>, Status> {
        use v1::ask_pairing_reply::State;
        let peer = Self::peer(&req)?;
        let Some(port) = self.page_port else {
            return Ok(Response::new(v1::AskPairingReply::default()));
        };
        let r = req.get_ref();
        let id = peer.device_id.to_string();
        let answer = {
            let mut asking = self.asking.lock().unwrap_or_else(|e| e.into_inner());
            if r.start {
                asking.ask(
                    &id,
                    &r.hub_name,
                    peer.addr.ip(),
                    r.share_port as u16,
                    now_secs(),
                )
            } else {
                asking.poll(&id, now_secs())
            }
        };
        let state = match answer {
            Some(Answer::Waiting) => State::Waiting,
            Some(Answer::Accepted) => State::Accepted,
            Some(Answer::Refused) => State::Refused,
            None if r.start => {
                return Err(Status::resource_exhausted(
                    "too many hubs are asking: answer them on the agent's page first",
                ));
            }
            None => State::None,
        };
        Ok(Response::new(v1::AskPairingReply {
            state: state as i32,
            page_port: port.into(),
            info: (state == State::Accepted)
                .then(|| self.info())
                .transpose()?,
        }))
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
            // Never what other machines sent.
            .filter(|v| !v.remote)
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
        let known = self.host.roots();
        let roots = if wanted.is_empty() {
            known
        } else {
            // Only folders inside the configured roots.
            let mut roots = Vec::new();
            for w in wanted {
                let Some(r) = known.iter().find(|r| w.starts_with(&r.path)) else {
                    return Err(Status::permission_denied(format!(
                        "{} is outside this agent's roots",
                        w.display()
                    )));
                };
                roots.push(autoscan::Root {
                    path: w,
                    ..r.clone()
                });
            }
            roots
        };
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            svc.host
                .exclusive(&mut || run_scans(&*svc.host, &svc.index, &roots, &tx));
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
        let path = self.index.clone();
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
        let path = self.index.clone();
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
        if !self.host.allow_actions() {
            return Err(Status::permission_denied(
                "this machine is read-only (allow changes on its page, or start it with --allow-actions)",
            ));
        }
        let act: gemello_core::actions::ActRequest = serde_json::from_str(&req.get_ref().json)
            .map_err(|e| Status::invalid_argument(format!("bad request: {e}")))?;
        // Every path must sit inside one of this agent's roots.
        let roots = self.roots();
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
            let Some(root) = roots.iter().find(|r| p.starts_with(r)) else {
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
        let index = self.index.clone();
        let outcome = tokio::task::spawn_blocking(move || {
            use gemello_core::actions::{ActRequest, Outcome};
            let outcome = gemello_core::actions::perform(&act, limit.as_deref());
            // Nothing else tells that a clone was made, or undone.
            if matches!(outcome, Outcome::Done { .. })
                && matches!(act, ActRequest::Reflink { .. } | ActRequest::Unshare { .. })
                && let Err(e) = Index::open(&index)
                    .and_then(|i| gemello_core::links::forget_places(&i, &act.paths()))
            {
                tracing::warn!("reading what files share again: {e}");
            }
            outcome
        })
        .await
        .map_err(|e| Status::internal(e.to_string()))?;
        let json = serde_json::to_string(&outcome).map_err(|e| Status::internal(e.to_string()))?;
        Ok(Response::new(v1::ActMessage { json }))
    }

    async fn decisions(
        &self,
        req: Request<v1::DecisionsRequest>,
    ) -> Result<Response<v1::DecisionsReply>, Status> {
        let peer = self.authorize(&req)?;
        let v1::DecisionsRequest { epoch, since } = req.into_inner();
        let (path, me) = (self.index.clone(), self.identity.device_id.to_string());
        let json = tokio::task::spawn_blocking(move || {
            let idx = Index::open(&path)?;
            if !decisions::enabled(&idx)? {
                return Ok(None);
            }
            if since == 0 {
                // Asked for the first time: what was decided until now.
                decisions::capture(&idx, &me)?;
            }
            let page = decisions::read(&idx, &me, peer.device_id.as_str(), &epoch, since)?;
            Ok::<_, gemello_core::index::IndexError>(serde_json::to_string(&page).ok())
        })
        .await
        .map_err(|e| Status::internal(e.to_string()))?
        .map_err(|e| Status::internal(e.to_string()))?
        .ok_or_else(|| Status::unimplemented("decisions are not shared by this machine"))?;
        Ok(Response::new(v1::DecisionsReply { json }))
    }

    type ReadStream = ReceiverStream<Result<v1::ReadChunk, Status>>;

    async fn read(
        &self,
        req: Request<v1::ReadRequest>,
    ) -> Result<Response<Self::ReadStream>, Status> {
        use tokio::io::{AsyncReadExt, AsyncSeekExt};
        self.authorize(&req)?;
        let r = req.into_inner();
        let path = self.own_file(r.id).await?;
        let gone = |e: std::io::Error| Status::not_found(e.to_string());
        let mut f = tokio::fs::File::open(&path).await.map_err(gone)?;
        let size = f.metadata().await.map_err(gone)?.len();
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        tokio::spawn(async move {
            let head = v1::ReadChunk {
                size,
                data: Vec::new(),
            };
            if tx.send(Ok(head)).await.is_err() || size != r.size {
                return;
            }
            if let Err(e) = f.seek(std::io::SeekFrom::Start(r.offset)).await {
                let _ = tx.send(Err(Status::internal(e.to_string()))).await;
                return;
            }
            let mut left = f.take(r.length);
            // Ends when the reader goes away (a player that seeks elsewhere).
            loop {
                let mut data = Vec::with_capacity(READ_CHUNK as usize);
                let part = match (&mut left).take(READ_CHUNK).read_to_end(&mut data).await {
                    Ok(0) => return,
                    Ok(_) => Ok(v1::ReadChunk { size: 0, data }),
                    Err(e) => Err(Status::internal(e.to_string())),
                };
                let failed = part.is_err();
                if tx.send(part).await.is_err() || failed {
                    return;
                }
            }
        });
        Ok(Response::new(ReceiverStream::new(rx)))
    }

    async fn peek(&self, req: Request<v1::PeekRequest>) -> Result<Response<v1::PeekReply>, Status> {
        self.authorize(&req)?;
        let path = self.own_file(req.into_inner().id).await?;
        let json = tokio::task::spawn_blocking(move || {
            serde_json::to_string(&gemello_core::peek::look(&path))
        })
        .await
        .map_err(|e| Status::internal(e.to_string()))?
        .map_err(|e| Status::internal(e.to_string()))?;
        Ok(Response::new(v1::PeekReply { json }))
    }

    async fn accept_damage(
        &self,
        req: Request<v1::AcceptDamageRequest>,
    ) -> Result<Response<v1::AcceptDamageReply>, Status> {
        let peer = self.authorize(&req)?;
        let v1::AcceptDamageRequest { id, found } = req.into_inner();
        let path = self.index.clone();
        let done = tokio::task::spawn_blocking(move || {
            Index::open(&path)
                .and_then(|idx| gemello_core::background::accept_found(&idx, id, &found))
        })
        .await
        .map_err(|e| Status::internal(e.to_string()))?
        .map_err(|e| Status::internal(e.to_string()))?;
        if !done {
            return Err(Status::failed_precondition(
                "the file changed again since: sync, then look at it again",
            ));
        }
        tracing::info!(
            "{} accepted the contents of file {id}",
            peer.device_id.short()
        );
        Ok(Response::new(v1::AcceptDamageReply {}))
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
        let path = self.index.clone();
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

/// Bytes sent at a time ([`v1::ReadRequest`]).
const READ_CHUNK: u64 = 256 << 10;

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
        place: e.place,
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
            sign: e.sign.clone().unwrap_or_default(),
        }),
        damage: e.damage.map(|d| v1::Damage {
            expected: d.expected,
            found: d.found,
            seen: d.seen,
        }),
    }
}

/// Scans `roots`, then does what follows changes. Progress goes to `tx`.
fn run_scans(
    host: &dyn Host,
    index: &Path,
    roots: &[autoscan::Root],
    tx: &tokio::sync::mpsc::Sender<Result<v1::ScanEvent, Status>>,
) {
    let send = |ev: v1::ScanEvent| {
        let _ = tx.blocking_send(Ok(ev));
    };
    let mut idx = match Index::open(index) {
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
        let options = ScanOptions {
            skip: root.excludes.clone(),
            ..ScanOptions::default()
        };
        let r = std::thread::scope(|s| {
            s.spawn(|| {
                while !done.load(std::sync::atomic::Ordering::Relaxed) {
                    let st = progress.snapshot();
                    send(v1::ScanEvent {
                        root: root.path.display().to_string(),
                        dirs: st.dirs,
                        files: st.files,
                        bytes: st.bytes,
                        ..Default::default()
                    });
                    std::thread::sleep(Duration::from_millis(500));
                }
            });
            let r = scan::scan(&mut idx, &root.path, &options, &progress);
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            r
        });
        let st = progress.snapshot();
        send(v1::ScanEvent {
            root: root.path.display().to_string(),
            dirs: st.dirs,
            files: st.files,
            bytes: st.bytes,
            error: r.err().map(|e| e.to_string()).unwrap_or_default(),
            finished: false,
        });
    }
    drop(idx);
    let r = host.after_changes(&HashProgress::default());
    send(v1::ScanEvent {
        finished: true,
        error: r.err().unwrap_or_default(),
        ..Default::default()
    });
}

/// The agent alone, as [`Host`]: folders and options of its page.
struct AgentHost {
    index: PathBuf,
    /// What the agent's page can change, in force now.
    options: RwLock<Options>,
    /// One scan at a time (requested or automatic).
    scanning: tokio::sync::Mutex<()>,
}

impl AgentHost {
    fn options(&self) -> Options {
        self.options
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl Host for AgentHost {
    fn name(&self) -> String {
        self.options().name
    }

    fn allow_actions(&self) -> bool {
        self.options().allow_actions
    }
}

impl autoscan::Hooks for AgentHost {
    fn roots(&self) -> Vec<autoscan::Root> {
        self.options()
            .roots
            .into_iter()
            .enumerate()
            .map(|(i, path)| autoscan::Root {
                key: i as i64,
                path,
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
            .options()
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

/// How a hub shares its own files.
pub struct ShareConfig {
    pub index: PathBuf,
    pub bind: SocketAddr,
    /// Address to tell others (defaults to `bind`).
    pub advertise: Option<String>,
    /// Port of the web UI, where pairings are approved; 0 when it only opens
    /// on this machine.
    pub page_port: u16,
    pub discovery: bool,
}

/// A machine allowed to see this one's files, or asking to.
#[derive(Debug, Clone, Serialize)]
pub struct Machine {
    pub id: String,
    pub name: String,
    /// Where the request comes from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// The service running inside a hub.
#[derive(Clone)]
pub struct Share {
    svc: Service,
    stop: Arc<tokio::sync::Notify>,
    task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

/// Serves this machine's own files from the index of a hub, until
/// [`Share::stop`]. One at a time per process.
pub async fn share(cfg: ShareConfig, host: Arc<dyn Host>) -> Result<Share> {
    let data = cfg
        .index
        .parent()
        .context("index path has no parent directory")?
        .to_path_buf();
    // The first time only; long on a large index.
    let (index, h) = (cfg.index.clone(), host.clone());
    tokio::task::spawn_blocking(move || {
        let idx = Index::open(&index)?;
        if idx.tracks_changes()? {
            return Ok(());
        }
        let mut done = Ok(());
        h.exclusive(&mut || done = idx.enable_sync_tracking());
        done
    })
    .await??;
    let identity = Identity::load_or_create(&data.join("identity"))?;
    let listener = tokio::net::TcpListener::bind(cfg.bind)
        .await
        .with_context(|| format!("binding {}", cfg.bind))?;
    let svc = Service {
        host,
        trust: Arc::new(Mutex::new(Trust::load(&data)?)),
        data,
        advertise: cfg
            .advertise
            .clone()
            .unwrap_or_else(|| advertised_addr(cfg.bind)),
        index: cfg.index,
        bind: cfg.bind,
        given_address: cfg.advertise,
        discovery: cfg.discovery,
        identity,
        asking: Arc::default(),
        page_port: Some(cfg.page_port),
        closed: Arc::default(),
        announcement: Arc::default(),
    };
    svc.announce();
    tracing::info!("sharing this machine's files on {}", listener.local_addr()?);
    SHARE_PORT.store(svc.bind.port(), Ordering::Relaxed);
    let stop = Arc::new(tokio::sync::Notify::new());
    let (served, until) = (svc.clone(), stop.clone());
    let task = tokio::spawn(async move {
        if let Err(e) = served.serve(listener, until.notified()).await {
            tracing::warn!("files are not shared any more: {e:#}");
        }
    });
    Ok(Share {
        svc,
        stop,
        task: Arc::new(Mutex::new(Some(task))),
    })
}

impl Share {
    /// Stops answering and announcing, and frees the port.
    pub async fn stop(&self) {
        self.svc.closed.store(true, Ordering::Relaxed);
        SHARE_PORT.store(0, Ordering::Relaxed);
        *self
            .svc
            .announcement
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        self.stop.notify_one();
        let task = self.task.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut t) = task
            && tokio::time::timeout(Duration::from_secs(3), &mut t)
                .await
                .is_err()
        {
            // A connection still open: cut.
            t.abort();
        }
        tracing::info!("this machine's files are not shared any more");
    }

    /// The files of machine `id` are not wanted here, even if it offers them.
    pub fn one_way(&self, id: &str) {
        let mut trust = self.svc.trust.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = trust.peers.get_mut(id)
            && !p.one_way
        {
            p.one_way = true;
            if let Err(e) = trust.save(&self.svc.data) {
                tracing::warn!("trust.json: {e:#}");
            }
        }
    }

    /// Where other machines connect.
    pub fn address(&self) -> &str {
        &self.svc.advertise
    }

    /// Machines allowed to see this one's files.
    pub fn machines(&self) -> Vec<Machine> {
        self.svc.machines()
    }

    /// Machines waiting for an answer.
    pub fn asking(&self) -> Vec<Machine> {
        self.svc.waiting()
    }

    pub fn answer(&self, id: &str, accept: bool) -> Result<()> {
        self.svc.answer(id, accept)
    }

    pub fn unpair(&self, id: &str) -> Result<()> {
        self.svc.unpair(id)
    }

    /// The host's name changed.
    pub fn renamed(&self) {
        self.svc.announce();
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

    // The page's settings win over the command line once saved.
    let options = Options::load(&data).unwrap_or_else(|| Options {
        name: cfg.name.clone(),
        roots: cfg.roots.clone(),
        allow_actions: cfg.allow_actions,
        watch: cfg.watch,
        rescan_hours: cfg.rescan.as_secs() / 3600,
    });
    let advertise = cfg
        .advertise
        .clone()
        .unwrap_or_else(|| advertised_addr(cfg.bind));
    // Only a convenience: hubs are served even when its port is taken.
    let page = match cfg.web {
        Some(addr) => match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => Some((l, addr)),
            Err(e) => {
                tracing::warn!("no page on {addr}: {e}");
                None
            }
        },
        None => None,
    };
    // Somebody must be able to sign in there to approve hubs.
    let page_port = page
        .as_ref()
        .filter(|_| cfg.qts_auth.is_some())
        .map(|(_, a)| a.port());

    println!(
        "Gemello agent {} — device ID {}",
        options.name, identity.device_id
    );
    println!("Paired hubs: {}", trust.peers.len());
    match page_port {
        Some(p) => println!("Hubs are approved on this machine's page, port {p}"),
        None => print_pairing(&advertise, &identity.device_id, &trust.token),
    }

    let host = Arc::new(AgentHost {
        index: cfg.index.clone(),
        options: RwLock::new(options),
        scanning: tokio::sync::Mutex::new(()),
    });
    let svc = Service {
        host: host.clone(),
        index: cfg.index.clone(),
        data,
        bind: cfg.bind,
        given_address: cfg.advertise.clone(),
        discovery: cfg.discovery,
        identity,
        trust: Arc::new(Mutex::new(trust)),
        asking: Arc::default(),
        page_port,
        closed: Arc::default(),
        advertise,
        announcement: Arc::default(),
    };
    svc.announce();
    let agent = Standalone {
        svc: svc.clone(),
        host: host.clone(),
        auto: Arc::default(),
    };
    // A scan right away, then changes as they happen (or periodic rescans).
    agent.start_autoscan()?;
    // Every file fingerprinted (and checked) while the agent is idle; the
    // hubs get the fingerprints with the next sync.
    let _fingerprints = {
        let auto = agent.auto.clone();
        let host = host.clone();
        gemello_core::background::Worker::start(
            cfg.index.clone(),
            Box::new(move || {
                host.scanning.try_lock().is_ok()
                    && auto
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .as_ref()
                        .is_none_or(|a| {
                            let s = a.status();
                            !s.analysing && s.activity.is_none()
                        })
            }),
        )
    };

    if let Some((l, addr)) = page {
        tracing::info!("page on {addr}");
        let page = crate::web::Page::new(cfg.qts_auth.as_deref(), Arc::new(agent.clone()))?;
        tokio::spawn(crate::web::serve(l, page));
    }

    if let Some(addr) = cfg.health {
        let l = tokio::net::TcpListener::bind(addr)
            .await
            .with_context(|| format!("binding health endpoint {addr}"))?;
        tokio::spawn(serve_health(l, host.clone()));
    }

    let listener = tokio::net::TcpListener::bind(cfg.bind)
        .await
        .with_context(|| format!("binding {}", cfg.bind))?;
    tracing::info!("agent listening on {}", listener.local_addr()?);
    svc.serve(listener, shutdown_signal()).await
}

fn print_pairing(advertise: &str, id: &DeviceId, token: &str) {
    println!("Pair a hub with:\n  {}", pairing_line(advertise, id, token));
    println!("Pairing code: {}", pairing_code(token));
}

impl Service {
    async fn serve(
        self,
        listener: tokio::net::TcpListener,
        until: impl Future<Output = ()>,
    ) -> Result<()> {
        let incoming = tls::incoming(listener, &self.identity)?;
        tonic::transport::Server::builder()
            // Releases (`Update`) are some ten megabytes.
            .add_service(agent_server::AgentServer::new(self).max_decoding_message_size(256 << 20))
            .serve_with_incoming_shutdown(incoming, until)
            .await?;
        Ok(())
    }

    /// Hubs on the local network list this agent; they still need to pair.
    fn announce(&self) {
        if !self.discovery {
            return;
        }
        let mut slot = self.announcement.lock().unwrap_or_else(|e| e.into_inner());
        // The former name is withdrawn first.
        *slot = None;
        match gemello_proto::discovery::announce(
            &self.host.name(),
            &self.identity.device_id.to_string(),
            self.bind.port(),
            self.given_address.as_deref(),
            gemello_core::VERSION,
        ) {
            Ok(a) => *slot = Some(a),
            Err(e) => tracing::warn!("not announced on the local network: {e:#}"),
        }
    }

    /// Tells the host about a paired machine showing its files on `port`.
    fn offered(&self, id: &str, name: &str, ip: std::net::IpAddr, port: u16) {
        let wanted = port != 0
            && self
                .trust
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .peers
                .get(id)
                .is_some_and(|p| !p.one_way);
        if wanted {
            self.host.offered(Offer {
                device_id: id.to_string(),
                name: name.to_string(),
                addr: SocketAddr::new(ip, port).to_string(),
            });
        }
    }

    /// Machines allowed to see this one's files.
    fn machines(&self) -> Vec<Machine> {
        self.trust
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .peers
            .iter()
            .map(|(id, p)| Machine {
                id: id.clone(),
                name: p.name.clone(),
                from: None,
            })
            .collect()
    }

    /// Machines waiting for an answer.
    fn waiting(&self) -> Vec<Machine> {
        self.asking
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .waiting(now_secs())
    }

    fn answer(&self, hub: &str, accept: bool) -> Result<()> {
        // Trusted before the hub is told so.
        let mut asking = self.asking.lock().unwrap_or_else(|e| e.into_inner());
        let Some(r) = asking
            .0
            .get_mut(hub)
            .filter(|r| r.answer == Answer::Waiting)
        else {
            anyhow::bail!("this hub is not asking any more");
        };
        if accept {
            let mut trust = self.trust.lock().unwrap_or_else(|e| e.into_inner());
            trust.peers.insert(
                hub.to_string(),
                TrustedPeer {
                    name: r.name.clone(),
                    paired_at: now_secs(),
                    synced_seq: 0,
                    one_way: false,
                },
            );
            trust.save(&self.data)?;
            r.answer = Answer::Accepted;
        } else {
            r.answer = Answer::Refused;
        }
        tracing::info!(
            "{} ({hub}): pairing {}",
            r.name,
            if accept { "accepted" } else { "refused" }
        );
        let (name, from, port) = (r.name.clone(), r.from, r.share_port);
        drop(asking);
        if accept {
            self.offered(hub, &name, from, port);
        }
        Ok(())
    }

    fn unpair(&self, hub: &str) -> Result<()> {
        // Nor may an earlier approval be read again.
        self.asking
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .0
            .remove(hub);
        let mut trust = self.trust.lock().unwrap_or_else(|e| e.into_inner());
        if trust.peers.remove(hub).is_some() {
            trust.save(&self.data)?;
            tracing::info!("{hub} is not paired any more");
        }
        Ok(())
    }
}

impl Standalone {
    /// (Re)starts the automatic scans with the options in force.
    fn start_autoscan(&self) -> Result<()> {
        let o = self.host.options();
        let mut slot = self.auto.lock().unwrap_or_else(|e| e.into_inner());
        *slot = None;
        if o.roots.is_empty() {
            tracing::warn!("no folder to index");
            return Ok(());
        }
        let mut settings = autoscan::Settings::new(self.svc.index.clone());
        settings.ignore.push(self.svc.data.clone());
        settings.watch = o.watch;
        let every = (o.rescan_hours > 0).then(|| Duration::from_secs(o.rescan_hours * 3600));
        settings.poll_every = every;
        settings.full_every = every;
        *slot = Some(
            autoscan::AutoScan::start(settings, self.host.clone())
                .context("starting automatic scans")?,
        );
        Ok(())
    }
}

/// What the agent's page shows and changes.
impl crate::web::Agent for Standalone {
    fn state(&self) -> crate::web::Status {
        let auto = self
            .auto
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|a| a.status())
            .unwrap_or_default();
        let options = self.host.options();
        crate::web::Status {
            busy: auto.activity.is_some() || auto.analysing,
            hubs: self.svc.machines(),
            asking: self.svc.waiting(),
            roots: options
                .roots
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let s = auto.roots.iter().find(|r| r.key == i as i64);
                    crate::web::Root {
                        path: p.clone(),
                        mode: s.map_or(autoscan::Mode::Pending, |s| s.mode),
                        scanned: s.and_then(|s| s.last_change_scan),
                        error: s.and_then(|s| s.last_error.clone()),
                    }
                })
                .collect(),
            options,
        }
    }

    fn answer(&self, hub: &str, accept: bool) -> Result<()> {
        self.svc.answer(hub, accept)
    }

    fn unpair(&self, hub: &str) -> Result<()> {
        self.svc.unpair(hub)
    }

    fn change(&self, f: &mut dyn FnMut(&mut Options) -> Result<()>) -> Result<()> {
        let (old, new) = {
            let mut o = self.host.options.write().unwrap_or_else(|e| e.into_inner());
            let mut new = o.clone();
            f(&mut new)?;
            new.save(&self.svc.data)?;
            (std::mem::replace(&mut *o, new.clone()), new)
        };
        if old.name != new.name {
            self.svc.announce();
        }
        // Folders not followed any more leave the index (and the hubs).
        let dropped: Vec<PathBuf> = old
            .roots
            .iter()
            .filter(|r| !new.roots.iter().any(|n| r.starts_with(n)))
            .cloned()
            .collect();
        if old.roots != new.roots || old.watch != new.watch {
            self.start_autoscan()?;
        }
        if !dropped.is_empty() {
            let svc = self.clone();
            std::thread::spawn(move || svc.forget(&dropped));
        }
        Ok(())
    }
}

impl Standalone {
    fn forget(&self, dropped: &[PathBuf]) {
        let _guard = self.host.scanning.blocking_lock();
        for p in dropped {
            // Followed again in the meantime?
            if self.host.options().roots.iter().any(|r| p.starts_with(r)) {
                continue;
            }
            let r = Index::open(&self.svc.index)
                .and_then(|i| gemello_core::folders::forget_path(&i, p));
            match r {
                Ok(n) => tracing::info!("{} left the index: {n} entries", p.display()),
                Err(e) => tracing::warn!("removing {} from the index: {e}", p.display()),
            }
        }
        // A folder still followed inside a dropped one left with it.
        if self
            .host
            .options()
            .roots
            .iter()
            .any(|r| dropped.iter().any(|p| r.starts_with(p)))
            && let Some(a) = &*self.auto.lock().unwrap_or_else(|e| e.into_inner())
        {
            a.rescan_all();
        }
    }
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
async fn serve_health(listener: tokio::net::TcpListener, host: Arc<AgentHost>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let started = std::time::Instant::now();
    loop {
        let Ok((mut sock, _)) = listener.accept().await else {
            continue;
        };
        let busy = host.scanning.try_lock().is_err();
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

    #[test]
    fn asking_is_bounded_and_expires() {
        let ip = "192.0.2.1".parse().unwrap();
        let mut a = Asking::default();
        for i in 0..Asking::MAX {
            assert_eq!(
                a.ask(&format!("h{i}"), "x", ip, 0, 0),
                Some(Answer::Waiting)
            );
        }
        assert_eq!(a.ask("late", "x", ip, 0, 1), None);
        // Asking again is not a second request.
        assert_eq!(a.ask("h0", "x", ip, 0, 100), Some(Answer::Waiting));
        assert_eq!(a.poll("h0", 130), Some(Answer::Waiting));
        assert_eq!(a.poll("h1", 130), None);
        assert_eq!(a.waiting(130).len(), 1);
    }

    #[test]
    fn old_codes_are_replaced() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("agent")).unwrap();
        std::fs::write(
            Trust::path(d.path()),
            r#"{"peers":{"A":{"name":"desk","paired_at":1}},"token":"abcdefghijklmnop"}"#,
        )
        .unwrap();
        let t = Trust::load(d.path()).unwrap();
        assert_ne!(t.token, "abcdefghijklmnop");
        assert!(t.peers.contains_key("A"));
        assert_eq!(Trust::load(d.path()).unwrap().token, t.token);
    }
}
