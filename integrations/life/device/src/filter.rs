//! Filtr Logitech nad kierownicą, sterownik `logi_generic_hid_filter`. Potrafi
//! ukryć przycisk przed grami.
//!
//! Opis kanału pochodzi z obserwacji sterownika, nie z dokumentacji. Dlatego
//! używamy tylko dwóch prostych komend i zawsze z dokładną długością danych.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;

use anyhow::{Context, Result, bail};
use lifengine_core::{Mode, Model, VENDOR};
use windows::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED;
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows_core::GUID;

use crate::interface;

const INTERFACE: GUID = GUID::from_u128(0x67477969_5223_4e0b_b203_692652c6081a);

const SET_HIDDEN: u32 = 0xffdc_2000;
const IS_HIDDEN: u32 = 0xffdc_2004;
const DESCRIBE: u32 = 0xffdc_2010;
const DESCRIPTION: usize = 0x806;
/// Milisekundy.
const TIMEOUT: u32 = 1000;

/// Strona HID z przyciskami. Przyciski liczą się od jednego.
const BUTTONS: u16 = 0x09;

pub struct Filter {
    file: File,
    event: HANDLE,
}

// Uchwyt zdarzenia można przenosić między wątkami.
unsafe impl Send for Filter {}

impl Filter {
    /// Filtr kierownicy w trybie natywnym. Bez G HUB na dysku go nie ma.
    pub fn open() -> Result<Self> {
        for path in interface::paths(&INTERFACE) {
            let Ok(filter) = Self::open_path(&path) else {
                continue;
            };
            if matches!(
                filter.product().ok().and_then(Model::of),
                Some((_, Mode::Native))
            ) {
                return Ok(filter);
            }
        }
        bail!(ngine_core::t!("life.error.filter_missing"))
    }

    fn open_path(path: &str) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_OVERLAPPED.0)
            .open(path)?;
        let event = unsafe { CreateEventW(None, true, false, None)? };
        Ok(Self { file, event })
    }

    fn product(&self) -> Result<u16> {
        let mut description = vec![0; DESCRIPTION];
        self.control(DESCRIBE, &[], &mut description)?;
        let word = |at: usize| u16::from_le_bytes([description[at], description[at + 1]]);
        match (word(0), word(2)) {
            (VENDOR, product) => Ok(product),
            (vendor, _) => bail!("{}", ngine_core::t!("life.error.vendor")),
        }
    }

    /// Numer przycisku jak w `report::BUTTONS`.
    pub fn is_hidden(&self, button: u8) -> Result<bool> {
        // Tu numer jest przed stroną, a przy zapisie odwrotnie.
        let [a, b] = (u16::from(button) + 1).to_le_bytes();
        let [c, d] = BUTTONS.to_le_bytes();
        let mut answer = [0];
        self.control(IS_HIDDEN, &[a, b, c, d], &mut answer)?;
        Ok(answer[0] != 0)
    }

    /// Ukryty przycisk znika z gier i ze zwykłego odczytu, ale nie z
    /// `Wheel::ask`. Oznaczenie zostaje po zamknięciu programu.
    pub fn hide(&self, button: u8, hidden: bool) -> Result<()> {
        let [a, b] = BUTTONS.to_le_bytes();
        let [c, d] = (u16::from(button) + 1).to_le_bytes();
        self.control(SET_HIDDEN, &[a, b, c, d, hidden.into()], &mut [])
            .context(ngine_core::t!("life.error.filter_hide"))
    }

    fn control(&self, code: u32, input: &[u8], output: &mut [u8]) -> Result<()> {
        unsafe {
            ResetEvent(self.event)?;
            let mut overlapped = OVERLAPPED {
                hEvent: self.event,
                ..Default::default()
            };
            let started = DeviceIoControl(
                self.handle(),
                code,
                (!input.is_empty()).then_some(input.as_ptr().cast()),
                input.len() as u32,
                (!output.is_empty()).then_some(output.as_mut_ptr().cast()),
                output.len() as u32,
                None,
                Some(&raw mut overlapped),
            );
            match started {
                Err(error) if error.code() != ERROR_IO_PENDING.to_hresult() => {
                    return Err(error.into());
                }
                _ => {}
            }
            if WaitForSingleObject(self.event, TIMEOUT) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(self.handle(), Some(&overlapped));
            }
            // Przerwanej operacji też trzeba doczekać, bo do końca pisze do
            // naszej pamięci.
            let mut count = 0;
            GetOverlappedResult(self.handle(), &overlapped, &mut count, true)
                .context(ngine_core::t!("life.error.filter_timeout"))
        }
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.file.as_raw_handle())
    }
}

impl Drop for Filter {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.event) };
    }
}
