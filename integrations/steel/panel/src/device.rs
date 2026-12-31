//! Ustawienia zapisywane w urządzeniach. Uchwyty HID należą do silnika, więc
//! wspólny panel rozmawia z urządzeniem za jego pośrednictwem.

use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use ngine_core::adapters::HardwareSnapshot;
use ngine_core::device::{Connection, Error, Setting, Settings};
use ngine_core::t;
use ngine_ui::device_panel::{Device, Lights};
use steelngine_core::settings::{self, Action, Adjustable, Reading, Request, Values};
use steelngine_core::{Command, Update, catalog, lamps, mice, nova};

/// Zapis profilu w starszej klawiaturze trwa kilka sekund.
const PATIENCE: Duration = Duration::from_secs(20);

/// Podłączony sprzęt SteelSeries. Niczego nie otwiera ani nie uruchamia.
pub fn connected() -> Vec<Device> {
    let scan = HardwareSnapshot::default();
    let found = scan.usb().iter().filter_map(|usb| {
        let device = crate::identify(usb.vid, usb.pid, usb.id.clone())?;
        Some(Device {
            lights: lights(usb.pid),
            note: note(usb.pid),
            kind: device.kind,
            name: device.name,
            instance: usb.id.clone(),
            connection: connection(usb.pid, usb.id.clone()),
        })
    });
    found.collect()
}

fn lights(pid: u16) -> Option<Lights> {
    let headset = headset_lights(pid);
    let shape = match headset {
        Some(model) => model.shape(),
        None => catalog::lights(pid)?.1,
    };
    Some(Lights {
        shape,
        single_colour: mice::find(pid).is_some_and(|profile| profile.is_single_colour()),
        still: headset.is_some(),
    })
}

fn headset_lights(pid: u16) -> Option<&'static lamps::Model> {
    lamps::find(pid).filter(|model| model.is_headset())
}

/// Uczciwa uwaga przy modelu, którego nie mieliśmy w ręku.
fn note(pid: u16) -> String {
    let has_mouse_lights = mice::find(pid).is_some_and(|profile| !profile.zones.is_empty());
    let is_verified = catalog::is_verified(pid);
    let notes = [
        (!is_verified).then(|| t!("steel.mix.unverified")),
        (is_verified && has_mouse_lights).then(|| t!("steel.mouse.reset")),
        headset_lights(pid).map(|_| t!("steel.headset.static_only")),
    ];
    notes.into_iter().flatten().collect::<Vec<_>>().join(" ")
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
        let reading = ask_engine(request)?;
        let mut settings = self.model.describe(&reading);
        settings::mark_stored(&mut settings, &reading.stored);
        Ok(settings)
    }
}

impl Connection for EngineConnection {
    fn read(&self) -> Result<Settings, Error> {
        self.perform(Action::Read)
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let changed = settings::to_write(before, after);
        if changed.is_empty() {
            return Ok(after.clone());
        }
        if let (Some(_), Some(profile), ngine_core::device::Identity::Own(source)) =
            (self.model.apex_pid(), before.profiles, &before.identity)
        {
            return self.perform(Action::ApexLive {
                bank: profile.active,
                source: source.clone(),
                wanted: Values::of(after),
                changed,
            });
        }
        self.perform(Action::Write {
            wanted: Values::of(after),
            changed,
            shown_profile: before.profiles.map(|profiles| profiles.active),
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
    exchange(
        Command::Device(request),
        PATIENCE,
        &|| true,
        |update| match update {
            Update::Device(result) => Some(result),
            _ => None,
        },
    )
}

pub(super) fn set_idle(before: u16, minutes: u16, active: &dyn Fn() -> bool) -> Result<(), Error> {
    exchange(
        Command::LightsSleep { before, minutes },
        Duration::from_secs(3),
        active,
        |update| match update {
            Update::LightsSleep(result) => Some(result),
            _ => None,
        },
    )
}

fn exchange<T: Send + 'static>(
    command: Command,
    timeout: Duration,
    active: &dyn Fn() -> bool,
    select: fn(Update) -> Option<Result<T, Error>>,
) -> Result<T, Error> {
    let connect = steelngine_core::ipc::connect;
    if !ngine_ui::link::ensure_engine(connect, "steelngine-engine.exe") {
        return Err(Error::Unavailable);
    }
    let (mut tx, mut rx) = connect().map_err(|_| Error::Unavailable)?;
    if !active() {
        return Err(Error::Unavailable);
    }
    tx.send(&command).map_err(|_| Error::Unavailable)?;
    let until = Instant::now() + timeout;
    let (done, answer) = mpsc::channel();
    // Odczyt z potoku nie ma limitu czasu, więc czeka na niego osobny wątek.
    thread::spawn(move || {
        while let Ok(Some(update)) = rx.recv::<Update>() {
            if let Some(result) = select(update) {
                let _ = done.send(result);
                break;
            }
            if Instant::now() > until {
                break;
            }
        }
    });
    let answer = answer.recv_timeout(timeout);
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
    fn lights_are_offered_for_every_model_the_engine_can_stream_to() {
        use ngine_core::lights::Shape;
        let shape = |pid| lights(pid).map(|lights| lights.shape);
        assert_eq!(shape(0x1618), Some(Shape::Keys { full: false }));
        for (pid, count) in [(mice::RIVAL_5, 10), (0x150a, 2), (0x161a, 10)] {
            assert_eq!(shape(pid).unwrap().spots().len(), count);
        }
        // Kolory słuchawek mogą trafiać do pamięci trwałej.
        for (pid, still) in [(0x1250, true), (0x12ec, true), (0x150a, false)] {
            assert_eq!(lights(pid).unwrap().still, still);
        }
        assert_eq!(shape(0x1250).unwrap().spots().len(), 2);
        assert!(note(0x1250).ends_with(t!("steel.headset.static_only")));
        assert_eq!(shape(nova::WIRELESS), None);
        assert_eq!(note(0x1618), "");
        assert!(!note(mice::RIVAL_5).is_empty() && !note(0x150a).is_empty());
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
