//! Odpytywanie myszy, z których poza nim czytamy tylko stan.
//!
//! Zapis dostały wyłącznie połączenia, na których ktoś sprawdził go na
//! prawdziwej myszy. Pozostałe pokazują samą wartość albo nic. Opisy i źródła:
//! docs/review-aim.md.

use std::{
    sync::{Mutex, PoisonError},
    time::Duration,
};

use ngine_core::{
    device::{Battery, Choice, Error, Input, Setting, Settings},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
};

use super::{
    Family, lamzu, sheet,
    telemetry::{Status, keychron_request},
    verified_edits,
};

#[cfg(test)]
mod tests;

pub struct Polling {
    status: Status,
    /// Ostatnio wysłana wartość, gdy mysz sama jej nie podaje.
    sent: Mutex<Option<u32>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Rate {
    /// Odczytane i zmienialne: wartość i dozwolone częstotliwości.
    Stored(u32, Vec<u32>),
    /// Odczytane, ale nikt nie sprawdził zapisu na tym modelu.
    Shown(u32),
    /// Mysz przyjmuje zmianę, ale nie mówi, co ma ustawione.
    Silent,
}

impl Polling {
    pub fn new(status: Status) -> Self {
        Self {
            status,
            sent: Mutex::default(),
        }
    }

    fn sent(&self) -> std::sync::MutexGuard<'_, Option<u32>> {
        self.sent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn rate(&self, port: &mut dyn Port) -> Result<Rate, Error> {
        match self.status {
            Status::Sora(true) | Status::Delux(true) => Ok(Rate::Silent),
            Status::Sora(false) => kmart::read(port),
            Status::Incott(radio) => incott::read(port, radio),
            Status::Rapoo(pid) => rapoo::read(port, pid),
            Status::Redragon(pid) => redragon::read(port, pid),
            Status::Mirage(radio) => mirage::read(port, radio),
            Status::Keychron(pid) => keychron::read(port, pid),
            Status::M5 => m5(port),
            Status::WlMouse => lamzu::wl_rate(port).map(Rate::Shown),
            _ => Err(Error::Unavailable),
        }
    }

    /// Te myszy zgłaszają baterię tylko wtedy, gdy ktoś nimi rusza. Na pytanie
    /// o odpytywanie odpowiadają od razu, więc karta nie czeka na ruch.
    fn answers_before_status(&self) -> bool {
        matches!(self.status, Status::Incott(_) | Status::Rapoo(_))
    }

    fn describe(&self, mut settings: Settings, rate: Rate) -> Settings {
        match rate {
            Rate::Stored(hertz, offered) => {
                settings.with(Setting::PollingRate, choice(hertz, &offered))
            }
            Rate::Shown(hertz) => {
                settings
                    .details
                    .push((Setting::PollingRate.label(), format!("{hertz} Hz")));
                settings
            }
            Rate::Silent => {
                let hertz = self.sent().unwrap_or(1000);
                settings.not_reported.push(Setting::PollingRate);
                settings.with(Setting::PollingRate, mouse::polling_rate(hertz, 1000))
            }
        }
    }
}

fn choice(hertz: u32, offered: &[u32]) -> Input {
    let list: Vec<_> = mouse::RATES
        .into_iter()
        .filter(|(rate, _)| offered.contains(rate))
        .collect();
    Input::choice(hertz, &Choice::list(&list))
}

impl Family for Polling {
    fn place(&self) -> Place {
        self.status.place()
    }

    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        self.status.battery(port)
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let first = self.answers_before_status();
        let early = if first { self.rate(port).ok() } else { None };
        let settings = match self.status.read(port) {
            Err(Error::Asleep) if early.is_some() => sheet(None),
            other => other?,
        };
        // Bez odpytywania karta nadal pokazuje baterię.
        let rate = if first { early } else { self.rate(port).ok() };
        Ok(match rate {
            Some(rate) => self.describe(settings, rate),
            None => settings,
        })
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let now = self.read(port)?;
        let edits = verified_edits(&now, before, after)?;
        match edits.as_slice() {
            [] => return Ok(()),
            [Setting::PollingRate] => {}
            _ => return Err(Error::Unavailable),
        }
        let hertz = after
            .number(Setting::PollingRate)
            .ok_or(Error::UnexpectedReply)?;
        match self.status {
            Status::Sora(_) | Status::Delux(true) => {
                kmart::write(port, hertz)?;
                *self.sent() = Some(hertz);
                Ok(())
            }
            Status::Incott(_) => incott::write(port, hertz),
            Status::Rapoo(pid) => rapoo::write(port, pid, hertz),
            Status::Redragon(pid) => redragon::write(port, pid, hertz),
            Status::Mirage(radio) => mirage::write(port, radio, hertz),
            Status::Keychron(pid) => keychron::write(port, pid, hertz),
            _ => Err(Error::Unavailable),
        }
    }
}

/// Ninjutso Sora V1 i Delux M800 Pro: raport Feature `0C`.
mod kmart {
    use super::*;

    const RATES: [(u32, u8); 4] = [(125, 8), (250, 4), (500, 2), (1000, 1)];
    const OFFERED: [u32; 4] = [125, 250, 500, 1000];
    const WRITE: u8 = 0x07;
    /// Tylko Sora i tylko na kablu. Odbiornik odsyła samo pytanie.
    const READ: u8 = 0x27;
    /// Odpowiedź powtarza ten bajt, więc nie pomylimy jej z poprzednią.
    const SEQUENCE: u8 = 0x5a;

    fn exchange(port: &mut dyn Port, command: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
        let mut request = [0; 33];
        request[..5].copy_from_slice(&[12, 1, command, 0, SEQUENCE]);
        if !data.is_empty() {
            request[5..7].copy_from_slice(&[1, data.len() as u8]);
            request[7..7 + data.len()].copy_from_slice(data);
        }
        port.send_feature(&request)?;
        port.pause(Duration::from_millis(40));
        let reply = port.feature(12, 33)?;
        if reply.len() < 8
            || reply[..3] != [12, 1, command]
            || reply[4] != SEQUENCE
            || reply[5] != 1
        {
            return Err(Error::UnexpectedReply);
        }
        Ok(reply)
    }

    pub fn read(port: &mut dyn Port) -> Result<Rate, Error> {
        let reply = exchange(port, READ, &[])?;
        if reply[6] == 0 {
            return Err(Error::Unavailable);
        }
        let hertz = mouse::rate_from_code(&RATES, reply[7]).ok_or(Error::UnexpectedReply)?;
        Ok(Rate::Stored(hertz, OFFERED.to_vec()))
    }

    /// Odpowiedź znaczy tylko tyle, że odbiornik przyjął raport.
    pub fn write(port: &mut dyn Port, hertz: u32) -> Result<(), Error> {
        let code = mouse::rate_code(&RATES, hertz).ok_or(Error::UnexpectedReply)?;
        exchange(port, WRITE, &[code])
            .map(drop)
            .map_err(|_| Error::NotConfirmed)
    }
}

/// Incott G23 V2 Pro: raport Feature `09`.
mod incott {
    use super::*;

    const RATES: [(u32, u8); 7] = [
        (1000, 0),
        (500, 1),
        (250, 2),
        (125, 3),
        (8000, 4),
        (4000, 5),
        (2000, 6),
    ];
    const WRITE: u8 = 0x01;
    const READ: u8 = 0x81;
    const SETTLE: Duration = Duration::from_millis(50);

    fn send(port: &mut dyn Port, command: u8, value: u8) -> Result<(), Error> {
        port.send_feature(&[9, command, value, 0, 0, 0, 0, 0, 0])
    }

    fn code(port: &mut dyn Port) -> Result<u8, Error> {
        let size = port.feature_size(9).ok_or(Error::Unavailable)?;
        // Mysz trzyma ostatnią odpowiedź, dopóki ktoś jej nie odbierze.
        let _ = port.feature(9, size);
        send(port, READ, 0)?;
        for _ in 0..10 {
            port.pause(SETTLE);
            if let Ok(reply) = port.feature(9, size)
                && let [9, READ, code, ..] = reply[..]
            {
                return Ok(code);
            }
        }
        Err(Error::Asleep)
    }

    pub fn read(port: &mut dyn Port, radio: bool) -> Result<Rate, Error> {
        let hertz = mouse::rate_from_code(&RATES, code(port)?).ok_or(Error::UnexpectedReply)?;
        // Na kablu ta mysz nie przekracza 1000 Hz.
        let highest = if radio { 8000 } else { 1000 };
        let offered = mouse::RATES.map(|(rate, _)| rate);
        Ok(Rate::Stored(
            hertz,
            offered
                .into_iter()
                .filter(|rate| *rate <= highest)
                .collect(),
        ))
    }

    pub fn write(port: &mut dyn Port, hertz: u32) -> Result<(), Error> {
        let wanted = mouse::rate_code(&RATES, hertz).ok_or(Error::UnexpectedReply)?;
        send(port, WRITE, wanted)?;
        port.pause(SETTLE);
        Ok(())
    }
}

/// Rapoo VT2: rejestry pod adresami, osobne dla każdego z ośmiu profili.
mod rapoo {
    use super::*;

    const RATES: [(u32, u8); 7] = [
        (125, 0x08),
        (250, 0x04),
        (500, 0x02),
        (1000, 0x01),
        (2000, 0x84),
        (4000, 0x82),
        (8000, 0x81),
    ];
    const PROFILE: u32 = 0x010c;
    const RATE: u32 = 0x0880;
    const PROFILE_STEP: u32 = 0x400;

    const fn is_radio(pid: u16) -> bool {
        matches!(pid, 0x1422 | 0x1423)
    }

    /// Zapis sprawdzono na VT2. VT2 Max ma te same rejestry według programu
    /// producenta, ale nikt nie potwierdził tego na myszy.
    const fn is_confirmed(pid: u16) -> bool {
        matches!(pid, 0x4622 | 0x1422)
    }

    fn exchange(
        port: &mut dyn Port,
        pid: u16,
        address: u32,
        length: u8,
        data: &[u8],
    ) -> Result<Vec<u8>, Error> {
        let size = port.feature_size(8).ok_or(Error::Unavailable)?;
        let link = if is_radio(pid) { 0xa5 } else { 0xff };
        let command = if data.is_empty() { 0xa4 } else { 0xa5 };
        let mut request = vec![6, link, command, length];
        request.extend(address.to_le_bytes());
        request.extend(data);
        port.send_output(&request)?;
        for attempt in 0..5 {
            port.pause(Duration::from_millis(if attempt == 0 { 10 } else { 100 }));
            let reply = port.feature(8, size)?;
            // Drugi bajt: 1 to gotowe, 2 to zajęte.
            if reply.starts_with(&[8, 1]) {
                let wanted = if data.is_empty() { length as usize } else { 0 };
                return reply
                    .get(5..5 + wanted)
                    .map(<[u8]>::to_vec)
                    .ok_or(Error::UnexpectedReply);
            }
        }
        Err(Error::Asleep)
    }

    fn address(port: &mut dyn Port, pid: u16) -> Result<u32, Error> {
        match exchange(port, pid, PROFILE, 1, &[])?[0] {
            profile @ 0..=7 => Ok(RATE + PROFILE_STEP * u32::from(profile)),
            _ => Err(Error::UnexpectedReply),
        }
    }

    pub fn read(port: &mut dyn Port, pid: u16) -> Result<Rate, Error> {
        let address = address(port, pid)?;
        let code = exchange(port, pid, address, 6, &[])?[0];
        let hertz = mouse::rate_from_code(&RATES, code).ok_or(Error::UnexpectedReply)?;
        Ok(if is_confirmed(pid) {
            Rate::Stored(hertz, mouse::RATES.map(|(rate, _)| rate).to_vec())
        } else {
            Rate::Shown(hertz)
        })
    }

    pub fn write(port: &mut dyn Port, pid: u16, hertz: u32) -> Result<(), Error> {
        if !is_confirmed(pid) {
            return Err(Error::Unavailable);
        }
        let code = mouse::rate_code(&RATES, hertz).ok_or(Error::UnexpectedReply)?;
        let address = address(port, pid)?;
        exchange(port, pid, address, 1, &[code]).map(drop)
    }
}

/// Redragon na układzie Compx: para bajtów pod adresem zero.
mod redragon {
    use super::*;
    use crate::protocols::telemetry::compx;

    const RATES: [(u32, u8); 4] = [(1000, 1), (500, 2), (250, 4), (125, 8)];
    const OFFERED: [u32; 4] = [125, 250, 500, 1000];
    /// Obie liczby w polu dają razem tyle.
    const PAIR: u8 = 0x55;
    const HELLO: u8 = 0x01;
    const PROGRAM: u8 = 0x02;
    const CONNECTED: u8 = 0x03;
    const WRITE: u8 = 0x07;
    const READ: u8 = 0x08;

    /// Zapis sprawdzono tylko na M719RGB Pro. Pamięć M991 ma ten sam układ,
    /// ale nikt do niej nie pisał.
    const fn is_confirmed(pid: u16) -> bool {
        matches!(pid, 0xfa7e | 0xfab0)
    }

    const fn is_radio(pid: u16) -> bool {
        matches!(pid, 0xfa7e | 0xfa07)
    }

    fn awake(port: &mut dyn Port, pid: u16) -> Result<(), Error> {
        if is_radio(pid) && compx(port, CONNECTED, &[])?[6] != 1 {
            return Err(Error::Asleep);
        }
        Ok(())
    }

    pub fn read(port: &mut dyn Port, pid: u16) -> Result<Rate, Error> {
        awake(port, pid)?;
        let reply = compx(port, READ, &[0, 0])?;
        let (code, rest) = (reply[6], reply[7]);
        if reply[3..6] != [0, 0, 2] || code.wrapping_add(rest) != PAIR {
            return Err(Error::UnexpectedReply);
        }
        let hertz = mouse::rate_from_code(&RATES, code).ok_or(Error::UnexpectedReply)?;
        Ok(if is_confirmed(pid) {
            Rate::Stored(hertz, OFFERED.to_vec())
        } else {
            Rate::Shown(hertz)
        })
    }

    pub fn write(port: &mut dyn Port, pid: u16, hertz: u32) -> Result<(), Error> {
        if !is_confirmed(pid) {
            return Err(Error::Unavailable);
        }
        let code = mouse::rate_code(&RATES, hertz).ok_or(Error::UnexpectedReply)?;
        awake(port, pid)?;
        // Inne marki na tym układzie odpowiadają na powitanie inaczej.
        let hello = compx(port, HELLO, &[0x17, 0x2a, 0x3d, 0x50])?;
        if hello[6..10] != [0x46, 0x91, 0x07, 0x57] {
            return Err(Error::OtherModel);
        }
        compx(port, PROGRAM, &[1])?;
        // Zajęta mysz nie odpowiada na zapis, więc ponawiamy go kilka razy.
        let mut written = Err(Error::NotConfirmed);
        for _ in 0..4 {
            written = compx(port, WRITE, &[code, PAIR - code]).map(drop);
            port.pause(Duration::from_millis(15));
            if written.is_ok() {
                break;
            }
        }
        let closed = compx(port, PROGRAM, &[0]).map(drop);
        written.and(closed)
    }
}

/// Redragon Mirage M690 Pro: cały blok ustawień, a za nim blok przycisków.
mod mirage {
    use super::*;
    use crate::protocols::telemetry::mirage as command;

    const RATES: [(u32, u8); 4] = [(125, 1), (250, 2), (500, 3), (1000, 4)];
    const OFFERED: [u32; 4] = [125, 250, 500, 1000];
    const REPORT: usize = 520;
    const RATE: usize = 10;
    const MODEL: (usize, u8) = (9, 0x13);
    const END: u8 = 0xa5;
    const LENGTH: usize = 3;

    /// Kabel i odbiornik mają osobne ustawienia i osobne numery bloków.
    struct Block {
        command: u8,
        length: usize,
    }

    const fn blocks(radio: bool) -> (Block, Block) {
        let bank = if radio { 0x20 } else { 0x10 };
        (
            Block {
                command: bank | 1,
                length: 154,
            },
            Block {
                command: bank | 2,
                length: 88,
            },
        )
    }

    fn fetch(port: &mut dyn Port, block: &Block) -> Result<Vec<u8>, Error> {
        port.send_feature(&[5, block.command, 0, 0, 0, 0, 0, 0])?;
        port.pause(Duration::from_millis(60));
        let mut data = port.feature(8, REPORT)?;
        if data.len() < block.length || data[..2] != [8, block.command] {
            return Err(Error::UnexpectedReply);
        }
        data.truncate(block.length);
        Ok(data)
    }

    fn settings(port: &mut dyn Port, radio: bool) -> Result<Vec<u8>, Error> {
        let data = fetch(port, &blocks(radio).0)?;
        if data[data.len() - 2] != END || data[MODEL.0] != MODEL.1 {
            return Err(Error::OtherModel);
        }
        Ok(data)
    }

    pub fn read(port: &mut dyn Port, radio: bool) -> Result<Rate, Error> {
        let code = settings(port, radio)?[RATE] & 0x0f;
        let hertz = mouse::rate_from_code(&RATES, code).ok_or(Error::UnexpectedReply)?;
        Ok(Rate::Stored(hertz, OFFERED.to_vec()))
    }

    fn store(port: &mut dyn Port, data: &[u8], end: Option<u8>) -> Result<(), Error> {
        let mut report = [0; REPORT];
        report[..data.len()].copy_from_slice(data);
        report[LENGTH] = (data.len() - 8) as u8;
        if let Some(end) = end {
            report[data.len()] = end;
        }
        port.send_feature(&report)?;
        port.pause(Duration::from_millis(200));
        Ok(())
    }

    pub fn write(port: &mut dyn Port, radio: bool, hertz: u32) -> Result<(), Error> {
        let code = mouse::rate_code(&RATES, hertz).ok_or(Error::UnexpectedReply)?;
        // Odbiornik przyjmuje zapis także dla uśpionej myszy, a ona go potem
        // cofa. Dlatego połączenie sprawdzamy tuż przed zapisem.
        if radio && command(port, 0x80)?[2] != 1 {
            return Err(Error::Asleep);
        }
        let mut data = settings(port, radio)?;
        let buttons = fetch(port, &blocks(radio).1)?;
        // Pustych przycisków nie odsyłamy, bo mysz przestałaby klikać.
        if buttons[8..].iter().all(|&byte| byte == 0) {
            return Err(Error::UnexpectedReply);
        }
        data[RATE] = (data[RATE] & 0xf0) | code;
        store(port, &data, None)?;
        // Program producenta po ustawieniach zawsze odsyła też przyciski.
        store(port, &buttons, Some(END))?;
        // Długość w nagłówku ma znaczenie tylko przy zapisie.
        let same = |found: &[u8], sent: &[u8]| found[LENGTH + 1..] == sent[LENGTH + 1..];
        if same(&settings(port, radio)?, &data) && same(&fetch(port, &blocks(radio).1)?, &buttons) {
            Ok(())
        } else {
            Err(Error::NotConfirmed)
        }
    }
}

/// Keychron M6 i pokrewne. Mysz trzyma listę prędkości i numer wybranej,
/// osobny dla kabla i odbiornika.
mod keychron {
    use super::*;

    const RATES: [u32; 6] = [125, 500, 1000, 2000, 4000, 8000];
    const QUERY: u8 = 0xb3;
    const CONTROL: u8 = 0xb5;
    const STATUS: u8 = 0x06;
    const VERSION: u8 = 0x02;
    const WRITE: u8 = 0x41;
    const ACKNOWLEDGED: u8 = 0xe4;
    /// Od tej wersji protokołu możliwości podaje pytanie o wersję.
    const NEWER: u16 = 6;
    /// Osobne listy dla obu połączeń. Tego zapisu nikt nie sprawdził.
    const SEPARATE: u8 = 0x02;

    #[derive(Debug, PartialEq, Eq)]
    pub struct Gears {
        pub level: usize,
        /// Numery z `RATES` w kolejności z myszy.
        pub table: Vec<u8>,
    }

    /// Wszystkie odczyty i ten zapis sprawdzono tylko na M6.
    const fn is_confirmed(pid: u16) -> bool {
        matches!(pid, 0xd060 | 0xd029)
    }

    pub fn gears(status: &[u8], radio: bool) -> Result<Gears, Error> {
        let count = usize::from(status[49]);
        let level = usize::from(status[2 + usize::from(radio)] >> 4);
        let table = &status[43..49];
        if !(1..=table.len()).contains(&count) || level >= count {
            return Err(Error::UnexpectedReply);
        }
        let table = table[..count].to_vec();
        if table.iter().any(|&index| usize::from(index) >= RATES.len()) {
            return Err(Error::UnexpectedReply);
        }
        Ok(Gears { level, table })
    }

    fn fetch(port: &mut dyn Port, pid: u16) -> Result<Gears, Error> {
        if !matches!(pid, 0xd029 | 0xd060 | 0xd048 | 0xd049) {
            return Err(Error::Unavailable);
        }
        let radio = pid == 0xd029;
        let reply = keychron_request(port, QUERY, &[STATUS])?;
        let status = reply.get(1..62).ok_or(Error::UnexpectedReply)?;
        let about = keychron_request(port, CONTROL, &[VERSION, radio.into()])?;
        let about = about.get(1..17).ok_or(Error::UnexpectedReply)?;
        let features = if u16::from_le_bytes([about[1], about[2]]) >= NEWER {
            about[13]
        } else {
            status[60]
        };
        if features & SEPARATE != 0 {
            return Err(Error::Unavailable);
        }
        gears(status, radio)
    }

    pub fn read(port: &mut dyn Port, pid: u16) -> Result<Rate, Error> {
        let Gears { level, table } = fetch(port, pid)?;
        let hertz = |index: u8| RATES[usize::from(index)];
        Ok(if is_confirmed(pid) {
            let offered = table.iter().map(|&index| hertz(index)).collect();
            Rate::Stored(hertz(table[level]), offered)
        } else {
            Rate::Shown(hertz(table[level]))
        })
    }

    pub fn write(port: &mut dyn Port, pid: u16, hertz: u32) -> Result<(), Error> {
        if !is_confirmed(pid) {
            return Err(Error::Unavailable);
        }
        let Gears { table, .. } = fetch(port, pid)?;
        let level = table
            .iter()
            .position(|&index| RATES[usize::from(index)] == hertz)
            .ok_or(Error::UnexpectedReply)? as u8;
        // Program producenta wpisuje ten sam numer dla kabla i odbiornika.
        let mut request = [0; 21];
        request[..4].copy_from_slice(&[CONTROL, WRITE, level, level]);
        request[4..4 + table.len()].copy_from_slice(&table);
        request[10] = table.len() as u8;
        port.send_output(&request)?;
        for _ in 0..6 {
            let Some(reply) = port.input(CONTROL + 1, Duration::from_millis(220))? else {
                continue;
            };
            match reply.get(1..4) {
                Some(&[WRITE, ..]) | Some(&[ACKNOWLEDGED, 0, WRITE]) => return Ok(()),
                Some(&[ACKNOWLEDGED, _, WRITE]) => return Err(Error::NotConfirmed),
                _ => {}
            }
        }
        Err(Error::NotConfirmed)
    }
}

/// Darmoshark M5 V2. Opis zapisu pochodzi z programu producenta, a na myszy
/// potwierdzono sam odczyt.
fn m5(port: &mut dyn Port) -> Result<Rate, Error> {
    const RATES: [(u32, u8); 6] = [
        (125, 0),
        (500, 2),
        (1000, 3),
        (2000, 4),
        (4000, 5),
        (8000, 6),
    ];
    let mut request = [0; 65];
    request[1..5].copy_from_slice(&[0x44, 0, 0x83, 0x03]);
    request[64] = 0xd7;
    port.send_output(&request)?;
    for _ in 0..4 {
        let Some(reply) = port.input(0, Duration::from_millis(150))? else {
            continue;
        };
        let sum = reply.iter().copied().fold(0u8, u8::wrapping_add);
        if reply.len() == 64 && sum == 0xa1 && reply[0] == 0x44 && reply[3] == 3 {
            let hertz = mouse::rate_from_code(&RATES, reply[8]).ok_or(Error::UnexpectedReply)?;
            return Ok(Rate::Shown(hertz));
        }
    }
    Err(Error::Asleep)
}
