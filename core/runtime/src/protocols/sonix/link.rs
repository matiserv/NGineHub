//! Wymiana pakietów. Pytanie zaczyna się od AA, odpowiedź od 55.
//! Kodów aktualizacji firmware'u celowo tu nie ma, więc nie da się ich wysłać.

use std::time::{Duration, Instant};

use crate::device::Error;

const REQUEST: u8 = 0xaa;
const REPLY: u8 = 0x55;
const HEADER: usize = 8;

/// Tyle danych mieści się w najkrótszym, 32-bajtowym raporcie.
const SHORTEST_CHUNK: usize = 24;
/// Jak długo i ile razy czekać na odpowiedź.
#[derive(Clone, Copy)]
struct Patience {
    wait: Duration,
    attempts: usize,
}

/// Klawiatura za odbiornikiem może odpowiadać do dwóch sekund.
const PATIENT: Patience = Patience {
    wait: Duration::from_secs(2),
    attempts: 2,
};
/// Kolory czekają na klawiaturę krócej niż panel, bo próba i tak wróci.
const QUICK: Patience = Patience {
    wait: Duration::from_millis(500),
    attempts: 2,
};
/// Spóźniona klatka jest bezużyteczna, więc czekamy tyle co producent.
const BRIEF: Patience = Patience {
    wait: Duration::from_millis(50),
    attempts: 3,
};
/// Klatek przez odbiornik klawiatura nie musi potwierdzać.
const RADIO_WAIT: Duration = Duration::from_millis(10);
/// Tyle raportów mieści kolejka HID w Windows.
const QUEUED_REPORTS: usize = 64;

const DEVICE_INFO: u8 = 0x10;
const DEVICE_INFO_SIZE: usize = 48;
/// Makra mają zmienną długość, więc czyta się je po kawałku.
const READ_MACROS: u8 = 0x15;
const WRITE_MACROS: u8 = 0x25;
const SELECT_PROFILE: u8 = 0x90;
/// Kolory nakładane na efekt z pamięci. Nie zapisują niczego na stałe.
const LIVE_COLOURS: u8 = 0x32;
/// To samo przez odbiornik, dla nowszych i starszych klawiatur.
const RADIO_COLOURS: u8 = 0x3c;
const OLDER_RADIO_COLOURS: u8 = 0x35;
/// Odbiornik sam zgłasza, że klawiatura się rozłączyła albo zasnęła.
const RADIO_NOTICE: u8 = 0xfc;
const DISCONNECTED: u8 = 4;
const FELL_ASLEEP: u8 = 6;
const RESTORE: u8 = 0x0f;
const RESTORE_EVERYTHING: u8 = 0xff;

/// Blok pamięci klawiatury. Zawsze czytamy i zapisujemy go w całości.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Block {
    Settings,
    Keys,
    FnKeys,
    Lighting,
    /// Kolory klawiszy: 128 wpisów {miejsce, R, G, B}.
    Colours,
    Actuation,
    /// Tabela DKS klawiatur magnetycznych.
    Dks,
}

impl Block {
    pub fn size(self) -> usize {
        match self {
            Self::Settings => 56,
            Self::Keys | Self::FnKeys | Self::Colours => 512,
            Self::Lighting => 16,
            Self::Actuation | Self::Dks => 1024,
        }
    }

    fn read_command(self) -> u8 {
        match self {
            Self::Settings => 0x11,
            Self::Keys => 0x12,
            Self::Lighting => 0x13,
            Self::Colours => 0x14,
            Self::FnKeys => 0x16,
            Self::Actuation => 0x17,
            Self::Dks => 0x18,
        }
    }

    /// Zapis ma ten sam numer co odczyt, przesunięty o 0x10.
    fn write_command(self) -> u8 {
        self.read_command() + 0x10
    }
}

/// To, co klawiatura mówi o sobie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Info {
    pub battery_percent: u8,
    pub active_profile: u8,
    pub profiles: u8,
    /// Dokładność punktu zadziałania i Rapid Trigger w klawiaturach magnetycznych.
    pub precision: u8,
    /// Od niej zależy format kolorów przez odbiornik.
    pub lighting: u8,
}

impl Info {
    fn parse(data: &[u8]) -> Result<Self, Error> {
        const FIRMWARE_DAMAGED: u8 = 1;
        let empty = data.iter().all(|&byte| byte == 0 || byte == 0xff);
        if empty || data[32] == FIRMWARE_DAMAGED {
            return Err(Error::UnexpectedReply);
        }
        Ok(Self {
            battery_percent: data[17],
            active_profile: data[19],
            precision: data[29],
            lighting: data[31],
            profiles: data[33],
        })
    }
}

/// Transport raportów, zastępowany w testach klawiaturą w pamięci.
pub(super) trait Port {
    fn send(&mut self, packet: &[u8]) -> Result<(), Error>;
    /// `None` oznacza, że w podanym czasie nic nie przyszło.
    fn receive(&mut self, wait_ms: i32) -> Result<Option<Vec<u8>>, Error>;
}

pub(super) struct Keyboard<P> {
    port: P,
    /// Liczba bajtów danych w raporcie, poznana z pierwszej odpowiedzi.
    chunk: usize,
}

impl<P: Port> Keyboard<P> {
    pub fn new(port: P) -> Self {
        Self {
            port,
            chunk: SHORTEST_CHUNK,
        }
    }

    #[cfg(test)]
    pub fn port(&self) -> &P {
        &self.port
    }

    pub fn identify(&mut self) -> Result<Info, Error> {
        self.identify_within(PATIENT)
    }

    /// Uśpiona klawiatura nie może zatrzymywać animacji na długo.
    pub fn identify_quickly(&mut self) -> Result<Info, Error> {
        self.identify_within(QUICK)
    }

    fn identify_within(&mut self, patience: Patience) -> Result<Info, Error> {
        let data = self.receive_all(DEVICE_INFO, 0, DEVICE_INFO_SIZE, patience)?;
        Info::parse(&data)
    }

    pub fn read(&mut self, block: Block) -> Result<Vec<u8>, Error> {
        self.receive_all(block.read_command(), 0, block.size(), PATIENT)
    }

    pub fn read_macros(&mut self, start: usize, size: usize) -> Result<Vec<u8>, Error> {
        self.receive_all(READ_MACROS, start, size, PATIENT)
    }

    pub fn write(&mut self, block: Block, data: &[u8]) -> Result<(), Error> {
        assert_eq!(data.len(), block.size());
        self.send_all(block.write_command(), 0, data, true, PATIENT)
    }

    /// Wpisy {miejsce, R, G, B}. Znikają same, gdy przestaną przychodzić.
    pub fn show(&mut self, colours: &[u8]) -> Result<(), Error> {
        self.forget_queued()?;
        self.send_all(LIVE_COLOURS, 0, colours, true, BRIEF)
    }

    /// Kolory RGB565 w kolejności klawiszy. `false` oznacza, że klawiatura
    /// niczego nie potwierdziła, co jeszcze nie jest błędem.
    pub fn show_by_radio(&mut self, info: Info, colours: &[u8]) -> Result<bool, Error> {
        const NEWER: u8 = 1;
        const LONG_REPORT: usize = 64;
        const SHORT_HEADER: usize = 4;
        if self.forget_queued()? {
            return Err(Error::Asleep);
        }
        let report = self.chunk + HEADER;
        let is_newer = report == LONG_REPORT && info.lighting == NEWER;
        let size = report - if is_newer { HEADER } else { SHORT_HEADER };
        let count = colours.len().div_ceil(size);
        let mut is_confirmed = false;
        for (index, part) in colours.chunks(size).enumerate() {
            let mut packet = if is_newer {
                header(RADIO_COLOURS, part.len(), index * size, index + 1 == count)
            } else {
                vec![REQUEST, OLDER_RADIO_COLOURS, index as u8, 0]
            };
            packet.extend(part);
            if !is_newer {
                packet.resize(report, 0);
            }
            self.port.send(&packet)?;
            is_confirmed |= self.reply_to(packet[1], RADIO_WAIT)?.is_some();
        }
        Ok(is_confirmed)
    }

    /// Otwarty uchwyt zbiera też powiadomienia i odpowiedzi dla panelu. Oddaje,
    /// czy było wśród nich zgłoszenie, że klawiatura za odbiornikiem zniknęła.
    fn forget_queued(&mut self) -> Result<bool, Error> {
        let mut is_gone = false;
        for _ in 0..QUEUED_REPORTS {
            let Some(report) = self.port.receive(0)? else {
                break;
            };
            is_gone = match report[..] {
                [REPLY, RADIO_NOTICE, DISCONNECTED | FELL_ASLEEP, ..] => true,
                // Odpowiedź lub wybudzenie po zgłoszeniu je unieważnia.
                _ => false,
            };
        }
        Ok(is_gone)
    }

    /// `is_end` oznacza koniec całego zapisu, a nie tylko tego kawałka.
    pub fn write_macros(&mut self, start: usize, data: &[u8], is_end: bool) -> Result<(), Error> {
        self.send_all(WRITE_MACROS, start, data, is_end, PATIENT)
    }

    fn send_all(
        &mut self,
        command: u8,
        start: usize,
        data: &[u8],
        is_end: bool,
        patience: Patience,
    ) -> Result<(), Error> {
        let count = data.len().div_ceil(self.chunk);
        for (index, part) in data.chunks(self.chunk).enumerate() {
            let offset = start + index * self.chunk;
            let last = is_end && index + 1 == count;
            let mut packet = header(command, part.len(), offset, last);
            packet.extend(part);
            self.exchange_within(&packet, patience)?;
        }
        Ok(())
    }

    pub fn select_profile(&mut self, number: u8) -> Result<(), Error> {
        let reply = self.exchange(&short_command(SELECT_PROFILE, number))?;
        if reply[2] == number {
            Ok(())
        } else {
            Err(Error::NotConfirmed)
        }
    }

    pub fn restore_factory(&mut self) -> Result<(), Error> {
        self.exchange(&short_command(RESTORE, RESTORE_EVERYTHING))
            .map(drop)
    }

    fn receive_all(
        &mut self,
        command: u8,
        start: usize,
        size: usize,
        patience: Patience,
    ) -> Result<Vec<u8>, Error> {
        let mut data = Vec::with_capacity(size);
        while data.len() < size {
            let offset = start + data.len();
            let length = self.chunk.min(size - data.len());
            let last = data.len() + length == size;
            let reply = self.exchange_within(&header(command, length, offset, last), patience)?;
            let echoed = usize::from(u16::from_le_bytes([reply[3], reply[4]]));
            if usize::from(reply[2]) != length || echoed != offset {
                return Err(Error::UnexpectedReply);
            }
            data.extend(
                reply
                    .get(HEADER..HEADER + length)
                    .ok_or(Error::UnexpectedReply)?,
            );
            self.chunk = reply.len() - HEADER;
        }
        Ok(data)
    }

    fn exchange(&mut self, packet: &[u8]) -> Result<Vec<u8>, Error> {
        self.exchange_within(packet, PATIENT)
    }

    fn exchange_within(&mut self, packet: &[u8], patience: Patience) -> Result<Vec<u8>, Error> {
        for _ in 0..patience.attempts {
            self.port.send(packet)?;
            if let Some(reply) = self.reply_to(packet[1], patience.wait)? {
                return Ok(reply);
            }
        }
        Err(Error::Unavailable)
    }

    /// Między pytaniem a odpowiedzią mogą przyjść powiadomienia klawiatury.
    fn reply_to(&mut self, command: u8, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(reply) = self.port.receive(left.as_millis() as i32)? else {
                return Ok(None);
            };
            let answers =
                reply.len() >= HEADER + SHORTEST_CHUNK && reply[0] == REPLY && reply[1] == command;
            if answers {
                return Ok(Some(reply));
            }
        }
    }
}

fn header(command: u8, length: usize, offset: usize, last: bool) -> Vec<u8> {
    let [low, high] = (offset as u16).to_le_bytes();
    vec![REQUEST, command, length as u8, low, high, 0, last.into(), 0]
}

/// Krótkie polecenia mają argument w miejscu długości.
fn short_command(command: u8, argument: u8) -> Vec<u8> {
    vec![REQUEST, command, argument, 0, 0, 0, 0, 0]
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::collections::{HashMap, VecDeque};

    /// Klawiatura w pamięci, która odpowiada raportami o zadanej długości.
    pub struct FakeKeyboard {
        pub blocks: HashMap<u8, Vec<u8>>,
        pub sent: Vec<Vec<u8>>,
        report: usize,
        replies: VecDeque<Vec<u8>>,
    }

    impl FakeKeyboard {
        pub fn new(report: usize) -> Self {
            let mut info = vec![0; DEVICE_INFO_SIZE];
            info[17] = 80;
            info[19] = 1;
            info[33] = 3;
            let mut blocks = HashMap::from([(DEVICE_INFO, info)]);
            for block in [
                Block::Settings,
                Block::Keys,
                Block::FnKeys,
                Block::Lighting,
                Block::Colours,
                Block::Actuation,
                Block::Dks,
            ] {
                blocks.insert(block.read_command(), vec![0; block.size()]);
            }
            blocks.insert(READ_MACROS, vec![0; crate::protocols::sonix::macros::SIZE]);
            Self {
                blocks,
                sent: Vec::new(),
                report,
                replies: VecDeque::new(),
            }
        }

        pub fn block(&mut self, block: Block) -> &mut Vec<u8> {
            self.blocks.get_mut(&block.read_command()).unwrap()
        }
    }

    impl Port for &mut FakeKeyboard {
        fn send(&mut self, packet: &[u8]) -> Result<(), Error> {
            assert!(packet.len() <= self.report);
            self.sent.push(packet.to_vec());
            let (command, length) = (packet[1], usize::from(packet[2]));
            let offset = usize::from(u16::from_le_bytes([packet[3], packet[4]]));
            let mut reply = vec![0; self.report];
            reply[..5].copy_from_slice(&packet[..5]);
            reply[0] = REPLY;
            if let Some(data) = self.blocks.get(&command) {
                reply[HEADER..HEADER + length].copy_from_slice(&data[offset..offset + length]);
            } else if let Some(data) = self.blocks.get_mut(&command.wrapping_sub(0x10)) {
                data[offset..offset + length].copy_from_slice(&packet[HEADER..]);
            }
            // Powiadomienie o wybudzeniu nie może zostać wzięte za odpowiedź.
            self.replies.push_back(vec![0xa6, 0xff, 1, 0, 0, 0, 0, 0]);
            self.replies.push_back(reply);
            Ok(())
        }

        fn receive(&mut self, _: i32) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.replies.pop_front())
        }
    }

    #[test]
    fn blocks_survive_a_round_trip_with_short_and_long_reports() {
        for report in [32, 64] {
            let mut fake = FakeKeyboard::new(report);
            let data: Vec<u8> = (0..512).map(|n| (n % 251) as u8).collect();
            let mut keyboard = Keyboard::new(&mut fake);
            let info = keyboard.identify().unwrap();
            assert_eq!((info.battery_percent, info.profiles), (80, 3));
            keyboard.write(Block::Keys, &data).unwrap();
            assert_eq!(keyboard.read(Block::Keys).unwrap(), data);
            let writes: Vec<_> = fake.sent.iter().filter(|p| p[1] == 0x22).collect();
            assert_eq!(writes.len(), 512usize.div_ceil(report - HEADER));
            let marked_last = writes.iter().filter(|packet| packet[6] == 1).count();
            assert_eq!(marked_last, 1);
            assert_eq!(writes.last().unwrap()[6], 1);
        }
    }

    #[test]
    fn a_silent_or_damaged_keyboard_is_never_accepted() {
        struct Silent;
        impl Port for Silent {
            fn send(&mut self, _: &[u8]) -> Result<(), Error> {
                Ok(())
            }
            fn receive(&mut self, _: i32) -> Result<Option<Vec<u8>>, Error> {
                Ok(None)
            }
        }
        assert_eq!(Keyboard::new(Silent).identify(), Err(Error::Unavailable));

        let mut fake = FakeKeyboard::new(64);
        fake.blocks.get_mut(&DEVICE_INFO).unwrap()[32] = 1;
        let reply = Keyboard::new(&mut fake).identify();
        assert_eq!(reply, Err(Error::UnexpectedReply));
        fake.blocks.insert(DEVICE_INFO, vec![0xff; 48]);
        let reply = Keyboard::new(&mut fake).identify();
        assert_eq!(reply, Err(Error::UnexpectedReply));
    }
}
