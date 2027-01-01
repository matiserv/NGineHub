//! Jedna klawiatura: profile i kolory na żywo.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard};

use ngine_core::{
    adapters::UsbInstance,
    config::Rgb,
    device::{Connection, Error, Origin, Profiles, Settings, Storage},
    lights::Output,
    live::Frame,
};

use crate::models::{COLUMNS, Lamp, ROWS};
use crate::port::HidPort;
use crate::protocol::{self, Command, Port};
use crate::wootility;

/// Klawiatury, którym program właśnie wysyła kolory. Windows oddaje odpowiedź
/// każdemu otwartemu uchwytowi, więc panel i animacja rozmawiają na zmianę.
fn turn() -> MutexGuard<'static, BTreeSet<String>> {
    static PAINTED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    PAINTED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub struct Keyboard(pub UsbInstance);

/// FW 1.x goes back to the profile's lights while changing banks.
static REPAINT: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

impl Keyboard {
    fn talk<T>(
        &self,
        action: impl FnOnce(&mut dyn Port, bool) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if blocked() {
            return Err(Error::Unavailable);
        }
        let painted = turn();
        let mut port = HidPort::open(&self.0)?;
        action(&mut port, painted.contains(&self.0.id))
    }

    pub fn live(&self, lamps: Vec<Lamp>) -> Result<Box<dyn Output>, Error> {
        if blocked() {
            return Err(Error::Unavailable);
        }
        let _turn = turn();
        let port = HidPort::open(&self.0)?;
        Ok(Box::new(Live {
            port,
            instance: self.0.id.clone(),
            lamps,
            is_engaged: false,
            is_blocked: blocked,
        }))
    }
}

pub(super) fn blocked() -> bool {
    wootility::is_running() || ngine_core::openrgb::external_active()
}

impl Connection for Keyboard {
    fn reshape_from(
        &self,
        stored: &Settings,
        changed: ngine_core::device::Setting,
        draft: Settings,
    ) -> Settings {
        crate::analog::reshape(stored, changed, draft)
    }

    fn can_preview_travel(&self) -> bool {
        self.0.vid == 0x31e3
    }

    fn preview_travel(&self, key: u16) -> Result<Box<dyn ngine_core::device::KeyTravel>, Error> {
        if blocked() {
            return Err(Error::Unavailable);
        }
        crate::analog::open(&self.0, key)
    }

    fn read(&self) -> Result<Settings, Error> {
        self.talk(|port, _| self.settings(port))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(|port, _| {
            crate::analog::write(port, self.0.pid, before, after)?;
            self.settings(port)?.confirm(before, after)
        })
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.talk(|port, is_live| {
            if is_live && matches!(port.wire(), protocol::Wire::Legacy { .. }) {
                REPAINT
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(self.0.id.clone());
                ngine_core::lights::watch::changed();
            }
            select(port, number, is_live)?;
            self.settings(port)
        })
    }
}

impl Keyboard {
    fn settings(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let current = read(port)?;
        let Some(slot) = current.profiles.map(|p| p.active - 1) else {
            return Ok(current);
        };
        Ok(match crate::analog::Profile::read(port, self.0.pid, slot) {
            Ok(profile) => profile.describe(current),
            Err(_) => current,
        })
    }
}

fn read(port: &mut dyn Port) -> Result<Settings, Error> {
    let mut settings = Settings::new(Storage::Device, Origin::Device);
    settings.profiles = protocol::profiles(port)?.map(|(active, count)| Profiles {
        active: active + 1,
        count,
    });
    if matches!(port.wire(), protocol::Wire::Legacy { .. }) {
        settings.storage = Storage::UntilReconnected;
        if let Ok(data) = protocol::ask(port, Command::V1Digital, 0)
            && let Some(byte) = data.first()
        {
            settings.details.push((
                ngine_core::t!("device.actuation_point").into(),
                format!("{} / 255", 255 - byte),
            ));
        }
    }
    Ok(settings)
}

fn select(port: &mut dyn Port, number: u8, is_live: bool) -> Result<(), Error> {
    let (_, count) = protocol::profiles(port)?.ok_or(Error::Unavailable)?;
    match number.checked_sub(1).filter(|profile| *profile < count) {
        Some(profile) => protocol::activate(port, profile, is_live),
        None => Err(Error::EmptyProfile),
    }
}

struct Live<P: Port> {
    port: P,
    instance: String,
    lamps: Vec<Lamp>,
    /// Ten uchwyt zapowiedział już klawiaturze swoje kolory.
    is_engaged: bool,
    /// Czy klawiaturą zajmuje się inny program.
    is_blocked: fn() -> bool,
}

impl<P: Port> Output for Live<P> {
    fn refresh_at(&self) -> Option<std::time::Instant> {
        self.refresh().then(std::time::Instant::now)
    }
    fn refresh(&self) -> bool {
        REPAINT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&self.instance)
    }

    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if (self.is_blocked)() {
            // Oddajemy światła, bo Wootility nie wie, że je zajęliśmy.
            let _ = self.release();
            return Err(Error::Unavailable);
        }
        let mut painted = turn();
        if !self.is_engaged {
            painted.insert(self.instance.clone());
            protocol::ask(&mut self.port, Command::Begin, 0)?;
            self.is_engaged = true;
        }
        let mut grid = [Rgb::default(); ROWS * COLUMNS];
        for (lamp, colour) in self.lamps.iter().zip(&frame.zones) {
            for cell in &lamp.cells {
                grid[*cell] = *colour;
            }
        }
        protocol::send_colours(&mut self.port, &grid)?;
        REPAINT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.instance);
        Ok(())
    }

    /// Klawiatura wraca do efektu z aktywnego profilu.
    fn release(&mut self) -> Result<(), Error> {
        let mut painted = turn();
        self.is_engaged = false;
        REPAINT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.instance);
        if painted.contains(&self.instance) {
            protocol::ask(&mut self.port, Command::ResetColours, 0)?;
            // Dopiero teraz, bo nieudane oddanie trzeba powtórzyć.
            painted.remove(&self.instance);
        }
        Ok(())
    }
}

impl<P: Port> Drop for Live<P> {
    fn drop(&mut self) {
        // Odłączonej klawiaturze nie ma czego oddawać.
        let _ = self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Plan;
    use crate::protocol::Wire;
    use crate::protocol::tests::{Fake, fake};

    const LARGE: Wire = Wire::Plain { small: false };

    fn live(keyboard: &Fake, instance: &str, is_blocked: fn() -> bool) -> Live<Fake> {
        Live {
            port: keyboard.clone(),
            instance: instance.into(),
            lamps: Plan::Sixty.lamps(),
            is_engaged: false,
            is_blocked,
        }
    }

    fn frame() -> Frame {
        let lamps = Plan::Sixty.lamps();
        let red = |lamp: &Lamp| match lamp.spot.key {
            Some(44) => Rgb(255, 0, 0),
            _ => Rgb::default(),
        };
        Frame {
            keys: Vec::new(),
            zones: lamps.iter().map(red).collect(),
        }
    }

    #[test]
    fn lights_are_borrowed_once_and_given_back_once() {
        let keyboard = fake(LARGE);
        let mut lights = live(&keyboard, "borrow", || false);
        lights.release().unwrap();
        assert!(keyboard.sent().is_empty(), "nie ma czego oddawać");
        lights.send(&frame()).unwrap();
        lights.send(&frame()).unwrap();
        assert_eq!(keyboard.sent(), [33]);
        assert_eq!(keyboard.0.borrow().colours.len(), 2);
        lights.release().unwrap();
        drop(lights);
        assert_eq!(keyboard.sent(), [32]);
    }

    #[test]
    fn every_lamp_under_the_space_bar_has_the_same_colour() {
        let keyboard = fake(LARGE);
        live(&keyboard, "space", || false).send(&frame()).unwrap();
        let state = keyboard.0.borrow();
        let row = 4 + 2 * 5 * COLUMNS;
        let lit: Vec<_> = (0..COLUMNS)
            .filter(|column| state.colours[0][row + 2 * column + 1] == 0xf8)
            .collect();
        assert_eq!(lit, [4, 5, 6, 7, 8]);
    }

    #[test]
    fn the_keyboard_is_given_back_when_wootility_starts() {
        let keyboard = fake(LARGE);
        let mut lights = live(&keyboard, "wootility", || false);
        lights.send(&frame()).unwrap();
        keyboard.sent();
        lights.is_blocked = || true;
        assert_eq!(lights.send(&frame()), Err(Error::Unavailable));
        assert_eq!(lights.send(&frame()), Err(Error::Unavailable));
        assert_eq!(keyboard.sent(), [32]);
        assert_eq!(keyboard.0.borrow().colours.len(), 1);
    }

    #[test]
    fn a_failed_release_is_repeated() {
        let keyboard = fake(LARGE);
        let mut lights = live(&keyboard, "owed", || false);
        lights.send(&frame()).unwrap();
        keyboard.0.borrow_mut().is_silent = true;
        assert!(lights.release().is_err());
        keyboard.0.borrow_mut().is_silent = false;
        keyboard.sent();
        lights.release().unwrap();
        assert_eq!(keyboard.sent(), [32]);
    }

    #[test]
    fn a_legacy_profile_change_wakes_and_requests_one_new_frame() {
        let keyboard = fake(Wire::Legacy { full: false });
        let mut lights = live(&keyboard, "v1-repaint", || false);
        REPAINT.lock().unwrap().insert("v1-repaint".into());
        assert!(
            lights
                .refresh_at()
                .is_some_and(|t| t <= std::time::Instant::now())
        );
        lights.send(&frame()).unwrap();
        assert!(lights.refresh_at().is_none());
    }

    #[test]
    fn v1_actuation_is_inverted_and_kept_out_of_saved_settings() {
        let mut kb = fake(Wire::Legacy { full: false });
        let s = read(&mut kb).unwrap();
        assert_eq!(
            s.profiles,
            Some(Profiles {
                active: 2,
                count: 4
            })
        );
        assert_eq!(s.details[0].1, "200 / 255");
        assert!(s.is_empty());
        assert_eq!(kb.sent(), [5, 12]);
        assert_eq!(select(&mut kb, 5, false), Err(Error::EmptyProfile));
    }

    #[test]
    fn only_profiles_that_exist_can_be_chosen() {
        let mut keyboard = fake(Wire::Numbered);
        let settings = read(&mut keyboard).unwrap();
        let expected = Profiles {
            active: 2,
            count: 4,
        };
        assert_eq!(settings.profiles, Some(expected));
        select(&mut keyboard, 4, false).unwrap();
        assert_eq!(keyboard.0.borrow().active, 3);
        for number in [0, 5] {
            let chosen = select(&mut keyboard, number, false);
            assert_eq!(chosen, Err(Error::EmptyProfile));
        }
    }
}
