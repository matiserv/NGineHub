//! Explicit, RAM-only colour frames. The matrix has its own address space,
//! independent of the analog key codes. No profile or mode switch on read.
use super::{Fault, Reply, Report, Session, checksum, refusal, status};
use ngine_core::{
    config::Rgb,
    device::{Error, Input, Setting, Settings},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Linear,
    Classic,
    Extended {
        rows: u8,
        activate: u8,
        length: u8,
        last: u8,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    pub width: u8,
    pub height: u8,
    format: Format,
}
impl Layout {
    pub(crate) fn for_pid(pid: u16) -> Option<Self> {
        // Matrix sizes refer to controller addresses. E.g. the TKL V3
        // accepts unused columns, while Ornata V3 has a single row of zones.
        let (height, width) = match pid {
            0x004c => (1, 21),
            0x0226 => (9, 22),
            0x0266 => (8, 22),
            0x0257 | 0x0282 | 0x02b0 => (5, 15),
            0x02b9 | 0x02ba => (5, 14),
            0x0296 | 0x0298 => (6, 17),
            0x0243 | 0x026b | 0x02d5 | 0x02d7 | 0x0a24 => (6, 18),
            0x028f | 0x02a1 => (1, 10),
            0x0294 | 0x02a2 => (1, 1),
            0x02a3 => (1, 8),
            0x0227 | 0x0228 | 0x022a | 0x0237 | 0x0241 | 0x024e | 0x025a | 0x025c | 0x025d
            | 0x025e | 0x026c | 0x0290 | 0x0292 | 0x0293 | 0x0295 | 0x02a6 | 0x02a7 | 0x02cf
            | 0x02ea => (6, 22),
            _ => return None,
        };
        let format = match pid {
            0x004c => Format::Linear,
            0x0237 => Format::Classic,
            _ => {
                let activate = match pid {
                    0x025c | 0x0290 | 0x0296 | 0x02ba | 0x02d5 => 159,
                    0x0226 | 0x0227 | 0x022a | 0x0241 | 0x0243 | 0x024e | 0x0257 | 0x025a
                    | 0x0292 | 0x0295 | 0x0298 | 0x0a24 => 63,
                    _ => 31,
                };
                // 0F03 has a distinct transaction and row format on some PIDs.
                // 0266 sends an extra black triplet after its 22 logical columns.
                // Preserve the advertised length on other compact keyboards.
                let (rows, length, last) = match pid {
                    0x0257 => (0x1f, 50, 14),
                    0x0266 => (0x1f, 74, 22),
                    0x024e | 0x025a | 0x0a24 => (0x1f, 71, width - 1),
                    _ => (activate, 71, width - 1),
                };
                Format::Extended {
                    rows,
                    activate,
                    length,
                    last,
                }
            }
        };
        Some(Self {
            width,
            height,
            format,
        })
    }
    fn length(self) -> usize {
        usize::from(self.width) * usize::from(self.height)
    }
    fn setting(self, n: usize) -> Setting {
        let index = n as u8;
        Setting::MatrixColour(index / self.width, index % self.width)
    }
    fn row(self, number: u8, colours: &[Rgb]) -> Reply<Report> {
        if number >= self.height || colours.len() != usize::from(self.width) || self.width > 22 {
            return Err(Fault::Refused);
        }
        let mut frame = [0; 90];
        let last = self.width - 1;
        let (tx, prefix): (_, &[u8]) = match self.format {
            // 004C advertises 50 bytes, but 21 triplets occupy 63 bytes.
            Format::Linear => (255, &[50, 3, 12, 0, last]),
            Format::Classic => (255, &[70, 3, 11, 255, number, 0, last]),
            Format::Extended {
                rows, length, last, ..
            } => (rows, &[length, 15, 3, 0, 0, number, 0, last]),
        };
        frame[1] = tx;
        frame[5..5 + prefix.len()].copy_from_slice(prefix);
        for (out, Rgb(r, g, b)) in frame[5 + prefix.len()..88]
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(colours)
        {
            out.copy_from_slice(&[*r, *g, *b]);
        }
        frame[88] = checksum(&frame);
        Ok(frame)
    }
    pub(super) fn send(self, s: &mut Session, colours: &[Rgb]) -> Reply<()> {
        if colours.len() != self.length() {
            return Err(Fault::Refused);
        }
        for (n, row) in colours.chunks_exact(usize::from(self.width)).enumerate() {
            let frame = self.row(n as u8, row)?;
            let reply = s.device.exchange(&frame).map_err(Fault::Broken)?;
            if reply[1..5] != frame[1..5]
                || reply[6..8] != frame[6..8]
                || reply[88] != checksum(&reply)
            {
                return Err(Fault::Broken(Error::UnexpectedReply));
            }
            if reply[0] != status::DONE {
                return Err(refusal(reply[0]));
            }
        }
        // Latch every complete frame, including an otherwise identical row.
        let result = match self.format {
            Format::Classic | Format::Linear => s.exchange(255, (3, 10), &[5, 0])?,
            Format::Extended { activate, .. } => {
                s.exchange(activate, (15, 2), &[0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0])?
            }
        };
        if result[0] != status::DONE {
            return Err(refusal(result[0]));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Grid {
    layout: Layout,
    colours: Vec<Rgb>,
}
impl Grid {
    pub fn new(pid: u16) -> Option<Self> {
        let layout = Layout::for_pid(pid)?;
        Some(Self {
            layout,
            colours: vec![Rgb(0, 0, 0); layout.length()],
        })
    }
    pub fn describe(&self, mut settings: Settings) -> Settings {
        for (i, c) in self.colours.iter().enumerate() {
            let k = self.layout.setting(i);
            settings = settings.with(k, Input::Colour(*c));
            settings.not_reported.push(k);
            settings.maybe_forgotten.push(k);
        }
        settings
    }
    pub fn recall(&mut self, s: &Settings) {
        for (i, c) in self.colours.iter_mut().enumerate() {
            if let Some(rgb) = s.colour(self.layout.setting(i)) {
                *c = rgb;
            }
        }
    }
    pub fn send(&self, s: &mut Session) -> Reply<()> {
        self.layout.send(s, &self.colours)
    }
}
#[cfg(test)]
mod captures;
#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Sink {
        sent: Vec<Report>,
        break_at: Option<usize>,
    }
    impl super::super::Transport for Sink {
        fn exchange(&mut self, q: &Report) -> Result<Report, Error> {
            assert_eq!(q[88], checksum(q));
            self.sent.push(*q);
            if self.break_at == Some(self.sent.len()) {
                return Err(Error::Unavailable);
            }
            let mut answer = *q;
            answer[0] = status::DONE;
            Ok(answer)
        }
    }
    #[test]
    fn full_linear_payload_and_every_activation() {
        let m = Layout::for_pid(0x004c).unwrap();
        let mut dev = Sink::default();
        let mut leds = [Rgb(1, 2, 3); 21];
        leds[20] = Rgb(4, 5, 6);
        for _ in 0..2 {
            m.send(&mut Session { device: &mut dev }, &leds).unwrap();
        }
        assert_eq!(dev.sent.len(), 4);
        assert_eq!(&dev.sent[0][5..10], &[50, 3, 12, 0, 20]);
        assert_eq!(&dev.sent[0][70..73], &[4, 5, 6]);
        assert_eq!(&dev.sent[3][5..10], &[2, 3, 10, 5, 0]);
    }
    #[test]
    fn mixed_transactions_and_incomplete_rows() {
        for (pid, upload, latch) in [
            (0x024e, 31, 63),
            (0x025a, 31, 63),
            (0x0257, 31, 63),
            (0x0266, 31, 31),
            (0x02ba, 159, 159),
            (0x0237, 255, 255),
            (0x02b0, 31, 31),
        ] {
            let m = Layout::for_pid(pid).unwrap();
            let colours = vec![Rgb(9, 8, 7); m.length()];
            let mut dev = Sink::default();
            m.send(&mut Session { device: &mut dev }, &colours).unwrap();
            assert_eq!(dev.sent.len(), usize::from(m.height) + 1);
            assert_eq!(dev.sent[0][1], upload);
            assert_eq!(dev.sent.last().unwrap()[1], latch);
            let mut interrupted = Sink {
                break_at: Some(2),
                ..Default::default()
            };
            assert!(
                m.send(
                    &mut Session {
                        device: &mut interrupted
                    },
                    &colours
                )
                .is_err()
            );
            assert_eq!(interrupted.sent.len(), 2);
            assert!(m.row(m.height, &[]).is_err());
        }
    }
}
