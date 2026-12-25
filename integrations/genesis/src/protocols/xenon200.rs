//! Podświetlenie Xenona 200 (258A:1007). Ten sam numer USB mają myszy innych
//! marek, a odróżnia je długość raportów z ustawieniami.

use ngine_core::{
    config::Rgb,
    device::{Error, Origin, Setting, Settings, Storage},
    protocols::{
        effects::{Effect, Effects, Look, Paint, is_changed},
        reports::{Place, Port},
    },
    t,
};

use super::Family;

const SETTINGS: u8 = 0x04;
const SETTINGS_SIZE: usize = 154;
/// Odesłanie tego raportu bez zmian zatwierdza ustawienia.
const COMMIT: u8 = 0x08;
const COMMIT_SIZE: usize = 9;
/// Raport tej długości mają pokrewne myszy. Prosimy o najdłuższy, żeby poznać
/// prawdziwy rozmiar.
const LONGEST_REPORT: usize = 520;

/// Położenie pól razem z numerem raportu.
mod field {
    pub const EFFECT: usize = 0x5d;
    /// Jasność albo tempo, zależnie od efektu.
    pub const LEVEL: usize = 0x60;
    pub const COLOUR: usize = 0x61;
}

const OFF: u8 = 0x11;
const BREATHING: u8 = 0x12;
const SPECTRUM: u8 = 0x14;
const STATIC: u8 = 0x18;

static EFFECTS: Effects = Effects {
    list: &[
        Effect::off(OFF, || t!("device.light.off")),
        Effect::still(STATIC, || t!("device.light.static")).painted(Paint::Chosen(1)),
        Effect {
            brightness: false,
            paint: Paint::Chosen(1),
            ..Effect::moving(BREATHING, || t!("device.light.breathing"))
        },
        Effect {
            brightness: false,
            ..Effect::moving(SPECTRUM, || t!("device.light.spectrum"))
        },
    ],
    brightness: 1..=3,
    speed: 1..=3,
};

/// Bajty kolejnych stopni jasności albo tempa.
fn levels(effect: u8) -> [u8; 3] {
    match effect {
        STATIC => [0x11, 0x51, 0xa1],
        BREATHING => [0x51, 0x31, 0x11],
        SPECTRUM => [0xc1, 0x81, 0x41],
        _ => [0; 3],
    }
}

pub struct Xenon200;

fn read_report(port: &mut dyn Port, id: u8, size: usize) -> Result<Vec<u8>, Error> {
    let report = port.feature(id, LONGEST_REPORT)?;
    if report.len() == size {
        Ok(report)
    } else {
        Err(Error::OtherModel)
    }
}

fn look(report: &[u8]) -> Look {
    let effect = report[field::EFFECT];
    let mut look = EFFECTS.usual(effect);
    let byte = report[field::LEVEL];
    let level = (1..).zip(levels(effect)).find(|(_, known)| *known == byte);
    if let Some((level, _)) = level {
        look.brightness = level;
        look.speed = level;
    }
    if let &[red, green, blue] = &report[field::COLOUR..field::COLOUR + 3] {
        look.colours[0] = Rgb(red, green, blue);
    }
    look
}

/// Nieznany efekt nie ma opisanych pól, więc go nie zapisujemy.
fn set_look(report: &mut [u8], look: &Look) -> Result<(), Error> {
    let effect = EFFECTS.find(look.effect).ok_or(Error::UnexpectedReply)?;
    let level = if effect.brightness {
        look.brightness
    } else {
        look.speed
    };
    // OpenRGB zeruje kolor w efektach, które go nie używają.
    let Rgb(red, green, blue) = match effect.paint {
        Paint::Chosen(_) => look.colours[0],
        _ => Rgb(0, 0, 0),
    };
    report[field::EFFECT] = look.effect;
    report[field::LEVEL] = levels(look.effect)[level as usize - 1];
    report[field::COLOUR..field::COLOUR + 3].copy_from_slice(&[red, green, blue]);
    Ok(())
}

impl Family for Xenon200 {
    const PLACE: Place = Place {
        interface: None,
        usages: &[(0xff00, Some(0x01))],
    };

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        read_report(port, COMMIT, COMMIT_SIZE)?;
        let report = read_report(port, SETTINGS, SETTINGS_SIZE)?;
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.notice = Some(t!("genesis.notice.unproven"));
        Ok(EFFECTS.describe(settings, &look(&report)))
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        if !is_changed(&after.changed_from(before)) {
            return Ok(());
        }
        read_report(port, COMMIT, COMMIT_SIZE)?;
        let mut report = read_report(port, SETTINGS, SETTINGS_SIZE)?;
        set_look(&mut report, &EFFECTS.look(after))?;
        port.send_feature(&report)?;
        let commit = read_report(port, COMMIT, COMMIT_SIZE)?;
        port.send_feature(&commit)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        EFFECTS.reshape(changed, draft)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::save, *};
    use ngine_core::device::Value;
    use std::time::Duration;

    struct FakeMouse {
        settings: Vec<u8>,
        commit: Vec<u8>,
        sent: Vec<u8>,
    }

    impl FakeMouse {
        fn new(size: usize) -> Self {
            let mut settings: Vec<u8> = (0..size).map(|index| index as u8).collect();
            settings[0] = SETTINGS;
            if size == SETTINGS_SIZE {
                settings[field::EFFECT] = STATIC;
                settings[field::LEVEL] = 0x51;
            }
            Self {
                settings,
                commit: vec![COMMIT, 1, 2, 3, 4, 5, 6, 7, 8],
                sent: Vec::new(),
            }
        }
    }

    impl Port for FakeMouse {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            self.sent.push(report[0]);
            match report[0] {
                SETTINGS => self.settings = report.to_vec(),
                COMMIT => assert_eq!(report, self.commit),
                _ => panic!("nieznany raport"),
            }
            Ok(())
        }

        fn feature(&mut self, id: u8, _: usize) -> Result<Vec<u8>, Error> {
            Ok(match id {
                SETTINGS => self.settings.clone(),
                _ => self.commit.clone(),
            })
        }

        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn lighting_is_written_whole_and_committed() {
        let mut mouse = FakeMouse::new(SETTINGS_SIZE);
        let old = mouse.settings.clone();
        let settings = Xenon200.read(&mut mouse).unwrap();
        assert_eq!(settings.number(Setting::Brightness), Some(2));
        let changes = [
            (Setting::Effect, Value::Number(BREATHING.into())),
            (Setting::Speed, Value::Number(3)),
            (Setting::Colour(1), Value::Colour(Rgb(9, 8, 7))),
        ];
        save(&Xenon200, &mut mouse, &changes).unwrap();
        assert_eq!(mouse.sent, [SETTINGS, COMMIT]);
        assert_eq!(mouse.settings[field::EFFECT], BREATHING);
        assert_eq!(mouse.settings[0x60..0x64], [0x11, 9, 8, 7]);
        let written = [0x5d, 0x60, 0x61, 0x62, 0x63];
        for at in (0..SETTINGS_SIZE).filter(|at| !written.contains(at)) {
            assert_eq!(mouse.settings[at], old[at]);
        }
    }

    #[test]
    fn other_mice_with_the_same_usb_number_receive_nothing() {
        // ZET Fury Pro oraz myszy z protokołem Xenona 770.
        for size in [59, 520] {
            let mut stranger = FakeMouse::new(size);
            assert_eq!(Xenon200.read(&mut stranger).unwrap_err(), Error::OtherModel);
            assert!(stranger.sent.is_empty());
        }
    }

    #[test]
    fn nothing_is_sent_without_a_change() {
        let mut mouse = FakeMouse::new(SETTINGS_SIZE);
        save(&Xenon200, &mut mouse, &[]).unwrap();
        assert!(mouse.sent.is_empty());
    }
}
