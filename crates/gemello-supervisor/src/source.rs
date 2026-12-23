//! Where releases come from. Only a local directory for now (e.g. `dist/`
//! or a NAS share); GitHub Releases and the hub will implement [`Source`] too.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::release::{self, Manifest, TARGET};

/// A verified release offered by a source.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub manifest: Manifest,
    pub source: String,
    archive: PathBuf,
}

pub trait Source: Send {
    fn name(&self) -> String;
    /// Releases for this target with a valid signature; problems with
    /// individual releases are returned as messages, not errors.
    fn candidates(&self, allow_unsigned: bool) -> Result<(Vec<Candidate>, Vec<String>)>;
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

    fn candidates(&self, allow_unsigned: bool) -> Result<(Vec<Candidate>, Vec<String>)> {
        let mut out = Vec::new();
        let mut problems = Vec::new();
        let suffix = format!("-{TARGET}.json");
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
                Ok(m) if m.target == TARGET => out.push(Candidate {
                    archive: self.dir.join(&m.archive),
                    manifest: m,
                    source: self.name(),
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
