//! Local transport identity. A title in an SDK message is only a display name.
//! A proxy is identified as the proxy, never as the foreground application.
use sha2::{Digest, Sha256};
use std::net::SocketAddr;

// Keep the same stem across launches, even with the longest PID and FILETIME.
const STEM_BYTES: usize = 128 - "@ffffffff.ffffffffffffffff/".len();

pub(super) fn executable_key(name: &str) -> String {
    let stem = super::game_key(name);
    if stem.len() <= STEM_BYTES {
        return stem;
    }
    // Two localized names can differ only at the end of a long common prefix.
    let digest = Sha256::digest(stem.as_bytes());
    let suffix = u128::from_be_bytes(digest[..16].try_into().unwrap());
    let prefix = &stem[..stem.floor_char_boundary(STEM_BYTES - 33)];
    format!("{prefix}~{suffix:032x}")
}

/// SDK limits count characters. The router and the shared channel count bytes.
pub(super) fn sdk_title(name: &str, max_chars: usize) -> Option<String> {
    if name.chars().nth(max_chars).is_some() || name.chars().any(char::is_control) {
        return None;
    }
    let name = name.trim();
    if name.is_empty() || name.eq_ignore_ascii_case(".exe") {
        return None;
    }
    Some(if name.len() > STEM_BYTES {
        executable_key(name)
    } else {
        name.to_owned()
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Process {
    pub pid: u32,
    /// Full Windows creation FILETIME, not the wall clock at first contact.
    pub started: u64,
    /// File name with extension. Do not retain the installation path.
    pub exe: String,
}

impl Process {
    /// Internal routing key, never sent to readers or used for authorization.
    /// Two launches of the same executable may reuse a PID but not its birth time.
    pub fn game_key(&self) -> String {
        let exe = executable_key(&self.exe);
        format!("@{:x}.{:x}/{exe}", self.pid, self.started)
    }
}

#[test]
fn long_process_stems_are_stable_across_launches_and_distinct_after_the_prefix() {
    let prefix = "星".repeat(62);
    let process = |pid, started, end| Process {
        pid,
        started,
        exe: format!("{prefix}{end}.EXE"),
    };
    let first = process(1, 1, 'A').game_key();
    let next = process(u32::MAX, u64::MAX, 'a').game_key();
    let other = process(2, 1, 'B').game_key();
    assert!(super::valid_name(&next));
    let stem = super::executable(&first);
    assert_eq!(stem, super::executable(&next));
    assert_ne!(stem, super::executable(&other));
    assert_eq!(stem, executable_key(&format!("{prefix}a.exe")));
    assert_eq!(stem, sdk_title(&format!("{prefix}a"), 64).unwrap());
}

#[cfg(windows)]
pub use win::{client, process};

#[cfg(not(windows))]
pub fn process(_: u32) -> Option<Process> {
    None
}

#[cfg(not(windows))]
pub fn client(_: SocketAddr, _: u16) -> Option<Process> {
    None
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::{
        cell::RefCell,
        net::{Ipv4Addr, SocketAddrV4},
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    };
    use windows::{
        Win32::{
            Foundation::{ERROR_INSUFFICIENT_BUFFER, FILETIME, HANDLE, WAIT_TIMEOUT},
            NetworkManagement::IpHelper::{
                GetExtendedTcpTable, MIB_TCP_STATE_ESTAB, TCP_TABLE_OWNER_PID_CONNECTIONS,
            },
            Networking::WinSock::AF_INET,
            System::Threading::{
                GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
                WaitForSingleObject,
            },
        },
        core::PWSTR,
    };

    struct Caller {
        handle: OwnedHandle,
        identity: Process,
    }

    impl Caller {
        fn open(pid: u32) -> Option<Self> {
            let mut creation = FILETIME::default();
            let mut path = [0u16; 32768];
            let mut len = path.len() as u32;
            // SAFETY: both queries use the same owned process handle. The path
            // capacity is in UTF-16 units, and each FILETIME has separate storage.
            let handle = unsafe {
                let raw = OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                    false,
                    pid,
                )
                .ok()?;
                let handle = OwnedHandle::from_raw_handle(raw.0);
                GetProcessTimes(
                    raw,
                    &mut creation,
                    &mut FILETIME::default(),
                    &mut FILETIME::default(),
                    &mut FILETIME::default(),
                )
                .ok()?;
                QueryFullProcessImageNameW(
                    raw,
                    PROCESS_NAME_WIN32,
                    PWSTR(path.as_mut_ptr()),
                    &mut len,
                )
                .ok()?;
                handle
            };
            let started =
                (u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime);
            let name = path
                .get(..len as usize)?
                .rsplit(|&c| c == b'\\' as u16 || c == b'/' as u16)
                .next()?;
            if started == 0 || name.is_empty() || name.contains(&0) {
                return None;
            }
            let exe = String::from_utf16(name).ok()?;
            Some(Self {
                handle,
                identity: Process { pid, started, exe },
            })
        }

        fn running(&self) -> bool {
            // SAFETY: SYNCHRONIZE is held for this handle. A zero timeout never
            // blocks the SDK worker. A signalled or invalid handle is a miss.
            unsafe { WaitForSingleObject(HANDLE(self.handle.as_raw_handle()), 0) == WAIT_TIMEOUT }
        }
    }

    thread_local! {
        // Listener threads generally receive many frames from a single game.
        // Cache one live process and reuse storage, never an address-to-PID result.
        static LAST: RefCell<Option<Caller>> = const { RefCell::new(None) };
        static TABLE: RefCell<Vec<u32>> = RefCell::new(vec![0; 4096]);
    }

    fn resolve(pid: u32, confirm: impl FnOnce() -> bool) -> Option<Process> {
        if pid == 0 {
            return None;
        }
        LAST.with_borrow_mut(|slot| {
            if let Some(last) = slot
                && last.identity.pid == pid
                && last.running()
            {
                return Some(last.identity.clone());
            }
            *slot = None;
            let caller = Caller::open(pid)?;
            if !confirm() || !caller.running() {
                return None;
            }
            let identity = caller.identity.clone();
            *slot = Some(caller);
            Some(identity)
        })
    }

    /// PID from the server end of a connected local pipe.
    pub fn process(pid: u32) -> Option<Process> {
        resolve(pid, || true)
    }

    // MIB_TCPROW_OWNER_PID, IPv4. Match the client's row, not the listener's
    // or the other half of the same connection in the server process.
    fn owner(rows: &[[u32; 6]], peer: SocketAddrV4, server_port: u16) -> Option<u32> {
        let client = u32::from_ne_bytes(peer.ip().octets());
        let server = u32::from_ne_bytes(Ipv4Addr::LOCALHOST.octets());
        let mut pids = rows
            .iter()
            .filter_map(|&[state, ip, port, dest, remote, pid]| {
                (state == MIB_TCP_STATE_ESTAB.0 as u32
                    && ip == client
                    && dest == server
                    && u16::from_be(port as u16) == peer.port()
                    && u16::from_be(remote as u16) == server_port)
                    .then_some(pid)
            });
        let pid = pids.next()?;
        (pid != 0 && pids.next().is_none()).then_some(pid)
    }

    fn lookup(peer: SocketAddrV4, server_port: u16) -> Option<u32> {
        TABLE.with_borrow_mut(|buf| {
            for _ in 0..4 {
                let mut bytes = size_of_val(&buf[..]) as u32;
                // SAFETY: u32 storage has the alignment of the count and rows.
                // The API receives the allocated byte length, never its new request.
                let result = unsafe {
                    GetExtendedTcpTable(
                        Some(buf.as_mut_ptr().cast()),
                        &mut bytes,
                        false,
                        u32::from(AF_INET.0),
                        TCP_TABLE_OWNER_PID_CONNECTIONS,
                        0,
                    )
                };
                if result == ERROR_INSUFFICIENT_BUFFER.0 && bytes <= 4 * 1024 * 1024 {
                    buf.resize(bytes.div_ceil(4) as usize, 0);
                    continue;
                }
                if result != 0 {
                    return None;
                }
                let (&count, data) = buf.split_first()?;
                let rows = data.as_chunks::<6>().0.get(..count as usize)?;
                return owner(rows, peer, server_port);
            }
            None
        })
    }

    /// Resolve while the request is still connected, before responding.
    pub fn client(peer: SocketAddr, server_port: u16) -> Option<Process> {
        let SocketAddr::V4(peer) = peer else {
            return None;
        };
        if !peer.ip().is_loopback() || peer.port() == 0 || server_port == 0 {
            return None;
        }
        let pid = lookup(peer, server_port)?;
        // A newly opened PID might have replaced a process that exited during
        // the first lookup. Confirm that it still owns this exact connection.
        resolve(pid, || lookup(peer, server_port) == Some(pid))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::net::{TcpListener, TcpStream};

        #[test]
        fn only_the_established_client_endpoint_identifies_the_sender() {
            let peer = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 51234);
            let ip = u32::from_ne_bytes(peer.ip().octets());
            let port = |n: u16| u32::from(n.to_be());
            let established = MIB_TCP_STATE_ESTAB.0 as u32;
            let mut rows = [
                [established, ip, port(54235), ip, port(51234), 10],
                [established, ip, port(51234), ip, port(49381), 11],
                [established, ip, port(51234), ip, port(54235), 12],
                [11, ip, port(51234), ip, port(54235), 13],
            ];
            assert_eq!(owner(&rows, peer, 54235), Some(12));
            rows[2][5] = 14;
            assert_eq!(owner(&rows, peer, 54235), Some(14));
            rows[3][0] = established;
            assert_eq!(owner(&rows, peer, 54235), None);
            assert_eq!(owner(&rows[..2], peer, 54235), None);
        }

        #[test]
        fn loopback_and_a_direct_pid_query_resolve_to_the_same_incarnation() {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let address = listener.local_addr().unwrap();
            let _client = TcpStream::connect(address).unwrap();
            let (_server, peer) = listener.accept().unwrap();
            // IP Helper can briefly lag behind accept on a busy test runner.
            let caller = (0..10)
                .find_map(|attempt| {
                    if attempt != 0 {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    client(peer, address.port())
                })
                .unwrap();
            assert_eq!(caller.pid, std::process::id());
            assert_ne!(caller.started, 0);
            let exe = std::env::current_exe().unwrap();
            assert_eq!(caller.exe, exe.file_name().unwrap().to_str().unwrap());
            assert_eq!(process(caller.pid), Some(caller.clone()));
            assert_eq!(client(peer, address.port()), Some(caller));
            assert_eq!(process(0), None);
            assert_eq!(client(peer, 0), None);
            assert_eq!(
                client(([192, 0, 2, 1], peer.port()).into(), address.port()),
                None
            );
        }
    }
}
