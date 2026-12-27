//! SABRE V2 używa rekordów o stałych adresach. Odbiornik ma ten sam
//! transport co kabel, ale przed użyciem sprawdzamy stan połączenia.
use super::{Error, Kind, Peer, Port, Setting, Value, exchange};

fn query(port: &mut dyn Port, command: u8) -> Result<u8, Error> {
    let mut packet = [0; 17];
    packet[0] = 8;
    packet[1] = command;
    packet[16] = 0x4d - command;
    let data = exchange(port, &packet)?;
    if data.len() < 17 || data[1] != command {
        return Err(Error::UnexpectedReply);
    }
    Ok(data[6])
}

pub(super) fn identify(port: &mut dyn Port, peer: &mut Peer) -> Result<(), Error> {
    if port.room() != 64 {
        return Err(Error::OtherModel);
    }
    if peer.kind == Kind::Sabre2Receiver {
        peer.pid = match peer.pid {
            0x2b2a => 0x2b28,
            0x2b34 => 0x2b29,
            0x2b35 => 0x2b25,
            _ => return Err(Error::OtherModel),
        };
        match query(port, 3)? {
            0 => return Err(Error::Asleep),
            1 => {}
            _ => return Err(Error::UnexpectedReply),
        }
    }
    Ok(())
}

pub(super) fn battery(port: &mut dyn Port) -> Result<u8, Error> {
    match query(port, 4)? {
        percent @ 0..=100 => Ok(percent),
        _ => Err(Error::UnexpectedReply),
    }
}

fn record(setting: Setting, value: Value) -> Result<[u8; 17], Error> {
    let mut packet = [0; 17];
    packet[..2].copy_from_slice(&[8, 7]);
    let (address, count) = match (setting, value) {
        (Setting::DpiStage(n @ 1..=5), Value::Number(dpi @ 100..=33000))
            if dpi.is_multiple_of(50) =>
        {
            let code = dpi / 50 - 1;
            let [lo, hi, _, _] = code.to_le_bytes();
            packet[6..9].copy_from_slice(&[lo, lo, hi * 0x44]);
            (12 + 4 * (n - 1), 4)
        }
        (Setting::ActiveDpiStage, Value::Number(n @ 1..=5)) => {
            packet[6] = n as u8 - 1;
            (4, 2)
        }
        (setting, Value::Toggle(on)) => {
            let address = match setting {
                Setting::AngleSnapping => 0xaf,
                Setting::MotionSync => 0xab,
                Setting::RippleControl => 0xb1,
                _ => return Err(Error::NotConfirmed),
            };
            packet[6] = u8::from(on);
            (address, 2)
        }
        _ => return Err(Error::NotConfirmed),
    };
    packet[4] = address;
    packet[5] = count;
    let end = 5 + usize::from(count);
    packet[end] = packet[6..end]
        .iter()
        .fold(0x55u8, |sum, &x| sum.wrapping_sub(x));
    packet[16] = 0xf1 - address - count;
    Ok(packet)
}

pub(super) fn write(port: &mut dyn Port, setting: Setting, value: Value) -> Result<(), Error> {
    let data = exchange(port, &record(setting, value)?)?;
    if data.len() < 17 || data[1] != 7 {
        return Err(Error::NotConfirmed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dpi_is_two_axes_in_fifty_dpi_steps_and_checksums_wrap() {
        for n in 1..=5 {
            for dpi in [100, 800, 12850, 33000] {
                let b = record(Setting::DpiStage(n), Value::Number(dpi)).unwrap();
                assert_eq!(&b[..6], &[8, 7, 0, 0, 8 + 4 * n, 4]);
                assert_eq!(b[6], b[7]);
                assert_eq!(b[6..10].iter().fold(0u8, |s, v| s.wrapping_add(*v)), 0x55);
                assert_eq!(b[16], 225 - 4 * (n - 1));
            }
        }
        assert_eq!(
            &record(Setting::DpiStage(5), Value::Number(33000)).unwrap()[6..9],
            &[0x93, 0x93, 0x88]
        );
        assert!(record(Setting::DpiStage(6), Value::Number(800)).is_err());
        assert!(record(Setting::DpiStage(1), Value::Number(801)).is_err());
    }
    #[test]
    fn selected_stage_and_sensor_flags_have_independent_addresses() {
        let stage = record(Setting::ActiveDpiStage, Value::Number(5)).unwrap();
        assert_eq!(&stage[4..8], &[4, 2, 4, 0x51]);
        assert_eq!(stage[16], 0xeb);
        for (setting, addr, tail) in [
            (Setting::MotionSync, 0xab, 0x44),
            (Setting::AngleSnapping, 0xaf, 0x40),
            (Setting::RippleControl, 0xb1, 0x3e),
        ] {
            let b = record(setting, Value::Toggle(true)).unwrap();
            assert_eq!(&b[4..8], &[addr, 2, 1, 0x54]);
            assert_eq!(b[16], tail);
        }
    }
}
