//! Kiro profile and Syn Max Air receiver. No background profile writes.
use super::Family;
use ngine_core::{
    adapters::UsbInstance,
    config::Rgb,
    device::{
        Battery, Choice, Error, Input, MouseButton, Origin, Setting, Settings, Storage, Unit,
    },
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};
use std::time::Duration;

pub struct Kiro;
pub struct SynMax;

const RATES: [(u32, u8); 4] = [(125, 0), (250, 1), (500, 2), (1000, 3)];
const BUTTONS: [MouseButton; 7] = [
    MouseButton::Forward,
    MouseButton::Back,
    MouseButton::Extra(6),
    MouseButton::Extra(7),
    MouseButton::Dpi,
    MouseButton::WheelUp,
    MouseButton::WheelDown,
];

fn sum(data: &[u8]) -> [u8; 2] {
    data[..50]
        .iter()
        .map(|&v| u16::from(v))
        .sum::<u16>()
        .to_le_bytes()
}

fn profile(port: &mut dyn Port) -> Result<Vec<u8>, Error> {
    let v = port.feature(6, 65)?;
    if v.len() != 65
        || v[..2] != [6, 52]
        || v[50..52] != sum(&v)
        || v[9] >= 5
        || v[3] & (1 << v[9]) == 0
        || v[10] & 15 > 3
        || !v[4..9].iter().all(|n| (5..=80).contains(n))
    {
        return Err(Error::UnexpectedReply);
    }
    Ok(v)
}

fn describe(v: &[u8]) -> Settings {
    let mut settings = Settings::new(Storage::Device, Origin::Device).with(
        Setting::PollingRate,
        mouse::polling_rate(125 << (v[10] & 15), 1000),
    );
    for (i, &cpi) in v[4..9].iter().enumerate() {
        settings = settings.with(
            Setting::DpiStage((i + 1) as u8),
            mouse::dpi(u32::from(cpi) * 50, 250..=4000, 50),
        );
    }
    let effects = Choice::list(&[
        (0, t!("device.light.off")),
        (1, t!("device.light.static")),
        (2, t!("oled.motion.blink")),
        (3, t!("device.light.breathing")),
    ]);
    if (1..=3).contains(&v[13]) && (1..=3).contains(&v[14]) {
        let effect = if v[11] & 3 == 0 { 0 } else { v[13] };
        settings = settings
            .with(Setting::Effect, Input::choice(effect.into(), &effects))
            .with(
                Setting::Speed,
                Input::range(v[14].into(), 1..=3, 1, Unit::Level),
            )
            .with(Setting::Colour(1), Input::Colour(Rgb(v[16], v[17], v[18])));
    }
    let actions = Choice::list(&[
        (1, t!("device.key.left_click")),
        (2, t!("device.key.right_click")),
        (3, t!("device.key.middle_click")),
        (7, t!("device.mouse.forward")),
        (8, t!("device.mouse.back")),
        (13, t!("device.mouse.wheel_up")),
        (14, t!("device.mouse.wheel_down")),
        (20, t!("device.mouse.next_dpi")),
        (21, t!("device.mouse.dpi_up")),
        (22, t!("device.mouse.dpi_down")),
    ]);
    for (i, button) in BUTTONS.into_iter().enumerate() {
        let at = 29 + 3 * i;
        let code = u32::from(v[at]);
        // Never reinterpret compound shortcuts or driver-only bindings.
        if v[at + 1..at + 3] == [0, 0] && actions.iter().any(|a| a.value == code) {
            settings = settings.with(Setting::Button(button), Input::choice(code, &actions));
        }
    }
    settings
}

impl Family for Kiro {
    fn open(&self, usb: &UsbInstance) -> Result<Box<dyn Port>, Error> {
        let place = Place {
            interface: Some(0),
            usages: &[(1, Some(2)), (0x0b, None), (0xff00, None), (0xff01, None)],
        };
        Ok(Box::new(place.open(usb)?))
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        Ok(describe(&profile(port)?))
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let mut v = profile(port)?;
        let current = describe(&v);
        let changes = after.changed_from(before);
        if changes.is_empty() {
            return Ok(());
        }
        for setting in changes {
            if current.value(setting) != before.value(setting) || before.value(setting).is_none() {
                return Err(Error::NotConfirmed);
            }
            let number = || after.number(setting).ok_or(Error::NotConfirmed);
            match setting {
                Setting::DpiStage(i @ 1..=5) => v[3 + usize::from(i)] = (number()? / 50) as u8,
                Setting::PollingRate => {
                    v[10] = (v[10] & 0xf0)
                        | mouse::rate_code(&RATES, number()?).ok_or(Error::NotConfirmed)?
                }
                Setting::Effect => {
                    let effect = number()? as u8;
                    if effect == 0 {
                        v[11] &= !3
                    } else {
                        v[11] |= 1;
                        v[13] = effect;
                    }
                }
                Setting::Speed => v[14] = number()? as u8,
                Setting::Colour(1) => {
                    let Rgb(r, g, b) = after.colour(setting).ok_or(Error::NotConfirmed)?;
                    v[11] |= 4;
                    v[12] = 0;
                    v[16..19].copy_from_slice(&[r, g, b]);
                }
                Setting::Button(button) => {
                    let index = BUTTONS
                        .iter()
                        .position(|&b| b == button)
                        .ok_or(Error::NotConfirmed)?;
                    v[29 + index * 3] = number()? as u8;
                }
                _ => return Err(Error::NotConfirmed),
            }
        }
        let check = sum(&v);
        v[50..52].copy_from_slice(&check);
        port.send_feature(&v)?;
        port.pause(Duration::from_millis(200));
        // The shared profile transaction reads the settings back and confirms the edit.
        Ok(())
    }
}

fn battery(packet: &[u8]) -> Result<Battery, Error> {
    if packet.len() < 11 || packet[..4] != [0x8a, 0x83, 6, 2] || packet[10] > 1 || packet[4] > 5 {
        return Err(Error::UnexpectedReply);
    }
    let mv = u16::from_le_bytes([packet[6], packet[7]]);
    if !(3000..=4350).contains(&mv) {
        return Err(Error::Asleep);
    }
    // The device does not report a percentage. Show its coarse level on the
    // dock, where the charging voltage cannot estimate remaining capacity.
    let charging = packet[10] == 1;
    let percent = if charging {
        packet[4] * 20
    } else {
        let (low, high, start, end) = match mv {
            ..=3500 => (3000, 3500, 0, 0),
            3501..=3700 => (3500, 3700, 0, 20),
            3701..=3800 => (3700, 3800, 20, 60),
            3801..=4000 => (3800, 4000, 60, 92),
            _ => (4000, 4150, 92, 100),
        };
        (start + (mv.min(high) - low) * (end - start) / (high - low)) as u8
    };
    Ok(Battery {
        percent,
        charging: Some(charging),
    })
}
impl Family for SynMax {
    fn open(&self, usb: &UsbInstance) -> Result<Box<dyn Port>, Error> {
        Ok(Box::new(
            Place {
                interface: None,
                usages: &[(0xff00, None)],
            }
            .open(usb)?,
        ))
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let mut sheet = Settings::new(Storage::Device, Origin::Device);
        sheet.battery_percent = self.battery(port)?.map(|b| b.percent);
        Ok(sheet)
    }
    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        let mut request = [0; 65];
        request[1..5].copy_from_slice(&[0x8a, 7, 6, 1]);
        port.send_output(&request)?;
        for _ in 0..5 {
            if let Some(data) = port.input(0, Duration::from_millis(100))?
                && data.starts_with(&[0x8a, 0x83, 6])
            {
                return battery(&data).map(Some);
            }
        }
        Err(Error::Asleep)
    }
    fn write(&self, _: &mut dyn Port, _: &Settings, _: &Settings) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::{change, fake::Fake};
    use ngine_core::device::Value;
    #[test]
    fn kiro_preserves_unedited_bytes_and_rejects_bad_checksum() {
        let mut v = vec![0; 65];
        v[0..11].copy_from_slice(&[6, 52, 4, 31, 9, 17, 25, 33, 41, 3, 0x62]);
        v[14] = 2;
        v[13] = 1;
        v[29] = 7;
        v[49] = 0xf0;
        v[62] = 0xa1;
        let check = sum(&v);
        v[50..52].copy_from_slice(&check);
        let mut p = Fake::new(|s, frame| {
            s.features.insert(6, frame.to_vec());
        });
        p.0.borrow_mut().features.insert(6, v.clone());
        change(
            &Kiro,
            &mut p,
            &[
                (Setting::DpiStage(3), Value::Number(1200)),
                (Setting::PollingRate, Value::Number(1000)),
            ],
        )
        .unwrap();
        let mut expected = v;
        expected[6] = 24;
        expected[10] = 0x63;
        let check = sum(&expected);
        expected[50..52].copy_from_slice(&check);
        assert_eq!(p.sent(), [expected]);
        p.0.borrow_mut().features.get_mut(&6).unwrap()[48] ^= 8;
        assert!(Kiro.read(&mut p).is_err());
    }
    #[test]
    fn receiver_distinguishes_empty_sleep_and_dock() {
        let mut frame = [0x8a, 0x83, 6, 2, 0, 0, 0, 0, 0, 0, 0];
        assert!(battery(&frame).is_err());
        frame[6..8].copy_from_slice(&3460u16.to_le_bytes());
        assert_eq!(battery(&frame).unwrap().percent, 0);
        frame[10] = 1;
        frame[4] = 3;
        assert_eq!(battery(&frame).unwrap().percent, 60);
        assert_eq!(battery(&frame).unwrap().charging, Some(true));
        assert!(battery(&frame[..10]).is_err());
    }
}
