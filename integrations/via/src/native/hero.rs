//! AULA HERO 68 XS. Report 9 carries full packets over USB and acknowledged
//! fragments through the 8K receiver. Never identify a paired board by PID.
use super::*;
use ngine_core::config::Rgb;

struct Channel<'a> {
    link: &'a mut dyn Link,
    receiver: bool,
    next: u8,
}

fn sum(data: &[u8]) -> u8 {
    data.iter().copied().fold(0, u8::wrapping_add)
}

fn part(seq: u8, index: u8, data: &[u8]) -> [u8; 19] {
    let mut result = [0; 19];
    result[0] = 0x66;
    for (i, n) in [5, index, data.len() as u8].into_iter().enumerate() {
        result[i + 1] = n | (((seq >> (2 - i)) & 1) << 7);
    }
    let end = 4 + data.len();
    result[4..end].copy_from_slice(data);
    result[end] = sum(&result[..end]);
    result
}

impl Channel<'_> {
    fn receive(&mut self) -> Result<Vec<u8>, Error> {
        for _ in 0..8 {
            let frame = self.link.receive()?;
            if self.receiver && frame.first() == Some(&0x0a) {
                if frame.get(4) == Some(&2) && frame.get(5) == Some(&0) {
                    return Err(Error::Unavailable);
                }
                continue;
            }
            if !self.receiver && frame.starts_with(&[0xfe, 5]) {
                continue;
            }
            return Ok(frame);
        }
        Err(BAD)
    }

    fn radio(&mut self, packet: &[u8; 64]) -> Result<Vec<u8>, Error> {
        for (i, chunk) in packet.chunks(14).enumerate() {
            let number = i as u8 + 1;
            let seq = self.next;
            self.next = (seq + 1) & 7;
            self.link.send(&part(seq, number, chunk))?;
            if self.receive()? != part(seq, number, &[]) {
                return Err(BAD);
            }
        }
        let mut data = Vec::with_capacity(63);
        for index in 1..=5 {
            let fragment = self.receive()?;
            let n = if index == 5 { 7 } else { 14 };
            if fragment.len() != 19
                || fragment[0] != 0x66
                || fragment[1] & 127 != 5
                || fragment[2] & 127 != index
                || usize::from(fragment[3] & 127) != n
                || sum(&fragment[..4 + n]) != fragment[4 + n]
            {
                return Err(BAD);
            }
            data.extend_from_slice(&fragment[4..4 + n]);
            let mut ack = [0; 19];
            ack[..4].copy_from_slice(&fragment[..4]);
            ack[3] &= 128;
            ack[4] = sum(&ack[..4]);
            self.link.send(&ack)?;
        }
        Ok(data)
    }

    fn transfer(&mut self, op: u8, id: u8, payload: &[u8]) -> Result<Vec<u8>, Error> {
        let mut packet = [0; 64];
        packet[..7].copy_from_slice(&[9, op, id, 0, 1, 0, payload.len() as u8]);
        packet[7..63]
            .get_mut(..payload.len())
            .ok_or(BAD)?
            .copy_from_slice(payload);
        packet[63] = !sum(&packet[..63]);
        let response = if self.receiver {
            self.radio(&packet)?
        } else {
            self.link.send(&packet[1..])?;
            self.receive()?
        };
        if response.len() != 63
            || sum(&response).wrapping_add(9) != 255
            || response[0] & 127 != op & 127
            || response[1] != id
            || response[5] > 56
        {
            return Err(BAD);
        }
        let len = if op == 0x82 {
            payload.len()
        } else {
            usize::from(response[5])
        };
        Ok(response[6..6 + len].to_vec())
    }

    fn identify(&mut self) -> Result<(), Error> {
        if self.transfer(0x82, 1, &[0; 6])? != [0x12, 0, 0, 0, 0, 0x10]
            || self.transfer(0x82, 2, &[0; 2])? != [0x17, 1]
        {
            return Err(Error::OtherModel);
        }
        Ok(())
    }

    fn settings(&mut self, change: Change<'_>) -> Result<Settings, Error> {
        self.identify()?;
        let mut state = Settings::new(Storage::Device, Origin::Device);
        state.own_name = Some(HERO);
        state.details.push(("FW".into(), "1.170".into()));
        let battery = self.transfer(0x87, 0, &[])?;
        if battery.len() >= 2 && battery[0] <= 100 {
            state.battery_percent = Some(battery[0]);
            state.charging = Some(battery[1] & 0xf0 != 0);
        }
        let mode = self.transfer(0x84, 0x11, &[])?;
        if matches!(mode.as_slice(), [0 | 1]) {
            state = state.with(Setting::MacLayout, Input::Toggle(mode[0] == 1));
        }
        let rate = self.transfer(0x84, 0x17, &[])?;
        if let [v @ 0..=6] = rate.as_slice() {
            let options = Choice::list(&[
                (125, "125 Hz"),
                (250, "250 Hz"),
                (500, "500 Hz"),
                (1000, "1000 Hz"),
                (2000, "2000 Hz"),
                (4000, "4000 Hz"),
                (8000, "8000 Hz"),
            ]);
            let hz = if *v < 4 { 1000 >> *v } else { 8000 >> (*v - 4) };
            state = state.with(Setting::PollingRate, Input::choice(hz, &options));
        }
        let mut light = self.transfer(0x84, 1, &[])?;
        let mut edge = self.transfer(0x84, 6, &[])?;
        let valid = |data: &[u8], mode: u8, limit: u8| {
            matches!(data.len(), 7 | 8)
                && data[0] <= mode
                && matches!(data[1], 0 | 7)
                && data[5] <= limit
                && data[6] <= 4
        };
        if !valid(&light, 19, 20) || !valid(&edge, 5, 4) {
            return Err(BAD);
        }
        state = state
            .with(
                Setting::Colour(1),
                Input::Colour(Rgb(light[2], light[3], light[4])),
            )
            .with(
                Setting::Colour(2),
                Input::Colour(Rgb(edge[2], edge[3], edge[4])),
            )
            .with(
                Setting::Brightness,
                Input::range(light[5].into(), 0..=20, 1, Unit::Level),
            )
            .with(
                Setting::Speed,
                Input::range(light[6].into(), 0..=4, 1, Unit::Level),
            )
            .with(
                Setting::Effect,
                Input::range(light[0].into(), 0..=19, 1, Unit::Level),
            )
            .with(Setting::RandomColour, Input::Toggle(light[1] == 7));
        let Some((before, after)) = change else {
            return Ok(state);
        };
        let (mut main, mut side) = (false, false);
        let mut plan = Vec::new();
        for key in after.changed_from(before) {
            if state.value(key).is_none() || state.value(key) != before.value(key) {
                return Err(Error::ChangedMeanwhile);
            }
            let value = || after.number(key).ok_or(BAD);
            match key {
                Setting::PollingRate => {
                    let hz = value()?;
                    let code = (0u8..=6)
                        .find(|&n| hz == if n < 4 { 1000 >> n } else { 8000 >> (n - 4) })
                        .ok_or(BAD)?;
                    plan.push((0x17, vec![code]));
                }
                Setting::MacLayout => {
                    plan.push((0x11, vec![u8::from(after.is_on(key).ok_or(BAD)?)]))
                }
                Setting::Colour(2) => {
                    let Rgb(r, g, b) = after.colour(key).ok_or(BAD)?;
                    edge[2..5].copy_from_slice(&[r, g, b]);
                    side = true;
                }
                _ => {
                    main = true;
                    match key {
                        Setting::Colour(1) => {
                            let Rgb(r, g, b) = after.colour(key).ok_or(BAD)?;
                            light[2..5].copy_from_slice(&[r, g, b]);
                        }
                        Setting::Brightness => {
                            light[5] = u8::try_from(value()?).map_err(|_| BAD)?
                        }
                        Setting::Speed => light[6] = u8::try_from(value()?).map_err(|_| BAD)?,
                        Setting::Effect => light[0] = u8::try_from(value()?).map_err(|_| BAD)?,
                        Setting::RandomColour => {
                            light[1] = if after.is_on(key).ok_or(BAD)? { 7 } else { 0 }
                        }
                        _ => return Err(Error::Unavailable),
                    }
                }
            }
        }
        if !valid(&light, 19, 20) {
            return Err(BAD);
        }
        if main {
            plan.push((1, light));
        }
        if side {
            plan.push((6, edge));
        }
        for (param, body) in plan {
            self.identify()?;
            self.transfer(4, param, &body)?;
        }
        self.settings(None)
    }
}

pub(super) fn settings(
    link: &mut dyn Link,
    receiver: bool,
    change: Change<'_>,
) -> Result<Settings, Error> {
    Channel {
        link,
        receiver,
        next: 1,
    }
    .settings(change)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receiver_sequence_wrap_preserves_the_index_and_ack() {
        for seq in 0..8 {
            let f = part(seq, 4, &[1; 14]);
            assert_eq!(f[1] & 127, 5);
            assert_eq!(f[2] & 127, 4);
            assert_eq!(f[3] & 127, 14);
            assert_eq!(f[18], sum(&f[..18]));
            let ack = part(seq, 4, &[]);
            assert_eq!(ack[3] & 127, 0);
            assert_eq!(ack[4], sum(&ack[..4]));
        }
    }

    struct Wrong;
    impl Link for Wrong {
        fn send(&mut self, bytes: &[u8]) -> Result<(), Error> {
            assert_eq!(bytes[..2], [0x82, 1]);
            assert_eq!(sum(bytes).wrapping_add(9), 255);
            Ok(())
        }
        fn receive(&mut self) -> Result<Vec<u8>, Error> {
            let mut bytes = vec![0u8; 63];
            bytes[..6].copy_from_slice(&[0x82, 1, 0, 1, 0, 6]);
            bytes[62] = !sum(&bytes[..62]).wrapping_add(9);
            Ok(bytes)
        }
    }
    #[test]
    fn wrong_model_on_the_same_collection_stops_before_settings() {
        assert_eq!(settings(&mut Wrong, false, None), Err(Error::OtherModel));
    }
}
