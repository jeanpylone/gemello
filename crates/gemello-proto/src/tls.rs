//! Node identity and pinned TLS (Syncthing-style).
//!
//! Every node owns a self-signed certificate; its **device ID** is derived
//! from the SHA-256 of that certificate. There is no certificate authority:
//! a connection is trusted when the peer's device ID is one we paired with.
//! Both sides always present a certificate (mutual TLS); authorisation
//! (paired or not) is decided by the service from the peer's device ID.

use std::fmt;
use std::net::SocketAddr;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use anyhow::{Context as _, Result, bail};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, SignatureScheme};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};

/// SNI name used between nodes (certificates are pinned, not name-checked).
const SERVER_NAME: &str = "gemello";

/// A node's identity: `SHA-256(certificate)`, shown as `XXXX-XXXX-…`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceId(String);

impl DeviceId {
    pub fn of(cert: &[u8]) -> Self {
        let digest = Sha256::digest(cert);
        let b32 = data_encoding::BASE32_NOPAD.encode(&digest[..20]);
        let groups: Vec<&str> = b32
            .as_bytes()
            .chunks(4)
            .map(|c| std::str::from_utf8(c).expect("ascii"))
            .collect();
        Self(groups.join("-"))
    }

    /// Accepts the display form with or without dashes, any case.
    pub fn parse(s: &str) -> Result<Self> {
        let clean: String = s
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_uppercase())
            .collect();
        if clean.len() != 32
            || data_encoding::BASE32_NOPAD
                .decode(clean.as_bytes())
                .is_err()
        {
            bail!("invalid device ID {s:?}");
        }
        let groups: Vec<String> = clean
            .as_bytes()
            .chunks(4)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect();
        Ok(Self(groups.join("-")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// First block, for compact display.
    pub fn short(&self) -> &str {
        self.0.split('-').next().unwrap_or(&self.0)
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Certificate and key of this node, stored in `<dir>/cert.der` and `key.der`.
#[derive(Clone)]
pub struct Identity {
    cert: CertificateDer<'static>,
    key: Arc<PrivatePkcs8KeyDer<'static>>,
    pub device_id: DeviceId,
}

impl Identity {
    pub fn load_or_create(dir: &Path) -> Result<Self> {
        let (cp, kp) = (dir.join("cert.der"), dir.join("key.der"));
        if !cp.exists() || !kp.exists() {
            std::fs::create_dir_all(dir)?;
            let ck = rcgen::generate_simple_self_signed(vec![SERVER_NAME.to_string()])
                .context("generating node certificate")?;
            std::fs::write(&kp, ck.signing_key.serialize_der())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&kp, std::fs::Permissions::from_mode(0o600))?;
            }
            std::fs::write(&cp, ck.cert.der().as_ref())?;
        }
        let cert = CertificateDer::from(std::fs::read(&cp)?).into_owned();
        let key = PrivatePkcs8KeyDer::from(std::fs::read(&kp)?).clone_key();
        Ok(Self {
            device_id: DeviceId::of(&cert),
            cert,
            key: Arc::new(key),
        })
    }

    fn key(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(self.key.as_ref().clone_key())
    }
}

/// `ring` rather than `aws-lc-rs`: it cross-compiles to static musl (NAS)
/// without a C toolchain dance. It lacks post-quantum key exchange, an
/// acceptable trade-off for file metadata on a LAN; revisit if that changes.
#[allow(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn algorithms() -> WebPkiSupportedAlgorithms {
    provider().signature_verification_algorithms
}

/// Client side: accepts the server only if its device ID is `expected`.
#[derive(Debug)]
struct PinnedServer {
    expected: DeviceId,
}

impl ServerCertVerifier for PinnedServer {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let got = DeviceId::of(end_entity);
        if got == self.expected {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(format!(
                "device ID mismatch: expected {}, got {got}",
                self.expected
            )))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &algorithms())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &algorithms())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        algorithms().supported_schemes()
    }
}

/// Server side: every client must present a certificate (proving it owns
/// its device ID); whether that ID is trusted is the service's decision.
#[derive(Debug)]
struct AnyClient;

impl ClientCertVerifier for AnyClient {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &algorithms())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &algorithms())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        algorithms().supported_schemes()
    }
}

// ---------------------------------------------------------------------------
// Server

/// Who is on the other end of a server connection (in request extensions).
#[derive(Debug, Clone)]
pub struct Peer {
    pub device_id: DeviceId,
    pub addr: SocketAddr,
}

/// A TLS connection whose peer is known.
pub struct PeerStream {
    inner: tokio_rustls::server::TlsStream<TcpStream>,
    peer: Peer,
}

impl tonic::transport::server::Connected for PeerStream {
    type ConnectInfo = Peer;
    fn connect_info(&self) -> Peer {
        self.peer.clone()
    }
}

impl AsyncRead for PeerStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for PeerStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

/// Accepts TLS connections on `listener`, yielding them with their peer.
/// Failed handshakes are dropped.
pub fn incoming(
    listener: TcpListener,
    identity: &Identity,
) -> Result<tokio_stream::wrappers::ReceiverStream<std::io::Result<PeerStream>>> {
    let config = rustls::ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(Arc::new(AnyClient))
        .with_single_cert(vec![identity.cert.clone()], identity.key())?;
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let (tx, rx) = tokio::sync::mpsc::channel(64);
    tokio::spawn(async move {
        loop {
            // The port is freed once nobody serves the connections any more.
            let accepted = tokio::select! {
                a = listener.accept() => a,
                () = tx.closed() => return,
            };
            let Ok((tcp, addr)) = accepted else {
                continue;
            };
            let (acceptor, tx) = (acceptor.clone(), tx.clone());
            tokio::spawn(async move {
                let accept =
                    tokio::time::timeout(std::time::Duration::from_secs(10), acceptor.accept(tcp));
                let Ok(Ok(tls)) = accept.await else { return };
                let Some(cert) = tls.get_ref().1.peer_certificates().and_then(|c| c.first()) else {
                    return;
                };
                let peer = Peer {
                    device_id: DeviceId::of(cert),
                    addr,
                };
                let _ = tx.send(Ok(PeerStream { inner: tls, peer })).await;
            });
        }
    });
    Ok(tokio_stream::wrappers::ReceiverStream::new(rx))
}

// ---------------------------------------------------------------------------
// Client

/// Opens a gRPC channel to `addr`, which must be the node `expected`.
pub async fn connect(
    addr: &str,
    expected: &DeviceId,
    identity: &Identity,
) -> Result<tonic::transport::Channel> {
    let config = rustls::ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedServer {
            expected: expected.clone(),
        }))
        .with_client_auth_cert(vec![identity.cert.clone()], identity.key())?;
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let target = addr.to_string();
    let label = target.clone();
    let channel = tonic::transport::Endpoint::from_shared(format!("http://{target}"))?
        .connect_timeout(std::time::Duration::from_secs(10))
        .connect_with_connector(tower::service_fn(move |_uri: tonic::codegen::http::Uri| {
            let (connector, target) = (connector.clone(), target.clone());
            async move {
                let tcp = TcpStream::connect(&target).await?;
                let name = ServerName::try_from(SERVER_NAME).expect("static name");
                let tls = connector.connect(name, tcp).await?;
                Ok::<_, std::io::Error>(hyper_util::rt::TokioIo::new(tls))
            }
        }))
        .await
        .with_context(|| format!("connecting to {label}"))?;
    Ok(channel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_ids() {
        let dir = tempfile::tempdir().unwrap();
        let a = Identity::load_or_create(dir.path()).unwrap();
        let again = Identity::load_or_create(dir.path()).unwrap();
        assert_eq!(a.device_id, again.device_id);
        assert_eq!(a.device_id.as_str().len(), 39); // 8 groups of 4 + 7 dashes
        let parsed =
            DeviceId::parse(&a.device_id.as_str().to_lowercase().replace('-', "")).unwrap();
        assert_eq!(parsed, a.device_id);
        assert!(DeviceId::parse("nope").is_err());
        let other = tempfile::tempdir().unwrap();
        assert_ne!(
            Identity::load_or_create(other.path()).unwrap().device_id,
            a.device_id
        );
    }
}
