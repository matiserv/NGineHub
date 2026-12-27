use super::*;

fn checksum(frame: &[u8]) -> Result<u8, Error> {
    let len = frame[1];
    let end = *frame.get(usize::from(len) + 3).ok_or(BAD)?;
    Ok([0x35u8, frame[0], len, frame[2], end]
        .into_iter()
        .fold(0, u8::wrapping_add))
}

fn ask(bus: &mut dyn Link, cmd: u8) -> Result<Vec<u8>, Error> {
    let mut request = [0x5c, 3, 0, 0, cmd, 255, 255];
    request[3] = checksum(&request)?;
    let reply = bus.exchange(&request)?;
    if reply.len() != 64
        || reply[0] != 0x5c
        || reply[2] != 0x80
        || checksum(&reply)? != reply[3]
        || reply[1] < 2
        || reply[5] != cmd
    {
        return Err(BAD);
    }
    Ok(reply[6..4 + usize::from(reply[1])].to_vec())
}

fn mode(bus: &mut dyn Link) -> Result<bool, Error> {
    match (ask(bus, 0x21)?.as_slice(), ask(bus, 0x22)?.as_slice()) {
        ([1, 255], [0, 255]) => Ok(false),
        ([0, 255], [1, 255]) => Ok(true),
        _ => Err(BAD),
    }
}

pub(super) fn settings(bus: &mut dyn Link, change: Change<'_>) -> Result<Settings, Error> {
    let reply = ask(bus, 0x26)?;
    if reply.get(..32).ok_or(BAD)?.split(|&b| b == 0).next() != Some(&b"KOCHI68"[..]) {
        return Err(Error::OtherModel);
    }
    let mut mac = mode(bus)?;
    if let Some((before, after)) = change {
        let wanted = after.is_on(Setting::MacLayout).ok_or(BAD)?;
        if before.is_on(Setting::MacLayout) != Some(mac) {
            return Err(Error::ChangedMeanwhile);
        }
        if wanted != mac {
            if ask(bus, if wanted { 0x31 } else { 0x30 })? != [1, 255] {
                return Err(Error::NotConfirmed);
            }
            mac = mode(bus)?;
        }
    }
    Ok(Settings::new(Storage::UntilReconnected, Origin::Device)
        .with(Setting::MacLayout, Input::Toggle(mac)))
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Mock(bool, u8);
    impl Link for Mock {
        fn send(&mut self, data: &[u8]) -> Result<(), Error> {
            assert_eq!(checksum(data)?, data[3]);
            self.1 = data[4];
            Ok(())
        }
        fn receive(&mut self) -> Result<Vec<u8>, Error> {
            let mut answer = vec![0; 64];
            answer[..8].copy_from_slice(&[
                0x5c,
                4,
                0x80,
                0,
                0,
                self.1,
                u8::from(self.0 || self.1 == 0x22),
                255,
            ]);
            answer[3] = checksum(&answer)?;
            Ok(answer)
        }
    }
    #[test]
    fn both_modes_must_agree() {
        assert_eq!(mode(&mut Mock(true, 0)), Err(BAD));
        assert_eq!(mode(&mut Mock(false, 0)), Ok(true));
    }
}
