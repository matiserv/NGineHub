//! Void, HS70 i pokrewne słuchawki. Pierwszy bajt jest numerem raportu.
//! Diod nie przejmujemy: polecenie, które to robi, wyłącza też lampkę
//! i przycisk wyciszenia mikrofonu.

use std::{collections::HashMap, sync::Mutex, time::Duration};

use ngine_core::device::{Error, Input, Origin, Setting, Settings, Storage, Unit};

use super::{
    After, Family,
    port::{Port, Usage},
};

const ASK: u8 = 0xc9;
const STATE: u8 = 0x64;
const SIDETONE: u8 = 0xff;
const SIDETONE_REPORT: usize = 63;

pub struct Void {
    /// Egzemplarz USB, bo ostatni poziom odsłuchu pamiętamy osobno.
    pub instance: String,
    /// Bez baterii mogą być tylko słuchawki, o których nie wiemy, że są
    /// bezprzewodowe.
    pub wireless: bool,
}

/// Ostatnio ustawiony odsłuch. Słuchawki nie pozwalają go odczytać i nikt nie
/// sprawdził, czy go zapamiętują, więc program pamięta go tylko do zamknięcia.
static LAST: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);

impl Void {
    fn last(&self) -> Option<u32> {
        let last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        last.as_ref()?.get(&self.instance).copied()
    }

    fn remember(&self, percent: u32) {
        let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        last.get_or_insert_default()
            .insert(self.instance.clone(), percent);
    }
}

/// Bity poziomu, najwyższy mówi tylko o położeniu mikrofonu.
fn battery(port: &mut dyn Port) -> Result<u8, Error> {
    const ATTEMPTS: usize = 5;
    const REPLY: Duration = Duration::from_millis(200);
    port.send(ASK, &[STATE])?;
    for _ in 0..ATTEMPTS {
        match port.receive(REPLY)?.as_deref() {
            Some([STATE, _, _, _, 0, ..]) => return Err(Error::Asleep),
            Some([STATE, _, level, _, _, ..]) => return Ok((level & 0x7f).min(100)),
            // Przyciski głośności zgłaszają się pod tym samym numerem kolekcji.
            Some(_) | None => {}
        }
    }
    Err(Error::Asleep)
}

/// Cichszych wartości niż 200 słuchawki nie odróżniają od wyłączenia.
fn sidetone_report(percent: u32) -> [u8; SIDETONE_REPORT] {
    const LOWEST: u32 = 200;
    let level = LOWEST + (255 - LOWEST) * percent.min(100) / 100;
    let mut data = [0; SIDETONE_REPORT];
    data[..11].copy_from_slice(&[
        0x0b,
        0x00,
        0xff,
        0x04,
        0x0e,
        0xff,
        0x05,
        0x01,
        0x04,
        0x00,
        level as u8,
    ]);
    data
}

impl Family for Void {
    const PLACE: Usage = (0xffc5, Some(1));
    const FEATURES: Option<Usage> = Some((0xff00, Some(1)));

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let percent = match battery(port) {
            Ok(percent) => Some(percent),
            Err(Error::Asleep) if !self.wireless => None,
            Err(error) => return Err(error),
        };
        let last = self.last();
        let origin = match last {
            Some(_) => Origin::Remembered,
            None => Origin::Assumed,
        };
        let mut settings = Settings::new(Storage::UntilReconnected, origin).with(
            Setting::Sidetone,
            Input::range(last.unwrap_or(0), 0..=100, 1, Unit::Percent),
        );
        settings.battery_percent = percent;
        settings.not_reported = vec![Setting::Sidetone];
        Ok(settings)
    }

    fn write(&self, port: &mut dyn Port, _: &Settings, after: &Settings) -> Result<After, Error> {
        let percent = after.number(Setting::Sidetone).ok_or(Error::NotConfirmed)?;
        port.send_feature(SIDETONE, &sidetone_report(percent))?;
        self.remember(percent);
        Ok(After::Ready)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::protocols::save;
    use ngine_core::device::Value;

    #[derive(Default)]
    struct FakeHeadset {
        replies: VecDeque<Vec<u8>>,
        sent: Vec<Vec<u8>>,
        features: Vec<Vec<u8>>,
    }

    impl Port for FakeHeadset {
        fn room(&self) -> usize {
            63
        }

        fn send(&mut self, number: u8, data: &[u8]) -> Result<(), Error> {
            self.sent.push([&[number], data].concat());
            Ok(())
        }

        fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.replies.pop_front())
        }

        fn send_feature(&mut self, number: u8, data: &[u8]) -> Result<(), Error> {
            self.features.push([&[number], data].concat());
            Ok(())
        }

        fn feature(&mut self, _: u8) -> Result<Vec<u8>, Error> {
            unreachable!("tego raportu nie da się odczytać")
        }

        fn pause(&mut self, _: Duration) {}
    }

    fn answering(replies: &[&[u8]]) -> FakeHeadset {
        FakeHeadset {
            replies: replies.iter().map(|reply| reply.to_vec()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn the_battery_ignores_the_microphone_bit_and_other_reports() {
        let mut headset = answering(&[&[1, 0, 0], &[0x64, 0, 0x80 | 47, 0xb1, 1]]);
        assert_eq!(battery(&mut headset), Ok(47));
        assert_eq!(headset.sent, [[0xc9, 0x64]]);
        let mut off = answering(&[&[0x64, 0, 0, 0xb1, 0]]);
        assert_eq!(battery(&mut off), Err(Error::Asleep));
        assert_eq!(battery(&mut answering(&[])), Err(Error::Asleep));
    }

    #[test]
    fn sidetone_is_one_feature_report_and_the_panel_admits_it_is_not_read_back() {
        let state: &[u8] = &[0x64, 0, 60, 0xb1, 1];
        let mut headset = answering(&[state, state]);
        let void = Void {
            instance: "sidetone_test".into(),
            wireless: true,
        };
        let settings = save(
            &void,
            &mut headset,
            &[(Setting::Sidetone, Value::Number(100))],
        )
        .unwrap();
        let head = [
            0xff, 0x0b, 0, 0xff, 0x04, 0x0e, 0xff, 0x05, 0x01, 0x04, 0, 255,
        ];
        assert_eq!(headset.features.len(), 1);
        assert_eq!(headset.features[0][..12], head);
        assert_eq!(headset.features[0].len(), 64);
        assert_eq!(settings.origin, Origin::Remembered);
        assert_eq!(settings.not_reported, [Setting::Sidetone]);
        assert_eq!(settings.storage, Storage::UntilReconnected);
        assert_eq!(sidetone_report(0)[10], 200);
    }

    #[test]
    fn only_headsets_with_a_cable_may_skip_the_battery() {
        let read = |wireless| {
            let instance = "battery_test".into();
            Void { instance, wireless }.read(&mut answering(&[]))
        };
        assert_eq!(read(true), Err(Error::Asleep));
        assert_eq!(read(false).unwrap().battery_percent, None);
    }
}
