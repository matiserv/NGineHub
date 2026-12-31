//! Kontrolery z własnym protokołem. Bateria każdej marki ma swoje pytanie
//! i odpowiedź potwierdzone przez właściciela pada, a ustawienia opisują osobne
//! moduły. Źródła i licencje: docs/review-pads.md.

use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use ngine_core::{
    adapters::UsbInstance,
    device::{self, Battery, Connection, Error, Origin, Setting, Settings, Storage},
    gamepad::Gamepad,
    protocols::reports::{HidPort, Place, Port},
    t,
};

use super::{
    eight_bit_do, flydigi, game_sir,
    memory::{self, Image, Memory},
    nova, xinput,
};

/// Pad wysyła między odpowiedziami swój stan, więc czekamy na czas, a nie na
/// liczbę raportów.
const PATIENCE: Duration = Duration::from_millis(800);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brand {
    /// Ultimate 2 Wireless.
    EightBitDo,
    Vader5,
    Apex5,
    Apex6,
    Cyclone2,
    G7Pro8k,
    Nova2,
    NovaVision,
    SuperNova,
    Beitong,
    Shield,
    Ultimate3,
    Raikiri,
    Rainbow,
    LeadJoy,
}

/// Poziom, jeśli pad go podał. Kilka marek ukrywa go podczas ładowania.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Charge {
    percent: Option<u8>,
    is_charging: bool,
}

fn charge(percent: u8, is_charging: bool) -> Option<Charge> {
    (percent <= 100).then_some(Charge {
        percent: Some(percent),
        is_charging,
    })
}

const HIDDEN: Charge = Charge {
    percent: None,
    is_charging: true,
};

impl Brand {
    pub fn place(self) -> Place {
        let usages: &[_] = match self {
            Self::EightBitDo => &[(0xff7a, Some(1)), (0xffa0, Some(1))],
            Self::Vader5 | Self::Apex5 | Self::Apex6 | Self::SuperNova | Self::Ultimate3 => {
                &[(0xffa0, Some(1))]
            }
            Self::Cyclone2 | Self::G7Pro8k => &[(0xfff0, None)],
            Self::Nova2 | Self::NovaVision => &[(0xff7a, None)],
            Self::Beitong => &[(0x00ff, Some(3))],
            Self::Shield => &[(1, Some(5))],
            Self::Raikiri => &[(0xff03, Some(1))],
            Self::Rainbow => &[(0xff7a, Some(1))],
            Self::LeadJoy => &[(0xff80, Some(1))],
        };
        let interface = (self == Self::Beitong).then_some(1);
        Place { interface, usages }
    }

    /// Ustawienia, których zapis ktoś sprawdził na takim padzie.
    fn memory(self) -> Option<&'static dyn Memory> {
        Some(match self {
            Self::EightBitDo => &eight_bit_do::Ultimate2,
            Self::Vader5 => &flydigi::Kind::Vader5,
            Self::Apex5 => &flydigi::Kind::Apex5,
            Self::Cyclone2 => &game_sir::Kind::Cyclone2,
            Self::G7Pro8k => &game_sir::Kind::G7Pro8k,
            Self::Nova2 => &nova::Lite,
            Self::SuperNova => &nova::SuperNova,
            _ => return None,
        })
    }

    fn ask(self, port: &mut dyn Port) -> Result<Charge, Error> {
        match self {
            Self::EightBitDo => eight_bit_do(port),
            Self::Vader5 => flydigi_steps(port, 0, flydigi::Kind::Vader5.models(), 5),
            Self::Apex5 => flydigi_steps(port, 3, flydigi::Kind::Apex5.models(), 5),
            Self::Apex6 => flydigi_steps(port, 0, &[149, 150, 152, 153], 10),
            Self::Cyclone2 | Self::G7Pro8k => {
                let kind = match self {
                    Self::Cyclone2 => game_sir::Kind::Cyclone2,
                    _ => game_sir::Kind::G7Pro8k,
                };
                let (percent, is_charging) = game_sir::charge(port, kind)?;
                known(percent, is_charging)
            }
            Self::Nova2 | Self::NovaVision => {
                port.send_output(&[0, 1, 1])?;
                let is_reply = |data: &[u8]| data.len() >= 19 && data[0] == 1;
                let reply = port.matching(0, PATIENCE, &is_reply)?;
                nova_level(reply.ok_or(Error::Asleep)?[18])
            }
            Self::SuperNova => {
                port.send_output(&padded(32, &[7, 3, 0x0a, 1]))?;
                let is_reply = |data: &[u8]| {
                    data.len() >= 15
                        && data[0] == 6
                        && data[2..4] == [0x0a, 1]
                        && data[1] >= 14
                        && usize::from(data[1]) < data.len()
                };
                let reply = port.matching(6, PATIENCE, &is_reply)?;
                nova_level(reply.ok_or(Error::Asleep)?[13])
            }
            Self::Beitong => {
                port.send_output(&padded(64, &[2, 0x15]))?;
                let is_reply = |data: &[u8]| data.len() >= 5 && data[..2] == [2, 0x15];
                let reply = port.matching(2, PATIENCE, &is_reply)?;
                let reply = reply.ok_or(Error::Asleep)?;
                match (reply[2], reply[4]) {
                    (level @ 1..=100, state @ (0x50 | 0x51)) => charge(level, state == 0x51),
                    _ => None,
                }
                .ok_or(Error::UnexpectedReply)
            }
            Self::Shield => shield(port),
            Self::Ultimate3 => {
                port.send_output(&padded(64, &[0x81, 0x85, 0xc0]))?;
                let is_reply =
                    |data: &[u8]| data.len() >= 22 && [4, 5].contains(&data[1]) && data[4] == 0xc0;
                let reply = port.matching(2, PATIENCE, &is_reply)?;
                known(reply.ok_or(Error::Asleep)?[21], false)
            }
            Self::Raikiri => raikiri(port),
            Self::Rainbow => {
                port.send_output(&padded(65, &[0, 0xa5, 4, 4, 0xad]))?;
                let is_reply = |data: &[u8]| {
                    data.len() >= 6 && data[..3] == [0xa5, 6, 4] && data[5] == sum(&data[..5])
                };
                let reply = port.matching(0, PATIENCE, &is_reply)?;
                let reply = reply.ok_or(Error::Asleep)?;
                known(reply[3], reply[4] == 1)
            }
            Self::LeadJoy => lead_joy(port),
        }
    }
}

fn padded(length: usize, start: &[u8]) -> Vec<u8> {
    let mut report = start.to_vec();
    report.resize(length, 0);
    report
}

fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, byte| sum.wrapping_add(*byte))
}

/// Zero to pusta odpowiedź, a nie rozładowany pad: taki już by nie odpisał.
fn known(percent: u8, is_charging: bool) -> Result<Charge, Error> {
    match percent {
        0 => Err(Error::Asleep),
        _ => charge(percent, is_charging).ok_or(Error::UnexpectedReply),
    }
}

fn raikiri(port: &mut dyn Port) -> Result<Charge, Error> {
    const NOBODY: [u8; 3] = [0xb0, 0xff, 0xaa];
    port.send_output(&padded(64, &[0xb0, 0x12, 4]))?;
    let is_reply =
        |data: &[u8]| data.len() >= 11 && (data[..3] == NOBODY || data[..3] == [0xb0, 0x12, 4]);
    let reply = port.matching(0xb0, PATIENCE, &is_reply)?;
    match reply {
        Some(reply) if reply[..3] != NOBODY => known(reply[5], reply[10] == 1),
        _ => Err(Error::Asleep),
    }
}

/// Pytanie i odpowiedź to `A5 długość CC` i dane MessagePack.
fn lead_joy(port: &mut dyn Port) -> Result<Charge, Error> {
    const STATUS: u8 = 14;
    port.send_output(&padded(
        65,
        &[0, 0xa5, 8, 0xcc, 0x81, 0xa1, b'c', STATUS, 0x0c],
    ))?;
    let read = |data: &[u8]| {
        if data.first() != Some(&0xa5) || data.get(2) != Some(&0xcc) {
            return None;
        }
        let mut fields = Vec::new();
        pack(&data[3..], "", &mut fields)?;
        Some(fields)
    };
    let find = |fields: &[(String, i64)], name: &str| {
        let field = fields.iter().find(|(key, _)| key == name);
        field.map(|(_, value)| *value)
    };
    let is_reply =
        |data: &[u8]| read(data).is_some_and(|fields| find(&fields, "/c") == Some(STATUS.into()));
    let reply = port.matching(0, PATIENCE, &is_reply)?;
    let fields = reply.and_then(|reply| read(&reply)).ok_or(Error::Asleep)?;
    if find(&fields, "/e").is_some_and(|error| error != 0) {
        return Err(Error::UnexpectedReply);
    }
    let level = find(&fields, "/r/mb").ok_or(Error::UnexpectedReply)?;
    let level = u8::try_from(level).map_err(|_| Error::UnexpectedReply)?;
    known(level, find(&fields, "/r/cs") == Some(1))
}

/// Mała część MessagePack: mapy, krótkie nazwy i liczby. Zwraca resztę danych,
/// a liczby zapisuje ze ścieżką, np. `/r/mb`. Inny typ kończy odczyt.
fn pack<'a>(data: &'a [u8], path: &str, found: &mut Vec<(String, i64)>) -> Option<&'a [u8]> {
    const DEEPEST: usize = 4;
    let (&kind, mut rest) = data.split_first()?;
    let mut number = |value: i64| found.push((path.into(), value));
    match kind {
        0..=0x7f => number(kind.into()),
        0xe0.. => number((kind as i8).into()),
        0xc0 => {}
        0xc2 | 0xc3 => number((kind & 1).into()),
        0xcc | 0xd0 => {
            let (&value, next) = rest.split_first()?;
            number(value.into());
            rest = next;
        }
        0xcd | 0xd1 => {
            let (value, next) = rest.split_first_chunk::<2>()?;
            number(u16::from_be_bytes(*value).into());
            rest = next;
        }
        0xa0..=0xbf => rest = rest.get(usize::from(kind & 0x1f)..)?,
        0x80..=0x8f if path.matches('/').count() < DEEPEST => {
            for _ in 0..kind & 0x0f {
                let (&name, next) = rest.split_first()?;
                let length = matches!(name, 0xa0..=0xbf).then_some(usize::from(name & 0x1f))?;
                let (name, next) = next.split_at_checked(length)?;
                let name = std::str::from_utf8(name).ok()?;
                rest = pack(next, &format!("{path}/{name}"), found)?;
            }
        }
        _ => return None,
    }
    Some(rest)
}

/// 255 oznacza ładowanie bez poziomu, a zero pustą odpowiedź. Nova Vision
/// podaje poziom także na kablu i zaznacza ładowanie najstarszym bitem.
fn nova_level(level: u8) -> Result<Charge, Error> {
    match level {
        0xff => Ok(HIDDEN),
        _ => known(level & 0x7f, level & 0x80 != 0),
    }
}

fn flydigi_steps(port: &mut dyn Port, id: u8, models: &[u8], steps: u8) -> Result<Charge, Error> {
    const INFO: u8 = 1;
    port.send_output(&padded(32, &[id, 0x5a, 0xa5, INFO, 2, 0]))?;
    // Apex 5 numeruje odpowiedzi czwórką, a pozostałe nie mają numeru.
    let reply_id = if id == 0 { 0 } else { 4 };
    let skipped = usize::from(reply_id != 0);
    let is_reply = |data: &[u8]| {
        let data = data.get(skipped..).unwrap_or_default();
        data.len() >= 12 && data[..3] == [0x5a, 0xa5, INFO]
    };
    let reply = port.matching(reply_id, PATIENCE, &is_reply)?;
    let reply = reply.ok_or(Error::Asleep)?;
    let data = &reply[skipped..];
    let (state, step) = (data[11] >> 4, data[11] & 0x0f);
    if !models.contains(&data[5]) || data[6] > 2 || step > steps {
        return Err(Error::UnexpectedReply);
    }
    match state {
        0 => charge(step * (100 / steps), false).ok_or(Error::UnexpectedReply),
        1 => Ok(HIDDEN),
        2 => charge(100, false).ok_or(Error::UnexpectedReply),
        _ => Err(Error::UnexpectedReply),
    }
}

fn eight_bit_do(port: &mut dyn Port) -> Result<Charge, Error> {
    const LINK: [u8; 2] = [0x20, 1];
    const LEVEL: [u8; 2] = [0x21, 1];
    /// Tu zaczynają się dane, po nagłówku.
    const DATA: usize = 18;
    let mut ask = |name: [u8; 2], length: u8| {
        port.send_output(&padded(64, &[0x81, 4, name[0], name[1], 0, 0, length]))?;
        let is_reply =
            |data: &[u8]| data.len() >= DATA + 6 && data[..4] == [2, 4, 4, 0] && data[4..6] == name;
        port.matching(2, PATIENCE / 2, &is_reply)
    };
    if ask(LINK, 0)?.is_some_and(|reply| reply[DATA] == 0) {
        return Err(Error::Asleep);
    }
    let reply = ask(LEVEL, 6)?.ok_or(Error::Asleep)?;
    let level = reply[DATA] & 0x7f;
    let is_charging = reply[DATA] & 0x80 != 0 && level < 100;
    match level {
        0 => Err(Error::Asleep),
        _ if reply[6..8] != [6, 0] => Err(Error::UnexpectedReply),
        _ => charge(level, is_charging).ok_or(Error::UnexpectedReply),
    }
}

fn shield(port: &mut dyn Port) -> Result<Charge, Error> {
    const LEVEL: u8 = 7;
    const CHARGER: u8 = 0x3a;
    let mut ask = |name: u8| {
        port.send_output(&padded(33, &[4, name]))?;
        let is_reply = |data: &[u8]| data.len() >= 15 && data[..3] == [3, name, 0];
        port.matching(3, PATIENCE, &is_reply)
    };
    let level = ask(LEVEL)?.ok_or(Error::Asleep)?;
    // Bez napięcia odpowiedź jest pusta.
    if level[3..5] == [0, 0] {
        return Err(Error::Asleep);
    }
    let charger = ask(CHARGER)?;
    let is_charging = charger.is_some_and(|reply| reply[3] == 1 && reply[5] == 2);
    charge(level[14], is_charging).ok_or(Error::UnexpectedReply)
}

pub struct Radio {
    brand: Brand,
    usb: UsbInstance,
    /// Stan i wibracje podaje Windows. Shield nie jest zgodny z XInput.
    pad: Option<xinput::Pad>,
    /// Ostatni odczyt. Panel potrzebuje go, żeby pokazać kolory innego efektu.
    last: Mutex<Option<Image>>,
}

/// Pytanie i odpowiedź tworzą parę, także przy dwóch otwartych panelach.
fn turn() -> MutexGuard<'static, ()> {
    static BUS: Mutex<()> = Mutex::new(());
    BUS.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Radio {
    pub fn new(brand: Brand, usb: UsbInstance, pad: Option<xinput::Pad>) -> Self {
        Self {
            brand,
            usb,
            pad,
            last: Mutex::default(),
        }
    }

    fn open(&self) -> Result<HidPort, Error> {
        self.brand.place().open(&self.usb)
    }

    fn keep(&self, image: Option<Image>) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = image;
    }

    /// Bateria i ustawienia razem. Pad z nieznanym układem pamięci albo inną
    /// wersją oprogramowania ma dalej samą baterię.
    fn look(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let charge = self.brand.ask(port)?;
        let found = self
            .brand
            .memory()
            .map(|memory| (memory, memory.load(port)));
        let mut settings = Settings::new(Storage::UntilReconnected, Origin::Device);
        self.keep(None);
        match found {
            Some((memory, Ok(image))) => {
                settings = memory.describe(&image);
                self.keep(Some(image));
            }
            Some((_, Err(error))) => {
                let text = format!("{:?}: settings were not read: {error:?}", self.brand);
                ngine_core::trace::note("pads", text);
                let explained = t!("pad.notice.battery_only");
                settings.details = vec![(t!("pad.settings.title").into(), explained.into())];
            }
            None => {}
        }
        settings.battery_percent = charge.percent;
        settings.charging = Some(charge.is_charging);
        Ok(settings)
    }
}

impl Connection for Radio {
    fn gamepad(&self) -> Option<&dyn Gamepad> {
        self.pad.as_ref().map(|pad| pad as &dyn Gamepad)
    }

    fn read(&self) -> Result<Settings, Error> {
        let _turn = turn();
        self.look(&mut self.open()?)
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        let _turn = turn();
        let charge = self.brand.ask(&mut self.open()?)?;
        Ok(charge.percent.map(|percent| Battery {
            percent,
            charging: Some(charge.is_charging),
        }))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let memory = self.brand.memory().ok_or(Error::Unavailable)?;
        let _saving = device::exclusive(&self.usb.id)?;
        let _turn = turn();
        let image = memory::save(memory, self.open()?, &|| self.open(), before, after)?;
        let mut settings = memory.describe(&image);
        self.keep(Some(image));
        settings.battery_percent = before.battery_percent;
        settings.charging = before.charging;
        settings.confirm(before, after)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        let last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        match (changed, self.brand.memory(), &*last) {
            (Setting::Effect, Some(memory), Some(image)) => {
                memory::show_effect(memory, image, draft)
            }
            (Setting::Colour(_), Some(memory), Some(image)) => {
                memory::settle_colour(memory, image, changed, draft)
            }
            _ => memory::keep_order(changed, draft),
        }
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        let memory = self.brand.memory().ok_or(Error::Unavailable)?;
        let _saving = device::exclusive(&self.usb.id)?;
        let _turn = turn();
        let mut port = self.open()?;
        memory.select(&mut port, number)?;
        if memory.leaves() {
            memory::wait_for(&mut port, &|| self.open())?;
        }
        self.look(&mut port)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    struct Fake {
        replies: VecDeque<Vec<u8>>,
        sent: Vec<Vec<u8>>,
    }

    impl Port for Fake {
        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            panic!("bateria nie wymaga raportów funkcji")
        }
        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            panic!("bateria nie wymaga raportów funkcji")
        }
        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            self.sent.push(report.to_vec());
            Ok(())
        }
        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.replies.pop_front())
        }
        fn pause(&mut self, _: Duration) {}
    }

    fn ask(brand: Brand, replies: &[Vec<u8>]) -> (Result<Charge, Error>, Vec<Vec<u8>>) {
        let replies = replies.iter().cloned().collect();
        let mut port = Fake {
            replies,
            sent: Vec::new(),
        };
        (brand.ask(&mut port), port.sent)
    }

    fn at(length: usize, start: &[u8], place: usize, value: u8) -> Vec<u8> {
        let mut report = padded(length, start);
        report[place] = value;
        report
    }

    /// Apex 5 przez odbiornik, z opisu openflydigi (CC0).
    const APEX5: [u8; 32] = [
        0x04, 0x5a, 0xa5, 0x01, 0x01, 0x00, 0x80, 0x02, 0x00, 0x00, 0x00, 0x00, 0x05, 0x45, 0x01,
        0x00, 0x70, 0x45, 0x21, 0x31, 0x45, 0x25, 0x00, 0x00, 0x01, 0x28, 0x00, 0x00, 0x11, 0x31,
        0x1f, 0x00,
    ];

    #[test]
    fn flydigi_counts_steps_and_hides_the_level_while_charging() {
        let mut stream = APEX5;
        stream[3] = 0xef;
        let (found, sent) = ask(Brand::Apex5, &[stream.to_vec(), APEX5.to_vec()]);
        assert_eq!(found, known(100, false));
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0][..6], [3, 0x5a, 0xa5, 1, 2, 0]);
        let with = |place: usize, value| {
            let mut reply = APEX5;
            reply[place] = value;
            ask(Brand::Apex5, &[reply.to_vec()]).0
        };
        assert_eq!(with(12, 0x02), known(40, false));
        assert_eq!(with(12, 0x13), Ok(HIDDEN));
        assert_eq!(with(12, 0x25), known(100, false));
        for (place, value) in [(12, 0x06), (12, 0x35), (6, 130), (7, 9)] {
            assert_eq!(with(place, value), Err(Error::UnexpectedReply));
        }
        let vader = at(32, &[0x5a, 0xa5, 1, 1, 0, 130, 1], 11, 0x15);
        assert_eq!(ask(Brand::Vader5, &[vader]).0, Ok(HIDDEN));
        let apex6 = at(32, &[0x5a, 0xa5, 1, 1, 0, 150, 1], 11, 0x07);
        assert_eq!(ask(Brand::Apex6, &[apex6]).0, known(70, false));
    }

    #[test]
    fn eight_bit_do_asks_about_the_link_first() {
        let link = |value| at(64, &[2, 4, 4, 0, 0x20, 1, 1, 0], 18, value);
        let level = |value| at(64, &[2, 4, 4, 0, 0x21, 1, 6, 0], 18, value);
        let of = |value| ask(Brand::EightBitDo, &[link(1), level(value)]).0;
        assert_eq!(of(73), known(73, false));
        assert_eq!(of(0x80 | 41), known(41, true));
        assert_eq!(of(0x80 | 100), known(100, false));
        assert_eq!(of(0), Err(Error::Asleep));
        assert_eq!(of(101), Err(Error::UnexpectedReply));
        let (found, sent) = ask(Brand::EightBitDo, &[link(0), level(73)]);
        assert_eq!(found, Err(Error::Asleep));
        assert_eq!(sent.len(), 1);
        let (_, sent) = ask(Brand::EightBitDo, &[link(1), level(73)]);
        assert_eq!(sent[1][..8], [0x81, 4, 0x21, 1, 0, 0, 6, 0]);
    }

    #[test]
    fn game_sir_state_frames_are_not_an_answer() {
        let nova = |value| at(64, &[1, 0xf4, 0x96, 0x50, 3, 0x25], 18, value);
        let state = at(64, &[0xf4, 0], 18, 50);
        let (found, sent) = ask(Brand::Nova2, &[state.clone(), nova(0x49)]);
        assert_eq!(found, known(73, false));
        assert_eq!(sent, [[0, 1, 1]]);
        assert_eq!(ask(Brand::Nova2, &[nova(0xff)]).0, Ok(HIDDEN));
        assert_eq!(ask(Brand::Nova2, &[nova(0x80 | 94)]).0, known(94, true));
        assert_eq!(
            ask(Brand::Nova2, &[nova(0x80 | 101)]).0,
            Err(Error::UnexpectedReply)
        );
        assert_eq!(ask(Brand::Nova2, &[nova(0)]).0, Err(Error::Asleep));
        assert_eq!(ask(Brand::Nova2, &[state]).0, Err(Error::Asleep));

        let head = [6, 14, 0x0a, 1, 5, 1, 2, 0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6];
        let nova = |value| at(64, &head, 13, value);
        assert_eq!(ask(Brand::SuperNova, &[nova(0x60)]).0, known(96, false));
        let mut short = nova(0x60);
        short[1] = 5;
        assert_eq!(ask(Brand::SuperNova, &[short]).0, Err(Error::Asleep));
    }

    #[test]
    fn the_remaining_brands_check_the_whole_answer() {
        let of = |brand, reply: Vec<u8>| ask(brand, &[reply]).0;
        let three = |value| at(64, &[2, 5, 0, 0, 0xc0], 21, value);
        assert_eq!(of(Brand::Ultimate3, three(64)), known(64, false));
        assert_eq!(of(Brand::Ultimate3, three(0)), Err(Error::Asleep));
        assert_eq!(
            of(Brand::Ultimate3, three(101)),
            Err(Error::UnexpectedReply)
        );

        let raikiri = |charger| at(64, &[0xb0, 0x12, 4, 0, 0, 0x60], 10, charger);
        assert_eq!(of(Brand::Raikiri, raikiri(0)), known(96, false));
        assert_eq!(of(Brand::Raikiri, raikiri(1)), known(96, true));
        let nobody = padded(64, &[0xb0, 0xff, 0xaa]);
        assert_eq!(of(Brand::Raikiri, nobody), Err(Error::Asleep));

        let rainbow = |sum| padded(64, &[0xa5, 6, 4, 79, 1, sum]);
        assert_eq!(of(Brand::Rainbow, rainbow(0xff)), known(79, true));
        assert_eq!(of(Brand::Rainbow, rainbow(0xfe)), Err(Error::Asleep));
    }

    #[test]
    fn lead_joy_answers_in_message_pack() {
        // {c: 14, r: {mb: 26, cs: 1}}
        let head = [0xa5, 15, 0xcc, 0x82, 0xa1, b'c', 14, 0xa1, b'r', 0x82];
        let body = |level: &[u8]| {
            let fields = [
                &head[..],
                &[0xa2, b'm', b'b'],
                level,
                &[0xa2, b'c', b's', 1],
            ];
            ask(Brand::LeadJoy, &[padded(64, &fields.concat())])
        };
        let (found, sent) = body(&[26]);
        assert_eq!(found, known(26, true));
        assert_eq!(
            sent[0][..9],
            [0, 0xa5, 8, 0xcc, 0x81, 0xa1, 0x63, 0x0e, 0x0c]
        );
        assert_eq!(body(&[0xcc, 200]).0, Err(Error::UnexpectedReply));
        assert_eq!(body(&[0xc0]).0, Err(Error::UnexpectedReply));
        // Inny typ albo urwane dane nie są odpowiedzią.
        assert_eq!(body(&[0xca]).0, Err(Error::Asleep));
        let cut = ask(Brand::LeadJoy, &[head[..6].to_vec()]).0;
        assert_eq!(cut, Err(Error::Asleep));
        let deep = [&[0xa5, 0, 0xcc][..], &[0x81, 0xa1, b'a'].repeat(20)].concat();
        assert_eq!(ask(Brand::LeadJoy, &[deep]).0, Err(Error::Asleep));
    }

    #[test]
    fn beitong_and_shield_check_the_whole_answer() {
        let beitong = |bytes: &[u8]| ask(Brand::Beitong, &[padded(64, bytes)]).0;
        assert_eq!(beitong(&[2, 0x15, 0x58, 0, 0x50, 1]), known(88, false));
        assert_eq!(beitong(&[2, 0x15, 0x60, 0, 0x51]), known(96, true));
        assert_eq!(beitong(&[2, 0x25, 0x58, 0, 0x50]), Err(Error::Asleep));
        assert_eq!(
            beitong(&[2, 0x15, 0x58, 0, 0x52]),
            Err(Error::UnexpectedReply)
        );
        assert_eq!(beitong(&[2, 0x15]), Err(Error::UnexpectedReply));

        let level = |volts, value| at(33, &[3, 7, 0, volts, 0x0f], 14, value);
        let charger = |state| padded(33, &[3, 0x3a, 0, 1, 2, state]);
        let shield = |level, charger| ask(Brand::Shield, &[level, charger]).0;
        assert_eq!(shield(level(0x6e, 81), charger(2)), known(81, true));
        assert_eq!(shield(level(0x6e, 81), charger(3)), known(81, false));
        assert_eq!(
            shield(level(0x6e, 101), charger(1)),
            Err(Error::UnexpectedReply)
        );
        let empty = padded(33, &[3, 7, 0]);
        assert_eq!(shield(empty, charger(1)), Err(Error::Asleep));
    }
}
