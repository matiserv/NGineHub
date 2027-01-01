//! Wired KC_HE. Stock firmware answers one position at a time. Never combine
//! a late reply with a newer sweep or infer pressure from digital keys.
use super::{BAD, Bank, Model, board, call, identity};
use ngine_core::{
    adapters::UsbInstance,
    analog::{Keys, Reader, Sample, Source},
    device::Error,
    protocols::qmk::{self, Port, Report, keymap},
};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Keyboard {
    usb: UsbInstance,
    model: Model,
    keys: Vec<u8>,
}

pub(crate) fn source(device: &crate::board::Board) -> Option<Arc<dyn Source>> {
    let model = board(device)?;
    // No calls to the device during discovery. VIA can remap positions.
    // The active layer-zero map is checked before any pressure requests.
    let keys = crate::axes::candidates(model.matrix);
    Some(Arc::new(Keyboard {
        usb: device.usb.clone(),
        model,
        keys,
    }))
}

impl Source for Keyboard {
    fn keys(&self) -> &[u8] {
        &self.keys
    }

    fn note(&self) -> Option<&'static str> {
        Some(ngine_core::t!("analog.keychron"))
    }

    fn open(&self, keys: Keys) -> Result<Box<dyn Reader>, Error> {
        let usb = &self.usb;
        let selection = qmk::talk(usb.vid, usb.pid, &usb.id, |port| {
            Selection::load(port, usb.pid, self.model, keys)
        })?;
        let port = qmk::TravelReader::keychron(usb.pid, &usb.id)?;
        Ok(Box::new(Stream { port, selection }))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Format {
    version: u8,
    max: u16,
}

impl Format {
    fn load(port: &mut dyn Port, model: Model, bank: Bank) -> Result<Self, Error> {
        if (bank.version < 5) != model.travel {
            return Err(Error::OtherModel);
        }
        let unit = bank.microns;
        let max = if bank.axis {
            let raw = call(port, 0x50, &[])?;
            u16::from_le_bytes([raw[3], raw[4]])
        } else if bank.version == 5 && matches!(unit, 1 | 10) {
            // Standard Keychron HE 8K switches have 3.35 mm travel.
            3350 / unit
        } else if bank.version < 5 {
            // Early Q/K firmware has no switch selector.
            40
        } else {
            return Err(Error::Unavailable);
        };
        if !(2000..=5000).contains(&(u32::from(max) * u32::from(unit))) {
            return Err(BAD);
        }
        Ok(Self {
            version: bank.version,
            max,
        })
    }

    fn depth(self, row: u8, col: u8, reply: Report) -> Result<u16, Error> {
        if reply[..2] != [0xa9, 0x30] || (self.version >= 3 && reply[3..5] != [row, col]) {
            return Err(BAD);
        }
        let (raw, max) = match self.version {
            1 => (u16::from(reply[2]), self.max),
            // Both the distance in tenths of a millimetre and a finer
            // 6-count-per-tenth reading are present in these revisions.
            2..=4 => {
                let offset = if self.version == 2 { 2 } else { 5 };
                let coarse = u16::from(reply[offset]);
                let fine = u16::from(reply[offset + 1]);
                if coarse == 0 || (fine.abs_diff(coarse * 6) <= 6 && fine != 0) {
                    (fine, self.max * 6)
                } else {
                    (coarse, self.max)
                }
            }
            5 => (u16::from_le_bytes([reply[5], reply[6]]), self.max),
            _ => return Err(BAD),
        };
        if raw > max + max / 4 {
            return Err(BAD);
        }
        let max = u32::from(max);
        Ok(((u32::from(raw).min(max) * 65535 + max / 2) / max) as u16)
    }
}

struct Selection {
    positions: [Option<(u8, u8)>; 10],
    format: Format,
}

impl Selection {
    fn load(port: &mut dyn Port, pid: u16, model: Model, keys: Keys) -> Result<Self, Error> {
        identity(port, pid)?;
        let bank = Bank::query(port)?;
        let format = Format::load(port, model, bank)?;
        let base = keymap::read_layer(port, model.matrix, 0)?;
        let cols = usize::from(model.matrix.1);
        let positions = crate::axes::positions(&base, keys)?.map(|position| {
            position.map(|idx| {
                let idx = usize::from(idx);
                ((idx / cols) as u8, (idx % cols) as u8)
            })
        });
        Ok(Self { positions, format })
    }

    fn sweep(
        &self,
        mut read: impl FnMut(u8, u8) -> Result<Option<Report>, Error>,
    ) -> Result<Option<Sample>, Error> {
        let mut sample = [0; 10];
        for (out, position) in sample.iter_mut().zip(self.positions) {
            if let Some((row, col)) = position {
                let Some(report) = read(row, col)? else {
                    return Ok(None);
                };
                *out = self.format.depth(row, col, report)?;
            }
        }
        Ok(Some(sample))
    }
}

struct Stream {
    port: qmk::TravelReader,
    selection: Selection,
}

impl Reader for Stream {
    fn read(&mut self) -> Result<Option<Sample>, Error> {
        std::thread::sleep(Duration::from_millis(2));
        let start = Instant::now();
        let data = self.selection.sweep(|row, col| {
            if start.elapsed() >= Duration::from_millis(25) {
                return Ok(None);
            }
            self.port.read(row, col)
        })?;
        Ok(data.filter(|_| start.elapsed() < Duration::from_millis(30)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keychron::model;

    struct TestPort {
        keys: [u8; 4],
        version: u8,
        axis: bool,
        maximum: u16,
    }

    impl Port for TestPort {
        fn exchange(&mut self, mut r: Report) -> Result<Report, Error> {
            match (r[0], r[1]) {
                (1, 0) => r[1..7].copy_from_slice(&[0, 12, 0x34, 0x34, 0x0b, 0x20]),
                (0x12, 0) => {
                    assert_eq!(&r[2..4], &[0, 8]);
                    for (dst, k) in r[4..12].as_chunks_mut::<2>().0.iter_mut().zip(self.keys) {
                        dst.copy_from_slice(&u16::from(k).to_be_bytes());
                    }
                }
                (0xa9, 1) => {
                    r[2] = self.version;
                    r[4] = self.axis.into();
                }
                (0xa9, 0x10) => r[2..9].copy_from_slice(&[0, 3, 200, 0, 0, 0, 3]),
                (0xa9, 0x50) if self.axis => r[3..5].copy_from_slice(&self.maximum.to_le_bytes()),
                _ => panic!("Unexpected write or configuration command"),
            }
            Ok(r)
        }
    }

    fn frame(row: u8, column: u8, coarse: u8, pressure: u8) -> Report {
        let mut r = [0; 32];
        r[..7].copy_from_slice(&[0xa9, 0x30, 0, row, column, coarse, pressure]);
        r
    }

    #[test]
    fn wired_kc_he_maps_the_actual_base_and_discards_partial_sweeps() {
        let model = Model {
            matrix: (2, 2),
            ..model(0x0b20).unwrap()
        };
        let mut port = TestPort {
            keys: [26, 4, 22, 7],
            version: 4,
            axis: true,
            maximum: 40,
        };
        let map = ngine_core::analog::Mapping::default().keys;
        let selection = Selection::load(&mut port, 0x0b20, model, map).unwrap();
        let data = selection
            .sweep(|r, c| {
                let distance = [40, 20, 10, 0][usize::from(r * 2 + c)];
                Ok(Some(frame(r, c, distance, distance * 6)))
            })
            .unwrap()
            .unwrap();
        assert_eq!(&data[..4], &[32768, 0, 16384, 65535]);
        assert_eq!(
            selection.sweep(|r, c| Ok((r == 0).then(|| frame(r, c, 40, 240)))),
            Ok(None)
        );
        assert_eq!(
            selection.sweep(|r, c| Ok(Some(frame(r, 1 - c, 20, 120)))),
            Err(BAD)
        );
        port.keys[3] = 4;
        assert!(matches!(
            Selection::load(&mut port, 0x0b20, model, map),
            Err(Error::Ambiguous)
        ));
        port.keys[3] = 0;
        assert!(matches!(
            Selection::load(&mut port, 0x0b20, model, map),
            Err(Error::OtherModel)
        ));
        port.maximum = 0;
        assert!(matches!(
            Selection::load(&mut port, 0x0b20, model, map),
            Err(Error::UnexpectedReply)
        ));
    }

    #[test]
    fn every_wire_version_uses_its_own_layout_and_scale() {
        let mut r = [0; 32];
        r[..4].copy_from_slice(&[0xa9, 0x30, 20, 121]);
        let mut f = Format {
            version: 1,
            max: 40,
        };
        assert_eq!(f.depth(4, 6, r), Ok(32768));
        f.version = 2;
        assert_eq!(f.depth(4, 6, r), Ok(33041));
        for v in [3, 4] {
            f.version = v;
            assert_eq!(f.depth(2, 7, frame(2, 7, 20, 120)), Ok(32768));
            assert_eq!(f.depth(2, 7, frame(2, 7, 255, 255)), Err(BAD));
        }
        let mut port = TestPort {
            keys: [0; 4],
            version: 5,
            axis: false,
            maximum: 0,
        };
        let bank = Bank::query(&mut port).unwrap();
        let f = Format::load(&mut port, model(0x1010).unwrap(), bank).unwrap();
        assert_eq!(f.max, 3350);
        let [lo, hi] = 1675u16.to_le_bytes();
        assert_eq!(f.depth(4, 6, frame(4, 6, lo, hi)), Ok(32768));
        assert_eq!(
            Format::load(&mut port, model(0x0b20).unwrap(), bank),
            Err(Error::OtherModel)
        );
    }

    #[test]
    fn eligible_boards_never_include_wireless_receivers_or_vial() {
        let mut b = crate::board::Board {
            usb: UsbInstance {
                vid: 0x3434,
                pid: 0x0b10,
                id: "unit".into(),
            },
            has_vial_mark: false,
        };
        assert!(source(&b).unwrap().keys().contains(&26));
        b.usb.pid = 0xd030;
        assert!(source(&b).is_none());
        b.usb.pid = 0x0b00;
        let pad = source(&b).unwrap();
        assert!(pad.keys().contains(&89));
        assert!(!pad.keys().contains(&26));
        b.has_vial_mark = true;
        assert!(source(&b).is_none());
    }
}
