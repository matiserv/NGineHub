//! Blokada uzgodniona z programami monitorującymi urządzenia Corsair.
//! Chroni jedną rozmowę z HID. Nie rezerwuje sprzętu na czas animacji.

use ngine_core::device::Error;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{
            CreateMutexExW, MUTEX_MODIFY_STATE, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE,
            WaitForSingleObject,
        },
    },
    core::{PCWSTR, w},
};

struct Guard(HANDLE);

impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: obiekt powstaje po udanym oczekiwaniu. HANDLE jest !Send,
        // więc mutex oddaje ten sam wątek, który go dostał.
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

pub(crate) fn guard() -> Result<impl Drop, Error> {
    guard_for(400)?.ok_or(Error::Unavailable)
}
pub(crate) fn guard_for(ms: u32) -> Result<Option<impl Drop>, Error> {
    // Testy rywalizują tak samo, ale nie z programami na tym komputerze.
    let name: PCWSTR = if cfg!(test) {
        w!("Local\\NGineHubCorsairTestMutex")
    } else {
        w!("Global\\CorsairLinkReadWriteGuardMutex")
    };
    let access = MUTEX_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE;
    // SAFETY: nazwa jest statyczna. Uchwyt trafia do Guard lub jest zamykany
    // od razu. Porzucony mutex system przydziela czekającemu wątkowi.
    unsafe {
        let handle = CreateMutexExW(None, name, 0, access.0).map_err(|_| Error::Unavailable)?;
        match WaitForSingleObject(handle, ms) {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Some(Guard(handle))),
            WAIT_TIMEOUT => {
                let _ = CloseHandle(handle);
                Ok(None)
            }
            _ => {
                let _ = CloseHandle(handle);
                Err(Error::Unavailable)
            }
        }
    }
}
