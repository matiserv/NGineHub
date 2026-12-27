//! MXIC, osobny protokół obsługiwany przez dwa typy mostka USB.
use super::*;

fn packet(bus: Bus, op: u8, value: Option<u8>) -> [u8; 64] {
    let mut bytes = [0; 64];
    let start = if bus == Bus::YsTech { 5 } else { 3 };
    let mode = matches!(op, 224 | 225);
    let len = (if mode { 1 } else { 3 }) + u8::from(value.is_some());
    bytes[..3].copy_from_slice(&[bus.number(), 128, 5 + len]);
    bytes[start..start + 6].copy_from_slice(&[
        80,
        65,
        if mode { 14 } else { 8 },
        if start == 3 { 8 } else { 0 },
        len,
        op,
    ]);
    if let Some(v) = value {
        if !mode {
            bytes[start + 7] = 1;
        }
        bytes[start + 4 + usize::from(len)] = v;
    }
    bytes
}
fn response(bytes: &[u8], bus: Bus, op: u8) -> Option<Result<u8, Error>> {
    if bytes.len() != 64 || bytes[0] != bus.number() {
        return None;
    }
    let start = if bus == Bus::YsTech { 2 } else { 3 };
    let mut tail = bytes.get(start..start + usize::from(bytes[start - 1]))?;
    let mut found = None;
    while !tail.is_empty() {
        if tail.len() < 10 || tail[..2] != [80, 73] {
            return Some(Err(Error::UnexpectedReply));
        }
        let size = usize::from(u16::from_le_bytes([tail[8], tail[9]]));
        let payload = tail.get(10..10 + size)?;
        let value = match (tail[2], payload) {
            (14, [224, n]) if op == 224 => Some(*n),
            (8, [cmd, 1, 1, n]) if *cmd == op => Some(*n),
            (8, [_, 2, 1, _]) => None,
            _ => return Some(Err(Error::UnexpectedReply)),
        };
        if let Some(n) = value
            && found.replace(n).is_some()
        {
            return Some(Err(Error::UnexpectedReply));
        }
        tail = &tail[10 + size..];
    }
    found.map(Ok)
}

impl Bridge {
    fn mxic(&self, op: u8, value: Option<u8>) -> Result<u8, Error> {
        let mut input = [0; 64];
        if self
            .device
            .read_timeout(&mut input, 0)
            .map_err(|_| Error::Unavailable)?
            != 0
        {
            return Err(Error::ChangedMeanwhile);
        }
        self.transmit(&packet(self.bus, op, value))?;
        if op == 225 {
            std::thread::sleep(Duration::from_millis(20));
            if self.mxic(224, None)? != value.unwrap_or(2) {
                return Err(Error::NotConfirmed);
            }
            return Ok(0);
        }
        self.wait(|buf| response(buf, self.bus, op))
    }
    fn forwarded<T>(&self, f: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
        let remote = self.mxic(224, None)?;
        if remote > 1 {
            return Err(Error::UnexpectedReply);
        }
        if remote == 1 {
            return f();
        }
        let result = self.mxic(225, Some(1)).and_then(|_| f());
        self.mxic(225, Some(0)).map_err(|_| Error::NotConfirmed)?;
        result
    }
    pub fn battery(&self) -> Result<Option<Battery>, Error> {
        match self.pid {
            0x0550 | 0x0552 => self.voltage().map(Some),
            0x0539 | 0x053a | 0x0555 | 0x0583 => self.forwarded(|| {
                if self.mxic(32, None)? != 1 {
                    return Err(Error::Asleep);
                }
                let state = self.mxic(42, None)?;
                let percent = self.mxic(33, None)?;
                if state > 2 || percent > 100 || self.mxic(32, None)? != 1 {
                    return Err(Error::UnexpectedReply);
                }
                Ok(Some(Battery {
                    percent,
                    charging: Some(state == 1),
                }))
            }),
            _ => Ok(None),
        }
    }
    pub fn read(&self) -> Result<Settings, Error> {
        let mut s = settings();
        if let Some(b) = self.battery()? {
            s = with_battery(s, b);
        }
        if !matches!(self.pid, 0x0550 | 0x0552) {
            let n = self.forwarded(|| self.mxic(25, None))?;
            if n > 15 {
                return Err(Error::UnexpectedReply);
            }
            s = s.with(
                Setting::Sidetone,
                Input::range(n.into(), 0..=15, 1, Unit::Level),
            );
        }
        Ok(s)
    }
    pub fn change(&self, s: &Settings, key: Setting) -> Result<(), Error> {
        if key != Setting::Sidetone || matches!(self.pid, 0x0550 | 0x0552) {
            return Err(Error::OtherModel);
        }
        self.forwarded(|| self.mxic(153, Some(level(s, key, 15)?)).map(|_| ()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unrelated_event_never_confirms_a_write() {
        let request = packet(Bus::Macronix, 153, Some(3));
        assert_eq!(request[..12], [1, 128, 9, 80, 65, 8, 8, 4, 153, 0, 1, 3]);
        let mut bytes = [0; 64];
        bytes[..16].copy_from_slice(&[2, 14, 80, 73, 8, 0, 0, 0, 0, 0, 4, 0, 153, 2, 1, 3]);
        assert_eq!(response(&bytes, Bus::YsTech, 153), None);
        bytes[13] = 1;
        assert_eq!(response(&bytes, Bus::YsTech, 153), Some(Ok(3)));
    }
}
