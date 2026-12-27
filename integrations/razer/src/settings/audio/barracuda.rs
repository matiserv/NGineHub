//! Barracuda X. Preferujemy odczyt procentowy. Starsze FW 2022 mogą
//! raportować tylko napięcie. Stan kabla nie oznacza ładowania.
use super::*;
mod mxic;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bus {
    YsTech,
    Macronix,
}
impl Bus {
    fn number(self) -> u8 {
        match self {
            Self::YsTech => 2,
            Self::Macronix => 1,
        }
    }
    fn request(self, seq: u8, command: Command) -> [u8; 64] {
        let mut frame = [0; 64];
        let offset = if self == Self::YsTech { 5 } else { 3 };
        let (group, body) = command.args();
        let length = if matches!(command, Command::Percent) {
            8
        } else {
            7
        };
        frame[..3].copy_from_slice(&[self.number(), 128, length]);
        frame[offset..offset + 4].copy_from_slice(&[80, 65, group, seq]);
        frame[offset + 4..offset + 7].copy_from_slice(&body);
        if self == Self::YsTech {
            let check = crc(&frame);
            frame[3..5].copy_from_slice(&check.to_le_bytes());
        }
        frame
    }
    fn answer(self, frame: &[u8], seq: u8, command: Command) -> Option<Result<u16, Error>> {
        let bytes = match (self, frame) {
            (Self::YsTech, [2, n, data @ ..]) | (Self::Macronix, [1, 128, n, data @ ..]) => {
                data.get(..usize::from(*n))?
            }
            _ => return None,
        };
        let mut tail = bytes;
        while tail.len() >= 10 && tail[..2] == [80, 73] {
            let size = usize::from(u16::from_le_bytes([tail[8], tail[9]]));
            let payload = tail.get(10..10 + size)?;
            let group = tail[2];
            tail = &tail[10 + size..];
            // GET carries a property identifier, not the RACE sequence echo.
            if matches!(command, Command::Percent) {
                if group == 8
                    && let [0x21, 1, 1, value, ..] = payload
                {
                    return Some(if *value <= 100 {
                        Ok((*value).into())
                    } else {
                        Err(Error::UnexpectedReply)
                    });
                }
                continue;
            }
            if !payload.starts_with(&[command.args().0, 128 | seq]) {
                continue;
            }
            if payload.get(2) != Some(&0) {
                return Some(Err(Error::Asleep));
            }
            if !matches!(command, Command::Battery) {
                return Some(Ok(0));
            }
            return Some(match payload.get(3..5) {
                Some([lo, hi]) => Ok(u16::from_le_bytes([*lo, *hi])),
                _ => Err(Error::UnexpectedReply),
            });
        }
        None
    }
}
#[derive(Clone, Copy)]
enum Command {
    Remote(bool),
    Battery,
    Percent,
}
impl Command {
    fn args(self) -> (u8, [u8; 3]) {
        match self {
            Self::Remote(on) => (14, [2, 225, u8::from(on)]),
            Self::Battery => (6, [1, 0, 49]),
            Self::Percent => (8, [3, 0x21, 0]),
        }
    }
}
fn crc(data: &[u8]) -> u16 {
    let mut sum = 0u16;
    for &b in data {
        sum ^= u16::from(b) << 8;
        for _ in 0..8 {
            sum = if sum & 0x8000 != 0 {
                (sum << 1) ^ 0x1021
            } else {
                sum << 1
            };
        }
    }
    sum
}

pub(super) struct Bridge {
    id: String,
    pid: u16,
    bus: Bus,
    device: HidDevice,
    #[cfg(windows)]
    input: Option<hid::Requests>,
}
impl Bridge {
    pub fn open(pid: u16, id: &str) -> Result<Self, Error> {
        let race = matches!(pid, 0x054e | 0x0550 | 0x0552);
        let bus = match pid {
            0x054e | 0x0550 | 0x0555 | 0x0583 | 0x0584 => Bus::YsTech,
            0x0552 | 0x0539..=0x053c => Bus::Macronix,
            _ => return Err(Error::OtherModel),
        };
        let mut candidates = hid::survey().into_iter().filter(|info| {
            let shape = &info.shape;
            info.vid == crate::catalog::VID
                && info.pid == pid
                && info.instance.as_deref() == Some(id)
                && (if race {
                    info.usage_page == 0xff00
                } else {
                    info.number == 3
                })
                && (cfg!(target_os = "linux") || shape.input == 64 && shape.output == 64)
                && ['i', 'o']
                    .iter()
                    .all(|&kind| shape.reports.contains(&(kind, bus.number())))
        });
        let path = candidates.next().ok_or(Error::Unavailable)?.path;
        if candidates.any(|i| i.path != path) {
            return Err(Error::Ambiguous);
        }
        let device = hid::open_instance_path(&path, id).map_err(|_| Error::Unavailable)?;
        Ok(Self {
            id: id.to_owned(),
            pid,
            device,
            bus,
            #[cfg(windows)]
            input: if bus == Bus::YsTech {
                Some(hid::Requests::open_checked(&path, Some(id)).map_err(|_| Error::Unavailable)?)
            } else {
                None
            },
        })
    }
    fn wait<T>(&self, parse: impl Fn(&[u8]) -> Option<Result<T, Error>>) -> Result<T, Error> {
        let end = Instant::now() + Duration::from_millis(800);
        for _ in 0..32 {
            let remaining = end.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let mut buffer = [0; 64];
            let n = self
                .device
                .read_timeout(&mut buffer, remaining.as_millis().max(1) as i32)
                .map_err(|_| Error::Unavailable)?;
            if n == 0 {
                break;
            }
            if let Some(answer) = parse(&buffer[..n]) {
                return answer;
            }
        }
        Err(Error::Unavailable)
    }
    fn command(&self, cmd: Command) -> Result<u16, Error> {
        static NEXT: AtomicU8 = AtomicU8::new(0);
        let seq = NEXT.fetch_add(1, Ordering::Relaxed) % 127 + 1;
        let msg = self.bus.request(seq, cmd);
        self.transmit(&msg)?;
        self.wait(|buf| self.bus.answer(buf, seq, cmd))
    }
    fn transmit(&self, msg: &[u8; 64]) -> Result<(), Error> {
        send(&self.device, msg, false)?;
        if self.bus == Bus::YsTech {
            std::thread::sleep(Duration::from_millis(20));
            let mut status = [0; 64];
            status[0] = 2;
            #[cfg(windows)]
            self.input
                .as_ref()
                .ok_or(Error::Unavailable)?
                .input(&mut status)
                .map_err(|_| Error::Unavailable)?;
            #[cfg(target_os = "linux")]
            if self
                .device
                .get_input_report(&mut status)
                .map_err(|_| Error::Unavailable)?
                < 2
            {
                return Err(Error::UnexpectedReply);
            }
            if status[..2] != [2, b'O'] {
                return Err(Error::UnexpectedReply);
            }
        }
        Ok(())
    }
    fn charge(&self) -> Result<Battery, Error> {
        if self.bus == Bus::Macronix {
            let mut mode = [0; 64];
            mode[..2].copy_from_slice(&[1, 64]);
            send(&self.device, &mode, false)?;
            self.wait(|f| {
                f.starts_with(&[1, 64])
                    .then_some(if f.starts_with(&[1, 64, 1, 1]) {
                        Ok(())
                    } else {
                        Err(Error::UnexpectedReply)
                    })
            })?;
        }
        let result = self.command(Command::Remote(true)).and_then(|_| {
            match self.command(Command::Percent) {
                Ok(value) => Ok(value as u8),
                Err(Error::Unavailable) if self.pid != 0x054e => {
                    percent(self.command(Command::Battery)?)
                }
                Err(e) => Err(e),
            }
        });
        // Nawet utrata odpowiedzi po wejściu w tryb zdalny wymaga powrotu.
        self.command(Command::Remote(false))
            .map_err(|_| Error::NotConfirmed)?;
        Ok(Battery {
            percent: result?,
            charging: None,
        })
    }
}
fn percent(mv: u16) -> Result<u8, Error> {
    const CURVE: [u16; 11] = [
        3300, 3680, 3750, 3790, 3830, 3870, 3910, 3960, 4020, 4080, 4150,
    ];
    if !(2500..=4500).contains(&mv) {
        return Err(Error::UnexpectedReply);
    }
    for (i, pair) in CURVE.windows(2).enumerate() {
        if mv <= pair[1] {
            return Ok(
                (10 * i) as u8 + (10 * mv.saturating_sub(pair[0]) / (pair[1] - pair[0])) as u8
            );
        }
    }
    Ok(100)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_charge_retains_zero_and_rejects_malformed_properties() {
        let group = [80, 73, 8, 0, 0, 0, 0, 0, 4, 0, 0x21, 1, 1, 0];
        for (bus, prefix) in [
            (Bus::YsTech, &[2, 14][..]),
            (Bus::Macronix, &[1, 128, 14][..]),
        ] {
            let mut answer = [prefix, &group].concat();
            let query = bus.request(9, Command::Percent);
            assert_eq!(query[2], 8);
            assert!(query.windows(8).any(|p| p == [80, 65, 8, 9, 3, 33, 0, 0]));
            assert_eq!(bus.answer(&answer, 9, Command::Percent), Some(Ok(0)));
            *answer.last_mut().unwrap() = 101;
            assert_eq!(
                bus.answer(&answer, 9, Command::Percent),
                Some(Err(Error::UnexpectedReply))
            );
            answer[prefix.len() + 10] = 0x2a;
            assert_eq!(bus.answer(&answer, 9, Command::Percent), None);
        }
    }
    #[test]
    fn two_bridges_accept_only_their_own_voltage_reply() {
        let payload = [80, 73, 0, 0, 0, 0, 0, 0, 5, 0, 6, 129, 0, 120, 15];
        let ys = [&[2, 15][..], &payload].concat();
        let mx = [&[1, 128, 15][..], &payload].concat();
        for (bus, good, bad) in [(Bus::YsTech, &ys, &mx), (Bus::Macronix, &mx, &ys)] {
            assert_eq!(bus.answer(good, 1, Command::Battery), Some(Ok(3960)));
            assert_eq!(bus.answer(good, 2, Command::Battery), None);
            assert_eq!(bus.answer(bad, 1, Command::Battery), None);
            for end in 0..good.len() {
                assert_eq!(bus.answer(&good[..end], 1, Command::Battery), None);
            }
        }
        assert_eq!(percent(3960), Ok(70));
        assert!(percent(0).is_err());
        assert_eq!(crc(b"123456789"), 0x31c3);
        assert_eq!(
            Bus::Macronix.request(1, Command::Battery)[..10],
            [1, 128, 7, 80, 65, 6, 1, 1, 0, 49]
        );
        assert_eq!(
            Bus::YsTech.request(2, Command::Remote(false))[5..12],
            [80, 65, 14, 2, 2, 225, 0]
        );
    }
}
