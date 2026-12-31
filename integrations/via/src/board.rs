//! Jedna klawiatura QMK. Co potrafi, wiadomo dopiero po rozmowie, więc wynik
//! zapamiętujemy, a okno korzysta tylko z tego, co już wiadomo.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::radio;
use crate::rates::{self, Rates};
use ngine_core::{
    adapters::UsbInstance,
    device::{Connection, Error, Origin, Setting, Settings, Storage},
    layout::Element,
    lights::{self, Output, Shape, Spot},
    protocols::qmk::{
        self, Firmware, Port, QmkKeyboard,
        definition::Place,
        keymap::{self, Identity, Lamp},
        names,
        vial::Keys,
    },
};

/// Tyle razy sprawdzamy, czy klawiatura przyjęła nową częstotliwość.
const RATE_CHECKS: u32 = 10;
const RATE_PAUSE: Duration = Duration::from_millis(200);

/// Wynik poznania. `None`, gdy to nie jest klawiatura QMK.
type Known = BTreeMap<String, Option<Arc<Profile>>>;

fn known() -> MutexGuard<'static, Known> {
    static KNOWN: Mutex<Known> = Mutex::new(BTreeMap::new());
    KNOWN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Stan klawiatury widoczny bez rozmowy z nią.
pub enum Knowledge {
    Nothing,
    NotQmk,
    Profile(Arc<Profile>),
}

#[derive(Clone)]
pub struct Board {
    pub usb: UsbInstance,
    /// Numer seryjny USB ma znacznik Vial.
    pub has_vial_mark: bool,
}

impl Board {
    pub fn knowledge(&self) -> Knowledge {
        match known().get(&self.usb.id) {
            None => Knowledge::Nothing,
            Some(None) => Knowledge::NotQmk,
            Some(Some(profile)) => Knowledge::Profile(profile.clone()),
        }
    }

    /// Rozmawia z klawiaturą, więc nie wolno tego wywołać w wątku okna.
    pub fn profile(&self) -> Result<Arc<Profile>, Error> {
        let before = match self.knowledge() {
            Knowledge::Profile(profile) => Some(profile),
            _ => None,
        };
        let profile = self.talk(|port| {
            let stamp = self.stamp(port)?;
            match before.filter(|profile| profile.stamp == stamp) {
                Some(profile) => Ok(profile),
                None => Profile::read(port, stamp).map(Arc::new),
            }
        });
        let result = match &profile {
            Ok(profile) => Some(profile.clone()),
            Err(Error::OtherModel) => None,
            Err(_) => return profile,
        };
        known().insert(self.usb.id.clone(), result);
        profile
    }

    /// Czy za odbiornikiem jest teraz klawiatura. `None`, gdy nie dało się spytać.
    pub fn answers(&self) -> Option<bool> {
        match self.talk(|port| keymap::identify(port, false)) {
            // Inny model też odpowiedział.
            Ok(_) | Err(Error::OtherModel) => Some(true),
            Err(Error::Unavailable) => Some(false),
            Err(_) => None,
        }
    }

    pub fn open_lights(&self) -> Option<(Shape, Box<dyn Output>)> {
        if crate::native::title(&self.usb).is_some() {
            return None;
        }
        let profile = self.profile().ok()?;
        let firmware = profile.firmware?;
        let keyboard = self.keyboard(firmware);
        let output = match firmware {
            Firmware::Vial => keyboard.live_by_led(),
            _ => keyboard.live(),
        };
        Some((profile.shape.clone()?, output.ok()?))
    }

    fn keyboard(&self, firmware: Firmware) -> QmkKeyboard {
        let UsbInstance { vid, pid, id } = &self.usb;
        QmkKeyboard::new(firmware, *vid, *pid, id.clone())
    }

    fn stamp(&self, port: &mut dyn Port) -> Result<Stamp, Error> {
        Stamp::read(port, self.has_vial_mark, (self.usb.vid, self.usb.pid))
    }

    fn talk<T>(&self, action: impl FnOnce(&mut dyn Port) -> Result<T, Error>) -> Result<T, Error> {
        qmk::talk(self.usb.vid, self.usb.pid, &self.usb.id, action)
    }

    /// `None`, gdy firmware nie podaje częstotliwości odpytywania.
    pub fn rates(&self) -> Option<Rates> {
        let is_stock = self.usb.vid == crate::KEYCHRON && !self.has_vial_mark;
        is_stock.then(|| self.talk(Rates::read).ok())?
    }

    /// Czy odbiornik sparowano z tą klawiaturą. `None`, gdy sam tego nie mówi.
    pub fn is_paired_with(&self, cable: &UsbInstance) -> Option<bool> {
        let paired = self.talk(radio::paired).ok()?;
        let cable = (cable.vid, cable.pid);
        (!paired.is_empty()).then(|| paired.iter().any(|slot| slot.usb == cable))
    }

    fn set_rates(
        &self,
        profile: &Profile,
        before: &Settings,
        after: &Settings,
    ) -> Result<(), Error> {
        let wanted = self.talk(|port| {
            if self.stamp(port)? != profile.stamp {
                return Err(Error::ChangedMeanwhile);
            }
            Rates::read(port)?.write(port, before, after)
        })?;
        // Klawiatura może na chwilę zniknąć, zanim zacznie działać po nowemu.
        for _ in 0..RATE_CHECKS {
            if self.rates() == Some(wanted) {
                return Ok(());
            }
            std::thread::sleep(RATE_PAUSE);
        }
        Err(Error::NotConfirmed)
    }
}

impl Connection for Board {
    fn can_preview_travel(&self) -> bool {
        crate::keychron::board(self).is_some_and(|m| m.travel)
    }
    fn preview_travel(&self, key: u16) -> Result<Box<dyn ngine_core::device::KeyTravel>, Error> {
        let board = crate::keychron::board(self).ok_or(Error::Unavailable)?;
        self.talk(|port| board.preview(port, &self.usb, key))
    }
    fn read(&self) -> Result<Settings, Error> {
        if crate::native::title(&self.usb).is_some() {
            return crate::native::run(&self.usb, None);
        }
        let profile = self.profile()?;
        let settings = match profile.firmware {
            Some(firmware) => self.keyboard(firmware).read()?,
            None => Settings::new(Storage::Device, Origin::Device),
        };
        let settings = match self.rates() {
            Some(rates) => rates.show(settings),
            None => settings,
        };
        if let Some(keys) = &profile.keys {
            return self.talk(|port| keys.read(port, settings));
        }
        if let Some(via) = &profile.standard {
            return self.talk(|port| {
                if self.stamp(port)? != profile.stamp {
                    return Err(Error::ChangedMeanwhile);
                }
                let settings = via.read(port, settings)?;
                if let Some(board) = crate::keychron::board(self) {
                    return board.extend(port, settings);
                }
                Ok(settings)
            });
        }
        Ok(settings)
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        if crate::native::title(&self.usb).is_some() {
            return crate::native::run(&self.usb, Some((before, after)));
        }
        let profile = self.profile()?;
        let changed = after.changed_from(before);
        let is_rate = |s: &Setting| rates::SETTINGS.contains(s);
        if changed.iter().any(is_rate) {
            self.set_rates(&profile, before, after)?;
        }
        let magnetic = |s: &Setting| matches!(s, Setting::Magnetic(..));
        if changed.iter().any(magnetic) {
            let board = crate::keychron::board(self).ok_or(Error::OtherModel)?;
            self.talk(|port| {
                if self.stamp(port)? != profile.stamp {
                    return Err(Error::ChangedMeanwhile);
                }
                board.apply(port, before, after)
            })?;
        }
        let is_key = |setting: &Setting| {
            matches!(
                setting,
                Setting::Key(_)
                    | Setting::FnKey(_)
                    | Setting::LayerKey(..)
                    | Setting::MatrixKey(..)
                    | Setting::Encoder(..)
            )
        };
        if changed.iter().any(is_key) {
            self.talk(|port| {
                if self.stamp(port)? != profile.stamp {
                    return Err(Error::ChangedMeanwhile);
                }
                match (&profile.keys, &profile.standard) {
                    (Some(keys), _) => keys.write(port, before, after),
                    (_, Some(via)) => via.write(port, before, after),
                    _ => Err(Error::Unavailable),
                }
            })?;
        }
        if let Some(firmware) = profile.firmware
            && changed
                .iter()
                .any(|s| !is_key(s) && !magnetic(s) && !is_rate(s))
        {
            self.keyboard(firmware).write(before, after)?;
        }
        self.read()?.confirm(before, after)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        if let Some(board) = crate::keychron::board(self) {
            self.talk(|port| {
                self.stamp(port)?;
                board.select(port, number)
            })?;
            return self.read();
        }
        crate::native::profile(&self.usb, number)
    }
}

/// Po zmianie firmware'u albo wariantu układu poznajemy klawiaturę od nowa.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Stamp {
    identity: Identity,
    layout_options: u32,
    model: (u16, u16),
    definition: Option<Vec<u8>>,
}

impl Stamp {
    fn read(port: &mut dyn Port, has_vial_mark: bool, model: (u16, u16)) -> Result<Self, Error> {
        let identity = if !has_vial_mark && matches!(model, (0x3434, 0x0a30 | 0xd030)) {
            keymap::identify_k3(port, model.1 == 0xd030)?
        } else if !has_vial_mark && model.0 == 0x3434 && crate::keychron::model(model.1).is_some() {
            crate::keychron::identity(port, model.1)?
        } else {
            keymap::identify(port, has_vial_mark)?
        };
        let (vid, pid) = if model == (0x3434, 0xd030) {
            (0x3434, 0x0a30)
        } else {
            model
        };
        let definition = if identity.vial.is_none() {
            keymap::local_definition(vid, pid)
        } else {
            None
        };
        let layout_options = if identity.vial.is_some() || definition.is_some() {
            keymap::layout_options(port)?
        } else {
            0
        };
        Ok(Self {
            identity,
            layout_options,
            model,
            definition,
        })
    }
}

#[derive(Debug)]
pub struct Profile {
    stamp: Stamp,
    firmware: Option<Firmware>,
    /// Diody, którym można wysyłać kolory na żywo.
    pub shape: Option<Shape>,
    /// Klawiatura, o której mówi odbiornik.
    pub behind: Option<(u16, u16)>,
    keys: Option<Keys>,
    standard: Option<crate::standard::Via>,
}

impl Profile {
    fn read(port: &mut dyn Port, stamp: Stamp) -> Result<Self, Error> {
        let identity = stamp.identity;
        // A shared receiver can be paired to another board between RGB frames.
        let firmware = if stamp.model == (0x3434, 0xd030) {
            None
        } else {
            keymap::lighting(port, identity)?
        };
        let standard = if identity.vial.is_none() {
            crate::standard::Via::probe(
                port,
                stamp.model,
                identity.via,
                stamp.definition.as_deref(),
                stamp.layout_options,
            )?
        } else {
            None
        };
        let keys = match identity.vial {
            Some(vial) => Keys::find(port, vial, stamp.layout_options)?,
            None => None,
        };
        let shape = match firmware {
            Some(Firmware::Vial) if keymap::has_direct_colours(port)? => {
                let lamps = keymap::lamps(port)?;
                Some(shape(&lamps, keys.as_ref()))
            }
            Some(Firmware::Other(wire)) if wire.has_colour() => {
                Some(Shape::line(Element::Keyboard, 1))
            }
            _ => None,
        };
        let is_receiver = qmk::is_receiver(stamp.model.0, stamp.model.1);
        Ok(Self {
            behind: is_receiver.then(|| radio::active(port)).flatten(),
            stamp,
            firmware,
            shape,
            keys,
            standard,
        })
    }
}

/// Diody w kolejności firmware'u. Dioda klawisza leży tam, gdzie klawisz na
/// rysunku, a pozostałe tam, gdzie umieścił je firmware.
fn shape(lamps: &[Lamp], keys: Option<&Keys>) -> Shape {
    const LAST_ROW: f32 = 5.;
    let places = keys.map_or(&[][..], |keys| &keys.places);
    let right = |(place, _): &(Place, u8)| place.x + place.width / 2.;
    let width = places.iter().map(right).fold(1., f32::max);
    let rows = places.iter().map(|(place, _)| place.y);
    let top = rows.clone().fold(f32::MAX, f32::min);
    let height = (rows.fold(0., f32::max) - top).max(1.);
    let spots = lamps.iter().map(|lamp| {
        let key = lamp.key.and_then(|(row, column)| {
            let here = |(place, _): &&(Place, u8)| (place.row, place.column) == (row, column);
            places.iter().find(here)
        });
        let Some((place, name)) = key else {
            let along = |value: u8, most: f32| (f32::from(value) / most).min(1.);
            return Spot::new(along(lamp.x, 224.), along(lamp.y, 64.));
        };
        let spot = Spot::new(place.x / width, (place.y - top) / height);
        names::drawn(*name).map_or(spot, |key| spot.under(key))
    });
    if places.is_empty() {
        return Shape::zones(spots);
    }
    let size = lights::Board {
        columns: width,
        first_row: (LAST_ROW - height.round()).max(0.) as u8,
    };
    Shape::board(size, spots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    use ngine_core::protocols::qmk::Report;

    const DEFINITION: &[u8] = include_bytes!("../../../core/runtime/testdata/vial-definition.xz");
    const ROWS: usize = 5;
    const COLUMNS: usize = 14;
    const LAYERS: usize = 4;

    /// Klawiatura Vial 60% z pamięcią klawiszy. Kody liter i cyfr nie mają tu
    /// znaczenia, bo główny blok ma nazwy z kształtu.
    struct Fake {
        keymap: Vec<u16>,
        vial_rgb: bool,
        written: Vec<Report>,
    }

    fn fake() -> Fake {
        let mut keymap = vec![0u16; ROWS * COLUMNS * LAYERS];
        keymap[0] = 0x29;
        // Fn trzyma warstwę 2.
        keymap[4 * COLUMNS + 6] = 0x5222;
        keymap[2 * ROWS * COLUMNS + 1] = 0x3a;
        Fake {
            keymap,
            vial_rgb: true,
            written: Vec::new(),
        }
    }

    impl Port for Fake {
        fn exchange(&mut self, request: Report) -> Result<Report, Error> {
            let mut reply = request;
            let at = |request: &Report| {
                let [layer, row, column] = [1, 2, 3].map(|n| usize::from(request[n]));
                (layer * ROWS + row) * COLUMNS + column
            };
            match request[..2] {
                [0xfe, 0] => {
                    reply.fill(0);
                    reply[0] = 6;
                    reply[4..12].fill(7);
                }
                [0xfe, 1] => {
                    let size = (DEFINITION.len() as u32).to_le_bytes();
                    reply[..4].copy_from_slice(&size);
                }
                [0xfe, 2] => {
                    let page = usize::from(request[2]) * 32;
                    let bytes = &DEFINITION[page..DEFINITION.len().min(page + 32)];
                    reply[..bytes.len()].copy_from_slice(bytes);
                }
                [0xfe, 5] => reply[..2].copy_from_slice(&[0, 0]),
                [1, _] => reply[2] = 9,
                [2, 2] => reply[2..6].fill(0),
                [4, _] => {
                    reply[4..6].copy_from_slice(&self.keymap[at(&request)].to_be_bytes());
                }
                [5, _] => {
                    self.written.push(request);
                    let code = u16::from_be_bytes([request[4], request[5]]);
                    self.keymap[at(&request)] = code;
                }
                [0x11, _] => reply[1] = LAYERS as u8,
                [0x12, _] => {
                    let start = usize::from(u16::from_be_bytes([request[1], request[2]]));
                    let bytes: Vec<_> = self.keymap.iter().flat_map(|c| c.to_be_bytes()).collect();
                    let length = usize::from(request[3]);
                    reply[4..4 + length].copy_from_slice(&bytes[start..start + length]);
                }
                [8, 0x40] if self.vial_rgb => reply[2..5].copy_from_slice(&[1, 0, 200]),
                [8, 0x42] => {
                    reply[2..].fill(0xff);
                    if request[2] == 0 {
                        reply[2..4].copy_from_slice(&[1, 0]);
                    }
                }
                [8, 0x43] => reply[2..4].copy_from_slice(&[3, 0]),
                [8, 0x44] => {
                    let lamp = [[0, 0, 4, 0, 0], [112, 64, 4, 4, 3], [224, 32, 2, 255, 255]];
                    reply[2..7].copy_from_slice(&lamp[usize::from(request[2])]);
                }
                [8, _] => {}
                _ => panic!("nieznane polecenie {request:02x?}"),
            }
            Ok(reply)
        }
    }

    fn profile(port: &mut Fake) -> Profile {
        let stamp = Stamp::read(port, true, (0, 0)).unwrap();
        Profile::read(port, stamp).unwrap()
    }

    fn empty() -> Settings {
        Settings::new(Storage::Device, Origin::Device)
    }

    #[test]
    fn an_unknown_vial_board_gives_its_keys_and_lamps() {
        let mut port = fake();
        let profile = profile(&mut port);
        assert_eq!(profile.firmware, Some(Firmware::Vial));
        let Some(Shape::Board { size, spots }) = &profile.shape else {
            panic!("klawiatura ma rysunek");
        };
        assert_eq!((size.columns, size.first_row), (15., 1));
        let keys: Vec<_> = spots.iter().map(|spot| spot.key).collect();
        assert_eq!(keys, [Some(0x29), Some(44), None]);
        assert_eq!((spots[1].x * 15., spots[1].y), (6.875, 1.));
        assert!(port.written.is_empty(), "poznanie niczego nie zapisuje");
    }

    #[test]
    fn both_layers_are_read_and_only_the_changed_key_is_written() {
        let mut port = fake();
        let keys = profile(&mut port).keys.unwrap();
        let before = keys.read(&mut port, empty()).unwrap();
        // Warstwa Fn to ta, do której prowadzi klawisz, czyli tu druga.
        assert_eq!(before.number(Setting::FnKey(30)), Some(0x3a));
        let mut after = before.clone();
        assert!(after.set(Setting::Key(57), Value::Number(0xe0)));
        assert!(after.set(Setting::FnKey(30), Value::Number(0xa9)));
        keys.write(&mut port, &before, &after).unwrap();
        let sent: Vec<_> = port.written.iter().map(|report| &report[..6]).collect();
        assert_eq!(sent, [[5, 0, 2, 0, 0, 0xe0], [5, 2, 0, 1, 0, 0xa9]]);
        // Zmieniony klawisz nadal nazywa się tak samo.
        let next = keys.read(&mut port, empty()).unwrap();
        assert_eq!(next.number(Setting::Key(57)), Some(0xe0));
    }

    #[test]
    fn a_key_changed_in_another_program_is_not_overwritten() {
        let mut port = fake();
        let keys = profile(&mut port).keys.unwrap();
        let before = keys.read(&mut port, empty()).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::Key(57), Value::Number(0xe0)));
        port.keymap[2 * COLUMNS] = 0x05;
        let written = keys.write(&mut port, &before, &after);
        assert_eq!(written, Err(Error::ChangedMeanwhile));
        assert!(port.written.is_empty());
    }

    #[test]
    fn a_board_without_lights_still_has_its_keys() {
        let mut port = fake();
        port.vial_rgb = false;
        let profile = profile(&mut port);
        assert_eq!((profile.firmware, &profile.shape), (None, &None));
        assert!(profile.keys.is_some());
    }
}
