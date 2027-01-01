//! MAD68 HE 373b:105c returns four five-byte records in one pressure reply.
//! Base positions are read from this unit instead of using a fixed layout.
use super::{BAD, Error, Link, base_map, number, version};
use crate::native::{BUS, Bus, MAD, title};
use ngine_core::{
    adapters::UsbInstance,
    analog::{Keys, Reader, Sample, Source},
};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Keyboard {
    usb: UsbInstance,
    keys: Vec<u8>,
}

pub(crate) fn source(board: &crate::board::Board) -> Option<Arc<dyn Source>> {
    if board.has_vial_mark || title(&board.usb) != Some(MAD) {
        return None;
    }
    Some(Arc::new(Keyboard {
        usb: board.usb.clone(),
        keys: crate::axes::candidates((5, 15)),
    }))
}

impl Source for Keyboard {
    fn keys(&self) -> &[u8] {
        &self.keys
    }

    fn note(&self) -> Option<&'static str> {
        Some(ngine_core::t!("analog.mad"))
    }

    fn open(&self, keys: Keys) -> Result<Box<dyn Reader>, Error> {
        let _turn = BUS.lock().unwrap_or_else(|e| e.into_inner());
        let mut bus = Bus::open(&self.usb)?;
        version(&mut bus)?;
        let base: Vec<u16> = base_map(&mut bus)?
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_be_bytes)
            .collect();
        let selection = Selection::new(crate::axes::positions(&base, keys)?);
        Ok(Box::new(Stream { bus, selection }))
    }
}

struct Selection {
    groups: Vec<u8>,
    positions: [Option<u8>; 10],
}

impl Selection {
    fn new(positions: [Option<u8>; 10]) -> Self {
        let mut groups = Vec::new();
        for key in positions.iter().flatten() {
            let start = key & !3;
            if !groups.contains(&start) {
                groups.push(start);
            }
        }
        Self { groups, positions }
    }

    fn sweep(
        &self,
        mut query: impl FnMut([u8; 8]) -> Result<[u8; 32], Error>,
    ) -> Result<Sample, Error> {
        let mut sample = [0; 10];
        for &group in &self.groups {
            let request = [2, 0x96, 0x1c, 0, 0, 0, group, (75 - group).min(4)];
            let reply = query(request)?;
            if reply[..3] != request[..3] || reply[5..8] != request[5..8] {
                return Err(BAD);
            }
            for (dst, position) in sample.iter_mut().zip(self.positions) {
                if let Some(position) = position
                    && position & !3 == group
                {
                    let offset = 10 + usize::from(position % 4) * 5;
                    let raw = number(&reply, offset).min(350);
                    *dst = ((raw * 65535 + 175) / 350) as u16;
                }
            }
        }
        Ok(sample)
    }
}

struct Stream {
    bus: Bus,
    selection: Selection,
}

impl Reader for Stream {
    fn read(&mut self) -> Result<Option<Sample>, Error> {
        std::thread::sleep(Duration::from_millis(2));
        let Ok(_turn) = BUS.try_lock() else {
            return Ok(None);
        };
        let start = Instant::now();
        let sample = self.selection.sweep(|request| {
            let mut reply = [0; 32];
            let mut pending = 0;
            while self
                .bus
                .device
                .read_key_travel(&mut reply, 0)
                .map_err(|_| Error::Unavailable)?
                > 0
            {
                pending += 1;
                if pending > 32 {
                    return Err(BAD);
                }
            }
            if start.elapsed() >= Duration::from_millis(25) {
                return Err(Error::Unavailable);
            }
            self.bus.send(&request)?;
            if self
                .bus
                .device
                .read_key_travel(&mut reply, 5)
                .map_err(|_| Error::Unavailable)?
                != 32
            {
                return Err(BAD);
            }
            Ok(reply)
        })?;
        Ok((start.elapsed() < Duration::from_millis(30)).then_some(sample))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_mad68_request_stops_at_the_matrix_boundary() {
        let mut positions = [None; 10];
        positions[9] = Some(74);
        let sample = Selection::new(positions)
            .sweep(|r| {
                assert_eq!(&r[6..], &[72, 3]);
                let mut reply = [0; 32];
                reply[..8].copy_from_slice(&r);
                reply[20..22].copy_from_slice(&350u16.to_be_bytes());
                Ok(reply)
            })
            .unwrap();
        assert_eq!(sample[9], u16::MAX);
    }

    #[test]
    fn mad68_returns_complete_scans_for_distinct_groups_only() {
        let selection = Selection::new([
            Some(6),
            Some(18),
            Some(5),
            Some(7),
            None,
            None,
            None,
            None,
            None,
            None,
        ]);
        let mut calls = Vec::new();
        let sample = selection
            .sweep(|r| {
                calls.push(r);
                let mut reply = [0; 32];
                reply[..8].copy_from_slice(&r);
                reply[15..17].copy_from_slice(&175u16.to_be_bytes());
                if r[6] == 4 {
                    reply[20..22].copy_from_slice(&350u16.to_be_bytes());
                }
                reply[25..27].copy_from_slice(&700u16.to_be_bytes());
                Ok(reply)
            })
            .unwrap();
        assert_eq!(
            calls,
            [
                [2, 0x96, 0x1c, 0, 0, 0, 4, 4],
                [2, 0x96, 0x1c, 0, 0, 0, 16, 4]
            ]
        );
        assert_eq!(&sample[..5], &[65535, 0, 32768, 65535, 0]);
        assert_eq!(
            selection.sweep(|r| {
                let mut reply = [0; 32];
                reply[..8].copy_from_slice(&r);
                reply[6] = 4;
                Ok(reply)
            }),
            Err(BAD)
        );
    }
}
