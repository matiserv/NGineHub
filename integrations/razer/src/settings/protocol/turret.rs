//! The 0904 receiver forwards both roles through USB report index zero.
//! See OpenRazer PR 2925. Role selection is encoded in the transaction ID.
use super::{Session, Transport, optional, switches::battery_reading};
use crate::{
    catalog::VID,
    settings::connection::{Link, bus, endpoint},
};
use ngine_core::{
    device::{Battery, Connection, Error, Identity, Origin, Settings, Storage},
    hid,
};
use std::{
    sync::atomic::{AtomicU8, Ordering},
    time::Duration,
};

pub(crate) const PID: u16 = 0x0904;
pub(crate) struct Receiver(pub String);
static KEYBOARD: AtomicU8 = AtomicU8::new(0);
static MOUSE: AtomicU8 = AtomicU8::new(0);

fn transaction(keyboard: bool) -> u8 {
    if keyboard {
        0xf0 | (KEYBOARD.fetch_add(1, Ordering::Relaxed).wrapping_add(1) & 15)
    } else {
        MOUSE
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| Some((n + 1) % 31))
            .unwrap()
            + 1
    }
}

fn roles(devices: &[hid::UsbInstance]) -> [bool; 2] {
    [0x023e, 0x0075].map(|wired| !devices.iter().any(|d| d.vid == VID && d.pid == wired))
}

fn level(device: &mut dyn Transport, keyboard: bool) -> Result<Option<Battery>, Error> {
    optional(battery_reading(
        transaction(keyboard),
        &mut Session { device },
    ))
}

fn readings(device: &mut dyn Transport, wireless: [bool; 2]) -> Result<Settings, Error> {
    let mut settings = Settings::new(Storage::UntilReconnected, Origin::Device);
    settings.identity = Identity::Unknown;
    for (keyboard, enabled) in [(true, wireless[0]), (false, wireless[1])] {
        if !enabled {
            continue;
        }
        let battery = match level(device, keyboard) {
            Ok(Some(b)) => b,
            Ok(None) | Err(Error::Asleep) => continue,
            Err(error) => return Err(error),
        };
        if keyboard {
            settings.battery_percent = Some(battery.percent);
        }
        let name = if keyboard {
            "Turret Keyboard"
        } else {
            "Turret Mouse"
        };
        settings
            .details
            .push((name.into(), format!("{}%", battery.percent)));
        let selector = u8::from(!keyboard);
        let response =
            Session { device }.get(transaction(keyboard), (15, 0x84), &[1, selector, 0], 3);
        if let Ok(data) = response
            && data[1] == selector
        {
            settings.details.push((
                format!("{} · {}", name, ngine_core::t!("device.brightness")),
                format!("{}%", (u16::from(data[2]) * 100 + 127) / 255),
            ));
        }
    }
    if settings.details.is_empty() {
        Err(Error::Asleep)
    } else {
        Ok(settings)
    }
}

impl Receiver {
    fn with<T>(
        &self,
        action: impl FnOnce(&mut dyn Transport, [bool; 2]) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let _turn = bus(&self.0)?;
        let wireless = roles(&hid::usb_instances());
        if !wireless.contains(&true) {
            return Err(Error::Unavailable);
        }
        let handle = endpoint(PID, &self.0, |i| i.interface_number() == 0)?;
        action(
            &mut Link {
                handle,
                wait: Duration::from_millis(30),
            },
            wireless,
        )
    }
}
impl Connection for Receiver {
    fn read(&self) -> Result<Settings, Error> {
        self.with(readings)
    }
    fn battery(&self) -> Result<Option<Battery>, Error> {
        self.with(|device, wireless| {
            if wireless[0] {
                level(device, true)
            } else {
                Ok(None)
            }
        })
    }
    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct ReceiverFake(Vec<u8>);
    impl Transport for ReceiverFake {
        fn exchange(
            &mut self,
            query: &super::super::Report,
        ) -> Result<super::super::Report, Error> {
            let mut answer = *query;
            let keyboard = answer[1] >= 0xf0;
            self.0.push(answer[1]);
            answer[0] = 2;
            match answer[6..8] {
                [7, 0x80] => answer[9] = if keyboard { 255 } else { 51 },
                [15, 0x84] => {
                    assert_eq!(answer[9], u8::from(!keyboard));
                    answer[10] = 128;
                }
                _ => panic!("only telemetry allowed"),
            }
            answer[88] = super::super::checksum(&answer);
            Ok(answer)
        }
    }
    #[test]
    fn one_receiver_keeps_two_levels_and_yields_per_role_to_the_wire() {
        let mut fake = ReceiverFake(Vec::new());
        let result = readings(&mut fake, [true, true]).unwrap();
        assert_eq!(result.battery_percent, Some(100));
        assert_eq!(result.details[2].1, "20%");
        assert!(fake.0[..2].iter().all(|n| *n >= 240));
        assert!(fake.0[2..].iter().all(|n| (1..=31).contains(n)));
        let wired = hid::UsbInstance {
            vid: VID,
            pid: 0x023e,
            id: "wire".into(),
        };
        assert_eq!(
            readings(&mut fake, roles(&[wired]))
                .unwrap()
                .battery_percent,
            None
        );
        assert!(matches!(
            readings(&mut fake, [false, false]),
            Err(Error::Asleep)
        ));
    }
}
