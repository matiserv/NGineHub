//! Pilot na kablu Cloud Alpha S. Umie tylko przełączyć odsłuch na przeciwny,
//! więc przed zmianą zawsze pytamy o stan.
//!
//! Źródło: HeadsetControl (adres w `docs/review-hyper.md`).

use std::time::Duration;

use ngine_core::device::{Error, Input, Setting, Settings};

use super::{Memory, Notes};
use crate::protocol::Packet;
use crate::wire::Wire;

const ID: u8 = 0x06;
const REPORT: usize = 62;
const STATUS: u8 = 0x09;
const TOGGLE_SIDETONE: u8 = 0x07;

pub static CLOUD_ALPHA_S: &dyn Memory = &CloudAlphaS;

#[derive(Debug)]
struct CloudAlphaS;

fn command(wire: &mut dyn Wire, code: u8) -> Result<Vec<u8>, Error> {
    const FAMILY: u8 = 0x9B;
    const ACCEPTED: u8 = 0x80;
    let mut report = vec![0; REPORT];
    report[..11].copy_from_slice(&[ID, 0, 1, 0, FAMILY, 0, 0, 0x68, 0x4A, 0x8E, code]);
    wire.send(&Packet::Output(report))?;
    wire.pause(Duration::from_millis(100));
    let reply = wire.input(ID, REPORT)?;
    match reply[..] {
        [ID, _, _, _, FAMILY, flags, ..] if flags & ACCEPTED != 0 => Ok(reply),
        _ => Err(Error::UnexpectedReply),
    }
}

fn sidetone(wire: &mut dyn Wire) -> Result<bool, Error> {
    const FLAGS: usize = 14;
    let status = command(wire, STATUS)?;
    let flags = status.get(FLAGS).ok_or(Error::UnexpectedReply)?;
    Ok(flags & 1 != 0)
}

impl Memory for CloudAlphaS {
    fn survives_unplugging(&self) -> bool {
        false
    }

    fn read(&self, wire: &mut dyn Wire, _: &Notes, shown: Settings) -> Result<Settings, Error> {
        Ok(shown.with(Setting::Sidetone, Input::Toggle(sidetone(wire)?)))
    }

    fn write(&self, wire: &mut dyn Wire, _: &Settings, after: &Settings) -> Result<Notes, Error> {
        let wanted = after
            .is_on(Setting::Sidetone)
            .ok_or(Error::UnexpectedReply)?;
        if sidetone(wire)? != wanted {
            command(wire, TOGGLE_SIDETONE)?;
        }
        Ok(Notes::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::fake::FakeWire;
    use ngine_core::device::{Origin, Storage, Value};

    fn pilot(mut on: bool) -> FakeWire {
        FakeWire::new(move |packet| {
            let mut reply = packet.bytes().to_vec();
            on ^= reply[10] == TOGGLE_SIDETONE;
            reply[5] = 0x80;
            reply[14] = on.into();
            vec![reply]
        })
    }

    fn save(wire: &mut FakeWire, on: bool) {
        let before = Settings::new(Storage::UntilReconnected, Origin::Device)
            .with(Setting::Sidetone, Input::Toggle(!on));
        let mut after = before.clone();
        after.set(Setting::Sidetone, Value::Toggle(on));
        CLOUD_ALPHA_S.write(wire, &before, &after).unwrap();
    }

    #[test]
    fn the_toggle_is_sent_only_when_the_state_differs() {
        let mut wire = pilot(false);
        save(&mut wire, true);
        assert_eq!(wire.sent.len(), 2);
        assert_eq!(
            wire.bytes()[1][..11],
            [6, 0, 1, 0, 0x9B, 0, 0, 0x68, 0x4A, 0x8E, 7]
        );
        assert_eq!(wire.bytes()[1].len(), REPORT);
        // Ktoś włączył odsłuch przyciskiem już po odczycie panelu.
        let mut wire = pilot(true);
        save(&mut wire, true);
        assert_eq!(wire.sent.len(), 1);
    }
}
