//! Ustawienia myszy, klawiatur i słuchawek ASUS. Wszystkie rozmawiają tak samo,
//! a różnią się poleceniami. Opis i źródła: docs/review-asus.md.

mod command;
#[cfg(test)]
mod fake;
pub mod headset;
pub mod keyboard;
mod link;
pub mod mouse;

use std::sync::Mutex;

use ngine_core::{
    adapters::UsbInstance,
    device::{Choice, Connection, Error, Identity, Input, Setting, Settings},
    protocols::reports::Place,
    t,
};
use ngine_ui::DeviceKind;

use crate::catalog::{self, Model};
use command::Question;
use link::{Address, Link};

/// Rozmowa z jednym modelem. Zapis ma zawsze ten sam przebieg, więc rodzina
/// podaje tylko odczyt, wysłanie zmian i polecenie trwałego zapisu.
pub trait Family: Send + Sync {
    /// `shown` to ustawienia z panelu. Potrzebuje ich urządzenie, które nie
    /// podaje wszystkich wartości.
    fn read(&self, link: &mut Link, shown: Option<&Settings>) -> Result<Settings, Error>;

    fn apply(&self, link: &mut Link, after: &Settings, changes: &[Setting]) -> Result<(), Error>;

    /// Utrwala zmiany. Puste, gdy polecenie zapisu nie jest znane.
    fn save(&self, _link: &mut Link) -> Result<(), Error> {
        Ok(())
    }

    fn select_profile(&self, _link: &mut Link, _number: u8) -> Result<(), Error> {
        Err(Error::Unavailable)
    }

    fn reshape(&self, _changed: Setting, draft: Settings) -> Settings {
        draft
    }
}

fn write(
    family: &dyn Family,
    link: &mut Link,
    before: &Settings,
    after: &Settings,
) -> Result<Settings, Error> {
    let current = family.read(link, Some(before))?;
    // Ustawienie, które zniknęło, też jest zmianą. Tak wygląda choćby wysokość
    // podniesienia po wybraniu podkładki w innym programie.
    let is_same = current.profiles == before.profiles
        && current.changed_from(before).is_empty()
        && before.changed_from(&current).is_empty();
    if !is_same {
        return Err(Error::ChangedMeanwhile);
    }
    let changes = after.changed_from(before);
    if changes.is_empty() {
        return Ok(current);
    }
    family.apply(link, after, &changes)?;
    // Do pamięci trafia dopiero to, co urządzenie potwierdziło.
    let changed = family.read(link, Some(after))?.confirm(before, after)?;
    family.save(link)?;
    Ok(changed)
}

fn select_profile(family: &dyn Family, link: &mut Link, number: u8) -> Result<Settings, Error> {
    family.select_profile(link, number)?;
    let settings = family.read(link, None)?;
    match settings.profiles {
        Some(profiles) if profiles.active == number => Ok(settings),
        _ => Err(Error::NotConfirmed),
    }
}

/// Jeden egzemplarz podłączony kablem albo przez własny odbiornik.
pub struct Direct {
    pub usb: UsbInstance,
    pub model: &'static Model,
    pub family: &'static dyn Family,
    pub wireless: bool,
}

/// Mysz albo klawiatura za odbiornikiem ROG Omni. Obie dzielą jeden egzemplarz
/// USB, a numer raportu każdej podaje dopiero lista sparowanych urządzeń.
pub struct Paired {
    pub usb: UsbInstance,
    pub kind: DeviceKind,
    /// Model z ostatniego odczytu. Panel pyta o kontrolki bez rozmowy
    /// z urządzeniem.
    pub family: Mutex<Option<&'static dyn Family>>,
}

/// Mysz i klawiatura za jednym odbiornikiem dzielą interfejs, a pytanie
/// i odpowiedź tworzą parę. Dlatego naraz trwa jedna rozmowa.
static BUS: Mutex<()> = Mutex::new(());

impl Direct {
    fn talk<T>(&self, action: impl FnOnce(&mut Link) -> Result<T, Error>) -> Result<T, Error> {
        let _turn = BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut port = self.model.place().open(&self.usb)?;
        action(&mut Link {
            port: &mut port,
            address: Address {
                report: self.model.report(),
                wireless: self.wireless,
            },
        })
    }
}

impl Connection for Direct {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(|link| {
            if !matches!(self.usb.pid, 0x18d6 | 0x194f) {
                return self.family.read(link, None);
            }
            use std::{
                collections::BTreeMap,
                sync::LazyLock,
                time::{Duration, Instant},
            };
            static LEVELS: LazyLock<Mutex<BTreeMap<String, (Instant, Settings)>>> =
                LazyLock::new(Mutex::default);
            let mut levels = LEVELS.lock().unwrap();
            levels.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(180));
            let reading = self
                .family
                .read(link, levels.get(&self.usb.id).map(|(_, s)| s))?;
            levels.insert(self.usb.id.clone(), (Instant::now(), reading.clone()));
            Ok(reading)
        })
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let _local = ngine_core::device::balance::writing(&self.usb.id, before, after);
        self.talk(|link| write(self.family, link, before, after))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        self.family.reshape(changed, draft)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.talk(|link| select_profile(self.family, link, number))
    }
}

const OMNI: Place = Place {
    interface: Some(2),
    usages: &[(0xff00, None), (0xff01, None), (0xff02, None)],
};

/// Szuka na liście urządzenia danego rodzaju i zostawia rozmowę skierowaną
/// do niego.
fn find_paired(
    link: &mut Link,
    kind: DeviceKind,
) -> Result<(Identity, &'static Model, &'static dyn Family), Error> {
    const RECEIVER: u8 = 1;
    const FIRST: usize = 4;
    const ENTRY: usize = 4;
    link.address = Address {
        report: RECEIVER,
        wireless: false,
    };
    let list = link.ask(Question::PairedDevices)?;
    let mut found = list[FIRST..]
        .as_chunks::<ENTRY>()
        .0
        .iter()
        .filter_map(|entry| {
            let pid = u16::from_le_bytes([entry[0], entry[1]]);
            let model = catalog::find(crate::parts::VID, pid)?.model;
            let report = entry[2];
            (model.kind == kind && report != 0).then_some((pid, model, report))
        });
    let (pid, model, report) = found.next().ok_or(Error::NotPaired)?;
    if found.next().is_some() {
        return Err(Error::Ambiguous);
    }
    link.address = Address {
        report,
        wireless: true,
    };
    let family = model.family.ok_or(Error::NotPaired)?;
    Ok((Identity::Own(format!("{pid:04x}")), model, family))
}

/// Do odbiornika można w międzyczasie sparować inną mysz. Ustawienia
/// poprzedniej nie mogą do niej trafić.
fn is_still(identity: &Identity, shown: Option<&Settings>) -> Result<(), Error> {
    match shown {
        Some(shown) if shown.identity != *identity => Err(Error::ChangedMeanwhile),
        _ => Ok(()),
    }
}

impl Paired {
    fn talk(
        &self,
        shown: Option<&Settings>,
        action: impl FnOnce(&'static dyn Family, &mut Link) -> Result<Settings, Error>,
    ) -> Result<Settings, Error> {
        let _turn = BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut port = OMNI.open(&self.usb)?;
        let mut link = Link {
            port: &mut port,
            address: Address {
                report: 0,
                wireless: false,
            },
        };
        let (identity, model, family) = find_paired(&mut link, self.kind)?;
        is_still(&identity, shown)?;
        *self.remembered() = Some(family);
        let mut settings = action(family, &mut link)?;
        settings.own_name = Some(model.name);
        settings.identity = identity;
        Ok(settings)
    }

    fn remembered(&self) -> std::sync::MutexGuard<'_, Option<&'static dyn Family>> {
        self.family
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Connection for Paired {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(None, |family, link| family.read(link, None))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(Some(before), |family, link| {
            write(family, link, before, after)
        })
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        match *self.remembered() {
            Some(family) => family.reshape(changed, draft),
            None => draft,
        }
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.talk(None, |family, link| select_profile(family, link, number))
    }
}

/// Czas uśpienia myszy i klawiatur. Kod nie jest liczbą minut.
fn sleep_time(code: u8) -> Input {
    let options = [
        (0, "1 min"),
        (1, "2 min"),
        (2, "3 min"),
        (3, "5 min"),
        (4, "10 min"),
        (0xff, t!("device.off")),
    ];
    Input::choice(code.into(), &Choice::list(&options))
}

fn battery_warning(percent: u32) -> Input {
    let options = [
        (0, t!("device.off")),
        (10, "10%"),
        (20, "20%"),
        (30, "30%"),
        (40, "40%"),
        (50, "50%"),
    ];
    Input::choice(percent, &Choice::list(&options))
}

fn percent(value: u8) -> Option<u8> {
    (value <= 100).then_some(value)
}

impl Direct {
    pub(crate) fn balance_reader(&self) -> Option<ngine_core::device::balance::Reader> {
        let _turn = BUS.lock().unwrap_or_else(|e| e.into_inner());
        let mut port = self.model.place().open(&self.usb).ok()?;
        let instance = self.usb.id.clone();
        let address = Address {
            report: self.model.report(),
            wireless: self.wireless,
        };
        Some(Box::new(move || {
            let _turn = BUS.lock().unwrap_or_else(|e| e.into_inner());
            if ngine_core::hid::lent::is_leaving(&instance) {
                return None;
            }
            headset::balance(&mut Link {
                port: &mut port,
                address,
            })
            .ok()
            .flatten()
        }))
    }
    pub(crate) fn balance(&self) -> Option<i16> {
        self.talk(headset::balance).ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use ngine_core::device::{Origin, Storage};

    use super::{
        fake::{Fake, Memory},
        *,
    };

    /// Odbiornik z listą sparowanych urządzeń.
    struct Receiver(Vec<u8>);

    impl Memory for Receiver {
        fn answer(&mut self, command: &[u8]) -> Option<Vec<u8>> {
            (command[..2] == [0xa0, 0x00]).then(|| self.0.clone())
        }
    }

    fn find(list: &[u8], kind: DeviceKind) -> Result<(&'static str, u8), Error> {
        let mut fake = Fake::new(Receiver(list.to_vec()));
        let mut link = Link {
            port: &mut fake,
            address: Address {
                report: 0,
                wireless: false,
            },
        };
        let (_, model, _) = find_paired(&mut link, kind)?;
        assert!(link.address.wireless);
        Ok((model.name, link.address.report))
    }

    /// Lista z zapisu rozmowy z prawdziwym odbiornikiem.
    const KEYBOARD_AND_MOUSE: [u8; 8] = [0x42, 0x1b, 2, 4, 0x0e, 0x1c, 3, 5];

    #[test]
    fn the_pair_list_names_each_device_and_its_report() {
        let mouse = find(&KEYBOARD_AND_MOUSE, DeviceKind::Mouse);
        assert_eq!(mouse, Ok(("ROG Keris II Origin", 3)));
        let keyboard = find(&KEYBOARD_AND_MOUSE, DeviceKind::Keyboard);
        assert_eq!(keyboard, Ok(("ROG Azoth Extreme", 2)));
    }

    #[test]
    fn a_missing_unknown_or_doubled_device_gets_no_commands() {
        let only_keyboard = &KEYBOARD_AND_MOUSE[..4];
        assert_eq!(
            find(only_keyboard, DeviceKind::Mouse),
            Err(Error::NotPaired)
        );
        let unknown = [0xff, 0xee, 3, 5];
        assert_eq!(find(&unknown, DeviceKind::Mouse), Err(Error::NotPaired));
        let without_report = [0x0e, 0x1c, 0, 0];
        assert_eq!(
            find(&without_report, DeviceKind::Mouse),
            Err(Error::NotPaired)
        );
        let two_mice = [0x0e, 0x1c, 3, 5, 0x4e, 0x1d, 3, 5];
        assert_eq!(find(&two_mice, DeviceKind::Mouse), Err(Error::Ambiguous));
    }

    #[test]
    fn settings_of_one_mouse_never_go_to_the_next_one() {
        let paired = |list: &[u8]| {
            let mut fake = Fake::new(Receiver(list.to_vec()));
            let mut link = Link {
                port: &mut fake,
                address: Address {
                    report: 0,
                    wireless: false,
                },
            };
            find_paired(&mut link, DeviceKind::Mouse).unwrap().0
        };
        let first = paired(&KEYBOARD_AND_MOUSE);
        let mut shown = Settings::new(Storage::Device, Origin::Device);
        shown.identity = first.clone();
        assert_eq!(is_still(&first, Some(&shown)), Ok(()));
        let other = paired(&[0x18, 0x1b, 3, 5]);
        assert_eq!(is_still(&other, Some(&shown)), Err(Error::ChangedMeanwhile));
    }
}
