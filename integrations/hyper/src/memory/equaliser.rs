//! Korektor Cloud III S: dziesięć pasm, które słuchawki przyjmują, ale nigdy
//! ich nie podają.
//!
//! Źródło: cloud3s-web-control (adres w `docs/review-hyper.md`).

use std::time::Duration;

use ngine_core::device::{Error, Input, Setting, Settings, Unit};

use super::{Memory, Notes};
use crate::protocol::Packet;
use crate::wire::Wire;

/// Środki pasm w hercach, w kolejności z protokołu.
const BANDS: [u16; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
/// Suwak ma kroki po pół decybela, od -8 do +8 dB.
const ZERO: u32 = 16;
const PACE: Duration = Duration::from_millis(40);

pub static CLOUD_III_S: &dyn Memory = &CloudIIIS;

#[derive(Debug)]
struct CloudIIIS;

/// Wzmocnienie w setnych częściach decybela.
fn gain(steps: u32) -> i16 {
    (steps.min(2 * ZERO) as i16 - ZERO as i16) * 50
}

impl Memory for CloudIIIS {
    /// Źródło nie mówi, czy korektor przetrwa wyłączenie słuchawek.
    fn survives_unplugging(&self) -> bool {
        false
    }

    fn read(&self, _: &mut dyn Wire, notes: &Notes, shown: Settings) -> Result<Settings, Error> {
        let mut shown = shown;
        for setting in BANDS.map(Setting::EqualiserBand) {
            let steps = notes.number(setting).unwrap_or(ZERO);
            let input = Input::range(steps, 0..=2 * ZERO, 1, Unit::HalfDecibels { zero: ZERO });
            shown = shown.with(setting, input);
            shown.not_reported.push(setting);
        }
        Ok(shown)
    }

    /// Wysyłamy wszystkie pasma, żeby słuchawki miały dokładnie to, co widać.
    fn write(&self, wire: &mut dyn Wire, _: &Settings, after: &Settings) -> Result<Notes, Error> {
        let mut notes = Notes::default();
        for (index, band) in BANDS.into_iter().enumerate() {
            let setting = Setting::EqualiserBand(band);
            let value = after.value(setting).ok_or(Error::UnexpectedReply)?;
            let steps = after.number(setting).ok_or(Error::UnexpectedReply)?;
            let [high, low] = gain(steps).to_be_bytes();
            // Znacznik przy ostatnim paśmie tłumi trzask przy zmianie całości.
            let last = u8::from(index + 1 == BANDS.len());
            let report = [0x0C, 2, 3, 0, 0, 0x5F, index as u8, high, low, last];
            wire.send(&Packet::Output(report.to_vec()))?;
            wire.pause(PACE);
            notes.keep(setting, value);
        }
        Ok(notes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::fake::FakeWire;
    use ngine_core::device::{Origin, Storage, Value};

    #[test]
    fn all_bands_are_sent_and_remembered() {
        let mut wire = FakeWire::new(|_| vec![]);
        let empty = || Settings::new(Storage::UntilReconnected, Origin::Device);
        let before = CLOUD_III_S
            .read(&mut wire, &Notes::default(), empty())
            .unwrap();
        let mut after = before.clone();
        after.set(Setting::EqualiserBand(64), Value::Number(ZERO + 12));
        after.set(Setting::EqualiserBand(16000), Value::Number(ZERO - 5));
        let notes = CLOUD_III_S.write(&mut wire, &before, &after).unwrap();
        let sent = wire.bytes();
        assert_eq!(sent.len(), 10);
        assert_eq!(sent[0], [0x0C, 2, 3, 0, 0, 0x5F, 0, 0, 0, 0]);
        // Przykłady ze źródła: +6 dB i -2,5 dB.
        assert_eq!(sent[1], [0x0C, 2, 3, 0, 0, 0x5F, 1, 0x02, 0x58, 0]);
        assert_eq!(sent[9], [0x0C, 2, 3, 0, 0, 0x5F, 9, 0xFF, 0x06, 1]);
        let shown = CLOUD_III_S.read(&mut wire, &notes, empty()).unwrap();
        assert!(shown.confirm(&before, &after).is_ok());
    }
}
