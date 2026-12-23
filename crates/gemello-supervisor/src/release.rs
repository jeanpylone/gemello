//! Signed release manifests.
//!
//! A release is an archive `gemello-<version>-<target>.tar.gz` plus a manifest
//! `gemello-<version>-<target>.json` describing it (version, target, index
//! schema, SHA-256) and a detached Ed25519 signature of the manifest bytes,
//! `….json.sig` (base64). The archive is trusted only through the manifest,
//! and the manifest only through a key embedded in the running binary.

use anyhow::{Context, Result, bail, ensure};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Target triple this binary was built for.
pub const TARGET: &str = env!("GEMELLO_TARGET");

/// Public keys accepted for releases, one base64 key per line (`#` comments).
/// Several keys allow rotation.
const TRUSTED_KEYS: &str = include_str!("../keys/release.pub");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub target: String,
    /// Index schema version the release opens (migrations are one-way).
    pub schema: i32,
    pub archive: String,
    pub sha256: String,
    pub size: u64,
    /// Unix seconds.
    pub released: i64,
}

impl Manifest {
    pub fn semver(&self) -> Result<semver::Version> {
        semver::Version::parse(&self.version).context("invalid version in manifest")
    }

    /// File name stem shared by archive, manifest and signature.
    pub fn stem(version: &str, target: &str) -> String {
        format!("gemello-{version}-{target}")
    }
}

fn trusted_keys() -> Vec<VerifyingKey> {
    TRUSTED_KEYS
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| B64.decode(l).ok())
        .filter_map(|b| <[u8; 32]>::try_from(b).ok())
        .filter_map(|b| VerifyingKey::from_bytes(&b).ok())
        .collect()
}

/// Parses `manifest_bytes` after checking `signature_b64` against the
/// embedded keys. With `allow_unsigned`, a missing or invalid signature is
/// accepted (development only).
pub fn verify(
    manifest_bytes: &[u8],
    signature_b64: Option<&str>,
    allow_unsigned: bool,
) -> Result<Manifest> {
    verify_with(
        manifest_bytes,
        signature_b64,
        allow_unsigned,
        &trusted_keys(),
    )
}

pub fn verify_with(
    manifest_bytes: &[u8],
    signature_b64: Option<&str>,
    allow_unsigned: bool,
    keys: &[VerifyingKey],
) -> Result<Manifest> {
    let signed = match signature_b64 {
        Some(sig) => {
            let raw = B64.decode(sig.trim()).context("signature is not base64")?;
            let sig = Signature::from_slice(&raw).context("malformed signature")?;
            keys.iter()
                .any(|k| k.verify_strict(manifest_bytes, &sig).is_ok())
        }
        None => false,
    };
    if !signed && !allow_unsigned {
        if keys.is_empty() {
            bail!("no release key embedded in this build: cannot verify updates");
        }
        bail!("manifest signature missing or not made by a trusted key");
    }
    let m: Manifest = serde_json::from_slice(manifest_bytes).context("invalid manifest")?;
    ensure!(m.name == "gemello", "manifest is not for gemello");
    m.semver()?;
    Ok(m)
}

/// Checks an archive against its manifest.
pub fn check_archive(m: &Manifest, bytes: &[u8]) -> Result<()> {
    ensure!(
        bytes.len() as u64 == m.size,
        "archive size {} differs from manifest ({})",
        bytes.len(),
        m.size
    );
    let hex = sha256_hex(bytes);
    ensure!(hex == m.sha256, "archive SHA-256 mismatch");
    Ok(())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// ---------------------------------------------------------------------------
// Signing side (used by `cargo xtask keygen` / `cargo xtask dist`)

/// New signing key; returns `(secret_b64, public_b64)`.
pub fn generate_key() -> Result<(String, String)> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| anyhow::anyhow!("no system randomness: {e}"))?;
    let sk = SigningKey::from_bytes(&seed);
    Ok((B64.encode(seed), B64.encode(sk.verifying_key().to_bytes())))
}

/// Base64 signature of `data` with the base64 secret `secret_b64`.
pub fn sign(secret_b64: &str, data: &[u8]) -> Result<String> {
    let raw = B64
        .decode(secret_b64.trim())
        .context("secret key is not base64")?;
    let seed: [u8; 32] = raw
        .try_into()
        .map_err(|_| anyhow::anyhow!("secret key must be 32 bytes"))?;
    Ok(B64.encode(SigningKey::from_bytes(&seed).sign(data).to_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Vec<u8> {
        serde_json::to_vec(&Manifest {
            name: "gemello".into(),
            version: "1.2.3".into(),
            target: TARGET.into(),
            schema: 2,
            archive: "a.tar.gz".into(),
            sha256: sha256_hex(b"archive"),
            size: 7,
            released: 0,
        })
        .unwrap()
    }

    fn key_of(public_b64: &str) -> VerifyingKey {
        let b: [u8; 32] = B64.decode(public_b64).unwrap().try_into().unwrap();
        VerifyingKey::from_bytes(&b).unwrap()
    }

    #[test]
    fn signature_roundtrip_and_tampering() {
        let (sk, pk) = generate_key().unwrap();
        let keys = [key_of(&pk)];
        let bytes = manifest();
        let sig = sign(&sk, &bytes).unwrap();

        let m = verify_with(&bytes, Some(&sig), false, &keys).unwrap();
        assert_eq!(m.version, "1.2.3");
        check_archive(&m, b"archive").unwrap();
        assert!(check_archive(&m, b"archivE").is_err());

        let mut tampered = bytes.clone();
        let pos = tampered.iter().position(|&b| b == b'3').unwrap();
        tampered[pos] = b'4';
        assert!(verify_with(&tampered, Some(&sig), false, &keys).is_err());

        let (_, other) = generate_key().unwrap();
        assert!(verify_with(&bytes, Some(&sig), false, &[key_of(&other)]).is_err());
        assert!(verify_with(&bytes, None, false, &keys).is_err());
        assert!(verify_with(&bytes, None, true, &keys).is_ok());
    }
}
