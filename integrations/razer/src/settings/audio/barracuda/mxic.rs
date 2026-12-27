//! MXIC, osobny protokół obsługiwany przez dwa typy mostka USB.
use super::*;

// Keep responsibility for forwarding until mode 0 has actually been read.
static FORWARDING: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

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

fn passive_power(
    pid: u16,
    mut query: impl FnMut(Command) -> Result<u16, Error>,
    mut read: impl FnMut(u8) -> Result<u8, Error>,
) -> Result<Option<Battery>, Error> {
    match pid {
        0x054e | 0x0550 | 0x0552 => {
            let percent = match query(Command::Percent) {
                Ok(n @ 0..=100) => n as u8,
                Ok(_) => return Err(Error::UnexpectedReply),
                Err(Error::Unavailable) if pid != 0x054e => percent(query(Command::Battery)?)?,
                Err(e) => return Err(e),
            };
            Ok(Some(Battery {
                percent,
                charging: None,
            }))
        }
        0x0539 | 0x053a | 0x0555 | 0x0583 => {
            if read(32)? != 1 {
                return Err(Error::Asleep);
            }
            let state = read(42)?;
            let percent = read(33)?;
            if state > 2 || percent > 100 || read(32)? != 1 {
                return Err(Error::UnexpectedReply);
            }
            Ok(Some(Battery {
                percent,
                charging: Some(state == 1),
            }))
        }
        _ => Ok(None),
    }
}

#[test]
fn polling_without_forwarding_even_when_the_bridge_is_silent() {
    for pid in [0x054e, 0x0550, 0x0552, 0x0539, 0x053a, 0x0555, 0x0583] {
        let power = passive_power(
            pid,
            |cmd| {
                assert!(matches!(cmd, Command::Battery | Command::Percent));
                Err(Error::Unavailable)
            },
            |op| {
                assert!(matches!(op, 32 | 33 | 42));
                Ok(u8::from(op == 32))
            },
        );
        if matches!(pid, 0x054e | 0x0550 | 0x0552) {
            assert_eq!(power, Err(Error::Unavailable));
        } else {
            assert_eq!(power.unwrap().unwrap().percent, 0);
        }
    }
}

impl Bridge {
    fn mxic(&self, op: u8, value: Option<u8>) -> Result<u8, Error> {
        let mut input = [0; 64];
        let mut drained = 0;
        while self
            .device
            .read_timeout(&mut input, 0)
            .map_err(|_| Error::Unavailable)?
            != 0
        {
            drained += 1;
            if drained >= 32 {
                return Err(Error::ChangedMeanwhile);
            }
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
        if remote == 1 && !FORWARDING.lock().unwrap().contains(&self.id) {
            return f();
        }
        FORWARDING.lock().unwrap().insert(self.id.clone());
        let result = if remote == 0 {
            self.mxic(225, Some(1)).and_then(|_| f())
        } else {
            f()
        };
        self.mxic(225, Some(0))
            .or_else(|_| self.mxic(225, Some(0)))
            .map_err(|_| Error::NotConfirmed)?;
        FORWARDING.lock().unwrap().remove(&self.id);
        result
    }
    /// Background polls may ask only for a property. Never enter remote mode,
    /// even as a fallback if the receiver declines an unforwarded request.
    pub fn battery(&self) -> Result<Option<Battery>, Error> {
        passive_power(self.pid, |cmd| self.command(cmd), |op| self.mxic(op, None))
    }
    fn panel_power(&self) -> Result<Option<Battery>, Error> {
        match self.pid {
            0x054e | 0x0550 | 0x0552 => self.charge().map(Some),
            0x0539 | 0x053a | 0x0555 | 0x0583 => self.forwarded(|| self.battery()),
            _ => Ok(None),
        }
    }
    pub fn read(&self) -> Result<Settings, Error> {
        let mut s = settings();
        if let Some(b) = self.panel_power()? {
            s = with_battery(s, b);
        }
        if !matches!(self.pid, 0x054e | 0x0550 | 0x0552) {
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
        if key != Setting::Sidetone || matches!(self.pid, 0x054e | 0x0550 | 0x0552) {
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
