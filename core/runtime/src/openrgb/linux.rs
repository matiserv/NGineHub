//! Sprawdzamy konflikty i PID prywatnego serwera. Sam nasłuch
//! na porcie 6742 nie potwierdza jeszcze, że to OpenRGB.
use super::{DEFAULT_PORT, Running};
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::net::{Ipv4Addr, TcpStream};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
enum Socket {
    Listening(u16),
    Connected { server: u16, client: u16 },
}

fn endpoint(value: &str) -> Option<(Ipv4Addr, u16)> {
    let (address, port) = value.split_once(':')?;
    // /proc/net/tcp6 zawiera również połączenia IPv4 serwera dual-stack.
    // Jądro drukuje każde 32-bitowe słowo w kolejności bajtów gospodarza.
    let address = match address.len() {
        8 => address,
        32 if address.bytes().all(|c| c == b'0') => "00000000",
        32 if address.starts_with(&format!("0000000000000000{:08X}", 0x0000ffffu32.to_be())) => {
            address.get(24..)?
        }
        _ => return None,
    };
    let ip = Ipv4Addr::from(u32::from_str_radix(address, 16).ok()?.to_ne_bytes());
    Some((ip, u16::from_str_radix(port, 16).ok()?))
}

fn socket_inode(line: &str, wanted: &Socket) -> Option<u64> {
    let mut parts = line.split_ascii_whitespace().skip(1);
    let (local, port) = endpoint(parts.next()?)?;
    let remote = parts.next()?;
    match (wanted, parts.next()?) {
        (Socket::Listening(server), "0A")
            if port == *server && (local == Ipv4Addr::LOCALHOST || local.is_unspecified()) => {}
        (Socket::Connected { server, client }, "01")
            if port == *server
                && local == Ipv4Addr::LOCALHOST
                && endpoint(remote)? == (Ipv4Addr::LOCALHOST, *client) => {}
        _ => return None,
    }
    // tx_queue, timers, retransmissions, uid, timeout, inode.
    parts.nth(5)?.parse::<u64>().ok().filter(|n| *n > 0)
}

fn sockets(wanted: Socket) -> io::Result<Vec<u64>> {
    let mut inodes = Vec::new();
    for path in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let file = match fs::File::open(path) {
            Err(e) if path.ends_with('6') && e.kind() == io::ErrorKind::NotFound => continue,
            result => result?,
        };
        for line in BufReader::new(file).lines() {
            if let Some(inode) = socket_inode(&line?, &wanted) {
                inodes.push(inode);
            }
        }
    }
    Ok(inodes)
}

fn openrgb(dir: &Path) -> bool {
    if !dir
        .metadata()
        .is_ok_and(|info| info.uid() == rustix::process::geteuid().as_raw())
    {
        return false;
    }
    fs::read_link(dir.join("exe"))
        .ok()
        .and_then(|path| Some(path.file_name()?.to_str()?.eq_ignore_ascii_case("openrgb")))
        .unwrap_or(false)
}

fn owns(dir: &Path, inodes: &[u64]) -> bool {
    !inodes.is_empty()
        && fs::read_dir(dir.join("fd"))
            .into_iter()
            .flatten()
            .filter_map(|entry| fs::read_link(entry.ok()?.path()).ok())
            .filter_map(|link| {
                link.to_str()?
                    .strip_prefix("socket:[")?
                    .strip_suffix(']')?
                    .parse()
                    .ok()
            })
            .any(|inode| inodes.contains(&inode))
}

pub(super) fn find() -> io::Result<Running> {
    let inodes = sockets(Socket::Listening(DEFAULT_PORT))?;
    let mut found = if inodes.is_empty() {
        Running::Nobody
    } else {
        Running::Occupied
    };
    for entry in fs::read_dir("/proc")?.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|s| s.parse().ok()) else {
            continue;
        };
        let dir = entry.path();
        if openrgb(&dir)
            && !fs::read_link(dir.join("exe")).is_ok_and(|path| super::package::contains(&path))
        {
            if owns(&dir, &inodes) {
                return Ok(Running::Server(pid));
            }
            found = Running::Unreachable;
        }
    }
    Ok(found)
}

pub(super) fn verify_peer(socket: &TcpStream, pid: u32) -> io::Result<()> {
    let dir = Path::new("/proc").join(pid.to_string());
    let client = socket.local_addr()?.port();
    let server = socket.peer_addr()?.port();
    // Po zakończeniu connect() druga strona może jeszcze czekać na accept().
    for attempt in 0..5 {
        if attempt != 0 {
            std::thread::sleep(Duration::from_millis(20));
        }
        let inodes = sockets(Socket::Connected { server, client })?;
        if owns(&dir, &inodes) {
            return Ok(());
        }
    }
    Err(io::ErrorKind::PermissionDenied.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    #[cfg(target_endian = "little")]
    fn verifies_the_exact_loopback_connection_and_handles_dual_stack_listeners() {
        let row = |local: &str, remote: &str, state: &str| {
            format!("1: {local} {remote} {state} 0:0 00:0 00 1000 0 12345")
        };
        let passive = row("00000000:1A56", "00000000:0000", "0A");
        let listener = Socket::Listening(DEFAULT_PORT);
        let connected = |client| Socket::Connected {
            server: DEFAULT_PORT,
            client,
        };
        assert_eq!(socket_inode(&passive, &listener), Some(12345));
        assert_eq!(socket_inode(&passive, &Socket::Listening(80)), None);
        let active = row("0100007F:1A56", "0100007F:ABCD", "01");
        assert_eq!(socket_inode(&active, &listener), None);
        assert_eq!(socket_inode(&active, &connected(0xabcd)), Some(12345));
        assert_eq!(socket_inode(&active, &connected(0xabcf)), None);
        let external = row("0100007F:1A56", "0101A8C0:ABCD", "01");
        assert_eq!(socket_inode(&external, &connected(0xabcd)), None);
        let mapped = "0000000000000000FFFF00000100007F";
        assert_eq!(
            endpoint(&format!("{mapped}:1A56")),
            Some((Ipv4Addr::LOCALHOST, DEFAULT_PORT))
        );
    }

    #[test]
    fn procfs_identifies_both_the_listener_and_its_accepted_socket() {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let server = listener.local_addr().unwrap().port();
        let process = Path::new("/proc/self");
        assert!(owns(process, &sockets(Socket::Listening(server)).unwrap()));
        let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, server)).unwrap();
        let (_accepted, _) = listener.accept().unwrap();
        let client = socket.local_addr().unwrap().port();
        assert!(owns(
            process,
            &sockets(Socket::Connected { server, client }).unwrap()
        ));
    }

    #[test]
    fn checks_executable_and_socket_ownership_independently() {
        let root = tempfile::tempdir().unwrap();
        let process = root.path();
        fs::create_dir(process.join("fd")).unwrap();
        symlink("socket:[111]", process.join("fd/3")).unwrap();
        assert!(owns(process, &[111]));
        assert!(!owns(process, &[112]));
        assert!(!openrgb(process));
        symlink("/usr/bin/OpenRGB", process.join("exe")).unwrap();
        assert!(openrgb(process));
    }
}
