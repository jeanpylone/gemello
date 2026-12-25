//! Where releases come from: a local directory (e.g. `dist/` or a NAS share)
//! or an HTTP(S) feed — any static hosting with an `index.json` listing the
//! manifests, such as `https://github.com/jeanpylone/gemello/releases/latest/download/`
//! or GitHub Pages. Everything is verified against the embedded keys, so the
//! hosting itself does not need to be trusted.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::release::{self, Manifest};

/// A verified release offered by a source.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub manifest: Manifest,
    pub source: String,
    archive: PathBuf,
    /// The manifest as signed, and its signature (to pass it on: hubs send
    /// releases to their agents, which check them again).
    pub signed: Vec<u8>,
    pub signature: Option<String>,
}

pub trait Source: Send {
    fn name(&self) -> String;
    /// Releases for `target` with a valid signature; problems with
    /// individual releases are returned as messages, not errors.
    fn candidates(
        &self,
        target: &str,
        allow_unsigned: bool,
    ) -> Result<(Vec<Candidate>, Vec<String>)>;
    /// Archive bytes, checked against the manifest.
    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>>;
}

/// A directory holding `gemello-<v>-<target>.{tar.gz,json,json.sig}`.
pub struct LocalDir {
    pub dir: PathBuf,
}

impl Source for LocalDir {
    fn name(&self) -> String {
        format!("dir:{}", self.dir.display())
    }

    fn candidates(
        &self,
        target: &str,
        allow_unsigned: bool,
    ) -> Result<(Vec<Candidate>, Vec<String>)> {
        let mut out = Vec::new();
        let mut problems = Vec::new();
        let suffix = format!("-{target}.json");
        let rd = fs::read_dir(&self.dir)
            .with_context(|| format!("cannot read {}", self.dir.display()))?;
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !(name.starts_with("gemello-") && name.ends_with(&suffix)) {
                continue;
            }
            let path = e.path();
            let bytes = fs::read(&path)?;
            let sig = fs::read_to_string(path.with_extension("json.sig")).ok();
            match release::verify(&bytes, sig.as_deref(), allow_unsigned) {
                Ok(m) if m.target == target => out.push(Candidate {
                    archive: self.dir.join(&m.archive),
                    manifest: m,
                    source: self.name(),
                    signed: bytes,
                    signature: sig,
                }),
                Ok(_) => {}
                Err(err) => problems.push(format!("{name}: {err:#}")),
            }
        }
        Ok((out, problems))
    }

    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>> {
        let bytes =
            fs::read(&c.archive).with_context(|| format!("reading {}", c.archive.display()))?;
        release::check_archive(&c.manifest, &bytes)?;
        Ok(bytes)
    }
}

/// `index.json` of a release feed (written by `cargo xtask dist`).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct FeedIndex {
    /// Manifest file names, relative to the feed.
    pub manifests: Vec<String>,
}

/// An HTTP(S) release feed.
pub struct HttpFeed {
    base: String,
    agent: ureq::Agent,
}

impl HttpFeed {
    // `ring`, like the node-to-node TLS (see gemello_proto::tls::provider).
    #[allow(deprecated)]
    pub fn new(url: &str) -> Self {
        let base = if url.ends_with('/') {
            url.to_string()
        } else {
            format!("{url}/")
        };
        let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(provider)
            .build();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(std::time::Duration::from_secs(120)))
            .user_agent(format!("gemello/{}", gemello_core::VERSION))
            .build()
            .into();
        Self { base, agent }
    }

    fn get(&self, name: &str, limit: u64) -> Result<Vec<u8>> {
        let url = format!("{}{name}", self.base);
        let mut resp = self
            .agent
            .get(&url)
            .call()
            .with_context(|| format!("GET {url}"))?;
        Ok(resp.body_mut().with_config().limit(limit).read_to_vec()?)
    }
}

impl Source for HttpFeed {
    fn name(&self) -> String {
        self.base.clone()
    }

    fn candidates(
        &self,
        target: &str,
        allow_unsigned: bool,
    ) -> Result<(Vec<Candidate>, Vec<String>)> {
        let index: FeedIndex = serde_json::from_slice(&self.get("index.json", 1 << 20)?)
            .context("invalid index.json")?;
        let suffix = format!("-{target}.json");
        let mut out = Vec::new();
        let mut problems = Vec::new();
        for name in index.manifests.iter().filter(|n| n.ends_with(&suffix)) {
            if name.contains('/') || name.contains("..") {
                problems.push(format!("{name}: invalid name"));
                continue;
            }
            let res = self.get(name, 1 << 20).and_then(|bytes| {
                let sig = self
                    .get(&format!("{name}.sig"), 4096)
                    .ok()
                    .and_then(|b| String::from_utf8(b).ok());
                let m = release::verify(&bytes, sig.as_deref(), allow_unsigned)?;
                Ok((m, bytes, sig))
            });
            match res {
                Ok((m, signed, signature)) if m.target == target => out.push(Candidate {
                    archive: PathBuf::from(&m.archive),
                    manifest: m,
                    source: self.name(),
                    signed,
                    signature,
                }),
                Ok(_) => {}
                Err(e) => problems.push(format!("{name}: {e:#}")),
            }
        }
        Ok((out, problems))
    }

    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>> {
        let name = c.manifest.archive.clone();
        anyhow::ensure!(
            !name.contains('/') && !name.contains(".."),
            "invalid archive name"
        );
        let bytes = self.get(&name, 512 << 20)?;
        release::check_archive(&c.manifest, &bytes)?;
        Ok(bytes)
    }
}

/// Where hubs drop releases for the agent next to this daemon
/// (`<data>/daemon/inbox`): always one of its sources.
pub const INBOX: &str = "inbox";

/// The official release feed (latest release).
pub const DEFAULT_FEED: &str = "https://github.com/jeanpylone/gemello/releases/latest/download/";

/// A local directory or an `http(s)://` feed.
pub fn from_spec(spec: &str) -> Box<dyn Source> {
    if spec.starts_with("http://") || spec.starts_with("https://") {
        Box::new(HttpFeed::new(spec))
    } else {
        Box::new(LocalDir {
            dir: PathBuf::from(spec),
        })
    }
}
