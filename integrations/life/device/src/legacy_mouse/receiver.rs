//! Logitech Nano C531 has one slot. Only read registers from a paired
//! G700 or G700s. Never forward a set-register or memory command.
use super::{Error, G700S, Origin, Port, Settings, Storage, current, t};
use lifengine_core::gadget::{Battery, BatteryLevel};
use ngine_core::device::{Identity, Setting};

struct Radio<'a>(&'a mut dyn Port);
impl Port for Radio<'_> {
    fn request(&mut self, frame: &[u8]) -> Result<Vec<u8>, Error> {
        match frame {
            [16, 0, 0x81, 7 | 0x64, 0, 0, 0] | [16, 0, 0x83, 0x63, 0, 0, 0] => {
                self.0.request(&[16, 1, frame[2], frame[3], 0, 0, 0])
            }
            _ => Err(Error::Unavailable),
        }
    }
}

fn model(port: &mut dyn Port) -> Result<(u16, &'static str, &'static str), Error> {
    for selector in [0x20, 0x04] {
        let Ok(data) = port.request(&[16, 255, 0x83, 0xb5, selector, 0, 0]) else {
            continue;
        };
        if data.len() != 16 || data[0] != selector {
            return Err(Error::UnexpectedReply);
        }
        return match data[3..5] {
            [0x10, 0x23] => Ok((0xc06b, "Logitech G700", "1023")),
            [0x10, 0x2a] => Ok((G700S, "Logitech G700s", "102A")),
            _ => Err(Error::OtherModel),
        };
    }
    Err(Error::NotPaired)
}

fn decode(data: &[u8]) -> Option<Battery> {
    let &[level, status, _] = data else {
        return None;
    };
    let charging = match status {
        0 => false,
        s if s & 0x23 == 0x21 => true,
        s if s & 0x23 == 0x22 => false,
        _ => return None,
    };
    let level = match level {
        0 if charging => None,
        1 => Some(BatteryLevel::Critical),
        3 => Some(BatteryLevel::Low),
        5 => Some(BatteryLevel::Good),
        7 => Some(BatteryLevel::Full),
        _ => return None,
    };
    Some(Battery {
        level,
        charging,
        ..Default::default()
    })
}

pub(super) fn add_battery(link: &mut dyn Port, state: &mut Settings) {
    if let Ok(data) = link.get(false, 7, 0, 0)
        && let Some(level) = decode(&data)
    {
        state
            .details
            .push((t!("life.memory.battery").into(), level.label()));
    }
}

pub(super) fn read(port: &mut dyn Port) -> Result<Settings, Error> {
    let (pid, name, wpid) = model(port)?;
    let mut link = Radio(port);
    let mut state = Settings::new(Storage::UntilReconnected, Origin::Device);
    state.own_name = Some(name);
    state.identity = Identity::Own(wpid.into());
    add_battery(&mut link, &mut state);
    if let Ok((x, y)) = current(&mut link, pid) {
        state.details.push(("DPI".into(), format!("{x} × {y}")));
    }
    if let Ok(rate) = link.get(false, 0x64, 0, 0)
        && let Some(ms @ 1..=8) = rate.first().copied()
    {
        state.details.push((
            Setting::PollingRate.label(),
            format!("{} Hz", 1000 / u16::from(ms)),
        ));
    }
    if state.details.is_empty() {
        return Err(Error::Asleep);
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake(u8);
    impl Port for Fake {
        fn request(&mut self, frame: &[u8]) -> Result<Vec<u8>, Error> {
            match frame {
                [16, 255, 131, 181, 32, 0, 0] => Err(Error::Unavailable),
                [16, 255, 131, 181, 4, 0, 0] => {
                    let mut data = vec![0; 16];
                    data[..5].copy_from_slice(&[4, 0, 0, 16, self.0]);
                    Ok(data)
                }
                [16, 1, 129, 7, 0, 0, 0] if self.0 == 42 => Ok(vec![3, 33, 0]),
                [16, 1, 131, 99, 0, 0, 0] if self.0 == 42 => Ok(vec![16, 0, 16, 0]),
                [16, 1, 129, 100, 0, 0, 0] if self.0 == 42 => Ok(vec![2, 0, 0]),
                _ => panic!("forbidden radio operation"),
            }
        }
    }

    #[test]
    fn only_a_known_pair_gets_reads_and_charging_is_discrete() {
        let mut f = Fake(42);
        let s = read(&mut f).unwrap();
        assert_eq!(s.own_name, Some("Logitech G700s"));
        assert_eq!(s.details.len(), 3);
        assert!(s.battery_percent.is_none());
        assert_eq!(s.details[1].1, "800 × 800");
        assert_eq!(s.details[2].1, "500 Hz");
        assert!(Radio(&mut f).request(&[16, 0, 128, 15, 0, 1, 0]).is_err());
        assert!(read(&mut Fake(2)).is_err());
        assert_eq!(model(&mut Fake(35)).unwrap().0, 0xc06b);
        assert!(decode(&[0, 33, 0]).unwrap().charging);
        assert_eq!(decode(&[7, 34, 0]).unwrap().level, Some(BatteryLevel::Full));
        assert!(decode(&[2, 0, 0]).is_none());
        assert!(decode(&[5, 0]).is_none());
    }
}
