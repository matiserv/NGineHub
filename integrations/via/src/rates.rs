//! Częstotliwość odpytywania w klawiaturach Keychron. Wersję 2 opisuje publiczny
//! firmware (`usb_report_rate.c`), a wersję 3 Keychron Launcher. Od wersji 3
//! klawiatura pamięta osobno kabel i odbiornik 2,4 GHz.

use ngine_core::{
    device::{Choice, Error, Input, Setting, Settings},
    protocols::qmk::{Port, Report},
};

const GROUP: u8 = 0xa7;
const VERSION: u8 = 0x01;
const GET: u8 = 0x0d;
const SET: u8 = 0x0e;

/// Poziom to liczba dzieleń tej wartości przez dwa.
const FASTEST: u32 = 8000;
const LABELS: [&str; 7] = [
    "8000 Hz", "4000 Hz", "2000 Hz", "1000 Hz", "500 Hz", "250 Hz", "125 Hz",
];

pub const SETTINGS: [Setting; 2] = [Setting::PollingRate, Setting::RadioPollingRate];

/// Jedno łącze: ustawiony poziom i maska poziomów, które przyjmuje.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rate {
    level: u8,
    mask: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rates {
    cable: Rate,
    /// `None`, gdy firmware ma jedną częstotliwość.
    radio: Option<Rate>,
}

impl Rate {
    fn new(level: u8, mask: u8) -> Result<Self, Error> {
        let rate = Self { level, mask };
        if rate.takes(level) {
            Ok(rate)
        } else {
            Err(Error::UnexpectedReply)
        }
    }

    /// Najszybsza wartość, poziomy i ustawiony poziom.
    fn block(bytes: &[u8]) -> Result<Self, Error> {
        let rate = Self::new(bytes[3], bytes[2])?;
        let fastest = u32::from(u16::from_le_bytes([bytes[0], bytes[1]]));
        if fastest != FASTEST >> rate.mask.trailing_zeros() {
            return Err(Error::UnexpectedReply);
        }
        Ok(rate)
    }

    fn takes(self, level: u8) -> bool {
        usize::from(level) < LABELS.len() && self.mask >> level & 1 == 1
    }

    fn input(self) -> Input {
        let levels = (0..LABELS.len() as u8).rev().filter(|&n| self.takes(n));
        let choices: Vec<_> = levels
            .map(|n| (FASTEST >> n, LABELS[usize::from(n)]))
            .collect();
        Input::choice(self.hz(), &Choice::list(&choices))
    }

    fn hz(self) -> u32 {
        FASTEST >> self.level
    }

    /// Ten sam zapis po zmianie na częstotliwość z panelu.
    fn changed(self, setting: Setting, before: &Settings, after: &Settings) -> Result<Self, Error> {
        if before.number(setting) != Some(self.hz()) {
            return Err(Error::ChangedMeanwhile);
        }
        let level = (0..LABELS.len() as u8)
            .filter(|&n| self.takes(n))
            .find(|&n| after.number(setting) == Some(FASTEST >> n))
            .ok_or(Error::Unavailable)?;
        Ok(Self { level, ..self })
    }
}

impl Rates {
    /// Tylko pyta. Firmware bez tych poleceń odmawia albo milczy.
    pub fn read(port: &mut dyn Port) -> Result<Self, Error> {
        const REPORTS_RATE: u8 = 1 << 5;
        let about = call(port, &[GROUP, VERSION])?;
        let version = u16::from_le_bytes([about[3], about[4]]);
        if version == 2 && about[5] & REPORTS_RATE == 0 || version < 2 {
            return Err(Error::Unavailable);
        }
        let reply = call(port, &[GROUP, GET])?;
        if version == 2 {
            return Ok(Self {
                cable: Rate::new(reply[3], reply[4])?,
                radio: None,
            });
        }
        let cable = Rate::block(&reply[3..7])?;
        let radio = match reply[10] {
            0 => None,
            _ => Some(Rate::block(&reply[8..12])?),
        };
        Ok(Self { cable, radio })
    }

    pub fn show(self, settings: Settings) -> Settings {
        let settings = settings.with(Setting::PollingRate, self.cable.input());
        match self.radio {
            Some(radio) => settings.with(Setting::RadioPollingRate, radio.input()),
            None => settings,
        }
    }

    /// Jedno polecenie niesie oba poziomy, więc niezmieniony idzie bez zmian.
    pub fn write(
        self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<Self, Error> {
        let cable = self.cable.changed(Setting::PollingRate, before, after)?;
        let radio = match self.radio {
            Some(radio) => Some(radio.changed(Setting::RadioPollingRate, before, after)?),
            None => None,
        };
        let wanted = Self { cable, radio };
        if wanted != self {
            let radio = radio.map_or(0, |radio| radio.level);
            call(port, &[GROUP, SET, cable.level, radio])?;
        }
        Ok(wanted)
    }
}

/// Odpowiedź powtarza polecenie, a zero za nim znaczy zgodę.
fn call(port: &mut dyn Port, start: &[u8]) -> Result<Report, Error> {
    let mut request = Report::default();
    request[..start.len()].copy_from_slice(start);
    let reply = port.exchange(request)?;
    if reply[..2] != request[..2] || reply[2] != 0 {
        return Err(Error::UnexpectedReply);
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::{Origin, Storage, Value};

    /// Odpowiedzi Keychron Q6 Ultra 8K z firmware 1.0.3 na kablu.
    const ABOUT: [u8; 7] = [0xa7, 0x01, 0, 3, 0, 0, 0];
    const NOW: [u8; 18] = [
        0xa7, 0x0d, 0, 0x40, 0x1f, 0x7f, 3, 0, 0x40, 0x1f, 0x7f, 3, 0, 0x7d, 0, 0x40, 0x40, 1,
    ];

    struct Fake {
        about: Vec<u8>,
        now: Vec<u8>,
        sent: Vec<Report>,
    }

    fn fake(about: &[u8], now: &[u8]) -> Fake {
        Fake {
            about: about.to_vec(),
            now: now.to_vec(),
            sent: Vec::new(),
        }
    }

    impl Port for Fake {
        fn exchange(&mut self, request: Report) -> Result<Report, Error> {
            let mut reply = Report::default();
            let answer = match request[1] {
                VERSION => &self.about,
                GET => &self.now,
                SET => {
                    self.sent.push(request);
                    (self.now[6], self.now[11]) = (request[2], request[3]);
                    return Ok([&[GROUP, SET, 0][..], &request[3..]]
                        .concat()
                        .try_into()
                        .unwrap());
                }
                _ => panic!("nieznane polecenie {request:02x?}"),
            };
            reply[..answer.len()].copy_from_slice(answer);
            Ok(reply)
        }
    }

    fn shown(rates: Rates) -> Settings {
        rates.show(Settings::new(Storage::Device, Origin::Device))
    }

    #[test]
    fn cable_and_receiver_have_their_own_rates() {
        let mut port = fake(&ABOUT, &NOW);
        let before = shown(Rates::read(&mut port).unwrap());
        assert_eq!(before.number(Setting::PollingRate), Some(1000));
        assert_eq!(before.number(Setting::RadioPollingRate), Some(1000));
        let mut after = before.clone();
        assert!(after.set(Setting::PollingRate, Value::Number(8000)));
        let rates = Rates::read(&mut port).unwrap();
        let wanted = rates.write(&mut port, &before, &after).unwrap();
        // Częstotliwość odbiornika zostaje taka, jaka była.
        assert_eq!(port.sent.len(), 1);
        assert_eq!(port.sent[0][..5], [0xa7, 0x0e, 0, 3, 0]);
        assert_eq!(Rates::read(&mut port), Ok(wanted));
        // Drugi zapis z tego samego okna widzi, że wartość jest już inna.
        let again = wanted.write(&mut port, &before, &after);
        assert_eq!(again, Err(Error::ChangedMeanwhile));
        assert_eq!(port.sent.len(), 1);
    }

    #[test]
    fn nothing_is_sent_without_a_change() {
        let mut port = fake(&ABOUT, &NOW);
        let rates = Rates::read(&mut port).unwrap();
        let settings = shown(rates);
        assert_eq!(rates.write(&mut port, &settings, &settings), Ok(rates));
        assert!(port.sent.is_empty());
    }

    #[test]
    fn older_firmware_has_one_rate_and_says_if_it_can_change_it() {
        let now = [0xa7, 0x0d, 0, 3, 0x7f];
        let rates = Rates::read(&mut fake(&[0xa7, 1, 0, 2, 0, 0x23], &now)).unwrap();
        let settings = shown(rates);
        assert_eq!(settings.number(Setting::PollingRate), Some(1000));
        assert_eq!(settings.number(Setting::RadioPollingRate), None);
        for about in [&[0xa7, 1, 0, 2, 0, 0x03][..], &[0xa7, 1, 0, 1, 0, 0x20]] {
            let refused = Rates::read(&mut fake(about, &now));
            assert_eq!(refused, Err(Error::Unavailable));
        }
    }

    #[test]
    fn a_reply_that_contradicts_itself_shows_no_rate() {
        // Zły poziom, poziom spoza maski, inna najszybsza wartość i odmowa.
        for (at, byte) in [(6, 7), (5, 0x77), (4, 0x03), (2, 1), (11, 9)] {
            let mut now = NOW;
            now[at] = byte;
            let read = Rates::read(&mut fake(&ABOUT, &now));
            assert_eq!(read, Err(Error::UnexpectedReply), "{at}");
        }
        // Wolniejszy model podaje niższą najszybszą wartość i krótszą maskę.
        let mut now = NOW;
        now[3..7].copy_from_slice(&[0xe8, 0x03, 0x78, 3]);
        now[10] = 0;
        let settings = shown(Rates::read(&mut fake(&ABOUT, &now)).unwrap());
        assert_eq!(settings.number(Setting::PollingRate), Some(1000));
        assert_eq!(settings.number(Setting::RadioPollingRate), None);
        let mut faster = settings.clone();
        assert!(!faster.set(Setting::PollingRate, Value::Number(8000)));
    }
}
