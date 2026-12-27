//! Kierownica w trybie natywnym.

use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use lifengine_core::command::Command;
use lifengine_core::report::{LENGTH, Report};
use lifengine_core::{Mode, Model};
use ngine_core::hid::{HidDevice, Requests, lent, usb_instance_for_hid};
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
        let ours = mode == Mode::Native && first && !lent::is_path_leaving(&path);
        ours.then_some((path, model))
    })
}

pub struct Wheel {
    pub model: &'static Model,
    device: HidDevice,
    requests: Requests,
    pub(crate) instance: String,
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
        let instance =
            usb_instance_for_hid(&path).context(ngine_core::t!("life.error.wheel_open"))?;
        let device = ngine_core::hid::open_instance_path(&path, &instance)
            .context(ngine_core::t!("life.error.wheel_open"))?;
        Ok(Self {
            model,
            device,
            requests: Requests::open_checked(&path, Some(&instance))?,
            instance,
        })
    }

    /// Czy trzeba oddać kierownicę, bo zaraz będzie ją nagrywać inny program.
    pub fn is_leaving(&self) -> bool {
        lent::is_leaving(&self.instance)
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
        self.requests
            .input(&mut bytes)
            .context(ngine_core::t!("life.error.wheel_timeout"))?;
        Report::parse(&bytes[1..]).context(ngine_core::t!("life.error.wheel_short"))
    }
}
