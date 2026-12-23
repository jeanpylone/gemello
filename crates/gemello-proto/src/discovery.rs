//! Local network discovery (mDNS / DNS-SD, `_gemello._tcp`).
//!
//! Agents announce their name, device ID and version; hubs list the agents
//! they hear about so pairing only needs the agent's pairing code. Nothing
//! secret is announced: the pairing token never leaves the agent, and the
//! TLS connection still checks the device ID.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};

pub const SERVICE: &str = "_gemello._tcp.local.";

/// Keeps the announcement alive; withdrawn when dropped.
pub struct Announcement {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Drop for Announcement {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

/// Announces an agent on the local network. `advertise` (host:port) is
/// passed along when the agent is reachable at a different address than
/// its interfaces (NAT, containers).
pub fn announce(
    name: &str,
    device_id: &str,
    port: u16,
    advertise: Option<&str>,
    version: &str,
) -> Result<Announcement> {
    let daemon = ServiceDaemon::new().context("starting mDNS")?;
    let host = format!("{}.local.", sanitize(&hostname()));
    let mut props = vec![
        ("id", device_id.to_string()),
        ("v", version.to_string()),
        ("role", "agent".to_string()),
    ];
    if let Some(a) = advertise {
        props.push(("addr", a.to_string()));
    }
    let info = ServiceInfo::new(SERVICE, name, &host, "", port, &props[..])
        .context("mDNS service")?
        .enable_addr_auto();
    let fullname = info.get_fullname().to_string();
    daemon.register(info).context("announcing on mDNS")?;
    Ok(Announcement { daemon, fullname })
}

/// An agent heard on the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovered {
    pub name: String,
    pub device_id: String,
    /// host:port to dial.
    pub addr: String,
    pub version: String,
    /// Unix seconds.
    pub last_seen: u64,
}

/// Listens for agents in the background.
pub struct Browser {
    _daemon: ServiceDaemon,
    seen: Arc<Mutex<HashMap<String, Discovered>>>,
}

impl Browser {
    pub fn start() -> Result<Self> {
        let daemon = ServiceDaemon::new().context("starting mDNS")?;
        let events = daemon.browse(SERVICE).context("browsing mDNS")?;
        let seen: Arc<Mutex<HashMap<String, Discovered>>> = Arc::default();
        let map = seen.clone();
        std::thread::Builder::new()
            .name("mdns-browse".into())
            .spawn(move || {
                while let Ok(ev) = events.recv() {
                    let mut map = map.lock().unwrap_or_else(|e| e.into_inner());
                    match ev {
                        ServiceEvent::ServiceResolved(s) => {
                            let Some(id) = s.get_property_val_str("id") else {
                                continue;
                            };
                            let addr = match s.get_property_val_str("addr") {
                                Some(a) => a.to_string(),
                                None => {
                                    let ips: Vec<IpAddr> =
                                        s.get_addresses_v4().into_iter().map(IpAddr::V4).collect();
                                    let Some(ip) = pick(&ips) else { continue };
                                    format!("{ip}:{}", s.get_port())
                                }
                            };
                            let name = s
                                .get_fullname()
                                .strip_suffix(&format!(".{SERVICE}"))
                                .unwrap_or(s.get_fullname())
                                .replace("\\.", ".")
                                .replace("\\\\", "\\");
                            map.insert(
                                s.get_fullname().to_string(),
                                Discovered {
                                    name,
                                    device_id: id.to_string(),
                                    addr,
                                    version: s.get_property_val_str("v").unwrap_or("").to_string(),
                                    last_seen: now(),
                                },
                            );
                        }
                        ServiceEvent::ServiceRemoved(_, fullname) => {
                            map.remove(&fullname);
                        }
                        _ => {}
                    }
                }
            })
            .context("mDNS thread")?;
        Ok(Self {
            _daemon: daemon,
            seen,
        })
    }

    /// Agents currently announced, by name.
    pub fn list(&self) -> Vec<Discovered> {
        let mut v: Vec<_> = self
            .seen
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }
}

/// Prefers private LAN addresses (a NAS may also have link-local ones).
fn pick(ips: &[IpAddr]) -> Option<IpAddr> {
    let private = |ip: &IpAddr| match ip {
        IpAddr::V4(v4) => v4.is_private(),
        IpAddr::V6(_) => false,
    };
    ips.iter()
        .find(|ip| private(ip))
        .or_else(|| ips.iter().find(|ip| !ip.is_loopback()))
        .copied()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "gemello".into())
}

/// A DNS label: letters, digits and dashes.
fn sanitize(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let out = out.trim_matches('-');
    if out.is_empty() {
        "gemello".into()
    } else {
        out.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_lan_addresses() {
        let ips: Vec<IpAddr> = ["169.254.3.4", "192.168.1.20"]
            .iter()
            .map(|s| s.parse().unwrap())
            .collect();
        assert_eq!(pick(&ips), Some("192.168.1.20".parse().unwrap()));
        assert_eq!(sanitize("NAS_TS-251D"), "NAS-TS-251D");
        assert_eq!(sanitize("__"), "gemello");
    }
}
