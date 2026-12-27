//! Kto może rozmawiać z naszymi programami. W potokach idą ustawienia i dziennik
//! urządzeń, więc inne konta na tym samym komputerze nie mają do nich dostępu.
//! Domyślne prawa potoku w Windows pozwalają czytać każdemu, a gniazdo
//! w Linuksie nie ma żadnych.

use std::io;

use interprocess::local_socket::{ListenerOptions, Stream};

#[cfg(windows)]
pub(super) fn restrict(options: ListenerOptions) -> io::Result<ListenerOptions> {
    use interprocess::os::windows::{
        local_socket::ListenerOptionsExt, security_descriptor::SecurityDescriptor,
    };
    // Konto podajemy wprost. Właścicielem obiektu programu z uprawnieniami
    // administratora jest cała grupa, a wtedy zwykłe okno nie miałoby wstępu.
    let rules = format!("D:P(A;;GA;;;{})(A;;GA;;;SY)", account()?);
    let rules = widestring::U16CString::from_str(rules).map_err(io::Error::other)?;
    Ok(options.security_descriptor(SecurityDescriptor::deserialize(&rules)?))
}

/// Identyfikator konta, na którym działa program.
#[cfg(windows)]
fn account() -> io::Result<String> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // Struktura i identyfikator za nią. Najdłuższy ma 68 bajtów.
    let mut buffer = [0u64; 16];
    // SAFETY: bufor ma podany rozmiar i wyrównanie struktury, a uchwyt zamyka
    // OwnedHandle.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = OwnedHandle::from_raw_handle(token.0);
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut 0,
        )?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        text(user.User.Sid)
    }
}

/// # Safety
/// Identyfikator musi być poprawny.
#[cfg(windows)]
unsafe fn text(sid: windows::Win32::Security::PSID) -> io::Result<String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    let mut text = windows::core::PWSTR::null();
    // SAFETY: tekst zwalniamy raz, po skopiowaniu.
    unsafe {
        ConvertSidToStringSidW(sid, &mut text)?;
        let copy = text.to_string().map_err(io::Error::other);
        LocalFree(Some(HLOCAL(text.0.cast())));
        copy
    }
}

/// Obce konto mogło zająć nazwę potoku, zanim wystartował nasz silnik, i odbierać
/// ustawienia od panelu. Nie może jednak podać się za właściciela.
#[cfg(windows)]
pub(super) fn is_ours(stream: &Stream) -> bool {
    use std::os::windows::io::{AsHandle, AsRawHandle};
    let Stream::NamedPipe(pipe) = stream;
    let handle = windows::Win32::Foundation::HANDLE(pipe.as_handle().as_raw_handle());
    matches!((owner(handle), account()), (Ok(owner), Ok(ours)) if is_trusted(&owner, &ours))
}

/// Silnik z uprawnieniami administratora tworzy potok w imieniu całej grupy.
#[cfg(windows)]
fn is_trusted(owner: &str, ours: &str) -> bool {
    const ADMINISTRATORS: &str = "S-1-5-32-544";
    const SYSTEM: &str = "S-1-5-18";
    [ours, ADMINISTRATORS, SYSTEM].contains(&owner)
}

#[cfg(windows)]
fn owner(object: windows::Win32::Foundation::HANDLE) -> io::Result<String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
    use windows::Win32::Security::{OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID};
    let (mut owner, mut rules) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: identyfikator właściciela leży w opisie praw, a ten zwalniamy raz,
    // gdy nie jest już potrzebny.
    unsafe {
        GetSecurityInfo(
            object,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut rules),
        )
        .ok()?;
        let owner = text(owner);
        LocalFree(Some(HLOCAL(rules.0)));
        owner
    }
}

/// Prawa pilnuje tu dopiero rozmowa, bo nazwa gniazda nie jest plikiem.
#[cfg(not(windows))]
pub(super) fn restrict(options: ListenerOptions) -> io::Result<ListenerOptions> {
    Ok(options)
}

#[cfg(not(windows))]
pub(super) fn is_ours(stream: &Stream) -> bool {
    use interprocess::local_socket::traits::StreamCommon;
    use std::os::unix::fs::MetadataExt;
    // Właścicielem tego wpisu jest konto, na którym działa program.
    let ours = std::fs::metadata("/proc/self").map(|data| data.uid()).ok();
    let theirs = stream.peer_creds().ok().and_then(|peer| peer.euid());
    ours.is_some() && ours == theirs
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use interprocess::local_socket::{GenericNamespaced, ToNsName, prelude::*};

    #[test]
    fn only_a_pipe_of_this_account_or_of_the_system_gets_our_messages() {
        let ours = account().unwrap();
        assert!(ours.starts_with("S-1-"));
        // Inne konto na tym komputerze, gość i wszyscy.
        for other in ["S-1-5-21-1-2-3-1001", "S-1-5-32-546", "S-1-1-0", ""] {
            assert!(!is_trusted(other, &ours), "{other}");
        }
        let name = format!("ngine-owner-{}", std::process::id());
        let name = name.to_ns_name::<GenericNamespaced>().unwrap();
        // Bez naszych praw, tak jak zrobiłby to dowolny program.
        let server = ListenerOptions::new().name(name.clone()).create_sync();
        let _server = server.unwrap();
        assert!(is_ours(&Stream::connect(name).unwrap()));
    }
}
