//! Klawiatury Apex z czujnikami Halla: punkt zadziałania, Rapid Trigger
//! i Rapid Tap.
//!
//! Tabele milimetrów w `data/switches.json` pochodzą z projektu steelmc
//! (licencja MIT). Klawiatura liczy ugięcie nieliniowo, a każdy model inaczej,
//! dlatego niczego tu nie wyliczamy pomiędzy wartościami z tabel.

pub mod axes;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ngine_core::device::{
    Choice, Error, Input, Origin, Setting, Settings, SnapPair, Storage, Unit, Value,
};
use serde::Deserialize;

use crate::boards;
pub(crate) mod preview;
use crate::packet::Packet;
use crate::settings::{self, Adjustable, Reading, Values, Wire};

const PATIENCE: Duration = Duration::from_millis(100);
/// Najdłuższy zwykły raport tych klawiatur.
const REPORT: usize = 64;

/// Punkt zadziałania i zwolnienia w jednostkach czujnika.
type Level = [u8; 2];

fn chosen(wanted: &Values, changed: &[Setting], setting: Setting) -> Option<u32> {
    let is_changed = changed.contains(&setting);
    is_changed.then(|| wanted.number(setting)).flatten()
}

fn is_snap_tap(setting: &Setting) -> bool {
    matches!(setting, Setting::SnapTap(_))
}

// --- Modele bez odczytu i bez znanego zapisu -------------------------------

#[derive(Deserialize)]
struct Data {
    tables: Vec<Table>,
}

#[derive(Deserialize)]
struct Table {
    models: Vec<u16>,
    /// Setne części milimetra, od których zaczyna panel.
    initial: u32,
    keys: Vec<u8>,
    /// Co 0,1 mm, od 0,1 do 4,0 mm.
    levels: Vec<Level>,
}

fn table(pid: u16) -> Option<&'static Table> {
    static DATA: OnceLock<Data> = OnceLock::new();
    let data = DATA.get_or_init(|| {
        let text = include_str!("../data/switches.json");
        serde_json::from_str(text).expect("wbudowane tabele przełączników")
    });
    data.tables.iter().find(|table| table.models.contains(&pid))
}

/// Te same polecenia mają inne kody na kablu, przez radio i w modelach
/// tylko przewodowych.
#[derive(Debug)]
struct Codes {
    actuation: &'static [u8],
    /// Bajt pomiędzy liczbą klawiszy a ich listą.
    actuation_gap: &'static [u8],
    rapid_trigger: &'static [u8],
    /// Wartość włączonego Rapid Triggera.
    rapid_on: u8,
    distance: &'static [u8],
    rapid_tap: &'static [u8],
    battery: Option<u8>,
    /// Długość długich raportów.
    length: usize,
}

const WIRED: Codes = Codes {
    actuation: &[0x38, 0x61],
    actuation_gap: &[0],
    rapid_trigger: &[0x38, 0x62],
    rapid_on: 2,
    distance: &[0x38, 0x65],
    rapid_tap: &[0x38, 0x66],
    battery: None,
    length: 644,
};

const CABLE: Codes = Codes {
    actuation: &[0x2f, 0],
    actuation_gap: &[],
    rapid_trigger: &[0x36],
    rapid_on: 1,
    distance: &[0x37],
    rapid_tap: &[0x17],
    battery: Some(0x92),
    length: 641,
};

const DONGLE: Codes = Codes {
    actuation: &[0x6f, 0],
    rapid_trigger: &[0x76],
    distance: &[0x77],
    rapid_tap: &[0x57],
    battery: Some(0xd2),
    ..CABLE
};

#[derive(Debug)]
pub struct Magnetic {
    pid: u16,
    codes: Codes,
}

const fn magnetic(pid: u16, codes: Codes) -> Magnetic {
    Magnetic { pid, codes }
}

const MINI: Codes = Codes {
    length: 512,
    ..WIRED
};

static MAGNETIC: [Magnetic; 10] = [
    magnetic(0x161e, MINI),
    magnetic(0x1648, MINI),
    magnetic(0x1628, WIRED),
    magnetic(0x1642, WIRED),
    magnetic(0x1626, CABLE),
    magnetic(0x1632, CABLE),
    magnetic(0x1646, CABLE),
    magnetic(0x1624, DONGLE),
    magnetic(0x1630, DONGLE),
    magnetic(0x1644, DONGLE),
];

pub fn find(pid: u16) -> Option<&'static Magnetic> {
    MAGNETIC.iter().find(|keyboard| keyboard.pid == pid)
}

/// Rapid Tap ma tu jeden włącznik, a pary zostają takie, jak w klawiaturze.
/// Fabrycznie to A i D.
const ONLY_PAIR: Setting = Setting::SnapTap(SnapPair::LeftRight);

impl Magnetic {
    fn table(&self) -> &'static Table {
        table(self.pid).expect("każdy model ma tabelę")
    }

    /// Jedno polecenie dla wszystkich klawiszy naraz.
    fn all_keys(&self, command: &[u8], gap: &[u8], value: &[u8]) -> Packet {
        let keys = &self.table().keys;
        let mut bytes = [command, &[keys.len() as u8], gap].concat();
        for key in keys {
            bytes.push(*key);
            bytes.extend(value);
        }
        self.answered(Packet::feature(0, bytes).padded(self.codes.length))
    }

    /// Odmiany bezprzewodowe potwierdzają każde polecenie.
    fn answered(&self, packet: Packet) -> Packet {
        Packet {
            reply: self.codes.battery.is_some(),
            ..packet
        }
    }

    fn level(&self, travel: u32) -> Option<&'static Level> {
        self.table()
            .levels
            .get((travel / 10).checked_sub(1)? as usize)
    }
}

impl Adjustable for Magnetic {
    fn apex_pid(&self) -> Option<u16> {
        matches!(self.pid, 0x1628 | 0x1642).then_some(self.pid)
    }
    fn describe(&self, reading: &Reading) -> Settings {
        if let Some(metadata) = &reading.apex {
            return preview::describe(reading, metadata);
        }
        let known = &reading.values;
        let travel = |setting, initial| {
            let value = known.number(setting).unwrap_or(initial);
            Input::range(value, 10..=400, 10, Unit::Travel)
        };
        let toggle = |setting| Input::Toggle(known.is_on(setting).unwrap_or(false));
        let mut settings = Settings::new(Storage::UntilReconnected, Origin::Assumed)
            .with(
                Setting::ActuationPoint,
                travel(Setting::ActuationPoint, self.table().initial),
            )
            .with(Setting::RapidTrigger, toggle(Setting::RapidTrigger))
            .with(
                Setting::RapidTriggerPress,
                travel(Setting::RapidTriggerPress, 20),
            )
            .with(ONLY_PAIR, toggle(ONLY_PAIR));
        settings.battery_percent = reading.battery;
        settings
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        if self.apex_pid().is_some() && draft.profiles.is_some() {
            return preview::reshape(changed, draft);
        }
        draft
    }

    fn read(&self, wire: &mut dyn Wire) -> Result<Reading, Error> {
        if let Some(pid) = self.apex_pid()
            && wire.apex_channel(pid)
        {
            return preview::load(wire, pid, 1);
        }
        let Some(code) = self.codes.battery else {
            return Ok(Reading::default());
        };
        let question = Packet::write(0, [code]).padded(REPORT);
        let reply = settings::ask(wire, &question, PATIENCE, |raw| {
            raw.len() > 1 && raw[0] == code
        })?;
        Ok(Reading {
            battery: reply.and_then(|raw| battery(raw[1])),
            ..Default::default()
        })
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        wanted: &Values,
        changed: &[Setting],
    ) -> Result<(), Error> {
        let codes = &self.codes;
        if let Some(travel) = chosen(wanted, changed, Setting::ActuationPoint) {
            let level = self.level(travel).ok_or(Error::Unavailable)?;
            wire.send(&self.all_keys(codes.actuation, codes.actuation_gap, level))?;
        }
        if let Some(travel) = chosen(wanted, changed, Setting::RapidTriggerPress) {
            let tenths = (travel / 10).clamp(1, 40) as u8;
            wire.send(&self.all_keys(codes.distance, &[], &[tenths]))?;
        }
        if changed.contains(&Setting::RapidTrigger) {
            let on = wanted.is_on(Setting::RapidTrigger).unwrap_or(false);
            let mode = if on { codes.rapid_on } else { 0 };
            wire.send(&self.all_keys(codes.rapid_trigger, &[], &[mode]))?;
        }
        if changed.contains(&ONLY_PAIR) {
            let on = wanted.is_on(ONLY_PAIR).unwrap_or(false);
            let bytes = [codes.rapid_tap, &[on as u8]].concat();
            wire.send(&self.answered(Packet::write(0, bytes).padded(REPORT)))?;
        }
        Ok(())
    }
}

/// Poziom co 5%, liczony od 1. Najstarszy bit oznacza ładowanie.
fn battery(raw: u8) -> Option<u8> {
    let percent = (raw & 0x7f).checked_sub(1)? as u16 * 5;
    (percent <= 100).then_some(percent as u8)
}

// --- Apex Pro z pamięcią pięciu profili --------------------------------------

/// Polecenia opisano dla tej jednej wersji oprogramowania. Na innej te same
/// bajty mogą znaczyć co innego, łącznie z trybem aktualizacji.
const FIRMWARE: u16 = 0x0416;

/// Setne części milimetra i punkty czujnika, które zna oprogramowanie.
const TRAVEL: [(u32, &str, Level); 20] = [
    (10, "0.1 mm", [5, 5]),
    (20, "0.2 mm", [6, 5]),
    (40, "0.4 mm", [10, 8]),
    (60, "0.6 mm", [14, 12]),
    (80, "0.8 mm", [18, 16]),
    (100, "1.0 mm", [23, 21]),
    (120, "1.2 mm", [28, 26]),
    (140, "1.4 mm", [34, 31]),
    (160, "1.6 mm", [42, 38]),
    (180, "1.8 mm", [50, 46]),
    (200, "2.0 mm", [60, 55]),
    (220, "2.2 mm", [71, 65]),
    (240, "2.4 mm", [84, 77]),
    (260, "2.6 mm", [99, 91]),
    (280, "2.8 mm", [118, 108]),
    (300, "3.0 mm", [139, 128]),
    (320, "3.2 mm", [165, 151]),
    (340, "3.4 mm", [201, 180]),
    (370, "3.7 mm", [210, 206]),
    (400, "4.0 mm", [215, 210]),
];

/// Klawisze z czujnikiem. Lewy Windows (E3) nie przyjmuje punktu zadziałania.
const SENSORS: [u8; 68] = [
    0x35, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2d, 0x2e, 0x89, 0x2b, 0x14,
    0x1a, 0x08, 0x15, 0x17, 0x1c, 0x18, 0x0c, 0x12, 0x13, 0x2f, 0x30, 0x31, 0x39, 0x04, 0x16, 0x07,
    0x09, 0x0a, 0x0b, 0x0d, 0x0e, 0x0f, 0x33, 0x34, 0x32, 0x28, 0xe1, 0x64, 0x1d, 0x1b, 0x06, 0x19,
    0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0x87, 0xe5, 0xe0, 0xe3, 0xe2, 0x8b, 0x2c, 0x8a, 0x88, 0xe6,
    0xe7, 0xf0, 0xe4, 0x2a,
];
const LEFT_WINDOWS: u8 = 0xe3;

const PAIRS: usize = 10;
const LAST_WINS: u8 = 0;
/// Kody HID klawiszy, które panel nazywa parami ruchu.
const SNAP_KEYS: [(SnapPair, [u8; 2]); 2] = [
    (SnapPair::LeftRight, [0x04, 0x07]),
    (SnapPair::ForwardBack, [0x1a, 0x16]),
];

/// Dwa klawisze i wskazanie, który z nich wygrywa.
type Pair = [u8; 3];

pub struct ApexPro;

/// Wartość większości klawiszy. Pojedyncze klawisze mogą mieć własną.
fn most_common<T: PartialEq + Copy>(values: &[T]) -> Option<T> {
    let count = |value: &T| values.iter().filter(|other| *other == value).count();
    values.iter().max_by_key(|value| count(value)).copied()
}

impl ApexPro {
    /// Pyta o wszystkie klawisze. Odpowiedź powtarza ich kody, a za każdym
    /// stoi `N` bajtów wartości.
    fn ask_keys<const N: usize>(
        &self,
        wire: &mut dyn Wire,
        code: u8,
        at_once: usize,
    ) -> Result<Vec<[u8; N]>, Error> {
        let mut values = Vec::new();
        for keys in SENSORS.chunks(at_once) {
            let mut bytes = vec![code, keys.len() as u8];
            for key in keys {
                bytes.push(*key);
                bytes.extend([0; N]);
            }
            let matches = |raw: &[u8]| {
                let mut records = raw.chunks_exact(1 + N).zip(keys);
                raw.len() >= keys.len() * (1 + N) && records.all(|(record, key)| record[0] == *key)
            };
            let question = Packet::write(0, bytes).padded(REPORT);
            let reply = settings::ask(wire, &question, PATIENCE, matches)?;
            let reply = reply.ok_or(Error::UnexpectedReply)?;
            let records = reply.chunks_exact(1 + N).take(keys.len());
            values.extend(records.map(|record| std::array::from_fn(|n| record[1 + n])));
        }
        Ok(values)
    }

    fn rapid_tap(&self, wire: &mut dyn Wire) -> Result<(bool, Vec<Pair>), Error> {
        let question = |bytes: &[u8]| Packet::write(0, bytes).padded(REPORT);
        let is_switch =
            |raw: &[u8]| raw.len() > 1 && raw[0] <= 1 && raw[1..].iter().all(|b| *b == 0);
        let switch = settings::ask(wire, &question(&[0x9a]), PATIENCE, is_switch)?;
        let is_list = |raw: &[u8]| {
            raw.len() >= 3 + 6 * PAIRS && raw[0] == 0x9b && raw[2] == PAIRS as u8 && raw[3] == 0
        };
        let list = settings::ask(wire, &question(&[0x9b, PAIRS as u8, 0]), PATIENCE, is_list)?;
        let (Some(switch), Some(list)) = (switch, list) else {
            return Err(Error::UnexpectedReply);
        };
        let pair = |n: usize| [list[4 + 6 * n], list[5 + 6 * n], list[6 + 6 * n] & 0x7f];
        let pairs = (0..PAIRS).map(pair).filter(|[a, b, _]| *a != 0 && *b != 0);
        Ok((switch[0] == 1, pairs.collect()))
    }

    /// Pary ustawione gdzie indziej zostają na swoich miejscach.
    fn write_rapid_tap(&self, wire: &mut dyn Wire, wanted: &Values) -> Result<(), Error> {
        let (was_on, mut pairs) = self.rapid_tap(wire)?;
        let mut on = false;
        for (snap, keys) in SNAP_KEYS {
            pairs.retain(|pair| !same_keys(pair, keys));
            if wanted.is_on(Setting::SnapTap(snap)).unwrap_or(false) {
                pairs.push([keys[0], keys[1], LAST_WINS]);
                on = true;
            }
        }
        if pairs.len() > PAIRS {
            return Err(Error::Unavailable);
        }
        on |= was_on && !pairs.is_empty();
        let mut bytes = vec![0x1b, PAIRS as u8];
        for slot in 0..PAIRS {
            let [a, b, mode] = pairs.get(slot).copied().unwrap_or_default();
            bytes.extend([slot as u8, a, b, mode, 0, 0]);
        }
        // Dwa ostatnie zera nie mieszczą się w raporcie.
        bytes.truncate(REPORT - 4);
        wire.send(&Packet::write(0, bytes).padded(REPORT))?;
        wire.send(&Packet::write(0, [0x1a, on as u8]).padded(REPORT))
    }

    /// `at_once` to największa liczba klawiszy w jednym poleceniu.
    fn send_keys(
        &self,
        wire: &mut dyn Wire,
        code: u8,
        at_once: usize,
        value: &[u8],
        accepts: fn(u8) -> bool,
    ) -> Result<(), Error> {
        let keys: Vec<u8> = SENSORS.into_iter().filter(|key| accepts(*key)).collect();
        keys.chunks(at_once).try_for_each(|keys| {
            let mut bytes = vec![code, keys.len() as u8];
            for key in keys {
                bytes.push(*key);
                bytes.extend(value);
            }
            wire.send(&Packet::write(0, bytes).padded(REPORT))
        })
    }

    fn write_keys(
        &self,
        wire: &mut dyn Wire,
        wanted: &Values,
        changed: &[Setting],
    ) -> Result<(), Error> {
        if let Some(travel) = chosen(wanted, changed, Setting::ActuationPoint) {
            let level = TRAVEL.iter().find(|(known, ..)| *known == travel);
            let (_, _, level) = level.ok_or(Error::Unavailable)?;
            self.send_keys(wire, 0x31, 20, level, |key| key != LEFT_WINDOWS)?;
        }
        if let Some(travel) = chosen(wanted, changed, Setting::RapidTriggerPress) {
            let tenths = (travel / 10).clamp(1, 40) as u8;
            self.send_keys(wire, 0x34, 30, &[tenths], |_| true)?;
        }
        if changed.contains(&Setting::RapidTrigger) {
            let on = wanted.is_on(Setting::RapidTrigger).unwrap_or(false);
            let mode = if on { 2 } else { 0 };
            self.send_keys(wire, 0x32, 30, &[mode], |_| true)?;
        }
        if changed.iter().any(is_snap_tap) {
            self.write_rapid_tap(wire, wanted)?;
        }
        Ok(())
    }
}

fn same_keys([a, b, _]: &Pair, keys: [u8; 2]) -> bool {
    keys == [*a, *b] || keys == [*b, *a]
}

impl Adjustable for ApexPro {
    /// Brak wartości oznacza inne oprogramowanie, więc nie ma czego ustawiać.
    fn describe(&self, reading: &Reading) -> Settings {
        let known = &reading.values;
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.profiles = boards::profiles(reading);
        let (Some(travel), Some(distance)) = (
            known.number(Setting::ActuationPoint),
            known.number(Setting::RapidTriggerPress),
        ) else {
            return settings;
        };
        let levels: Vec<_> = TRAVEL.iter().map(|(mm, label, _)| (*mm, *label)).collect();
        let levels: Arc<[Choice]> = Choice::list(&levels);
        let toggle = |setting| Input::Toggle(known.is_on(setting).unwrap_or(false));
        settings = settings
            .with(Setting::ActuationPoint, Input::choice(travel, &levels))
            .with(Setting::RapidTrigger, toggle(Setting::RapidTrigger))
            .with(
                Setting::RapidTriggerPress,
                Input::range(distance, 10..=400, 10, Unit::Travel),
            );
        for (pair, _) in SNAP_KEYS {
            let setting = Setting::SnapTap(pair);
            settings = settings.with(setting, toggle(setting));
        }
        settings
    }

    fn read(&self, wire: &mut dyn Wire) -> Result<Reading, Error> {
        if wire.release() != FIRMWARE {
            return Ok(Reading::default());
        }
        let points = most_common(&self.ask_keys::<2>(wire, 0xb1, 12)?);
        let modes = most_common(&self.ask_keys::<1>(wire, 0xb2, 30)?);
        let distances = most_common(&self.ask_keys::<1>(wire, 0xb4, 30)?);
        let (Some(point), Some([mode]), Some([distance])) = (points, modes, distances) else {
            return Err(Error::UnexpectedReply);
        };
        // Zero oznacza punkt spoza tabeli i pojawia się jako „Inne”.
        let level = TRAVEL.iter().find(|(_, _, level)| *level == point);
        let travel = level.map_or(0, |(travel, ..)| *travel);
        let (on, pairs) = self.rapid_tap(wire)?;
        let mut values = vec![
            (Setting::ActuationPoint, Value::Number(travel)),
            (Setting::RapidTrigger, Value::Toggle(mode == 2)),
            (
                Setting::RapidTriggerPress,
                Value::Number(distance as u32 * 10),
            ),
        ];
        for (snap, keys) in SNAP_KEYS {
            let wins = |pair: &Pair| same_keys(pair, keys) && pair[2] == LAST_WINS;
            let active = on && pairs.iter().any(wins);
            values.push((Setting::SnapTap(snap), Value::Toggle(active)));
        }
        Ok(Reading {
            values: values.into(),
            profile: boards::active_profile(wire)?,
            ..Default::default()
        })
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        wanted: &Values,
        changed: &[Setting],
    ) -> Result<(), Error> {
        if wire.release() != FIRMWARE {
            return Err(Error::Unavailable);
        }
        self.write_keys(wire, wanted, changed)
    }

    fn has_profiles(&self) -> bool {
        true
    }

    fn active_profile(&self, wire: &mut dyn Wire) -> Result<Option<u8>, Error> {
        if wire.release() != FIRMWARE {
            return Err(Error::Unavailable);
        }
        boards::active_profile(wire)
    }

    fn select_profile(&self, wire: &mut dyn Wire, number: u8) -> Result<(), Error> {
        if wire.release() != FIRMWARE {
            return Err(Error::Unavailable);
        }
        boards::select_profile(wire, number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::fake::Recorder;
    use crate::settings::{Action, perform};

    fn write(setting: Setting, value: Value) -> Action {
        Action::Write {
            wanted: vec![(setting, value)].into(),
            changed: vec![setting],
            shown_profile: None,
        }
    }

    fn sent(pid: u16, setting: Setting, value: Value) -> Vec<Packet> {
        let mut wire = Recorder::default();
        let keyboard = find(pid).unwrap();
        perform(keyboard, &mut wire, &write(setting, value)).unwrap();
        let battery = keyboard.codes.battery;
        wire.sent.retain(|packet| Some(packet.bytes[0]) != battery);
        wire.sent
    }

    #[test]
    fn every_magnetic_model_has_a_complete_table_that_fits_the_report() {
        for keyboard in &MAGNETIC {
            let table = keyboard.table();
            assert_eq!((table.levels.len(), table.keys.len()), (40, 68));
            assert!(crate::keyboards::find(keyboard.pid).is_some());
            assert!(3 + 1 + 68 * 3 <= keyboard.codes.length);
        }
    }

    #[test]
    fn each_connection_uses_its_own_codes() {
        let actuation = |pid| sent(pid, Setting::ActuationPoint, Value::Number(100)).remove(0);
        let wired = actuation(0x1628);
        assert!(wired.feature && wired.raw().len() == 645);
        assert_eq!(wired.bytes[..7], [0x38, 0x61, 68, 0, 4, 21, 18]);
        assert_eq!(actuation(0x1626).bytes[..6], [0x2f, 0, 68, 4, 23, 20]);
        assert_eq!(actuation(0x1644).bytes[..4], [0x6f, 0, 68, 4]);
        let trigger = |pid| sent(pid, Setting::RapidTrigger, Value::Toggle(true)).remove(0);
        assert_eq!(trigger(0x161e).bytes[..5], [0x38, 0x62, 68, 4, 2]);
        assert_eq!(trigger(0x1632).bytes[..4], [0x36, 68, 4, 1]);
        let tap = sent(0x1630, ONLY_PAIR, Value::Toggle(true)).remove(0);
        assert!(!tap.feature);
        assert_eq!(tap.bytes[..2], [0x57, 1]);
    }

    #[test]
    fn a_distance_outside_the_table_is_never_guessed() {
        let mut wire = Recorder::default();
        let action = write(Setting::ActuationPoint, Value::Number(410));
        let result = perform(find(0x1628).unwrap(), &mut wire, &action);
        assert_eq!(result, Err(Error::Unavailable));
        assert!(wire.sent.is_empty());
    }

    /// Odpowiada jak klawiatura: powtarza klawisze z pytania.
    struct Keyboard {
        firmware: u16,
        point: Level,
        pairs: Vec<Pair>,
        rapid_tap: bool,
        waiting: Option<Vec<u8>>,
        commands: Vec<Vec<u8>>,
    }

    impl Keyboard {
        fn new(firmware: u16) -> Self {
            Self {
                firmware,
                point: [50, 46],
                pairs: vec![[4, 7, 0], [30, 31, 1]],
                rapid_tap: false,
                waiting: None,
                commands: Vec::new(),
            }
        }

        fn records(asked: &[u8], width: usize, value: &[u8]) -> Vec<u8> {
            let mut reply = Vec::new();
            for record in asked[2..].chunks(1 + width).take(asked[1] as usize) {
                reply.push(record[0]);
                reply.extend(value);
            }
            reply.resize(REPORT, 0);
            reply
        }
    }

    impl Wire for Keyboard {
        fn send(&mut self, packet: &Packet) -> Result<(), Error> {
            let bytes = &packet.bytes;
            let mut reply = vec![0; REPORT];
            match bytes[0] {
                0xb1 => reply = Self::records(bytes, 2, &self.point),
                0xb2 => reply = Self::records(bytes, 1, &[0]),
                0xb4 => reply = Self::records(bytes, 1, &[2]),
                0x9a => reply[0] = self.rapid_tap as u8,
                0x9b => {
                    (reply[0], reply[2]) = (0x9b, 10);
                    for (n, pair) in self.pairs.iter().enumerate() {
                        reply[4 + 6 * n..7 + 6 * n].copy_from_slice(pair);
                    }
                }
                0xe2 => reply[0] = 3,
                command => {
                    match command {
                        0x31 => self.point = [bytes[3], bytes[4]],
                        0x1a => self.rapid_tap = bytes[1] == 1,
                        0x1b => {
                            let pair =
                                |n: usize| [bytes[3 + 6 * n], bytes[4 + 6 * n], bytes[5 + 6 * n]];
                            self.pairs = (0..9).map(pair).filter(|pair| pair[0] != 0).collect();
                        }
                        _ => {}
                    }
                    self.commands.push(bytes.clone());
                    return Ok(());
                }
            }
            self.waiting = Some(reply);
            Ok(())
        }

        fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.waiting.take())
        }

        fn release(&self) -> u16 {
            self.firmware
        }

        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn apex_pro_changes_every_key_and_saves_the_active_profile_once() {
        let mut keyboard = Keyboard::new(FIRMWARE);
        let action = Action::Write {
            wanted: vec![(Setting::ActuationPoint, Value::Number(40))].into(),
            changed: vec![Setting::ActuationPoint],
            shown_profile: Some(3),
        };
        let reading = perform(&ApexPro, &mut keyboard, &action).unwrap();
        assert_eq!(reading.profile, Some(3));
        assert_eq!(reading.values.number(Setting::ActuationPoint), Some(40));
        let codes: Vec<_> = keyboard
            .commands
            .iter()
            .map(|bytes| bytes[..2].to_vec())
            .collect();
        assert_eq!(
            codes,
            [[0x31, 20], [0x31, 20], [0x31, 20], [0x31, 7], [9, 3]]
        );
        let windows = |bytes: &Vec<u8>| bytes[2..].chunks(3).any(|key| key[0] == LEFT_WINDOWS);
        assert!(!keyboard.commands[..4].iter().any(windows));
    }

    #[test]
    fn apex_pro_refuses_changes_meant_for_another_profile() {
        let mut keyboard = Keyboard::new(FIRMWARE);
        let action = Action::Write {
            wanted: vec![(Setting::ActuationPoint, Value::Number(40))].into(),
            changed: vec![Setting::ActuationPoint],
            shown_profile: Some(1),
        };
        let result = perform(&ApexPro, &mut keyboard, &action);
        assert_eq!(result, Err(Error::ChangedMeanwhile));
        assert!(keyboard.commands.is_empty());
    }

    #[test]
    fn apex_pro_keeps_rapid_tap_pairs_it_does_not_show() {
        let mut keyboard = Keyboard::new(FIRMWARE);
        let forward = Setting::SnapTap(SnapPair::ForwardBack);
        let sides = Setting::SnapTap(SnapPair::LeftRight);
        let action = Action::Write {
            wanted: vec![
                (forward, Value::Toggle(true)),
                (sides, Value::Toggle(false)),
            ]
            .into(),
            changed: vec![forward],
            shown_profile: Some(3),
        };
        let reading = perform(&ApexPro, &mut keyboard, &action).unwrap();
        assert_eq!(keyboard.pairs, [[30, 31, 1], [0x1a, 0x16, 0]]);
        assert_eq!(reading.values.is_on(forward), Some(true));
        assert_eq!(reading.values.is_on(sides), Some(false));
        assert_eq!(keyboard.commands[0].len(), REPORT);
    }

    #[test]
    fn apex_pro_with_other_firmware_gets_no_commands() {
        let mut keyboard = Keyboard::new(0x0120);
        let reading = perform(&ApexPro, &mut keyboard, &Action::Read).unwrap();
        assert!(ApexPro.describe(&reading).is_empty());
        let action = write(Setting::ActuationPoint, Value::Number(40));
        let result = perform(&ApexPro, &mut keyboard, &action);
        assert_eq!(result, Err(Error::Unavailable));
        assert!(perform(&ApexPro, &mut keyboard, &Action::SelectProfile(1)).is_err());
        assert!(keyboard.commands.is_empty() && keyboard.waiting.is_none());
    }
}
