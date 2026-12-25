//! Opcjonalny sterownik PawnIO. Samo wykrywanie nie pobiera plików.
//! Oficjalna wersja z https://github.com/namazso/PawnIO.Setup/releases/tag/2.2.0
//! Podpis Authenticode wydania zweryfikowano dla namazso (CN=namazso.eu).

use std::fs::File;
use std::io::Seek;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::Mutex;

use windows::Win32::Foundation::{
    ERROR_CANCELLED, ERROR_SUCCESS_REBOOT_REQUIRED, HANDLE, HWND, INVALID_HANDLE_VALUE,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CHOICE_FILE, WTD_DISABLE_MD2_MD4, WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT,
    WTD_REVOKE_WHOLECHAIN, WTD_STATEACTION_IGNORE, WTD_UI_NONE, WinVerifyTrust,
};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

use super::package;

const URL: &str =
    "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe";
const SIZE: u64 = 3_410_960;
const SHA256: &str = "1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032";
pub const CANCELLED: &str = "UAC cancelled";

/// Sprawdza rejestrację sterownika jądra, bez otwierania urządzenia.
/// https://github.com/namazso/PawnIO/blob/master/PawnIO/PawnIO.inf.in
pub fn installed() -> bool {
    let mut kind = 0u32;
    let mut bytes = size_of::<u32>() as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SYSTEM\CurrentControlSet\Services\PawnIO"),
            w!("Type"),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut kind).cast()),
            Some(&mut bytes),
        )
    };
    result.is_ok() && bytes == size_of::<u32>() as u32 && kind == 1
}

/// Wywoływać na wątku roboczym dopiero po osobnej zgodzie na pobranie
/// i instalację. Nie aktualizuje ani nie usuwa zastanej wersji.
pub fn install_after_consent() -> Result<(), String> {
    static INSTALLING: Mutex<()> = Mutex::new(());
    let _guard = INSTALLING
        .try_lock()
        .map_err(|_| "PawnIO setup already running")?;
    if installed() {
        return Ok(());
    }

    let folder = tempfile::Builder::new()
        .prefix("NGineHub-PawnIO-")
        .tempdir()
        .map_err(|e| format!("PawnIO temp directory: {e}"))?;
    let path = folder.path().join("PawnIO_setup.exe");
    package::download(URL, &path, SIZE).map_err(|e| format!("PawnIO download: {e}"))?;

    let file = verify_release(&path)?;
    if installed() {
        return Ok(());
    }

    let process = launch(&path)?;
    drop(file);
    let exit_code = wait(&process)?;
    check_result(exit_code, installed())
}

/// SHA-256 przypina konkretny podpisany plik. WinVerifyTrust niezależnie
/// sprawdza jego podpis, łańcuch zaufania i odwołanie certyfikatów.
fn verify_release(path: &Path) -> Result<File, String> {
    let mut file = package::verify(path, SIZE, SHA256).map_err(|e| format!("PawnIO: {e}"))?;
    file.rewind().map_err(|e| format!("PawnIO: {e}"))?;
    verify_signature(path, &file)?;
    Ok(file)
}

fn verify_signature(path: &Path, file: &File) -> Result<(), String> {
    let path = HSTRING::from(path);
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        hFile: HANDLE(file.as_raw_handle()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_WHOLECHAIN,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_IGNORE,
        dwProvFlags: WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT | WTD_DISABLE_MD2_MD4,
        ..Default::default()
    };
    let mut policy = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let status = unsafe {
        WinVerifyTrust(
            HWND(INVALID_HANDLE_VALUE.0),
            &mut policy,
            std::ptr::from_mut(&mut data).cast(),
        )
    };
    // WinVerifyTrust zwraca LONG, wyłącznie zero oznacza sukces.
    if status != 0 {
        return Err(format!("PawnIO Authenticode: 0x{status:08X}"));
    }
    Ok(())
}

fn launch(path: &Path) -> Result<OwnedHandle, String> {
    let directory = HSTRING::from(path.parent().ok_or("PawnIO setup directory")?);
    let executable = HSTRING::from(path);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(executable.as_ptr()),
        lpDirectory: PCWSTR(directory.as_ptr()),
        lpParameters: w!("-install -silent"),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // Zwykła zgoda Windows na podniesienie uprawnień samego instalatora.
    let result = unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
            .ok()
            .map_err(|e| format!("PawnIO COM: {e}"))?;
        let result = ShellExecuteExW(&mut info);
        CoUninitialize();
        result
    };
    if let Err(error) = result {
        if error.code() == ERROR_CANCELLED.to_hresult() {
            return Err(CANCELLED.into());
        }
        return Err(format!("PawnIO setup: {error}"));
    }
    if info.hProcess.is_invalid() {
        return Err("PawnIO setup did not return a process".into());
    }
    // SEE_MASK_NOCLOSEPROCESS przekazuje nam własność uchwytu.
    Ok(unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) })
}

fn wait(process: &OwnedHandle) -> Result<u32, String> {
    let handle = HANDLE(process.as_raw_handle());
    // Nie przerywamy instalacji sterownika w połowie, nawet po upływie limitu.
    match unsafe { WaitForSingleObject(handle, 300_000) } {
        WAIT_OBJECT_0 => {}
        WAIT_TIMEOUT => return Err("PawnIO setup still running after 5 minutes".into()),
        _ => return Err(format!("PawnIO setup: {}", std::io::Error::last_os_error())),
    }
    let mut code = 0;
    unsafe { GetExitCodeProcess(handle, &mut code) }.map_err(|e| format!("PawnIO: {e}"))?;
    Ok(code)
}

fn check_result(code: u32, registered: bool) -> Result<(), String> {
    match code {
        0 if registered => Ok(()),
        0 => Err("PawnIO driver registration not found".into()),
        n if n == ERROR_CANCELLED.0 => Err(CANCELLED.into()),
        n if n == ERROR_SUCCESS_REBOOT_REQUIRED.0 => Err("PawnIO requires a restart".into()),
        _ => Err(format!("PawnIO setup exit code: 0x{code:08X}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_requires_success_and_registration() {
        assert_eq!(check_result(0, true), Ok(()));
        assert!(check_result(0, false).is_err());
        assert!(check_result(1, true).is_err());
        assert_eq!(check_result(1223, false).unwrap_err(), CANCELLED);
    }

    #[test]
    fn unsigned_file_is_rejected_without_launching_anything() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("unsigned.exe");
        std::fs::write(&path, b"not an executable").unwrap();
        let file = File::open(&path).unwrap();
        assert!(verify_signature(&path, &file).is_err());
    }

    #[test]
    #[ignore = "Wymaga lokalnej kopii wydania wskazanej przez NGINE_PAWNIO_SETUP"]
    fn verify_local_release_without_installation() {
        let path = std::env::var_os("NGINE_PAWNIO_SETUP").unwrap();
        verify_release(Path::new(&path)).unwrap();
    }
}
