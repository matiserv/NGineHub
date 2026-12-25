//! Kierownica w trybie natywnym.

use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::os::windows::io::AsRawHandle;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use hidapi::{HidApi, HidDevice};
use lifengine_core::command::Command;
use lifengine_core::report::{LENGTH, Report};
use lifengine_core::{Mode, Model};
use windows::Win32::Devices::HumanInterfaceDevice::HidD_GetInputReport;
use windows::Win32::Foundation::HANDLE;
use windows_core::GUID;

use crate::{interface, ps4};

pub(crate) const HID: GUID = GUID::from_u128(0x4d1e55b2_f16f_11cf_88cb_001111000030);

/// Ścieżka i model kierownicy. Osie i przyciski ma jej pierwszy interfejs USB.
pub fn find() -> Option<(String, &'static Model)> {
    interface::paths(&HID).into_iter().find_map(|path| {
        let (model, mode) = Model::of(ps4::product(&path)?)?;
        let lower = path.to_lowercase();
        // Starsze kierownice mają tylko jeden interfejs, bez numeru w ścieżce.
        let first = !lower.contains("&mi_") || lower.contains("&mi_00#");
        (mode == Mode::Native && first).then_some((path, model))
    })
}

pub struct Wheel {
    pub model: &'static Model,
    device: HidDevice,
    /// Osobny uchwyt do pytań, których `hidapi` nie ma.
    file: File,
}

impl Wheel {
    /// Gry i G HUB mogą używać kierownicy obok.
    pub fn open() -> Result<Self> {
        let Some((path, model)) = find() else {
            if ps4::find().is_some() {
                bail!(ngine_core::t!("life.error.ps4_mode"));
            }
            bail!(ngine_core::t!("life.error.wheel_missing"));
        };
        // Znamy ścieżkę, a przeglądanie wszystkich urządzeń HID trwa.
        #[expect(deprecated)]
        let api = HidApi::new_without_enumerate()?;
        let device = api
            .open_path(&CString::new(path.as_str())?)
            .context(ngine_core::t!("life.error.wheel_open"))?;
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        Ok(Self {
            model,
            device,
            file,
        })
    }

    pub fn send(&self, command: Command) -> Result<()> {
        // Pierwszy bajt to numer raportu, którego G29 nie używa.
        let mut report = [0; 8];
        report[1..].copy_from_slice(&command);
        self.device
            .write(&report)
            .context(ngine_core::t!("life.error.wheel_command"))?;
        Ok(())
    }

    /// Następny raport albo `None`, gdy w tym czasie nic nie przyszło. Stojąca
    /// kierownica nic nie wysyła.
    pub fn read(&self, wait: Duration) -> Result<Option<Report>> {
        let mut bytes = [0; 64];
        let count = self
            .device
            .read_timeout(&mut bytes, wait.as_millis() as i32)?;
        Ok(Report::parse(&bytes[..count]).filter(|_| self.model.report))
    }

    /// Pyta kierownicę o bieżące położenie. Widzi też przyciski ukryte przed
    /// grami.
    pub fn ask(&self) -> Result<Report> {
        ensure!(self.model.report, ngine_core::t!("life.error.wheel_layout"));
        // Pierwszy bajt to numer raportu.
        let mut bytes = [0u8; LENGTH + 1];
        let asked = unsafe {
            HidD_GetInputReport(
                HANDLE(self.file.as_raw_handle()),
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
            )
        };
        if !asked {
            return Err(windows_core::Error::from_thread())
                .context(ngine_core::t!("life.error.wheel_timeout"));
        }
        Report::parse(&bytes[1..]).context(ngine_core::t!("life.error.wheel_short"))
    }
}
