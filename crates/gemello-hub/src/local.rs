//! On loopback, the hub of a user is for that user: other accounts of the
//! computer can reach the port, so the owner of each connection is checked.
//! Linux tells it in `/proc/net/tcp`; nothing to type, nothing to set.

use std::net::SocketAddr;

/// Accounts of people start here (Debian, Fedora, Arch…): a hub run by a
/// system account (`gemello.service`, root) serves everybody on the machine.
#[cfg(target_os = "linux")]
const FIRST_USER: u32 = 1000;

/// Who may use a hub bound to `addr`: `None` is anybody who reaches it.
pub fn owner(addr: SocketAddr, any_user: bool) -> Option<u32> {
    if any_user || !addr.ip().is_loopback() {
        return None;
    }
    #[cfg(target_os = "linux")]
    {
        let uid = my_uid().filter(|u| *u >= FIRST_USER)?;
        // A system hiding this table cannot be checked.
        std::fs::read_to_string("/proc/net/tcp").ok()?;
        Some(uid)
    }
    #[cfg(not(target_os = "linux"))]
    None
}

/// Whether the connection `peer` → `local` was opened by `owner` (or root).
pub fn allowed(owner: u32, peer: SocketAddr, local: SocketAddr) -> bool {
    ["/proc/net/tcp", "/proc/net/tcp6"]
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .any(|t| table_allows(&t, owner, peer, local))
}

#[cfg(target_os = "linux")]
fn my_uid() -> Option<u32> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = s.lines().find_map(|l| l.strip_prefix("Uid:"))?;
    // Real, effective, saved, file system.
    line.split_whitespace().nth(1)?.parse().ok()
}

/// `table`: `/proc/net/tcp` or `tcp6`, seen from the client's socket.
fn table_allows(table: &str, owner: u32, peer: SocketAddr, local: SocketAddr) -> bool {
    const ESTABLISHED: &str = "01";
    table.lines().skip(1).any(|line| {
        let f: Vec<&str> = line.split_whitespace().collect();
        let (Some(from), Some(to), Some(state), Some(uid)) =
            (f.get(1), f.get(2), f.get(3), f.get(7))
        else {
            return false;
        };
        if !is(from, peer) || !is(to, local) {
            return false;
        }
        match uid.parse::<u32>() {
            // Closed sockets also show as root's: only a live one is.
            Ok(0) => *state == ESTABLISHED,
            Ok(u) => u == owner,
            Err(_) => false,
        }
    })
}

/// `0100007F:1D24` (words in memory order) is `addr`?
fn is(hex: &str, addr: SocketAddr) -> bool {
    let Some((ip, port)) = hex.split_once(':') else {
        return false;
    };
    if u16::from_str_radix(port, 16) != Ok(addr.port()) {
        return false;
    }
    let mut bytes = Vec::with_capacity(16);
    for i in (0..ip.len()).step_by(8) {
        match ip.get(i..i + 8).map(|w| u32::from_str_radix(w, 16)) {
            Some(Ok(w)) => bytes.extend(w.to_ne_bytes()),
            _ => return false,
        }
    }
    let ip = match bytes.len() {
        4 => <[u8; 4]>::try_from(bytes).map(std::net::IpAddr::from).ok(),
        16 => <[u8; 16]>::try_from(bytes).map(std::net::IpAddr::from).ok(),
        _ => None,
    };
    ip.is_some_and(|ip| ip.to_canonical() == addr.ip().to_canonical())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn owner_of_a_real_connection() {
        let me = my_uid().unwrap();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let c = std::net::TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let (s, peer) = l.accept().unwrap();
        let local = s.local_addr().unwrap();
        assert_eq!(peer, c.local_addr().unwrap());
        assert!(allowed(me, peer, local));
        if me != 0 {
            assert!(!allowed(me + 1, peer, local));
        }
        // Somebody else's port.
        let other = SocketAddr::new(peer.ip(), peer.port() ^ 1);
        assert!(!allowed(me, other, local));
    }

    #[cfg(target_endian = "little")]
    #[test]
    fn closed_sockets_are_not_root() {
        let row = |state: &str, uid: u32| {
            format!(
                "  sl  local_address rem_address\n   0: 0100007F:C350 0100007F:1D24 {state} 00000000:00000000 00:00000000 00000000 {uid} 0 1"
            )
        };
        let (peer, local) = (
            "127.0.0.1:50000".parse().unwrap(),
            "127.0.0.1:7460".parse().unwrap(),
        );
        assert!(table_allows(&row("01", 0), 1000, peer, local));
        assert!(table_allows(&row("01", 1000), 1000, peer, local));
        assert!(!table_allows(&row("01", 1001), 1000, peer, local));
        for closed in ["04", "05", "06"] {
            assert!(!table_allows(&row(closed, 0), 1000, peer, local));
        }
        let v6 = "h\n 0: 0000000000000000FFFF00000100007F:C350 0000000000000000FFFF00000100007F:1D24 01 0:0 0:0 0 1000 0 1";
        assert!(table_allows(v6, 1000, peer, local));
    }
}
