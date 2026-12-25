//! Ustawienia zapisywane w urządzeniach. Uchwyty HID należą do silnika, więc
//! wspólny panel rozmawia z urządzeniem za jego pośrednictwem.

use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use ngine_core::adapters::HardwareSnapshot;
use ngine_core::device::{Connection, Error, Setting, Settings};
use ngine_ui::device_panel::Device;
use steelngine_core::nova;
use steelngine_core::settings::{self, Action, Adjustable, Reading, Request, Values};
use steelngine_core::{Command, Update};

/// Zapis profilu w starszej klawiaturze trwa kilka sekund.
const PATIENCE: Duration = Duration::from_secs(20);

/// Podłączony sprzęt SteelSeries. Niczego nie otwiera ani nie uruchamia.
pub fn connected() -> Vec<Device> {
    let scan = HardwareSnapshot::default();
    let found = scan.usb().iter().filter_map(|usb| {
        let device = crate::identify(usb.vid, usb.pid, usb.id.clone())?;
        Some(Device {
            kind: device.kind,
            name: device.name,
            instance: usb.id.clone(),
            connection: connection(usb.pid, usb.id.clone()),
        })
    });
    found.collect()
}

fn connection(pid: u16, instance: String) -> Option<Arc<dyn Connection>> {
    let (_, model) = settings::find(pid)?;
    Some(Arc::new(EngineConnection { model, instance }))
}

struct EngineConnection {
    model: &'static dyn Adjustable,
    instance: String,
}

impl EngineConnection {
    fn perform(&self, action: Action) -> Result<Settings, Error> {
        let request = Request {
            instance: self.instance.clone(),
            action,
        };
        Ok(self.model.describe(&ask_engine(request)?))
    }
}

impl Connection for EngineConnection {
    fn read(&self) -> Result<Settings, Error> {
        self.perform(Action::Read)
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let changed = after.changed_from(before);
        if changed.is_empty() {
            return Ok(after.clone());
        }
        self.perform(Action::Write {
            wanted: Values::of(after),
            changed,
        })
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        self.model.reshape(changed, draft)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.perform(Action::SelectProfile(number))
    }
}

/// Osobne, krótkie połączenie: odpowiedź trafia tylko do tego, kto pytał.
fn ask_engine(request: Request) -> Result<Reading, Error> {
    let connect = steelngine_core::ipc::connect;
    if !ngine_ui::link::ensure_engine(connect, "steelngine-engine.exe") {
        return Err(Error::Unavailable);
    }
    let (mut tx, mut rx) = connect().map_err(|_| Error::Unavailable)?;
    tx.send(&Command::Device(request))
        .map_err(|_| Error::Unavailable)?;
    let until = Instant::now() + PATIENCE;
    let (done, answer) = mpsc::channel();
    // Odczyt z potoku nie ma limitu czasu, więc czeka na niego osobny wątek.
    thread::spawn(move || {
        while let Ok(Some(update)) = rx.recv::<Update>() {
            if let Update::Device(result) = update {
                let _ = done.send(result);
                break;
            }
            if Instant::now() > until {
                break;
            }
        }
    });
    let answer = answer.recv_timeout(PATIENCE);
    let _ = tx.finish();
    answer.unwrap_or(Err(Error::Unavailable))
}

/// Zapisuje kształt korektora w stacji Nova Pro. `instance` wskazuje
/// egzemplarz otwarty w hubie.
pub fn store_equaliser(gains: [f32; 10], instance: Option<&str>) -> Result<(), Error> {
    let scan = HardwareSnapshot::default();
    let is_wanted = |id: &str| instance.is_none_or(|wanted| wanted == id);
    let station = scan
        .usb()
        .iter()
        .find(|usb| usb.vid == 0x1038 && nova::find(usb.pid).is_some() && is_wanted(&usb.id));
    let station = station.ok_or(Error::Unavailable)?;
    let connection = connection(station.pid, station.id.clone()).ok_or(Error::Unavailable)?;
    let before = connection.read()?;
    connection.write(&before, &nova::with_equaliser(before.clone(), gains))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_without_changes_does_not_reach_the_engine() {
        let (_, model) = settings::find(nova::WIRELESS).unwrap();
        let connection = EngineConnection {
            model,
            instance: "test".into(),
        };
        let settings = model.describe(&Reading::default());
        assert_eq!(connection.write(&settings, &settings), Ok(settings.clone()));
    }

    #[test]
    fn every_recognised_model_has_a_connection() {
        let known = |pid: &u16| crate::identify(0x1038, *pid, String::new()).is_some();
        let models: Vec<_> = (0..=u16::MAX).filter(known).collect();
        assert!(models.len() > 150);
        for pid in models {
            assert!(connection(pid, "test".into()).is_some(), "{pid:04x}");
        }
    }
}
