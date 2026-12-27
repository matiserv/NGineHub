//! rzDevice40. Rozróżniamy raporty Feature oraz OUT/IN Airoha i maskę
//! podłączonych słuchawek Hammerhead. Numer transakcji nie wchodzi do XOR.
use super::*;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Airoha,
    Mako,
    Chroma,
    Hammerhead,
    Kuromi,
}
impl Family {
    pub fn from_pid(pid: u16) -> Option<Self> {
        Some(match pid {
            0x0592 | 0x0593 => Self::Airoha,
            0x05ab | 0x05ad => Self::Mako,
            0x059f | 0x05b9 => Self::Chroma,
            0x0a61 | 0x0a64 | 0x0a68 | 0x0a6c => Self::Hammerhead,
            0x0a81 => Self::Kuromi,
            _ => return None,
        })
    }
    pub fn open(self, pid: u16, id: &str) -> Result<Device, Error> {
        let number = if matches!(pid, 0x0592 | 0x0593 | 0x05b9 | 0x0a61) {
            3
        } else {
            0
        };
        let h = endpoint(pid, id, |i| i.interface_number() == number)?;
        Ok(Device {
            pid,
            kind: self,
            h,
            seq: 0,
        })
    }
    fn packet(self, seq: u8, class: u8, op: u8, data: &[u8]) -> [u8; 64] {
        let mut bytes = [0; 64];
        bytes[0] = if self == Self::Mako { 7 } else { 2 };
        bytes[2] = match self {
            Self::Airoha if op == 154 => 224,
            Self::Airoha => 96,
            Self::Mako | Self::Kuromi => 96 | seq,
            _ => seq,
        };
        bytes[6..9].copy_from_slice(&[data.len() as u8, class, op]);
        bytes[9..9 + data.len()].copy_from_slice(data);
        bytes[62] = xor(&bytes[3..62]);
        bytes
    }
}
pub(super) struct Device {
    kind: Family,
    pid: u16,
    h: HidDevice,
    seq: u8,
}
impl Device {
    fn ask(&mut self, class: u8, op: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
        self.seq = self.seq % 31 + 1;
        let p = self.kind.packet(self.seq, class, op, data);
        let feature = self.kind != Family::Airoha;
        send(&self.h, &p, feature)?;
        let mut answer = [0; 64];
        answer[0] = p[0];
        let n = if feature {
            std::thread::sleep(Duration::from_millis(100));
            self.h.get_feature_report(&mut answer)
        } else {
            self.h.read_timeout(&mut answer, 400)
        }
        .map_err(|_| Error::Unavailable)?;
        if n != 64
            || answer[..6] != [p[0], 2, p[2], 0, 0, 0]
            || answer[6] > 53
            || answer[7..9] != [class, op]
            || answer[62] != xor(&answer[3..62])
        {
            return Err(Error::UnexpectedReply);
        }
        let reply = &answer[9..9 + usize::from(answer[6])];
        if op < 128 && !reply.is_empty() && reply != data {
            return Err(Error::NotConfirmed);
        }
        Ok(reply.to_vec())
    }
    fn mask(&mut self) -> Result<u8, Error> {
        match self.ask(24, 154, &[1])?.as_slice() {
            [1, mask @ 1..=3, 0..=3] => Ok(*mask),
            _ => Err(Error::Asleep),
        }
    }
    fn online(&mut self) -> Result<(), Error> {
        if self.pid == 0x0592 && !matches!(self.ask(24, 154, &[0])?.as_slice(), [1, 0..=1]) {
            return Err(Error::Asleep);
        }
        Ok(())
    }
    pub fn battery(&mut self) -> Result<Option<Battery>, Error> {
        match self.kind {
            Family::Airoha => {
                self.online()?;
                let [0, percent @ 0..=100] = self.ask(7, 128, &[])?[..] else {
                    return Err(Error::UnexpectedReply);
                };
                let charging = match self.ask(7, 132, &[0, 0])?.as_slice() {
                    [0, 1 | 4 | 5] => Some(true),
                    [0, 0] => Some(false),
                    _ => None,
                };
                Ok(Some(Battery { percent, charging }))
            }
            Family::Hammerhead | Family::Kuromi => {
                let mask = self.mask()?;
                let levels = self.ask(7, 128, &[])?;
                if self.mask()? != mask {
                    return Err(Error::ChangedMeanwhile);
                }
                Ok(Some(Battery {
                    percent: weaker(mask, &levels)?,
                    charging: None,
                }))
            }
            _ => Ok(None),
        }
    }
    pub fn read(&mut self) -> Result<Settings, Error> {
        let mut s = settings();
        if let Some(b) = self.battery()? {
            s = with_battery(s, b);
        }
        if matches!(self.kind, Family::Mako | Family::Chroma) {
            let [1, 0, n] = self.ask(15, 132, &[1, 0, 0])?[..] else {
                return Err(Error::UnexpectedReply);
            };
            s = s.with(
                Setting::Brightness,
                Input::range(n.into(), 0..=255, 1, Unit::Level),
            );
        }
        if matches!(self.pid, 0x0592 | 0x0593 | 0x05b9) {
            let [1, 3, n @ 0..=15] = self.ask(24, 131, &[1, 3])?[..] else {
                return Err(Error::UnexpectedReply);
            };
            s = s.with(
                Setting::Sidetone,
                Input::range(n.into(), 0..=15, 1, Unit::Level),
            );
        }
        Ok(s)
    }
    pub fn change(&mut self, s: &Settings, key: Setting) -> Result<(), Error> {
        self.online()?;
        match key {
            Setting::Brightness if matches!(self.kind, Family::Mako | Family::Chroma) => {
                self.ask(15, 4, &[1, 0, level(s, key, 255)?])?
            }
            Setting::Sidetone if matches!(self.pid, 0x0592 | 0x0593 | 0x05b9) => {
                self.ask(24, 3, &[1, 3, level(s, key, 15)?])?
            }
            _ => return Err(Error::OtherModel),
        };
        Ok(())
    }
}
fn weaker(mask: u8, levels: &[u8]) -> Result<u8, Error> {
    if levels.len() != 2 || levels.iter().any(|&v| v > 100 && v != 255) {
        return Err(Error::UnexpectedReply);
    }
    levels
        .iter()
        .copied()
        .enumerate()
        .filter(|(index, v)| mask & (1 << index) != 0 && *v != 255)
        .map(|(_, v)| v)
        .min()
        .ok_or(Error::Asleep)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_and_target_match_the_connection() {
        for (kind, id, tx) in [(Family::Mako, 7, 100), (Family::Chroma, 2, 4)] {
            let p = kind.packet(4, 15, 4, &[1, 0, 127]);
            assert_eq!(p[..12], [id, 0, tx, 0, 0, 0, 3, 15, 4, 1, 0, 127]);
            assert_eq!(p[62], 118);
        }
        assert_eq!(weaker(1, &[88, 3]), Ok(88));
        assert_eq!(weaker(3, &[88, 3]), Ok(3));
        assert!(weaker(1, &[255, 80]).is_err());
    }
}
