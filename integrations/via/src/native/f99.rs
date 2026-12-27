//! F99 Pro 2.4 GHz. The receiver exposes a global lighting page. No key,
//! RGB plane, macro or reset opcodes are issued over this link.
use super::*;
use std::time::Duration;

fn sum(body: &[u8]) -> u8 {
    body.iter().copied().fold(0x13, u8::wrapping_add)
}
fn fragment(command: u8, total: u8, i: u8, write: bool, payload: &[u8]) -> [u8; 19] {
    // Link inserts report 0x13. It still participates in the checksum.
    let mut body = [0; 19];
    body[..4].copy_from_slice(&[
        command,
        total,
        i,
        (u8::from(write) << 4) | payload.len() as u8,
    ]);
    body[4..4 + payload.len()].copy_from_slice(payload);
    body[18] = sum(&body[..18]);
    body
}

fn read(bus: &mut dyn Link, cmd: u8) -> Result<Vec<u8>, Error> {
    bus.send(&fragment(cmd, 1, 0, false, &[]))?;
    let mut parts: Vec<Option<Vec<u8>>> = Vec::new();
    let mut total = None;
    let mut seen = 0;
    for _ in 0..24 {
        let reply = bus.receive()?;
        if reply.len() != 19 || sum(&reply[..18]) != reply[18] {
            return Err(BAD);
        }
        if reply[0] & 127 != cmd {
            continue;
        }
        let [count, index, len] = [reply[1], reply[2], reply[3]];
        if reply[0] != cmd
            || !(1..=10).contains(&count)
            || index >= count
            || !(1..=14).contains(&len)
            || total.replace(count).is_some_and(|n| n != count)
        {
            return Err(BAD);
        }
        parts.resize(usize::from(count), None);
        if parts[usize::from(index)]
            .replace(reply[4..4 + usize::from(len)].to_vec())
            .is_some()
        {
            return Err(BAD);
        }
        seen += 1;
        if seen == count {
            return Ok(parts.into_iter().flatten().flatten().collect());
        }
    }
    Err(BAD)
}

fn identify(bus: &mut dyn Link) -> Result<(), Error> {
    if read(bus, 5)?.starts_with(&[3, 0, 0, 0, 1, 0x58]) {
        Ok(())
    } else {
        Err(Error::OtherModel)
    }
}

fn page(bus: &mut dyn Link) -> Result<Vec<u8>, Error> {
    let data = read(bus, 0x44)?;
    if data.len() != 128 || data[126..] != [0x5a, 0xa5] || data[9] > 1 || data[10] > 19 {
        return Err(BAD);
    }
    Ok(data)
}

fn slot(effect: u8) -> Option<usize> {
    (1..=18)
        .contains(&effect)
        .then(|| 0x3a + 2 * usize::from(effect - 1))
}

fn describe(power: &[u8], data: &[u8]) -> Settings {
    let mut state = Settings::new(Storage::Device, Origin::Device);
    state.own_name = Some(F99);
    if power.len() >= 2 && power[0] <= 100 {
        state.battery_percent = Some(power[0]);
        state.charging = Some(power[1] & 16 != 0);
    }
    if data[9] != 0 || data[10] == 19 || data[0x1a] != 0 {
        return state;
    }
    state = state.with(
        Setting::Effect,
        Input::range(data[10].into(), 0..=18, 1, Unit::Level),
    );
    if let Some(at) = slot(data[10]) {
        if data[at] <= 9 {
            state = state.with(
                Setting::Brightness,
                Input::range(data[at].into(), 0..=9, 1, Unit::Level),
            );
        }
        let speed = data[at + 1] >> 4;
        if speed <= 4 {
            state = state.with(
                Setting::Speed,
                Input::range(speed.into(), 0..=4, 1, Unit::Level),
            );
        }
    }
    state
}

pub(super) fn settings(bus: &mut dyn Link, change: Change<'_>) -> Result<Settings, Error> {
    identify(bus)?;
    let power = read(bus, 0x4a)?;
    let original = page(bus)?;
    let current = describe(&power, &original);
    let Some((before, after)) = change else {
        return Ok(current);
    };
    let mut next = original.clone();
    if current.value(Setting::Effect) != before.value(Setting::Effect) {
        return Err(Error::ChangedMeanwhile);
    }
    let wanted = after
        .number(Setting::Effect)
        .filter(|n| *n <= 18)
        .ok_or(BAD)? as u8;
    for key in after.changed_from(before) {
        if current.value(key).is_none() || current.value(key) != before.value(key) {
            return Err(Error::ChangedMeanwhile);
        }
        let value = u8::try_from(after.number(key).ok_or(BAD)?).map_err(|_| BAD)?;
        match key {
            Setting::Effect => next[10] = wanted,
            Setting::Brightness if value <= 9 => next[slot(wanted).ok_or(BAD)?] = value,
            Setting::Speed if value <= 4 => {
                let at = slot(wanted).ok_or(BAD)? + 1;
                next[at] = (next[at] & 15) | (value << 4);
            }
            _ => return Err(Error::Unavailable),
        }
    }
    if next == original {
        return Ok(current);
    }
    if page(bus)? != original {
        return Err(Error::ChangedMeanwhile);
    }
    identify(bus)?;
    for (i, payload) in next.chunks(14).enumerate() {
        bus.send(&fragment(4, 10, i as u8, true, payload))?;
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(50));
    identify(bus)?;
    if page(bus)? != next {
        return Err(Error::NotConfirmed);
    }
    Ok(describe(&power, &next))
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake(Vec<Vec<u8>>);
    impl Link for Fake {
        fn send(&mut self, data: &[u8]) -> Result<(), Error> {
            assert_eq!(data[0], 0x44);
            assert_eq!(&data[1..4], &[1, 0, 0]);
            assert_eq!(data[18], 0x58);
            Ok(())
        }
        fn receive(&mut self) -> Result<Vec<u8>, Error> {
            self.0.pop().ok_or(BAD)
        }
    }
    #[test]
    fn receiver_checks_each_fragment_and_keeps_zero_percent() {
        let mut bytes = [0; 128];
        bytes[10] = 3;
        bytes[62] = 8;
        bytes[63] = 0x27;
        bytes[126..].copy_from_slice(&[0x5a, 0xa5]);
        let packets: Vec<_> = bytes
            .chunks(14)
            .enumerate()
            .map(|(i, b)| fragment(0x44, 10, i as u8, false, b).to_vec())
            .collect();
        let data = page(&mut Fake(packets.clone())).unwrap();
        assert_eq!(data, bytes);
        let s = describe(&[0, 1], &data);
        assert_eq!(s.battery_percent, Some(0));
        assert_eq!(s.charging, Some(false));
        assert_eq!(s.number(Setting::Speed), Some(2));
        assert_eq!(s.number(Setting::Brightness), Some(8));
        let mut broken = packets;
        broken[0][7] ^= 1;
        assert!(page(&mut Fake(broken)).is_err());
    }
}
