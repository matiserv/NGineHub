//! Stealth 600 Gen 3. Nadajnik przyjmuje zwykłe zapytania CoAP, opakowane
//! w pakiety układu Airoha i pocięte na raporty po 59 bajtów. Ten sam kanał
//! służy aktualizacji, więc wysyłamy tylko odczyt i zapis nazwanych ustawień.

use std::{
    fs::{File, OpenOptions},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use ngine_core::{
    adapters::UsbInstance,
    device::{Battery, Choice, Error, Input, Origin, Setting, Settings, Storage, Unit},
    hid::{self, HidDevice},
    protocols::reports::Port,
    t,
};
use serde_json::Value as Json;
use windows::Win32::{Devices::HumanInterfaceDevice::HidD_GetInputReport, Foundation::HANDLE};

use super::Family;

const OUTPUT: u8 = 0x06;
const INPUT: u8 = 0x07;
/// Raport ma numer, długość, znacznik i dane.
const REPORT: usize = 62;
const CHUNK: usize = REPORT - 3;

const GET: u8 = 0x01;
const PUT: u8 = 0x03;

const MICROPHONE: &str = "Mic";
const PROMPTS: &str = "Prm";
const STATUS: &str = "GSI";

/// Numery opcji uśpienia w kolejności, w jakiej podają je słuchawki.
const SLEEP: [u32; 5] = [0, 5, 10, 20, 30];

/// Grupa, klucz i ustawienie. Sterujemy tylko tym, co jest na tej liście.
const PERCENTS: [(&str, &str, Setting); 3] = [
    (MICROPHONE, "630", Setting::Sidetone),
    (MICROPHONE, "610", Setting::MicrophoneVolume),
    (PROMPTS, "c00", Setting::VoicePrompts),
];
const SLEEP_KEY: &str = "280";
const BATTERY_KEY: &str = "240";
const CHARGING_KEY: &str = "250";

/// Odpowiedzi trzeba odpytywać poleceniem odczytu raportu, tak jak robi to
/// Swarm II. Biblioteka HID nie ma go w Windows, stąd drugi uchwyt.
struct Polled {
    device: HidDevice,
    requests: File,
}

impl Polled {
    fn open(path: &str) -> Option<Self> {
        const SHARE_READ_AND_WRITE: u32 = 3;
        // Do samych pytań wystarcza uchwyt bez prawa odczytu i zapisu.
        let requests = OpenOptions::new()
            .access_mode(0)
            .share_mode(SHARE_READ_AND_WRITE)
            .open(path)
            .ok()?;
        let device = hid::open_path(path).ok()?;
        Some(Self { device, requests })
    }

    /// Błąd oznacza tu także brak nowych danych.
    fn ask(&self, id: u8) -> Option<Vec<u8>> {
        let mut report = vec![0; REPORT];
        report[0] = id;
        // SAFETY: bufor i uchwyt żyją do końca wywołania, a długość jest jego.
        let received = unsafe {
            HidD_GetInputReport(
                HANDLE(self.requests.as_raw_handle()),
                report.as_mut_ptr().cast(),
                REPORT as u32,
            )
        };
        (received && report[1] > 0).then_some(report)
    }
}

impl Port for Polled {
    fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
        Err(Error::Unavailable)
    }

    fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
        Err(Error::Unavailable)
    }

    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        hid::send(&self.device, report, false).map_err(|_| Error::Unavailable)
    }

    fn input(&mut self, id: u8, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        let until = Instant::now() + wait;
        loop {
            if let Some(report) = self.ask(id) {
                return Ok(Some(report));
            }
            if Instant::now() >= until {
                return Ok(None);
            }
            self.pause(Duration::from_millis(20));
        }
    }

    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// Pakiet Airoha: 5, rodzaj, długość razem z numerem i numer polecenia.
fn packet(message: &[u8]) -> Vec<u8> {
    let length = (message.len() as u16 + 2).to_le_bytes();
    let head = [0x05, 0x5a, length[0], length[1], 0x02, 0x99];
    [&head, message].concat()
}

fn send(port: &mut dyn Port, message: &[u8]) -> Result<(), Error> {
    for part in packet(message).chunks(CHUNK) {
        let mut report = [0; REPORT];
        report[0] = OUTPUT;
        report[1] = part.len() as u8;
        report[3..][..part.len()].copy_from_slice(part);
        port.send_output(&report)?;
    }
    Ok(())
}

/// Pytanie CoAP. Ścieżki są krótkie, więc wystarcza najprostszy zapis opcji.
fn request(code: u8, path: &str, body: &str) -> ([u8; 4], Vec<u8>) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    // Odpowiedź na pytanie sprzed ponownego uruchomienia ma inny znacznik.
    let start = std::process::id().wrapping_mul(0x9e37);
    let number = NEXT.fetch_add(1, Ordering::Relaxed).wrapping_add(start);
    let token = number.to_be_bytes();
    let mut message = vec![0x44, code, token[2], token[3]];
    message.extend(token);
    message.push(0xb0 | path.len() as u8);
    message.extend(path.bytes());
    if !body.is_empty() {
        // Opcja 12 z wartością 50 oznacza JSON, a FF zaczyna treść.
        message.extend([0x11, 50, 0xff]);
        message.extend(body.bytes());
    }
    (token, message)
}

struct Message<'a> {
    needs_receipt: bool,
    code: u8,
    number: [u8; 2],
    token: &'a [u8],
    body: &'a [u8],
}

fn message(bytes: &[u8]) -> Option<Message<'_>> {
    let (&[first, code, high, low], rest) = bytes.split_first_chunk()?;
    if first >> 6 != 1 {
        return None;
    }
    let (token, mut rest) = rest.split_at_checked(usize::from(first & 0x0f))?;
    let body = loop {
        let Some((&option, next)) = rest.split_first() else {
            break &[][..];
        };
        if option == 0xff {
            break next;
        }
        // Obie połówki bajtu mogą mieć ciąg dalszy w następnych.
        let mut next = next;
        let mut extended = |nibble: u8| {
            let (size, base) = match nibble {
                13 => (1, 13),
                14 => (2, 269),
                15 => return None,
                _ => (0, usize::from(nibble)),
            };
            let (more, after) = next.split_at_checked(size)?;
            next = after;
            Some(
                more.iter()
                    .fold(0, |sum, &byte| sum << 8 | usize::from(byte))
                    + base,
            )
        };
        extended(option >> 4)?;
        let length = extended(option & 0x0f)?;
        rest = next.get(length..)?;
    };
    Some(Message {
        needs_receipt: first >> 4 & 3 == 0,
        code,
        number: [high, low],
        token,
        body,
    })
}

/// Wyjmuje z bufora pierwszy cały pakiet z treścią CoAP.
fn next_message(buffer: &mut Vec<u8>) -> Option<Vec<u8>> {
    loop {
        // Po zgubionym raporcie szukamy początku następnego pakietu.
        let start = buffer.iter().position(|&byte| byte == 0x05)?;
        buffer.drain(..start);
        let &[_, kind, low, high, ..] = &buffer[..] else {
            return None;
        };
        let length = 4 + usize::from(u16::from_le_bytes([low, high]));
        if buffer.len() < length {
            return None;
        }
        let packet: Vec<_> = buffer.drain(..length).collect();
        if matches!(kind, 0x5b | 0x5d) && packet.get(4..6) == Some(&[0x02, 0x99]) {
            return Some(packet[6..].to_vec());
        }
    }
}

fn ask(port: &mut dyn Port, code: u8, path: &str, body: &str) -> Result<Vec<u8>, Error> {
    const ATTEMPTS: usize = 20;
    const REPLY: Duration = Duration::from_millis(100);
    let (token, question) = request(code, path, body);
    send(port, &question)?;
    let mut buffer = Vec::new();
    for _ in 0..ATTEMPTS {
        let Some(report) = port.input(INPUT, REPLY)? else {
            continue;
        };
        let length = report.get(1).copied().unwrap_or_default();
        buffer.extend(report.iter().skip(3).take(length.into()));
        while let Some(bytes) = next_message(&mut buffer) {
            let Some(answer) = message(&bytes) else {
                continue;
            };
            if answer.needs_receipt {
                let [high, low] = answer.number;
                send(port, &[0x60, 0, high, low])?;
            }
            if answer.token != token || answer.code == 0 {
                continue;
            }
            return match answer.code >> 5 {
                2 => Ok(answer.body.to_vec()),
                _ => Err(Error::UnexpectedReply),
            };
        }
    }
    Err(Error::Asleep)
}

/// Wartości jednej grupy. Słuchawki podają je jako tekst.
struct Group(Json);

impl Group {
    fn read(port: &mut dyn Port, name: &str) -> Result<Self, Error> {
        let body = ask(port, GET, name, "")?;
        serde_json::from_slice(&body)
            .map(Self)
            .map_err(|_| Error::UnexpectedReply)
    }

    fn number(&self, key: &str) -> Option<u32> {
        self.0.get("KVP")?.get(key)?.as_str()?.parse().ok()
    }

    /// Zero i liczby ponad sto oznaczają, że słuchawki nie znają stanu.
    fn battery(&self) -> Option<Battery> {
        let percent = u8::try_from(self.number(BATTERY_KEY)?).ok()?;
        (1..=100).contains(&percent).then(|| Battery {
            percent,
            charging: self.number(CHARGING_KEY).map(|state| state != 0),
        })
    }
}

fn sleep_choices() -> [(u32, &'static str); 5] {
    [
        (0, t!("device.off")),
        (5, "5 min"),
        (10, "10 min"),
        (20, "20 min"),
        (30, "30 min"),
    ]
}

pub struct Stealth600;

impl Family for Stealth600 {
    fn open(&self, usb: &UsbInstance) -> Result<Box<dyn Port>, Error> {
        let collections = hid::instance_collections(usb.vid, usb.pid, &usb.id)?;
        let info = collections.iter().find(|info| info.usage_page() == 0xff13);
        let path = info.and_then(|info| info.path().to_str().ok());
        let port = path.and_then(Polled::open).ok_or(Error::Unavailable)?;
        Ok(Box::new(port))
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let status = Group::read(port, STATUS)?;
        let microphone = Group::read(port, MICROPHONE)?;
        let prompts = Group::read(port, PROMPTS)?;
        let mut sheet = Settings::new(Storage::Device, Origin::Device);
        for (group, key, setting) in PERCENTS {
            let source = if group == MICROPHONE {
                &microphone
            } else {
                &prompts
            };
            if let Some(percent) = source.number(key).filter(|percent| *percent <= 100) {
                let input = Input::range(percent, 0..=100, 1, Unit::Percent);
                sheet = sheet.with(setting, input);
            }
        }
        let sleep = status.number(SLEEP_KEY);
        if let Some(minutes) = sleep.and_then(|code| SLEEP.get(code as usize)) {
            let choices = Choice::list(&sleep_choices());
            sheet = sheet.with(Setting::SleepTime, Input::choice(*minutes, &choices));
        }
        let battery = status.battery();
        sheet.battery_percent = battery.map(|battery| battery.percent);
        sheet.charging = battery.and_then(|battery| battery.charging);
        Ok(sheet)
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        for setting in after.changed_from(before) {
            let number = after.number(setting).ok_or(Error::NotConfirmed)?;
            let (key, value) = if setting == Setting::SleepTime {
                let code = SLEEP.iter().position(|minutes| *minutes == number);
                (SLEEP_KEY, code.ok_or(Error::NotConfirmed)?.to_string())
            } else {
                let known = PERCENTS.iter().find(|(.., other)| *other == setting);
                (known.ok_or(Error::NotConfirmed)?.1, number.to_string())
            };
            ask(port, PUT, "set_kvp", &format!(r#"{{"0x{key}":"{value}"}}"#))?;
        }
        Ok(())
    }

    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        Ok(Group::read(port, STATUS)?.battery())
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

    /// Słuchawki, które odpowiadają na te same zapytania co prawdziwe.
    fn react(state: &mut State, report: &[u8]) {
        let length = usize::from(report[1]);
        assert_eq!((report[0], report.len(), report[2]), (OUTPUT, REPORT, 0));
        let question = state.features.entry(0).or_default();
        question.extend(&report[3..3 + length]);
        let total = 4 + usize::from(u16::from_le_bytes([question[2], question[3]]));
        if question.len() < total {
            return;
        }
        let question = std::mem::take(question);
        assert_eq!(question[..2], [0x05, 0x5a]);
        let asked = &question[6..];
        if asked[0] == 0x60 {
            return;
        }
        let path_length = usize::from(asked[8] & 0x0f);
        let path = std::str::from_utf8(&asked[9..9 + path_length]).unwrap();
        let answer = |state: &State, group: u8| {
            let text = state.features[&group].clone();
            String::from_utf8(text).unwrap()
        };
        let (code, body) = match (asked[1], path) {
            (GET, MICROPHONE) => (0x45, answer(state, 1)),
            (GET, PROMPTS) => (0x45, answer(state, 2)),
            (GET, STATUS) => (0x45, answer(state, 3)),
            (PUT, "set_kvp") => {
                let body = &asked[9 + path_length + 3..];
                let Json::Object(pairs) = serde_json::from_slice(body).unwrap() else {
                    panic!("zapis to jeden obiekt");
                };
                for (key, value) in pairs {
                    let key = key.strip_prefix("0x").unwrap();
                    for group in 1..=3 {
                        let mut json: Json = serde_json::from_str(&answer(state, group)).unwrap();
                        if json["KVP"].get(key).is_some() {
                            json["KVP"][key] = value.clone();
                            state.features.insert(group, json.to_string().into_bytes());
                        }
                    }
                }
                (0x44, String::new())
            }
            other => panic!("nieznane zapytanie {other:?}"),
        };
        // Najpierw powiadomienie, o które nikt nie prosił.
        let notice = [&[0x40, 0x45, 9, 9, 0xff][..], br#"{"UP":"Mic"}"#].concat();
        let reply = [&[0x64, code], &asked[2..8], &[0xff], body.as_bytes()].concat();
        let mut stream = Vec::new();
        for message in [notice, reply] {
            let mut packet = packet(&message);
            packet[1] = 0x5d;
            stream.extend(packet);
        }
        for part in stream.chunks(CHUNK) {
            state
                .inputs
                .push_back([&[INPUT, part.len() as u8, 0], part].concat());
        }
    }

    fn headset() -> Fake {
        let fake = Fake::new(react);
        for (group, body) in [
            (1, r#"{"UP":"Mic","KVP":{"600":"0","610":"100","630":"0"}}"#),
            (2, r#"{"UP":"Prm","KVP":{"c00":"20"}}"#),
            (
                3,
                r#"{"UP":"GSI","KVP":{"220":"Stealth 600","240":"78","250":"0","280":"3"}}"#,
            ),
        ] {
            let body = body.as_bytes().to_vec();
            fake.0.borrow_mut().features.insert(group, body);
        }
        fake
    }

    #[test]
    fn settings_and_battery_come_from_the_headset() {
        let settings = Stealth600.read(&mut headset()).unwrap();
        assert_eq!(settings.number(Setting::Sidetone), Some(0));
        assert_eq!(settings.number(Setting::MicrophoneVolume), Some(100));
        assert_eq!(settings.number(Setting::VoicePrompts), Some(20));
        assert_eq!(settings.number(Setting::SleepTime), Some(20));
        assert_eq!(settings.battery_percent, Some(78));
        assert_eq!(settings.charging, Some(false));
    }

    #[test]
    fn a_change_is_written_and_read_back() {
        let mut fake = headset();
        let changes = [
            (Setting::Sidetone, Value::Number(45)),
            (Setting::SleepTime, Value::Number(5)),
        ];
        change(&Stealth600, &mut fake, &changes).unwrap();
        let state = fake.0.borrow();
        let text = |group: u8| String::from_utf8(state.features[&group].clone()).unwrap();
        assert!(text(1).contains(r#""630":"45""#));
        assert!(text(3).contains(r#""280":"1""#));
    }

    #[test]
    fn a_switched_off_headset_is_asleep() {
        assert_eq!(Stealth600.read(&mut Fake::default()), Err(Error::Asleep));
        let unknown = Group(serde_json::json!({ "KVP": { "240": "255" } }));
        assert_eq!(unknown.battery(), None);
    }

    #[test]
    fn broken_replies_never_panic() {
        let whole = packet(&[0x44, 0x45, 0, 1, 1, 2, 3, 4, 0xd1, 0, 7, 0xff, b'{', b'}']);
        for length in 0..whole.len() {
            let mut buffer = whole[..length].to_vec();
            assert_eq!(next_message(&mut buffer), None);
            message(&whole[whole.len() - length..]);
        }
        let mut noisy = [&[1, 2, 3][..], &whole].concat();
        noisy[4] = 0x5b;
        let bytes = next_message(&mut noisy).unwrap();
        let parsed = message(&bytes).unwrap();
        assert_eq!((parsed.token, parsed.body), (&[1, 2, 3, 4][..], &b"{}"[..]));
        assert!(message(&[0x44, 0x45, 0, 1, 1, 2, 3, 4, 0xf0]).is_none());
        // Długość krótsza niż numer polecenia.
        assert_eq!(next_message(&mut vec![5, 0x5b, 0, 0, 5]), None);
    }
}
