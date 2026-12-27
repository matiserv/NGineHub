//! Ustawienia klawiatur Apex bez czujników Halla: jasność, przygaszanie,
//! odświeżanie i profile. Polecenia według projektu steelmc (licencja MIT).

use std::sync::Arc;
use std::time::Duration;

use ngine_core::device::{Choice, Error, Origin, Profiles, Setting, Settings, SnapPair, Storage};
use ngine_core::t;

use crate::controls::{self, Control, RATES, Shape, choice, percent, range, switch};
use crate::family::{COMMON, Family};
use crate::packet::Packet;
use crate::settings::{self, Adjustable, Port, Reading, Values, Wire};

const fn port(interface: i32) -> Port {
    Port {
        interface,
        page: 0xffc0,
    }
}

// --- Profile w pamięci klawiatury --------------------------------------------

pub const PROFILES: u8 = 5;
const PATIENCE: Duration = Duration::from_millis(200);
/// Zapis profilu potrafi zająć klawiaturze kilka sekund.
const SAVE_CHECKS: usize = 32;

fn packet(bytes: &[u8]) -> Packet {
    Packet::write(0, bytes).padded(64)
}

/// `None`, gdy odpowiedzi brak albo wskazuje profil, którego nie ma.
pub fn active_profile(wire: &mut dyn Wire) -> Result<Option<u8>, Error> {
    let reply = settings::ask(wire, &packet(&[0xe2]), PATIENCE, |raw| !raw.is_empty())?;
    Ok(reply
        .map(|raw| raw[0])
        .filter(|number| (1..=PROFILES).contains(number)))
}

pub fn profiles(reading: &Reading) -> Option<Profiles> {
    let active = reading.profile?;
    Some(Profiles {
        active,
        count: PROFILES,
    })
}

/// Zapisuje bieżące ustawienia w profilu i czeka, aż klawiatura znów odpowie.
pub fn save_profile(wire: &mut dyn Wire, number: u8) -> Result<(), Error> {
    // Klawiatura nie sprawdza numeru, więc robimy to za nią.
    if !(1..=PROFILES).contains(&number) {
        return Err(Error::UnexpectedReply);
    }
    if active_profile(wire)? != Some(number) {
        return Err(Error::NotConfirmed);
    }
    wire.send(&packet(&[0x09, number]))?;
    for _ in 0..SAVE_CHECKS {
        wire.pause(Duration::from_millis(250));
        if let Ok(Some(current)) = active_profile(wire) {
            return if current == number {
                Ok(())
            } else {
                Err(Error::NotConfirmed)
            };
        }
    }
    Err(Error::NotConfirmed)
}

pub fn select_profile(wire: &mut dyn Wire, number: u8) -> Result<(), Error> {
    if !(1..=PROFILES).contains(&number) {
        return Err(Error::Unavailable);
    }
    wire.send(&packet(&[0x89, number]))?;
    wire.pause(Duration::from_millis(100));
    match active_profile(wire)? {
        Some(active) if active == number => Ok(()),
        _ => Err(Error::NotConfirmed),
    }
}

// --- Apex 5 i Apex 7 ---------------------------------------------------------

/// Klawiatura z pięcioma profilami, która nie umie podać swoich ustawień.
pub struct WithProfiles {
    controls: &'static [Control],
}

fn idle_times() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("device.off")),
        (5, "5 s"),
        (10, "10 s"),
        (30, "30 s"),
        (60, "1 min"),
        (300, "5 min"),
        (600, "10 min"),
        (900, "15 min"),
        (1800, "30 min"),
        (2700, "45 min"),
        (3600, "1 h"),
        (7200, "2 h"),
        (10_800, "3 h"),
        (18_000, "5 h"),
    ])
}

const IDLE: Control =
    choice(Setting::LightingTimeout, &[0x6d, 0, 0, 0], idle_times).shaped(Shape::Milliseconds);
const IDLE_BRIGHTNESS: Control = percent(Setting::IdleBrightness, &[0x42]).shaped(Shape::WholeByte);

/// Jeden włącznik dla par ustawionych w klawiaturze. Fabrycznie to A i D.
const fn rapid_tap(command: &'static [u8]) -> Control {
    switch(Setting::SnapTap(SnapPair::LeftRight), command)
}

pub static APEX_5: WithProfiles = WithProfiles {
    controls: &[IDLE, IDLE_BRIGHTNESS],
};

pub static APEX_7: WithProfiles = WithProfiles {
    controls: &[IDLE, IDLE_BRIGHTNESS, rapid_tap(&[0x1a])],
};

impl Adjustable for WithProfiles {
    fn describe(&self, reading: &Reading) -> Settings {
        let mut settings = Settings::new(Storage::Device, Origin::Assumed);
        settings.profiles = profiles(reading);
        controls::describe(self.controls, &reading.values, settings)
    }

    fn read(&self, wire: &mut dyn Wire) -> Result<Reading, Error> {
        Ok(Reading {
            profile: active_profile(wire)?,
            ..Default::default()
        })
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        wanted: &Values,
        changed: &[Setting],
    ) -> Result<(), Error> {
        for bytes in controls::changes(self.controls, wanted, changed) {
            wire.send(&packet(&bytes))?;
        }
        Ok(())
    }

    fn has_profiles(&self) -> bool {
        true
    }

    fn active_profile(&self, wire: &mut dyn Wire) -> Result<Option<u8>, Error> {
        active_profile(wire)
    }

    fn select_profile(&self, wire: &mut dyn Wire, number: u8) -> Result<(), Error> {
        select_profile(wire, number)
    }
}

// --- Pozostałe ----------------------------------------------------------------

fn rates() -> Arc<[Choice]> {
    Choice::list(&RATES[..4])
}

const RATE_CODES: Shape = Shape::Codes(&[(1000, &[1]), (500, &[2]), (250, &[3]), (125, &[4])]);

/// Odświeżanie zapisane kolejnym numerem od 1000 Hz w dół.
pub const fn rate(command: &'static [u8]) -> Control {
    choice(Setting::PollingRate, command, rates)
        .starting_at(1000)
        .shaped(RATE_CODES)
}

const fn brightness(command: &'static [u8]) -> Control {
    percent(Setting::Brightness, command)
}

const OLD: Family = Family {
    length: 32,
    port: port(0),
    save: Some(&[0x09, 0]),
    ..COMMON
};

pub static APEX_3: Family = Family {
    port: port(3),
    controls: &[brightness(&[0x0a, 0]), rate(&[0x04, 0])],
    ..OLD
};

pub static APEX_150: Family = Family {
    port: port(3),
    controls: &[brightness(&[0x05, 0]), rate(&[0x04, 0])],
    ..OLD
};

pub static APEX_3_TKL: Family = Family {
    port: port(1),
    controls: &[range(Setting::Brightness, &[0x23], 0, 16)],
    save: None,
    ..COMMON
};

pub static APEX_9: Family = Family {
    port: port(1),
    controls: &[rapid_tap(&[0x38, 0x66])],
    save: None,
    ..COMMON
};

pub static APEX_M800: Family = Family {
    controls: &[
        choice(Setting::LightingTimeout, &[0x0e, 0, 0, 0], idle_times).shaped(Shape::Milliseconds),
    ],
    ..OLD
};

/// Apex M400, M500 i 100.
pub static ONE_COLOUR: Family = Family {
    controls: &[brightness(&[0x05, 0]).starting_at(66), rate(&[0x04, 0])],
    ..OLD
};

/// Pierwsze Apex mają pięć stref, a jasność każdej ustawia się osobno.
pub static FIVE_ZONES: Family = Family {
    controls: &[
        range(Setting::Brightness, &[0x05, 1], 1, 8).repeated(&[
            &[0x05, 2],
            &[0x05, 3],
            &[0x05, 4],
            &[0x05, 5],
        ]),
        rate(&[0x04, 0]),
    ],
    ..OLD
};

pub static APEX_RAW: Family = Family {
    controls: &[
        range(Setting::Brightness, &[0x05, 1], 1, 8),
        rate(&[0x04, 0]),
    ],
    ..OLD
};

const M_BRIGHTNESS: Control = brightness(&[0, 0, 0, 3, 1, 2, 1, 0]).shaped(Shape::WholeByte);

pub static APEX_M750: Family = Family {
    feature: true,
    length: 512,
    port: port(2),
    controls: &[M_BRIGHTNESS, rate(&[0, 0, 0, 1, 0, 4])],
    save: None,
    ..COMMON
};

pub static APEX_M650: Family = Family {
    feature: true,
    length: 64,
    port: port(2),
    controls: &[M_BRIGHTNESS],
    save: None,
    ..COMMON
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::fake::Recorder;
    use crate::settings::{Action, perform};
    use ngine_core::device::Value;

    fn write(setting: Setting, value: u32) -> Action {
        Action::Write {
            wanted: vec![(setting, Value::Number(value))].into(),
            changed: vec![setting],
            shown_profile: Some(4),
        }
    }

    #[test]
    fn apex_7_saves_only_the_active_profile() {
        let mut wire = Recorder::answering(&[(&[0xe2], &[4, 0, 0])]);
        let reading = perform(&APEX_7, &mut wire, &write(Setting::LightingTimeout, 5)).unwrap();
        assert_eq!(reading.profile, Some(4));
        let sent = wire.commands();
        assert_eq!(sent[0][..8], [0x6d, 0, 0, 0, 136, 19, 0, 0]);
        assert_eq!(sent[1][..3], [9, 4, 0]);
        assert_eq!((sent.len(), sent[0].len()), (2, 64));
    }

    #[test]
    fn an_unknown_active_profile_blocks_the_save() {
        for reply in [[0u8, 0], [6, 0], [0xff, 0]] {
            let mut wire = Recorder::answering(&[(&[0xe2], &reply)]);
            let result = perform(&APEX_7, &mut wire, &write(Setting::IdleBrightness, 10));
            assert_eq!(result, Err(Error::UnexpectedReply));
            assert!(wire.commands().is_empty());
        }
    }

    #[test]
    fn a_missing_or_moving_profile_never_targets_another_bank() {
        struct Sequence {
            replies: std::collections::VecDeque<Option<u8>>,
            reply: Option<u8>,
            sent: Vec<[u8; 2]>,
        }
        impl Wire for Sequence {
            fn send(&mut self, packet: &Packet) -> Result<(), Error> {
                if packet.bytes[0] == 0xe2 {
                    self.reply = self.replies.pop_front().unwrap_or(None);
                } else {
                    self.sent.push([packet.bytes[0], packet.bytes[1]]);
                }
                Ok(())
            }
            fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
                Ok(self.reply.take().map(|number| vec![number]))
            }
            fn release(&self) -> u16 {
                0
            }
            fn pause(&mut self, _: Duration) {}
        }
        let save = Action::Write {
            wanted: vec![(Setting::IdleBrightness, Value::Number(10))].into(),
            changed: vec![Setting::IdleBrightness],
            shown_profile: Some(1),
        };
        for (answers, sent, error) in [
            ([None, Some(2), None, None], 0, Some(Error::UnexpectedReply)),
            ([Some(1), Some(2), None, None], 1, Some(Error::NotConfirmed)),
            (
                [Some(1), Some(1), Some(2), None],
                2,
                Some(Error::NotConfirmed),
            ),
            (
                [Some(1), Some(1), Some(1), Some(2)],
                2,
                Some(Error::NotConfirmed),
            ),
            ([Some(1); 4], 2, None),
        ] {
            let mut wire = Sequence {
                replies: answers.into(),
                reply: None,
                sent: Vec::new(),
            };
            assert_eq!(perform(&APEX_7, &mut wire, &save).err(), error);
            assert_eq!(wire.sent.len(), sent);
            assert!(!wire.sent.contains(&[9, 2]));
            assert_eq!(wire.sent.contains(&[9, 1]), sent == 2);
        }
    }

    #[test]
    fn a_profile_switched_on_the_keyboard_stops_the_save() {
        let save = |shown| Action::Write {
            wanted: vec![(Setting::IdleBrightness, Value::Number(10))].into(),
            changed: vec![Setting::IdleBrightness],
            shown_profile: Some(shown),
        };
        let mut wire = Recorder::answering(&[(&[0xe2], &[2, 0, 0])]);
        let result = perform(&APEX_7, &mut wire, &save(1));
        assert_eq!(result, Err(Error::ChangedMeanwhile));
        assert!(wire.commands().is_empty());
        assert!(perform(&APEX_7, &mut wire, &save(2)).is_ok());
        assert_eq!(wire.commands()[1][..2], [9, 2]);
    }

    #[test]
    fn choosing_a_profile_is_confirmed_by_the_keyboard() {
        let mut wire = Recorder::answering(&[(&[0xe2], &[2])]);
        assert!(perform(&APEX_5, &mut wire, &Action::SelectProfile(2)).is_ok());
        assert_eq!(wire.commands()[0][..2], [0x89, 2]);
        let result = perform(&APEX_5, &mut wire, &Action::SelectProfile(3));
        assert_eq!(result, Err(Error::NotConfirmed));
        let result = perform(&APEX_5, &mut wire, &Action::SelectProfile(6));
        assert_eq!(result, Err(Error::Unavailable));
    }

    #[test]
    fn old_keyboards_set_every_zone_and_save_once() {
        let mut wire = Recorder::default();
        perform(&FIVE_ZONES, &mut wire, &write(Setting::Brightness, 3)).unwrap();
        let starts: Vec<_> = wire.sent.iter().map(|p| p.bytes[..3].to_vec()).collect();
        let zone = |n| vec![5, n, 3];
        let expected = [zone(1), zone(2), zone(3), zone(4), zone(5), vec![9, 0, 0]];
        assert_eq!(starts, expected);
        assert!(wire.sent.iter().all(|p| p.raw().len() == 33));

        let mut wire = Recorder::default();
        perform(&APEX_3, &mut wire, &write(Setting::PollingRate, 250)).unwrap();
        assert_eq!(wire.sent[0].bytes[..3], [4, 0, 3]);
    }
}
