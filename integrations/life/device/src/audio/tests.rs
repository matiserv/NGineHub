use super::*;
use ngine_core::device::Value;
use std::collections::VecDeque;

#[derive(Default)]
struct Fake {
    sent: Vec<Packet>,
    incoming: VecDeque<Vec<u8>>,
}
impl Port for Fake {
    fn write_packet(&mut self, packet: &Packet) -> Result<(), Error> {
        self.sent.push(*packet);
        Ok(())
    }
    fn receive(&mut self, _: bool) -> Result<Vec<u8>, Error> {
        self.incoming.pop_front().ok_or(Error::Unavailable)
    }
}

#[test]
fn g930_samples_three_reports_and_sets_only_sidetone() {
    let mut device = Fake::default();
    for level in [44, 81, 91] {
        let mut sample = vec![0; 64];
        sample[0] = 255;
        sample[13] = level;
        device.incoming.push_back(sample);
    }
    let before = read(&mut device, G930).unwrap();
    assert_eq!(before.battery_percent, Some(100));
    assert_eq!(device.sent.len(), 1);
    let mut after = before.clone();
    assert!(after.set(Setting::Sidetone, Value::Number(58)));
    let packet = plan(G930, &before, &after).unwrap();
    assert_eq!(
        packet[0][..12],
        [255, 10, 0, 255, 244, 16, 5, 218, 143, 242, 1, 58]
    );
    assert!(plan(A50, &before, &after).is_err());
}

#[test]
fn a50_validates_lengths_and_separates_reading_from_writing() {
    let mut device = Fake::default();
    device.incoming.push_back(astro(10, 12, &[6]).to_vec());
    device
        .incoming
        .push_back(astro(6, 12, &[80, 0, 1]).to_vec());
    device.incoming.push_back(astro(8, 0, &[11, 0, 9]).to_vec());
    let before = read(&mut device, A50).unwrap();
    assert_eq!(before.battery_percent, Some(80));
    assert_eq!(before.charging, Some(true));
    assert_eq!(before.number(Setting::Volume), Some(9));
    assert!(plan(A50, &before, &before).unwrap().is_empty());
    let mut after = before.clone();
    for (key, n) in [
        (Setting::Volume, 11),
        (Setting::MicrophoneGate, 2),
        (Setting::EqualiserBand(20), 0),
        (Setting::EqualiserBand(20000), 24),
    ] {
        assert!(after.set(key, Value::Number(n)));
    }
    let writes = plan(A50, &before, &after).unwrap();
    assert_eq!(writes.len(), 3);
    assert_eq!(writes[0][..8], [2, 12, 5, 0, 8, 27, 255, 11]);
    assert_eq!(writes[1][..7], [2, 12, 4, 0, 20, 45, 4]);
    assert_eq!(
        writes[2][..14],
        [2, 12, 56, 0, 13, 44, 1, 3, 0, 0, 20, 32, 0, 0]
    );
    assert_eq!(writes[2][54..59], [78, 32, 32, 0, 240]);
    device.incoming.push_back(astro(8, 0, &[9]).to_vec());
    assert!(query(&mut device, 8).is_err());
}
#[test]
fn game_chat_has_a_real_center_and_no_write_command() {
    assert_eq!([0, 6, 12].map(|n| balance(n).unwrap()), [100, 0, -100]);
    assert!(balance(13).is_err());
    let mut device = Fake::default();
    device.incoming.push_back(astro(10, 0, &[12]).to_vec());
    assert_eq!(query(&mut device, 10).unwrap()[6], 12);
    assert_eq!(device.sent, [astro(10, 12, &[])]);
}
