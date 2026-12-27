//! Ustawienia myszy w raporcie 06. Każda rodzina ma te same pola w innych
//! miejscach, a mysz trzyma pięć profili. Zmieniamy tylko bajty wybranych
//! ustawień, więc makra, przyciski i zapisane efekty zostają bez zmian.

use std::time::Duration;

use ngine_core::{
    adapters::UsbInstance,
    device::{Error, Input, Origin, Profiles, Setting, Settings, Storage, Unit},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
};

use super::Family;

const STATUS: u8 = 0x04;
const PROFILE: u8 = 0x05;
const SETTINGS: u8 = 0x06;
const DEBOUNCE: u8 = 0x11;

const STAGES: u8 = 5;
const PROFILES: u8 = 5;
const LONGEST_DEBOUNCE: u8 = 10;
const LONGEST_LIGHT: u8 = 30;
const RATE_CODES: [(u32, u8); 4] = [(125, 0), (250, 1), (500, 2), (1000, 3)];

/// Starsze myszy. Dla Kovy i Kone AIMO źródła podają stronę 0x0B, a dla
/// pozostałych nie podają żadnej, więc o wyborze decyduje numer raportu.
pub const OLDER: Place = Place {
    interface: None,
    usages: &[(0x000b, None), (0xff00, None), (0xff01, None)],
};
pub const NEWER: Place = Place {
    interface: Some(3),
    usages: &[(0x000b, None), (0xff00, None), (0xff01, None)],
};

/// Zapis czułości: `dpi = (kod + shift) * unit`.
struct Sensitivity {
    at: usize,
    /// Oś pionowa, gdy mysz trzyma ją osobno.
    vertical: Option<usize>,
    wide: bool,
    unit: u32,
    shift: u32,
    lowest: u32,
    highest: u32,
    step: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Debounce {
    At(usize),
    /// Wspólny dla wszystkich profili, w osobnym raporcie 11.
    Shared,
}

pub struct Layout {
    place: Place,
    length: usize,
    /// Reszta raportu 04 po numerze profilu.
    select: &'static [u8],
    /// Tyon podaje sam numer profilu, bez liczby profili.
    counts_profiles: bool,
    /// Bit na każdy poziom czułości, który jest w obiegu.
    enabled: usize,
    active: usize,
    /// `None`, gdy mysz ma własną tabelę kodów czułości.
    dpi: Option<Sensitivity>,
    /// Starsze myszy trzymają w górnej połowie bajtu inny przełącznik.
    polling: usize,
    snapping: Option<usize>,
    debounce: Option<Debounce>,
    brightness: Option<usize>,
    /// Minuty do zgaszenia diod, a w następnym bajcie wyłącznik.
    light_timeout: Option<usize>,
}

const fn words(at: usize, vertical: usize, lowest: u32, highest: u32) -> Sensitivity {
    Sensitivity {
        at,
        vertical: Some(vertical),
        wide: true,
        unit: 50,
        shift: 0,
        lowest,
        highest,
        step: 50,
    }
}

const fn bytes(at: usize, lowest: u32, highest: u32, step: u32) -> Sensitivity {
    Sensitivity {
        at,
        vertical: None,
        wide: false,
        unit: 50,
        shift: 0,
        lowest,
        highest,
        step,
    }
}

pub const KOVA: Layout = Layout {
    place: OLDER,
    length: 28,
    select: &[0x80],
    counts_profiles: true,
    enabled: 6,
    active: 12,
    dpi: Some(bytes(7, 250, 7000, 50)),
    polling: 13,
    snapping: None,
    debounce: None,
    brightness: None,
    light_timeout: None,
};

pub const KOVA_AIMO: Layout = Layout {
    length: 37,
    dpi: Some(bytes(7, 100, 7000, 50)),
    ..KOVA
};

pub const TYON: Layout = Layout {
    length: 30,
    counts_profiles: false,
    dpi: Some(bytes(7, 200, 8200, 200)),
    ..KOVA
};

pub const NYTH: Layout = Layout {
    length: 33,
    active: 17,
    dpi: Some(Sensitivity {
        at: 7,
        vertical: None,
        wide: true,
        unit: 1,
        shift: 0,
        lowest: 200,
        highest: 12_000,
        step: 10,
    }),
    polling: 18,
    ..KOVA
};

pub const KONE_EMP: Layout = Layout {
    length: 41,
    active: 17,
    dpi: Some(Sensitivity {
        at: 7,
        vertical: Some(12),
        wide: false,
        unit: 100,
        shift: 1,
        lowest: 100,
        highest: 12_000,
        step: 100,
    }),
    polling: 18,
    ..KOVA
};

pub const KONE_AIMO: Layout = Layout {
    length: 105,
    enabled: 4,
    active: 10,
    dpi: Some(bytes(5, 100, 12_000, 50)),
    polling: 11,
    snapping: Some(12),
    debounce: Some(Debounce::At(14)),
    brightness: Some(20),
    ..KOVA
};

pub const KONE_REMASTERED: Layout = Layout {
    length: 126,
    enabled: 4,
    active: 5,
    dpi: Some(words(6, 16, 100, 16_000)),
    polling: 26,
    snapping: Some(27),
    debounce: Some(Debounce::At(29)),
    brightness: Some(35),
    ..KOVA
};

pub const KAIN_120: Layout = Layout {
    place: NEWER,
    length: 63,
    select: &[0x80, 0x00],
    counts_profiles: true,
    enabled: 5,
    active: 6,
    dpi: Some(words(7, 17, 50, 16_000)),
    polling: 29,
    snapping: None,
    debounce: None,
    brightness: Some(32),
    light_timeout: None,
};

/// Kody czułości Kaina 100 opisuje tylko jedno źródło i nikt ich nie sprawdził.
pub const KAIN_100: Layout = Layout {
    dpi: None,
    ..KAIN_120
};

pub const BURST_PRO: Layout = Layout {
    dpi: Some(words(7, 17, 200, 16_000)),
    ..KAIN_120
};

/// Swarm ma dla tej myszy osobną tabelę czułości, której nie znamy.
pub const BURST_CORE: Layout = KAIN_100;

pub const KONE_PRO: Layout = Layout {
    length: 69,
    dpi: Some(words(7, 17, 50, 19_000)),
    debounce: Some(Debounce::Shared),
    ..KAIN_120
};

pub const KONE_XP: Layout = Layout {
    length: 174,
    dpi: Some(words(7, 17, 50, 19_000)),
    snapping: Some(27),
    light_timeout: Some(33),
    ..KAIN_120
};

pub(super) const XP_AIR: Layout = Layout {
    length: 78,
    dpi: Some(Sensitivity {
        unit: 1,
        ..words(7, 17, 50, 19_000)
    }),
    light_timeout: None,
    ..KONE_XP
};

/// Numer raportu, długość, dane i suma wszystkich poprzednich bajtów.
pub(super) fn seal(report: &mut [u8]) {
    let body = report.len() - 2;
    let sum = checksum(&report[..body]);
    report[body..].copy_from_slice(&sum);
}

pub fn checksum(bytes: &[u8]) -> [u8; 2] {
    let sum = bytes.iter().map(|&byte| u16::from(byte));
    sum.fold(0, u16::wrapping_add).to_le_bytes()
}

pub(super) fn is_sealed(report: &[u8], id: u8, length: usize) -> bool {
    report.len() == length
        && report[..2] == [id, length as u8]
        && report[length - 2..] == checksum(&report[..length - 2])
}

impl Sensitivity {
    fn raw(&self, report: &[u8], at: usize, stage: u8) -> u32 {
        let stage = usize::from(stage);
        if self.wide {
            u16::from_le_bytes([report[at + 2 * stage], report[at + 2 * stage + 1]]).into()
        } else {
            report[at + stage].into()
        }
    }

    fn get(&self, report: &[u8], at: usize, stage: u8) -> Result<Input, Error> {
        let dpi = (self.raw(report, at, stage) + self.shift) * self.unit;
        // Taka czułość oznacza, że pole leży gdzie indziej, niż myślimy.
        if dpi > self.highest {
            return Err(Error::UnexpectedReply);
        }
        Ok(mouse::dpi(dpi, self.lowest..=self.highest, self.step))
    }

    fn set(&self, report: &mut [u8], at: usize, stage: u8, dpi: u32) -> Result<(), Error> {
        let raw = (dpi / self.unit)
            .checked_sub(self.shift)
            .filter(|_| dpi <= self.highest)
            .ok_or(Error::NotConfirmed)?;
        let stage = usize::from(stage);
        let [low, high, ..] = raw.to_le_bytes();
        if self.wide {
            report[at + 2 * stage..][..2].copy_from_slice(&[low, high]);
        } else {
            report[at + stage] = low;
        }
        Ok(())
    }
}

/// Ile pierwszych poziomów jest w obiegu. Mysz pozwala też włączyć na przykład
/// tylko drugi i czwarty, czego wspólny panel nie opisuje.
fn stage_count(enabled: u8) -> Option<u8> {
    let count = enabled.trailing_ones() as u8;
    (count > 0 && enabled >> count == 0).then_some(count)
}

fn wait_ready(port: &mut dyn Port, length: usize) -> Result<(), Error> {
    const READY: u8 = 1;
    const BUSY: u8 = 3;
    const ATTEMPTS: usize = 20;
    // Tyle samo czeka program producenta, zanim zapyta pierwszy raz.
    port.pause(Duration::from_millis(150));
    for _ in 0..ATTEMPTS {
        match port.feature(STATUS, length)?.get(1) {
            Some(&READY) => return Ok(()),
            Some(&BUSY) => port.pause(Duration::from_millis(50)),
            _ => return Err(Error::UnexpectedReply),
        }
    }
    Err(Error::Unavailable)
}

impl Layout {
    fn status_length(&self) -> usize {
        2 + self.select.len()
    }

    fn send(&self, port: &mut dyn Port, report: &[u8]) -> Result<(), Error> {
        port.send_feature(report)?;
        wait_ready(port, self.status_length())
    }

    /// Numer od zera i liczba profili.
    fn profile(&self, port: &mut dyn Port) -> Result<(u8, u8), Error> {
        let length = if self.counts_profiles { 4 } else { 3 };
        let report = port.feature(PROFILE, length)?;
        if report.len() != length || report[..2] != [PROFILE, length as u8] {
            return Err(Error::UnexpectedReply);
        }
        let count = report.get(3).map_or(PROFILES, |&count| count);
        if report[2] >= count || count > PROFILES {
            return Err(Error::UnexpectedReply);
        }
        Ok((report[2], count))
    }

    /// Każde pole ma znane granice. Wartość spoza nich to znak, że model
    /// trzyma dane inaczej, a wtedy zapis mógłby zepsuć profil.
    fn report(&self, port: &mut dyn Port, profile: u8) -> Result<Vec<u8>, Error> {
        self.send(port, &[&[STATUS, profile], self.select].concat())?;
        let report = port.feature(SETTINGS, self.length)?;
        let valid = is_sealed(&report, SETTINGS, self.length)
            && report[2] == profile
            && report[self.enabled] < 1 << STAGES
            && report[self.active] < STAGES
            && report[self.polling] & 0x0f < RATE_CODES.len() as u8;
        valid.then_some(report).ok_or(Error::UnexpectedReply)
    }

    pub(super) fn describe(&self, report: &[u8], mut sheet: Settings) -> Result<Settings, Error> {
        let level = |value: u8| Input::range(value.into(), 1..=STAGES.into(), 1, Unit::Level);
        // Bez listy czułości numer poziomu nic by użytkownikowi nie mówił.
        if let Some(dpi) = &self.dpi {
            if let Some(count) = stage_count(report[self.enabled]) {
                sheet = sheet
                    .with(Setting::DpiStageCount, level(count))
                    .with(Setting::ActiveDpiStage, level(report[self.active] + 1));
            }
            for stage in 0..STAGES {
                let across = dpi.get(report, dpi.at, stage)?;
                if let Some(at) = dpi.vertical {
                    let along = dpi.get(report, at, stage)?;
                    if along != across {
                        sheet = sheet.with(Setting::DpiStageVertical(stage + 1), along);
                    }
                }
                sheet = sheet.with(Setting::DpiStage(stage + 1), across);
            }
        }
        let rate = mouse::rate_from_code(&RATE_CODES, report[self.polling] & 0x0f);
        let rate = mouse::polling_rate(rate.ok_or(Error::UnexpectedReply)?, 1000);
        sheet = sheet.with(Setting::PollingRate, rate);
        if let Some(at) = self.snapping {
            sheet = sheet.with(Setting::AngleSnapping, Input::Toggle(report[at] != 0));
        }
        if let Some(Debounce::At(at)) = self.debounce {
            sheet = sheet.with(Setting::Debounce, debounce(report[at])?);
        }
        if let Some(at) = self.brightness {
            let percent = (u32::from(report[at]) * 100 + 127) / 255;
            let input = Input::range(percent, 0..=100, 1, Unit::Percent);
            sheet = sheet.with(Setting::Brightness, input);
        }
        if let Some(at) = self.light_timeout {
            let minutes = match report[at + 1] {
                0 => report[at],
                _ => 0,
            };
            let input = Input::range(
                minutes.into(),
                0..=LONGEST_LIGHT.into(),
                1,
                Unit::MinutesOrOff,
            );
            sheet = sheet.with(Setting::LightingTimeout, input);
        }
        Ok(sheet)
    }

    pub(super) fn apply(
        &self,
        report: &mut [u8],
        setting: Setting,
        after: &Settings,
    ) -> Result<(), Error> {
        let number = || after.number(setting).ok_or(Error::NotConfirmed);
        let byte = || u8::try_from(number()?).map_err(|_| Error::NotConfirmed);
        match (setting, &self.dpi) {
            (Setting::DpiStageCount, _) => report[self.enabled] = (1 << byte()?.min(STAGES)) - 1,
            (Setting::ActiveDpiStage, _) => report[self.active] = byte()?.saturating_sub(1),
            (Setting::DpiStage(stage), Some(dpi)) => {
                dpi.set(report, dpi.at, stage - 1, number()?)?;
                let split = after.number(Setting::DpiStageVertical(stage)).is_some();
                if let Some(at) = dpi.vertical.filter(|_| !split) {
                    dpi.set(report, at, stage - 1, number()?)?;
                }
            }
            (
                Setting::DpiStageVertical(stage),
                Some(
                    dpi @ Sensitivity {
                        vertical: Some(at), ..
                    },
                ),
            ) => dpi.set(report, *at, stage - 1, number()?)?,
            (Setting::PollingRate, _) => {
                let code = mouse::rate_code(&RATE_CODES, number()?).ok_or(Error::NotConfirmed)?;
                report[self.polling] = report[self.polling] & 0xf0 | code;
            }
            (Setting::AngleSnapping, _) => {
                let on = after.is_on(setting) == Some(true);
                self.put(report, self.snapping, on.into())?;
            }
            (Setting::Debounce, _) => {
                let at = match self.debounce {
                    Some(Debounce::At(at)) => Some(at),
                    _ => None,
                };
                self.put(report, at, byte()?)?;
            }
            (Setting::Brightness, _) => {
                let level = (number()?.min(100) * 255 + 50) / 100;
                self.put(report, self.brightness, level as u8)?;
            }
            (Setting::LightingTimeout, _) => {
                let minutes = byte()?;
                let off = if minutes == 0 { 0xff } else { 0 };
                self.put(report, self.light_timeout.map(|at| at + 1), off)?;
                if minutes > 0 {
                    self.put(report, self.light_timeout, minutes)?;
                }
            }
            _ => return Err(Error::NotConfirmed),
        }
        Ok(())
    }

    fn put(&self, report: &mut [u8], at: Option<usize>, value: u8) -> Result<(), Error> {
        report[at.ok_or(Error::NotConfirmed)?] = value;
        Ok(())
    }
}

fn debounce(milliseconds: u8) -> Result<Input, Error> {
    if milliseconds > LONGEST_DEBOUNCE {
        return Err(Error::UnexpectedReply);
    }
    let limits = 0..=LONGEST_DEBOUNCE.into();
    Ok(Input::range(
        milliseconds.into(),
        limits,
        1,
        Unit::Milliseconds,
    ))
}

const SHARED_DEBOUNCE: usize = 13;

fn shared_debounce(port: &mut dyn Port) -> Result<Input, Error> {
    let report = port.feature(DEBOUNCE, SHARED_DEBOUNCE)?;
    if report.len() != SHARED_DEBOUNCE || report[..2] != [DEBOUNCE, SHARED_DEBOUNCE as u8] {
        return Err(Error::UnexpectedReply);
    }
    debounce(report[2])
}

impl Family for &'static Layout {
    fn open(&self, usb: &UsbInstance) -> Result<Box<dyn Port>, Error> {
        Ok(Box::new(self.place.open(usb)?))
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let (active, count) = self.profile(port)?;
        let report = self.report(port, active)?;
        let sheet = Settings::new(Storage::Device, Origin::Device);
        let mut sheet = self.describe(&report, sheet)?;
        if self.debounce == Some(Debounce::Shared) {
            sheet = sheet.with(Setting::Debounce, shared_debounce(port)?);
        }
        sheet.profiles = Some(Profiles {
            active: active + 1,
            count,
        });
        Ok(sheet)
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let (active, _) = self.profile(port)?;
        if before.profiles.map(|profiles| profiles.active) != Some(active + 1) {
            return Err(Error::ChangedMeanwhile);
        }
        let mut changed = after.changed_from(before);
        if self.debounce == Some(Debounce::Shared) && changed.contains(&Setting::Debounce) {
            changed.retain(|setting| *setting != Setting::Debounce);
            let time = after.number(Setting::Debounce).unwrap_or_default();
            let mut report = [0; SHARED_DEBOUNCE];
            report[..3].copy_from_slice(&[DEBOUNCE, SHARED_DEBOUNCE as u8, time as u8]);
            seal(&mut report);
            self.send(port, &report)?;
        }
        if changed.is_empty() {
            return Ok(());
        }
        let mut report = self.report(port, active)?;
        for setting in changed {
            self.apply(&mut report, setting, after)?;
        }
        seal(&mut report);
        self.send(port, &report)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        mouse::keep_active_stage(changed, draft)
    }

    fn select_profile(&self, port: &mut dyn Port, number: u8) -> Result<(), Error> {
        let (_, count) = self.profile(port)?;
        let index = number.checked_sub(1).filter(|index| *index < count);
        let index = index.ok_or(Error::EmptyProfile)?;
        let report: &[u8] = if self.counts_profiles {
            &[PROFILE, 4, index, count]
        } else {
            &[PROFILE, 3, index]
        };
        self.send(port, report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::{
        change,
        fake::{Fake, State},
    };
    use ngine_core::device::Value;

    /// Profile z nagrań prawdziwych myszy w projekcie rockcat-swarm.
    const TYON_1: &str = "06 1e 01 00 06 06 1f 10 20 40 80 a4 00 03 03 00 01 02 00 05 90 fe 00 00 \
                          05 90 fe 00 13 05";
    const TYON_GAP: &str = "06 1e 03 00 06 06 0e 10 18 24 34 a4 01 03 33 00 01 02 09 e7 dc 00 00 \
                            09 e7 dc 00 00 37 05";
    const KOVA_1: &str = "06 1c 01 00 06 ff 02 08 2e 30 46 8c 01 03 03 00 01 02 00 05 90 fe 00 05 \
                          90 fe 92 05";
    const EMP_0: &str = "06 29 00 00 01 01 10 02 07 0b 1b 77 02 07 0b 1b 77 04 03 0f 00 01 03 14 \
                         37 00 6e 15 04 ca ff 14 37 00 6e 15 00 00 00 10 05";
    const KAIN_1: &str = "06 3f 01 06 06 1f 01 08 00 10 00 18 00 20 00 40 00 08 00 10 00 18 00 20 \
                          00 40 00 00 00 03 0a 06 ff 0f 00 00 14 ff 00 48 ff 14 ff 00 48 ff 14 ff \
                          00 48 ff 00 00 00 00 00 00 00 00 00 00 c1 09";
    const REMASTERED_0: &str = "06 7e 00 06 1f 04 08 00 10 00 18 00 20 00 40 00 08 00 10 00 18 00 \
        20 00 40 00 03 00 00 08 ff 07 00 0a 06 ff 1d 13 ff 00 ff 59 ff 00 00 ff fd fd 00 00 ff f4 \
        64 00 00 ff f4 00 00 00 ff ff ff 00 00 00 ff ff 00 00 00 ff ff 50 00 00 ff ff 50 00 00 ff \
        e6 8c 00 00 ff ff 00 00 00 ff ff 50 00 00 ff ff 50 00 00 ff e6 8c 00 00 ff e6 8c 00 00 ff \
        e6 8c 00 00 00 01 00 00 00 00 00 00 ac 28";

    fn bytes(text: &str) -> Vec<u8> {
        text.split_whitespace()
            .map(|byte| u8::from_str_radix(byte, 16).unwrap())
            .collect()
    }

    /// Zapamiętuje raporty, a po wyborze profilu oddaje jego ustawienia.
    fn react(state: &mut State, report: &[u8]) {
        if report[0] != STATUS {
            state.features.insert(report[0], report.to_vec());
        }
    }

    fn mouse(report: &str, counts: bool) -> Fake {
        let report = bytes(report);
        let fake = Fake::new(react);
        let profile = if counts {
            vec![PROFILE, 4, report[2], 5]
        } else {
            vec![PROFILE, 3, report[2]]
        };
        let mut state = fake.0.borrow_mut();
        state.features.insert(STATUS, vec![STATUS, 1, 0, 0]);
        state.features.insert(PROFILE, profile);
        state.features.insert(SETTINGS, report);
        drop(state);
        fake
    }

    fn numbers(settings: &Settings, list: &[Setting]) -> Vec<Option<u32>> {
        list.iter()
            .map(|setting| settings.number(*setting))
            .collect()
    }

    const DPI: [Setting; 5] = [
        Setting::DpiStage(1),
        Setting::DpiStage(2),
        Setting::DpiStage(3),
        Setting::DpiStage(4),
        Setting::DpiStage(5),
    ];

    #[test]
    fn recorded_profiles_are_read_correctly() {
        let cases: [(&'static Layout, &str, bool, [u32; 5]); 6] = [
            (&TYON, TYON_1, false, [800, 1600, 3200, 6400, 8200]),
            (&TYON, TYON_GAP, false, [800, 1200, 1800, 2600, 8200]),
            (&KOVA, KOVA_1, true, [400, 2300, 2400, 3500, 7000]),
            (&KONE_EMP, EMP_0, true, [300, 800, 1200, 2800, 12_000]),
            (&KAIN_120, KAIN_1, true, [400, 800, 1200, 1600, 3200]),
            (
                &KONE_REMASTERED,
                REMASTERED_0,
                true,
                [400, 800, 1200, 1600, 3200],
            ),
        ];
        for (layout, report, counts, dpi) in cases {
            let settings = layout.read(&mut mouse(report, counts)).unwrap();
            assert_eq!(numbers(&settings, &DPI), dpi.map(Some));
            assert_eq!(settings.number(Setting::PollingRate), Some(1000));
            assert_eq!(settings.number(Setting::DpiStageVertical(1)), None);
        }
    }

    #[test]
    fn stages_with_gaps_hide_the_order_but_not_the_values() {
        let gap = (&TYON).read(&mut mouse(TYON_GAP, false)).unwrap();
        assert_eq!(gap.number(Setting::DpiStageCount), None);
        assert_eq!(gap.number(Setting::ActiveDpiStage), None);
        let whole = (&TYON).read(&mut mouse(TYON_1, false)).unwrap();
        assert_eq!(whole.number(Setting::DpiStageCount), Some(5));
        assert_eq!(whole.number(Setting::ActiveDpiStage), Some(1));
        assert_eq!(whole.profiles.unwrap().active, 2);
    }

    #[test]
    fn a_change_touches_only_its_own_bytes() {
        let mut fake = mouse(KAIN_1, true);
        let changes = [
            (Setting::DpiStage(5), Value::Number(16_000)),
            (Setting::DpiStageCount, Value::Number(1)),
            (Setting::PollingRate, Value::Number(500)),
            (Setting::Brightness, Value::Number(50)),
        ];
        change(&&KAIN_120, &mut fake, &changes).unwrap();
        let old = bytes(KAIN_1);
        let new = fake.0.borrow().features[&SETTINGS].clone();
        let touched: Vec<_> = (0..old.len()).filter(|n| old[*n] != new[*n]).collect();
        // Skrócenie listy przestawia mysz na pierwszy poziom.
        assert_eq!(touched, [5, 6, 16, 26, 29, 32, 61]);
        assert_eq!([new[5], new[6], new[29], new[32]], [1, 0, 2, 128]);
        assert_eq!([new[15], new[16], new[25], new[26]], [0x40, 1, 0x40, 1]);
        assert!(is_sealed(&new, SETTINGS, 63));
    }

    #[test]
    fn the_other_half_of_the_polling_byte_stays() {
        let mut report = bytes(TYON_1);
        report[13] = 0x13;
        seal(&mut report);
        let mut fake = mouse(TYON_1, false);
        fake.0.borrow_mut().features.insert(SETTINGS, report);
        let polling = [(Setting::PollingRate, Value::Number(125))];
        change(&&TYON, &mut fake, &polling).unwrap();
        assert_eq!(fake.0.borrow().features[&SETTINGS][13], 0x10);
    }

    #[test]
    fn separate_axes_are_shown_and_kept_apart() {
        let mut report = bytes(KAIN_1);
        report[17] = 0x10;
        seal(&mut report);
        let mut fake = mouse(KAIN_1, true);
        fake.0.borrow_mut().features.insert(SETTINGS, report);
        let settings = (&KAIN_120).read(&mut fake).unwrap();
        assert_eq!(settings.number(Setting::DpiStageVertical(1)), Some(800));
        let across = [(Setting::DpiStage(1), Value::Number(1000))];
        change(&&KAIN_120, &mut fake, &across).unwrap();
        let state = fake.0.borrow();
        assert_eq!(
            [state.features[&SETTINGS][7], state.features[&SETTINGS][17]],
            [20, 16]
        );
    }

    #[test]
    fn kone_pro_keeps_debounce_in_a_report_of_its_own() {
        let mut report = vec![0; 69];
        report[..7].copy_from_slice(&[SETTINGS, 69, 0, 6, 6, 0x1f, 0]);
        for at in (7..27).step_by(2) {
            report[at] = 16;
        }
        seal(&mut report);
        let text: Vec<_> = report.iter().map(|byte| format!("{byte:02x}")).collect();
        let mut fake = mouse(&text.join(" "), true);
        fake.0
            .borrow_mut()
            .features
            .insert(DEBOUNCE, bytes("11 0d 0a 00 00 00 00 00 00 00 00 28 00"));
        let time = [(Setting::Debounce, Value::Number(0))];
        change(&&KONE_PRO, &mut fake, &time).unwrap();
        let written: Vec<_> = fake
            .sent()
            .into_iter()
            .filter(|report| report[0] != STATUS)
            .collect();
        assert_eq!(written, [bytes("11 0d 00 00 00 00 00 00 00 00 00 1e 00")]);
    }

    #[test]
    fn kone_xp_turns_its_lights_off_after_minutes_or_never() {
        let mut report = vec![0; 174];
        report[33] = 15;
        let read = |report: &[u8]| {
            let sheet = Settings::new(Storage::Device, Origin::Device);
            KONE_XP.describe(report, sheet).unwrap()
        };
        let before = read(&report);
        assert_eq!(before.number(Setting::LightingTimeout), Some(15));
        let mut after = before.clone();
        assert!(after.set(Setting::LightingTimeout, Value::Number(0)));
        KONE_XP
            .apply(&mut report, Setting::LightingTimeout, &after)
            .unwrap();
        assert_eq!(report[33..35], [15, 0xff]);
        assert_eq!(read(&report).number(Setting::LightingTimeout), Some(0));
    }

    #[test]
    fn every_brightness_survives_a_round_trip() {
        let mut report = vec![0; 63];
        for percent in 0..=100 {
            let sheet = Settings::new(Storage::Device, Origin::Device);
            let mut after = KAIN_120.describe(&report, sheet.clone()).unwrap();
            assert!(after.set(Setting::Brightness, Value::Number(percent)));
            KAIN_120
                .apply(&mut report, Setting::Brightness, &after)
                .unwrap();
            let read = KAIN_120.describe(&report, sheet).unwrap();
            assert_eq!(read.number(Setting::Brightness), Some(percent));
        }
    }

    #[test]
    fn unexpected_data_is_refused_before_anything_is_written() {
        // Suma kontrolna, inny profil, zbyt duża czułość, nieznane odpytywanie.
        for (at, value, sealed) in [(10, 1, false), (2, 4, true), (8, 9, true), (29, 7, true)] {
            let mut report = bytes(KAIN_1);
            report[at] = value;
            if sealed {
                seal(&mut report);
            }
            let mut fake = mouse(KAIN_1, true);
            fake.0.borrow_mut().features.insert(SETTINGS, report);
            assert_eq!((&KAIN_120).read(&mut fake), Err(Error::UnexpectedReply));
            assert_eq!(fake.sent(), [[STATUS, 1, 0x80, 0]]);
        }
        let mut short = mouse("06 3f 01", true);
        assert_eq!((&KAIN_120).read(&mut short), Err(Error::UnexpectedReply));
        let refusing = mouse(KAIN_1, true);
        let status = vec![STATUS, 2, 0, 0];
        refusing.0.borrow_mut().features.insert(STATUS, status);
        assert!((&KAIN_120).read(&mut refusing.clone()).is_err());
    }

    #[test]
    fn a_profile_changed_on_the_mouse_stops_the_write() {
        let mut fake = mouse(KAIN_1, true);
        let before = (&KAIN_120).read(&mut fake).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::PollingRate, Value::Number(125)));
        let other = vec![PROFILE, 4, 3, 5];
        fake.0.borrow_mut().features.insert(PROFILE, other);
        fake.0.borrow_mut().sent.clear();
        let written = (&KAIN_120).write(&mut fake, &before, &after);
        assert_eq!(written, Err(Error::ChangedMeanwhile));
        assert!(fake.sent().is_empty());
    }

    #[test]
    fn profiles_are_switched_the_way_each_mouse_expects() {
        for (layout, report, counts, expected) in [
            (&KAIN_120, KAIN_1, true, vec![PROFILE, 4, 4, 5]),
            (&TYON, TYON_1, false, vec![PROFILE, 3, 4]),
        ] {
            let mut fake = mouse(report, counts);
            assert_eq!(
                layout.select_profile(&mut fake, 6),
                Err(Error::EmptyProfile)
            );
            layout.select_profile(&mut fake, 5).unwrap();
            assert_eq!(fake.sent(), [expected]);
        }
    }
}
