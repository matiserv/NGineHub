//! G300 i G600 nie znają HID++. Trzymają trzy profile w pamięci i oddają je
//! w całości jako raporty HID, więc zmieniamy tylko te bajty, które opisuje
//! sterownik libratbag (MIT): driver-logitech-g300.c i driver-logitech-g600.c.

use std::sync::{Arc, Mutex};

use lifengine_core::VENDOR;
use lifengine_core::config::Rgb;
use lifengine_core::controls::{
    Control, button_controls, edit_levels, level_controls, number, rate_input,
};
use lifengine_core::gadget::Dial;
use ngine_core::device::{
    Choice, Connection, Error, Input, MouseButton, Origin, Profiles, Setting, Settings, Storage,
    Unit,
};
use ngine_core::hid::{self, HidDevice};
use ngine_core::t;

const PROFILES: u8 = 3;
const LEVELS: usize = 4;
/// Raport z numerem profilu i poziomu czułości, które teraz działają.
const ACTIVE: u8 = 0xf0;
const FIRST_PROFILE: u8 = 0xf3;
const SELECT_PROFILE: u8 = 0x80;
const SELECT_LEVEL: u8 = 0x40;
const LEFT_CLICK: u32 = 0x01_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    G300,
    G600,
}

/// Układ raportu z profilem. Miejsca liczymy razem z numerem raportu.
struct Layout {
    pid: u16,
    size: usize,
    colour: usize,
    rate: usize,
    levels: usize,
    buttons: usize,
    button_names: &'static [MouseButton],
    dpi_step: u16,
    /// Najmniejsza i największa czułość, w krokach.
    dpi_steps: (u8, u8),
    rates: &'static [u16],
}

const G300: Layout = Layout {
    pid: 0xc246,
    size: 35,
    colour: 1,
    rate: 2,
    levels: 3,
    buttons: 8,
    // Miejsca według rysunku myszy z programu Piper.
    button_names: &[
        MouseButton::Left,
        MouseButton::Right,
        MouseButton::Middle,
        MouseButton::Extra(4),
        MouseButton::Extra(5),
        MouseButton::Extra(6),
        MouseButton::Extra(7),
        MouseButton::Extra(8),
        MouseButton::Extra(9),
    ],
    dpi_step: 250,
    dpi_steps: (1, 10),
    rates: &[125, 250, 500, 1000],
};

const G600: Layout = Layout {
    pid: 0xc24a,
    size: 154,
    colour: 1,
    rate: 11,
    levels: 14,
    buttons: 31,
    button_names: &[
        MouseButton::Left,
        MouseButton::Right,
        MouseButton::Middle,
        MouseButton::TiltLeft,
        MouseButton::TiltRight,
        MouseButton::Extra(6),
        MouseButton::Extra(7),
        MouseButton::Extra(8),
        side(1),
        side(2),
        side(3),
        side(4),
        side(5),
        side(6),
        side(7),
        side(8),
        side(9),
        side(10),
        side(11),
        side(12),
    ],
    dpi_step: 50,
    dpi_steps: (4, 164),
    rates: &[125, 142, 166, 200, 250, 333, 500, 1000],
};

/// Klawisze na boku G600, w grze pod kciukiem.
const fn side(number: u8) -> MouseButton {
    MouseButton::Side { panel: 12, number }
}

/// Pola, które ma tylko G600.
mod g600 {
    pub const EFFECT: usize = 4;
    pub const SECONDS: usize = 5;
    pub const DEFAULT_LEVEL: usize = 13;
    pub const MOST_SECONDS: u8 = 15;
}

/// G300 oznacza zwykły poziom najstarszym bitem jego czułości.
const G300_DEFAULT_LEVEL: u8 = 0x80;
/// Numery częstotliwości w G300.
const G300_RATES: [u16; 4] = [1000, 125, 250, 500];

impl Model {
    fn layout(self) -> &'static Layout {
        match self {
            Self::G300 => &G300,
            Self::G600 => &G600,
        }
    }

    fn describe(self, report: &[u8], active_profile: u8) -> Settings {
        let layout = self.layout();
        let (low, high) = layout.dpi_steps;
        let dial = Dial {
            options: (low..=high)
                .map(|step| u16::from(step) * layout.dpi_step)
                .collect(),
            value: 0,
        };
        let (levels, active) = self.levels(report);
        let mut controls = level_controls(&dial, &levels, active);
        if self == Self::G300 {
            // Nie wiadomo, czy G300 umie wyłączyć poziom.
            controls.retain(|(setting, _)| *setting != Setting::DpiStageCount);
        }
        let rate = rate_input(layout.rates, self.rate(report));
        controls.push((Setting::PollingRate, rate));
        controls.push((Setting::Colour(1), Input::Colour(self.colour(report))));
        if self == Self::G600 {
            controls.extend(effect_controls(report));
        }
        let presses: Vec<u32> = (0..layout.button_names.len())
            .map(|n| press(&report[layout.buttons + n * 3..]))
            .collect();
        controls.extend(button_controls(
            layout.button_names,
            &presses,
            LEFT_CLICK,
            &self.actions(),
        ));

        let empty = Settings::new(Storage::Device, Origin::Device);
        let mut settings = controls
            .into_iter()
            .fold(empty, |settings, (setting, input)| {
                settings.with(setting, input)
            });
        settings.profiles = Some(Profiles {
            active: active_profile + 1,
            count: PROFILES,
        });
        settings
    }

    fn apply(self, report: &mut [u8], before: &Settings, after: &Settings) {
        let layout = self.layout();
        let changed = after.changed_from(before);
        let (old, old_active) = self.levels(report);
        let (mut levels, mut active) = (old, old_active);
        edit_levels(&mut levels, &mut active, &changed, after);
        if (levels, active) != (old, old_active) {
            self.set_levels(report, levels, active);
        }
        for setting in changed {
            let value = number(after, setting);
            match setting {
                Setting::PollingRate => self.set_rate(report, value as u16),
                Setting::Colour(1) => {
                    self.set_colour(report, after.colour(setting).unwrap_or_default());
                }
                Setting::Effect => {
                    report[g600::EFFECT] = value as u8;
                    // Stały kolor może mieć zerowy czas, a cykl musi mieć jakiś.
                    report[g600::SECONDS] = report[g600::SECONDS].max(1);
                }
                Setting::Speed => {
                    report[g600::SECONDS] = g600::MOST_SECONDS + 1 - value as u8;
                }
                Setting::Button(button) => {
                    let mut names = layout.button_names.iter();
                    if let Some(place) = names.position(|name| *name == button) {
                        let start = layout.buttons + place * 3;
                        report[start..][..3].copy_from_slice(&value.to_be_bytes()[1..]);
                    }
                }
                _ => {}
            }
        }
    }

    /// Czułości i miejsce zwykłego poziomu, liczone od zera.
    fn levels(self, report: &[u8]) -> ([u16; LEVELS], u8) {
        let layout = self.layout();
        let bytes = &report[layout.levels..][..LEVELS];
        let dpi = |byte: u8| u16::from(byte) * layout.dpi_step;
        match self {
            Self::G300 => {
                let marked = |byte: &u8| byte & G300_DEFAULT_LEVEL != 0;
                let active = bytes.iter().position(marked).unwrap_or_default() as u8;
                let levels = std::array::from_fn(|n| dpi(bytes[n] & !G300_DEFAULT_LEVEL));
                (levels, active)
            }
            Self::G600 => {
                let active = report[g600::DEFAULT_LEVEL].saturating_sub(1);
                (std::array::from_fn(|n| dpi(bytes[n])), active)
            }
        }
    }

    fn set_levels(self, report: &mut [u8], levels: [u16; LEVELS], active: u8) {
        let layout = self.layout();
        for (n, dpi) in levels.into_iter().enumerate() {
            let mut byte = (dpi / layout.dpi_step) as u8;
            if self == Self::G300 && n == usize::from(active) {
                byte |= G300_DEFAULT_LEVEL;
            }
            report[layout.levels + n] = byte;
        }
        if self == Self::G600 {
            report[g600::DEFAULT_LEVEL] = active + 1;
        }
    }

    fn rate(self, report: &[u8]) -> u16 {
        let byte = report[self.layout().rate];
        match self {
            Self::G300 => G300_RATES
                .get(usize::from(byte))
                .copied()
                .unwrap_or_default(),
            Self::G600 => 1000 / (u16::from(byte) + 1),
        }
    }

    fn set_rate(self, report: &mut [u8], rate: u16) {
        let byte = match self {
            Self::G300 => G300_RATES.iter().position(|known| *known == rate),
            Self::G600 => Some(usize::from(1000 / rate.max(1)).saturating_sub(1)),
        };
        if let Some(byte) = byte {
            report[self.layout().rate] = byte as u8;
        }
    }

    /// Światło G300 zapala lub gasi każdą z trzech barw, bez odcieni.
    fn colour(self, report: &[u8]) -> Rgb {
        let bytes = &report[self.layout().colour..];
        match self {
            Self::G300 => {
                let part = |bit: u8| if bytes[0] >> bit & 1 == 1 { 255 } else { 0 };
                Rgb(part(0), part(1), part(2))
            }
            Self::G600 => Rgb(bytes[0], bytes[1], bytes[2]),
        }
    }

    fn set_colour(self, report: &mut [u8], Rgb(r, g, b): Rgb) {
        let bytes = &mut report[self.layout().colour..];
        match self {
            Self::G300 => {
                let on = |part: u8, bit: u8| u8::from(part >= 128) << bit;
                bytes[0] = bytes[0] & !7 | on(r, 0) | on(g, 1) | on(b, 2);
            }
            Self::G600 => bytes[..3].copy_from_slice(&[r, g, b]),
        }
    }

    fn actions(self) -> Arc<[Choice]> {
        let clicks = [
            (0x00, t!("device.key.disabled")),
            (0x01, t!("device.key.left_click")),
            (0x02, t!("device.key.right_click")),
            (0x03, t!("device.key.middle_click")),
            (0x04, t!("device.mouse.back")),
            (0x05, t!("device.mouse.forward")),
        ];
        let special: &[(u32, &'static str)] = match self {
            Self::G300 => &[
                (0x0a, t!("life.dpi.up")),
                (0x0b, t!("life.dpi.down")),
                (0x0c, t!("life.dpi.next")),
                (0x0d, t!("life.memory.cycle")),
                (0x0e, t!("life.dpi.aim")),
                (0x0f, t!("life.dpi.default")),
            ],
            Self::G600 => &[
                (0x11, t!("life.dpi.up")),
                (0x12, t!("life.dpi.down")),
                (0x13, t!("life.dpi.next")),
                (0x14, t!("life.memory.cycle")),
                (0x15, t!("life.dpi.aim")),
                (0x17, "G-Shift"),
            ],
        };
        clicks
            .iter()
            .chain(special)
            .map(|&(code, label)| Choice {
                value: code << 16,
                label,
            })
            .collect()
    }
}

/// Działanie przycisku: kod, klawisze dodatkowe i klawisz.
fn press(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]])
}

fn effect_controls(report: &[u8]) -> [Control; 2] {
    let effects = Choice::list(&[
        (0, t!("device.light.static")),
        (1, t!("device.light.breathing")),
        (2, t!("device.light.spectrum")),
    ]);
    let most = g600::MOST_SECONDS;
    let speed = most + 1 - report[g600::SECONDS].clamp(1, most);
    [
        (
            Setting::Effect,
            Input::choice(report[g600::EFFECT].into(), &effects),
        ),
        (
            Setting::Speed,
            Input::range(speed.into(), 1..=most.into(), 1, Unit::Level),
        ),
    ]
}

/// Raporty z ustawieniami jednej myszy.
trait Port {
    fn backup(&self, report: &[u8]) -> Result<(), Error>;
    fn get(&self, report: u8, size: usize) -> Result<Vec<u8>, Error>;
    fn set(&self, report: &[u8]) -> Result<(), Error>;
}

struct Talk<P> {
    model: Model,
    port: P,
}

impl<P: Port> Talk<P> {
    /// Numer działającego profilu, liczony od zera.
    fn active_profile(&self) -> Result<u8, Error> {
        let profile = self.port.get(ACTIVE, 4)?[1] >> 4;
        if profile < PROFILES {
            Ok(profile)
        } else {
            Err(Error::UnexpectedReply)
        }
    }

    fn profile(&self, number: u8) -> Result<Vec<u8>, Error> {
        self.port
            .get(FIRST_PROFILE + number, self.model.layout().size)
    }

    fn read(&self) -> Result<Settings, Error> {
        let active = self.active_profile()?;
        Ok(self.model.describe(&self.profile(active)?, active))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let active = self.active_profile()?;
        if before.profiles.map(|profiles| profiles.active) != Some(active + 1) {
            return Err(Error::ChangedMeanwhile);
        }
        let old = self.profile(active)?;
        let mut new = old.clone();
        self.model.apply(&mut new, before, after);
        if new != old {
            self.port.backup(&old)?;
            self.port.set(&new)?;
            if self.profile(active)? != new {
                return Err(Error::NotConfirmed);
            }
            self.use_default_level(&new)?;
        }
        Ok(self.model.describe(&new, active))
    }

    fn select(&self, number: u8) -> Result<Settings, Error> {
        let profile = number
            .checked_sub(1)
            .filter(|profile| *profile < PROFILES)
            .ok_or(Error::EmptyProfile)?;
        self.port
            .set(&[ACTIVE, SELECT_PROFILE | profile << 4, 0, 0])?;
        if self.active_profile()? != profile {
            return Err(Error::NotConfirmed);
        }
        let report = self.profile(profile)?;
        self.use_default_level(&report)?;
        Ok(self.model.describe(&report, profile))
    }

    /// Po zmianie profilu mysz zostaje na poprzednim poziomie czułości.
    fn use_default_level(&self, report: &[u8]) -> Result<(), Error> {
        let (_, level) = self.model.levels(report);
        self.port.set(&[ACTIVE, SELECT_LEVEL | level << 1, 0, 0])
    }
}

struct HidPort(HidDevice, String);

fn backup_first(dir: &std::path::Path, instance: &str, report: &[u8]) -> std::io::Result<()> {
    use std::{
        fs,
        io::{ErrorKind, Write},
    };
    let slot = *report.first().ok_or(ErrorKind::InvalidInput)?;
    let id = ngine_core::adapters::interface_key(instance);
    let path = dir.join(format!("logitech-{id}-{slot:02x}.bin"));
    if path.try_exists()? {
        let saved = fs::read(path)?;
        if saved.len() != report.len() || saved.first() != Some(&slot) {
            return Err(ErrorKind::InvalidData.into());
        }
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    file.write_all(report)?;
    file.sync_all()?;
    drop(file);
    let result = fs::hard_link(&temp, &path);
    let _ = fs::remove_file(temp);
    result
}

impl Port for HidPort {
    fn backup(&self, report: &[u8]) -> Result<(), Error> {
        ngine_core::device::history::pending_reports_dir()
            .and_then(|dir| backup_first(&dir, &self.1, report))
            .map_err(|_| Error::Unavailable)
    }
    fn get(&self, report: u8, size: usize) -> Result<Vec<u8>, Error> {
        // Windows wymaga bufora na najdłuższy raport kolekcji.
        let mut bytes = [0; 256];
        bytes[0] = report;
        match self.0.get_feature_report(&mut bytes) {
            Ok(count) if count >= size && bytes[0] == report => Ok(bytes[..size].to_vec()),
            Ok(_) => Err(Error::UnexpectedReply),
            Err(_) => Err(Error::Unavailable),
        }
    }

    fn set(&self, report: &[u8]) -> Result<(), Error> {
        hid::send(&self.0, report, true).map_err(|_| Error::Unavailable)
    }
}

/// Jeden egzemplarz myszy wskazany kluczem USB.
pub struct ReportMouse {
    model: Model,
    instance: String,
}

impl ReportMouse {
    pub fn new(model: Model, instance: String) -> Self {
        Self { model, instance }
    }

    /// Mysz ma kilka kolekcji producenta, a ustawienia oddaje tylko jedna.
    fn talk<T>(&self, action: impl FnOnce(&Talk<HidPort>) -> Result<T, Error>) -> Result<T, Error> {
        // Odczyt, zapis i sprawdzenie to jedna całość, także przy dwóch panelach.
        static BUS: Mutex<()> = Mutex::new(());
        let _turn = BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let collections =
            hid::instance_collections(VENDOR, self.model.layout().pid, &self.instance)?;
        let mut failure = Error::Unavailable;
        for info in collections
            .iter()
            .filter(|info| info.usage_page() >= 0xff00)
        {
            let path = info.path().to_str().ok();
            let Some(device) =
                path.and_then(|path| hid::open_instance_path(path, &self.instance).ok())
            else {
                continue;
            };
            let talk = Talk {
                model: self.model,
                port: HidPort(device, self.instance.clone()),
            };
            match talk.active_profile() {
                Ok(_) => return action(&talk),
                Err(error) => failure = error,
            }
        }
        Err(failure)
    }
}

impl Connection for ReportMouse {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(Talk::read)
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(|talk| talk.write(before, after))
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.talk(|talk| talk.select(number))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    use std::cell::{Cell, RefCell};

    struct Memory {
        profiles: RefCell<Vec<Vec<u8>>>,
        active: Cell<u8>,
        level: Cell<u8>,
        writes: Cell<u32>,
        ignores_writes: bool,
    }

    #[test]
    fn backup_keeps_the_first_report_for_each_slot() {
        let dir = std::env::temp_dir().join(format!("logitech-test-{}", std::process::id()));
        backup_first(&dir, "a", &[1, 2, 3]).unwrap();
        backup_first(&dir, "a", &[1, 4, 5]).unwrap();
        let file = dir.join(format!(
            "logitech-{}-01.bin",
            ngine_core::adapters::interface_key("a")
        ));
        assert_eq!(std::fs::read(&file).unwrap(), [1, 2, 3]);
        std::fs::remove_file(file).unwrap();
    }
    impl Port for Memory {
        fn backup(&self, _: &[u8]) -> Result<(), Error> {
            Ok(())
        }
        fn get(&self, report: u8, size: usize) -> Result<Vec<u8>, Error> {
            if report == ACTIVE {
                let state = self.active.get() << 4 | self.level.get() << 1;
                return Ok(vec![ACTIVE, state, 0, 0]);
            }
            let profile = self.profiles.borrow()[usize::from(report - FIRST_PROFILE)].clone();
            assert_eq!(profile.len(), size);
            Ok(profile)
        }

        fn set(&self, report: &[u8]) -> Result<(), Error> {
            if report[0] != ACTIVE {
                self.writes.set(self.writes.get() + 1);
                if !self.ignores_writes {
                    self.profiles.borrow_mut()[usize::from(report[0] - FIRST_PROFILE)] =
                        report.to_vec();
                }
            } else if report[1] & SELECT_PROFILE != 0 {
                self.active.set(report[1] >> 4 & 3);
            } else {
                self.level.set(report[1] >> 1 & 3);
            }
            Ok(())
        }
    }

    fn mouse(model: Model) -> Talk<Memory> {
        let layout = model.layout();
        // Każdy nieznany bajt ma własną wartość, żeby było widać, że zostaje.
        let profile = |number: u8| {
            let mut report: Vec<u8> = (0..layout.size).map(|n| n as u8 | 0x40).collect();
            report[0] = FIRST_PROFILE + number;
            model.set_levels(&mut report, [500, 1000, 1500, 2000], 1);
            model.set_rate(&mut report, 1000);
            model.set_colour(&mut report, Rgb(255, 0, 0));
            report[layout.buttons..][..3].copy_from_slice(&[1, 0, 0]);
            if model == Model::G600 {
                report[g600::EFFECT..=g600::SECONDS].copy_from_slice(&[0, 4]);
            }
            report
        };
        Talk {
            model,
            port: Memory {
                profiles: RefCell::new((0..PROFILES).map(profile).collect()),
                active: Cell::new(1),
                level: Cell::new(0),
                writes: Cell::new(0),
                ignores_writes: false,
            },
        }
    }

    fn changed_bytes(old: &[u8], new: &[u8]) -> Vec<usize> {
        (0..old.len()).filter(|n| old[*n] != new[*n]).collect()
    }

    #[test]
    fn g600_reads_the_active_slot_and_profile_three_fields_from_libratbag_1307() {
        struct Replay;
        impl Port for Replay {
            fn backup(&self, _: &[u8]) -> Result<(), Error> {
                panic!("read only");
            }
            fn set(&self, _: &[u8]) -> Result<(), Error> {
                panic!("read only");
            }
            fn get(&self, report: u8, size: usize) -> Result<Vec<u8>, Error> {
                match (report, size) {
                    (0xf0, 4) => Ok(vec![0xf0, 8, 0, 0]),
                    (0xf5, 154) => {
                        let mut profile = vec![0; 154];
                        profile[..6].copy_from_slice(&[0xf5, 0x1a, 0x5f, 0xb4, 0, 4]);
                        profile[12..18].copy_from_slice(&[8, 2, 8, 24, 40, 64]);
                        Ok(profile)
                    }
                    _ => panic!("unexpected report {report:02x}/{size}"),
                }
            }
        }
        let talk = Talk {
            model: Model::G600,
            port: Replay,
        };
        assert_eq!(talk.active_profile().unwrap(), 0);
        let profile = talk.profile(2).unwrap();
        let settings = talk.model.describe(&profile, 2);
        assert_eq!(settings.colour(Setting::Colour(1)), Some(Rgb(26, 95, 180)));
        assert_eq!(settings.number(Setting::ActiveDpiStage), Some(2));
        for (stage, dpi) in [(1, 400), (2, 1200), (3, 2000), (4, 3200)] {
            assert_eq!(settings.number(Setting::DpiStage(stage)), Some(dpi));
        }
    }

    #[test]
    fn both_mice_describe_their_active_profile() {
        for model in [Model::G300, Model::G600] {
            let settings = mouse(model).read().unwrap();
            assert_eq!(settings.storage, Storage::Device);
            let profiles = Profiles {
                active: 2,
                count: 3,
            };
            assert_eq!(settings.profiles, Some(profiles));
            assert_eq!(settings.number(Setting::DpiStage(3)), Some(1500));
            assert_eq!(settings.number(Setting::ActiveDpiStage), Some(2));
            assert_eq!(settings.number(Setting::PollingRate), Some(1000));
            assert_eq!(settings.colour(Setting::Colour(1)), Some(Rgb(255, 0, 0)));
            let left = Setting::Button(MouseButton::Left);
            assert_eq!(settings.number(left), None);
        }
    }

    #[test]
    fn one_change_touches_only_its_own_bytes() {
        let button = Setting::Button(MouseButton::Right);
        let thumb = Setting::Button(side(1));
        for (model, setting, value, bytes) in [
            (Model::G300, Setting::PollingRate, 250, vec![2]),
            (Model::G300, Setting::DpiStage(1), 750, vec![3]),
            (Model::G300, Setting::ActiveDpiStage, 1, vec![3, 4]),
            (Model::G300, button, 0x0a_0000, vec![11, 12, 13]),
            (Model::G600, Setting::PollingRate, 125, vec![11]),
            (Model::G600, Setting::DpiStage(4), 8200, vec![17]),
            (Model::G600, Setting::ActiveDpiStage, 4, vec![13]),
            (Model::G600, Setting::Effect, 2, vec![4]),
            (Model::G600, Setting::Speed, 15, vec![5]),
            (Model::G600, button, 0x17_0000, vec![34, 35, 36]),
            (Model::G600, thumb, 0x04_0000, vec![55, 56, 57]),
        ] {
            let mouse = mouse(model);
            let old = mouse.profile(1).unwrap();
            let before = mouse.read().unwrap();
            let mut after = before.clone();
            assert!(after.set(setting, Value::Number(value)));
            let result = mouse.write(&before, &after).unwrap();
            assert_eq!(result.number(setting), Some(value));
            assert_eq!(changed_bytes(&old, &mouse.profile(1).unwrap()), bytes);
            assert_eq!(mouse.port.writes.get(), 1);
        }
    }

    #[test]
    fn an_unchanged_profile_costs_no_write_and_a_lost_one_is_reported() {
        let mut mouse = mouse(Model::G600);
        let before = mouse.read().unwrap();
        mouse.write(&before, &before).unwrap();
        assert_eq!(mouse.port.writes.get(), 0);
        mouse.port.ignores_writes = true;
        let mut after = before.clone();
        assert!(after.set(Setting::Effect, Value::Number(1)));
        assert_eq!(mouse.write(&before, &after), Err(Error::NotConfirmed));
        mouse.port.active.set(0);
        assert_eq!(mouse.write(&before, &after), Err(Error::ChangedMeanwhile));
    }

    #[test]
    fn a_selected_profile_starts_on_its_own_dpi_level() {
        let mouse = mouse(Model::G300);
        let settings = mouse.select(3).unwrap();
        assert_eq!(settings.profiles.unwrap().active, 3);
        assert_eq!((mouse.port.active.get(), mouse.port.level.get()), (2, 1));
        assert_eq!(mouse.select(4), Err(Error::EmptyProfile));
        assert_eq!(mouse.port.writes.get(), 0);
    }

    #[test]
    fn g300_rounds_a_colour_to_what_its_light_can_show() {
        let mouse = mouse(Model::G300);
        let before = mouse.read().unwrap();
        let mut after = before.clone();
        let orange = Value::Colour(Rgb(250, 140, 10));
        assert!(after.set(Setting::Colour(1), orange));
        let result = mouse.write(&before, &after).unwrap();
        assert_eq!(result.colour(Setting::Colour(1)), Some(Rgb(255, 255, 0)));
    }
}
