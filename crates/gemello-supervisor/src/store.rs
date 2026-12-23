//! Installed worker versions: `<data>/daemon/versions/<version>/gemello`.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::release::{Manifest, TARGET};

pub const BIN: &str = if cfg!(windows) {
    "gemello.exe"
} else {
    "gemello"
};

/// What `gemello version --json` prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildInfo {
    pub version: String,
    pub target: String,
    pub schema: i32,
}

impl BuildInfo {
    pub fn current() -> Self {
        Self {
            version: gemello_core::VERSION.into(),
            target: TARGET.into(),
            schema: gemello_core::index::SCHEMA_VERSION,
        }
    }
}

/// Which version runs, which one to fall back to, which ones failed.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    pub current: Option<String>,
    pub previous: Option<String>,
    /// Versions that failed their probation: never installed again.
    #[serde(default)]
    pub bad: Vec<String>,
}

pub struct Store {
    pub dir: PathBuf,
}

impl Store {
    pub fn open(daemon_dir: &Path) -> Result<Self> {
        let dir = daemon_dir.to_path_buf();
        fs::create_dir_all(dir.join("versions"))?;
        fs::create_dir_all(dir.join("backups"))?;
        Ok(Self { dir })
    }

    pub fn load_state(&self) -> State {
        fs::read(self.dir.join("state.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save_state(&self, s: &State) -> Result<()> {
        write_atomic(&self.dir.join("state.json"), &serde_json::to_vec_pretty(s)?)
    }

    pub fn version_dir(&self, v: &str) -> PathBuf {
        self.dir.join("versions").join(v)
    }

    pub fn bin(&self, v: &str) -> PathBuf {
        self.version_dir(v).join(BIN)
    }

    pub fn is_installed(&self, v: &str) -> bool {
        self.bin(v).is_file()
    }

    pub fn installed(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.dir.join("versions"))
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.path().join(BIN).is_file())
                    .filter_map(|e| e.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by(|a, b| cmp_versions(a, b));
        v
    }

    /// Index schema of an installed version.
    pub fn schema_of(&self, v: &str) -> Option<i32> {
        let p = self.version_dir(v).join("build.json");
        let info: BuildInfo = serde_json::from_slice(&fs::read(p).ok()?).ok()?;
        Some(info.schema)
    }

    /// Installs the running executable as the first version.
    pub fn install_self(&self) -> Result<String> {
        let info = BuildInfo::current();
        if !self.is_installed(&info.version) {
            let exe = std::env::current_exe().context("locating own executable")?;
            let staging = self.staging(&info.version)?;
            fs::copy(&exe, staging.join(BIN))?;
            self.commit_install(&staging, &info)?;
        }
        Ok(info.version)
    }

    /// Unpacks a verified release archive and checks the binary it contains.
    pub fn install_archive(&self, m: &Manifest, archive: &[u8]) -> Result<()> {
        ensure!(
            m.target == TARGET,
            "release is for {}, not {TARGET}",
            m.target
        );
        if self.is_installed(&m.version) {
            return Ok(());
        }
        let staging = self.staging(&m.version)?;
        let mut found = false;
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
        for entry in tar.entries()? {
            let mut entry = entry?;
            let path = entry.path()?.into_owned();
            if path.file_name().is_some_and(|n| n == BIN) && entry.header().entry_type().is_file() {
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf)?;
                fs::write(staging.join(BIN), buf)?;
                found = true;
                break;
            }
        }
        ensure!(found, "{BIN} not found in the archive");
        let info = BuildInfo {
            version: m.version.clone(),
            target: m.target.clone(),
            schema: m.schema,
        };
        fs::write(staging.join("manifest.json"), serde_json::to_vec_pretty(m)?)?;
        self.commit_install(&staging, &info)
    }

    fn staging(&self, v: &str) -> Result<PathBuf> {
        let p = self.dir.join("versions").join(format!(".{v}.partial"));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p)?;
        Ok(p)
    }

    /// Smoke-tests the staged binary, then moves it into place.
    fn commit_install(&self, staging: &Path, expected: &BuildInfo) -> Result<()> {
        let bin = staging.join(BIN);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o755))?;
        }
        let got = probe(&bin)?;
        if got.version != expected.version || got.target != expected.target {
            let _ = fs::remove_dir_all(staging);
            bail!(
                "binary reports {} ({}), expected {} ({})",
                got.version,
                got.target,
                expected.version,
                expected.target
            );
        }
        fs::write(staging.join("build.json"), serde_json::to_vec_pretty(&got)?)?;
        let dest = self.version_dir(&expected.version);
        let _ = fs::remove_dir_all(&dest);
        fs::rename(staging, &dest)?;
        Ok(())
    }

    /// Removes old versions, keeping `current`, `previous` and the `keep`
    /// most recent ones.
    pub fn prune(&self, state: &State, keep: usize) -> Vec<String> {
        let all = self.installed();
        let mut removed = Vec::new();
        let n = all.len();
        for (i, v) in all.into_iter().enumerate() {
            let protected = Some(&v) == state.current.as_ref()
                || Some(&v) == state.previous.as_ref()
                || i + keep >= n;
            if !protected && fs::remove_dir_all(self.version_dir(&v)).is_ok() {
                removed.push(v);
            }
        }
        removed
    }
}

/// Runs `<bin> version --json`.
pub fn probe(bin: &Path) -> Result<BuildInfo> {
    let out = Command::new(bin)
        .args(["version", "--json"])
        .output()
        .with_context(|| format!("cannot run {}", bin.display()))?;
    ensure!(out.status.success(), "{} version failed", bin.display());
    serde_json::from_slice(&out.stdout).context("unexpected `version --json` output")
}

pub fn cmp_versions(a: &str, b: &str) -> std::cmp::Ordering {
    match (semver::Version::parse(a), semver::Version::parse(b)) {
        (Ok(x), Ok(y)) => x.cmp(&y),
        _ => a.cmp(b),
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_keeps_current_previous_and_recent() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        for v in ["0.1.0", "0.2.0", "0.10.0", "0.3.0", "0.4.0"] {
            fs::create_dir_all(store.version_dir(v)).unwrap();
            fs::write(store.bin(v), b"x").unwrap();
        }
        assert_eq!(
            store.installed(),
            ["0.1.0", "0.2.0", "0.3.0", "0.4.0", "0.10.0"]
        );
        let state = State {
            current: Some("0.10.0".into()),
            previous: Some("0.1.0".into()),
            bad: vec![],
        };
        let removed = store.prune(&state, 2);
        assert_eq!(removed, ["0.2.0", "0.3.0"]);
        assert_eq!(store.installed(), ["0.1.0", "0.4.0", "0.10.0"]);
    }
}
