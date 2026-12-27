use super::*;
use crate::protocols::{link::Address, write};
use ngine_core::device::Value;

#[derive(Default)]
struct Fake {
    sent: Vec<Vec<u8>>,
    answer: Option<Vec<u8>>,
    colour: Vec<u8>,
    timer: u16,
    stale: bool,
    refused: bool,
}
impl Fake {
    fn link(&mut self, report: u8) -> Link<'_> {
        Link {
            port: self,
            address: Address {
                report,
                wireless: true,
            },
        }
    }
}
impl Port for Fake {
    fn send_feature(&mut self, data: &[u8]) -> Result<(), Error> {
        assert_eq!((data.len(), data[0]), (64, 0xff));
        if data[9] == 11 {
            self.timer = u16::from_le_bytes([data[10], data[11]]);
        }
        self.sent.push(data.to_vec());
        Ok(())
    }
    fn feature(&mut self, id: u8, size: usize) -> Result<Vec<u8>, Error> {
        let mut reply = vec![0; size];
        reply[0] = id;
        reply[1] = if self.stale { 8 } else { 27 };
        reply[3] = 0xfe;
        reply[8] = 1;
        reply[11..13].copy_from_slice(&3700u16.to_le_bytes());
        reply[21..23].copy_from_slice(&self.timer.to_le_bytes());
        Ok(reply)
    }
    fn send_output(&mut self, data: &[u8]) -> Result<(), Error> {
        self.sent.push(data.to_vec());
        if data.len() == 32 {
            return Ok(());
        }
        assert_eq!((data.len(), data[0]), (64, 0xcc));
        let mut reply = data.to_vec();
        let body = match data[1..3] {
            [0x12, 0x13] => vec![1],
            [0x12, 7] => vec![0, 53, 66, 79],
            [0x12, 8] => vec![2],
            [0x12, 3] => self.colour.clone(),
            [0x51, 0x28] => {
                self.colour = data[5..].to_vec();
                vec![]
            }
            [0x51, 0x10] | [0x50, 0x55] => vec![],
            _ => panic!("unexpected command"),
        };
        reply[5..5 + body.len()].copy_from_slice(&body);
        if self.refused {
            reply[5..7].copy_from_slice(&[0xff, 0xaa]);
        }
        self.answer = Some(reply);
        Ok(())
    }
    fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.answer.take())
    }
    fn pause(&mut self, _: Duration) {}
}

#[test]
fn below_quarter_remains_low_and_rejected_echo_is_not_a_setting() {
    assert_eq!(voltage(3300, false, None), 10);
    assert_eq!(voltage(3508, false, Some(10)), 10);
    assert_eq!(voltage(3498, false, Some(25)), 25);
    let mut fake = Fake {
        refused: true,
        ..Default::default()
    };
    assert_eq!(
        Legacy::Clavis.read(&mut fake.link(0xcc), None),
        Err(Error::NotConfirmed)
    );
}
#[test]
fn strix_uses_seconds_and_ignores_stale_status() {
    let mut fake = Fake {
        timer: 180,
        ..Default::default()
    };
    let before = Legacy::Strix.read(&mut fake.link(0xff), None).unwrap();
    assert_eq!(before.battery_percent, Some(50));
    assert_eq!(before.number(Setting::SleepTime), Some(3));
    let mut after = before.clone();
    assert!(after.set(Setting::SleepTime, Value::Number(10)));
    write(&Legacy::Strix, &mut fake.link(0xff), &before, &after).unwrap();
    assert_eq!(fake.timer, 600);
    let read_only = Legacy::StrixReadOnly
        .read(&mut fake.link(0xff), None)
        .unwrap();
    assert_eq!(read_only.number(Setting::SleepTime), None);
    fake.stale = true;
    assert_eq!(
        Legacy::Strix.read(&mut fake.link(0xff), None),
        Err(Error::Asleep)
    );
}

#[test]
fn speednova_and_clavis_use_different_offsets_and_confirm_colours() {
    for (model, colour, offset) in [
        (Legacy::Clavis, vec![1, 0, 4, 0, 0, 10, 20, 30], 10),
        (Legacy::SpeedNova, vec![1, 1, 10, 20, 30], 7),
    ] {
        let mut fake = Fake {
            colour,
            ..Default::default()
        };
        let before = model.read(&mut fake.link(0xcc), None).unwrap();
        assert_eq!(before.colour(Setting::Colour(1)), Some(Rgb(10, 20, 30)));
        assert_eq!(before.number(Setting::Brightness), None);
        if model == Legacy::SpeedNova {
            assert_eq!(before.details.len(), 3);
            assert_eq!(before.battery_percent, Some(53));
            assert_eq!(before.charging, Some(true));
        }
        let mut after = before.clone();
        after.set(Setting::Colour(1), Value::Colour(Rgb(1, 2, 3)));
        write(&model, &mut fake.link(0xcc), &before, &after).unwrap();
        let mut paints = fake.sent.iter().filter(|r| r[1..3] == [0x51, 0x28]);
        if model == Legacy::Clavis {
            assert_eq!(paints.next().unwrap()[10..13], [0; 3]);
            assert!(
                fake.sent
                    .iter()
                    .all(|r| !matches!(r[1..3], [0x12, 0x13] | [0x51, 0x10]))
            );
        }
        let paint = paints.next().unwrap();
        assert_eq!(paint[offset..offset + 3], [1, 2, 3]);
    }
}

#[test]
fn cetra_has_no_readback_and_uses_32_bytes() {
    let mut fake = Fake::default();
    let before = Legacy::Cetra.read(&mut fake.link(0xcc), None).unwrap();
    assert_eq!(before.origin, Origin::Assumed);
    assert!(fake.sent.is_empty());
    let mut after = before.clone();
    after.set(Setting::Colour(1), Value::Colour(Rgb(1, 2, 3)));
    write(&Legacy::Cetra, &mut fake.link(0xcc), &before, &after).unwrap();
    assert_eq!(fake.sent.len(), 2);
    assert_eq!(fake.sent[0].len(), 32);
    assert_eq!(fake.sent[0][10..13], [1, 2, 3]);
    assert_eq!(fake.sent[1][..3], [0xcc, 0x50, 0x55]);
}
