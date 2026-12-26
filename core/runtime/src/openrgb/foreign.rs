//! OpenRGB uruchomiony przez użytkownika, np. jako usługa systemowa. Dwa takie
//! programy naraz walczyłyby o te same diody i magistralę SMBus, dlatego
//! korzystamy z jego serwera SDK zamiast uruchamiać własny.
use std::io;
use std::mem::size_of_val;
use std::net::Ipv4Addr;
use std::path::PathBuf;

use windows::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, HANDLE},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, TCP_TABLE_CLASS, TCP_TABLE_OWNER_PID_LISTENER,
    },
    Networking::WinSock::AF_INET,
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
};
use windows::core::PWSTR;

use super::{DEFAULT_PORT, Running, package};

const PROGRAM: &str = "OpenRGB.exe";

/// Stan, porty i PID jednego gniazda, w kolejności pól systemu.
/// https://learn.microsoft.com/windows/win32/api/tcpmib/ns-tcpmib-mib_tcprow_owner_pid
pub(super) type Row = [u32; 6];

pub(super) fn sockets(class: TCP_TABLE_CLASS) -> io::Result<Vec<Row>> {
    let mut buffer = vec![0u32; 4096];
    for _ in 0..4 {
        let mut bytes = size_of_val(&buffer[..]) as u32;
        // SAFETY: bufor ma dokładnie tyle bajtów, ile podajemy.
        let result = unsafe {
            GetExtendedTcpTable(
                Some(buffer.as_mut_ptr().cast()),
                &mut bytes,
                false,
                AF_INET.0 as u32,
                class,
                0,
            )
        };
        if result == ERROR_INSUFFICIENT_BUFFER.0 && bytes <= 4 * 1024 * 1024 {
            buffer.resize(bytes.div_ceil(4) as usize, 0);
            continue;
        }
        if result != 0 {
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        let rows = buffer[1..].as_chunks::<6>().0;
        return Ok(rows.iter().take(buffer[0] as usize).copied().collect());
    }
    Err(io::ErrorKind::Interrupted.into())
}

/// Procesy nasłuchujące na domyślnym porcie SDK, dostępnym z tego komputera.
fn listeners(rows: &[Row]) -> Vec<u32> {
    let localhost = u32::from_ne_bytes(Ipv4Addr::LOCALHOST.octets());
    rows.iter()
        .filter(|[_, ip, port, ..]| {
            u16::from_be(*port as u16) == DEFAULT_PORT && (*ip == 0 || *ip == localhost)
        })
        .map(|row| row[5])
        .collect()
}

/// Ścieżka usługi systemowej jest niedostępna bez uprawnień administratora,
/// a nasze procesy działają na koncie użytkownika.
fn path(pid: u32) -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: uchwyt zamyka OwnedHandle, a długość opisuje cały bufor.
    unsafe {
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let _owner = OwnedHandle::from_raw_handle(process.0);
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
        .ok()?;
    }
    Some(PathBuf::from(String::from_utf16_lossy(
        buffer.get(..length as usize)?,
    )))
}

/// Numery procesów OpenRGB, których nie uruchomił żaden program NGineHub.
fn processes() -> io::Result<Vec<u32>> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    // SAFETY: migawka należy do OwnedHandle, a struktura ma ustawiony rozmiar.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let owner = OwnedHandle::from_raw_handle(snapshot.0);
        let snapshot = HANDLE(owner.as_raw_handle());
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Vec::new();
        let mut next = Process32FirstW(snapshot, &mut entry);
        while next.is_ok() {
            let name = entry.szExeFile.split(|&unit| unit == 0).next();
            let name = String::from_utf16_lossy(name.unwrap_or_default());
            let pid = entry.th32ProcessID;
            if name.eq_ignore_ascii_case(PROGRAM)
                && !path(pid).is_some_and(|path| package::contains(&path))
            {
                found.push(pid);
            }
            next = Process32NextW(snapshot, &mut entry);
        }
        Ok(found)
    }
}

fn choose(programs: &[u32], listeners: &[u32]) -> Running {
    if let Some(pid) = listeners.iter().find(|pid| programs.contains(pid)) {
        return Running::Server(*pid);
    }
    if programs.is_empty() && listeners.is_empty() {
        Running::Nobody
    } else {
        Running::Unreachable
    }
}

/// Tylko odczyt list systemowych. Niczego nie uruchamia i z nikim się nie łączy.
pub(super) fn find() -> io::Result<Running> {
    let listeners = listeners(&sockets(TCP_TABLE_OWNER_PID_LISTENER)?);
    Ok(choose(&processes()?, &listeners))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attaches_only_to_a_listener_that_really_is_openrgb() {
        assert_eq!(choose(&[], &[]), Running::Nobody);
        assert_eq!(choose(&[7], &[7]), Running::Server(7));
        assert_eq!(choose(&[7], &[5, 7]), Running::Server(7));
        // Program bez serwera SDK i obcy program na tym porcie też wykluczają
        // uruchomienie własnego serwera.
        assert_eq!(choose(&[7], &[]), Running::Unreachable);
        assert_eq!(choose(&[], &[5]), Running::Unreachable);
        assert_eq!(choose(&[7], &[5]), Running::Unreachable);
    }

    #[test]
    fn only_local_sockets_on_the_sdk_port_count() {
        let port = |port: u16| u32::from(port.to_be());
        let localhost = u32::from_ne_bytes([127, 0, 0, 1]);
        let other = u32::from_ne_bytes([192, 168, 0, 2]);
        let rows = [
            [2, 0, port(DEFAULT_PORT), 0, 0, 1],
            [2, localhost, port(DEFAULT_PORT), 0, 0, 2],
            [2, other, port(DEFAULT_PORT), 0, 0, 3],
            [2, localhost, port(80), 0, 0, 4],
        ];
        assert_eq!(listeners(&rows), [1, 2]);
    }
}
