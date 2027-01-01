//! One travel request per occupied half of the Gamma sensor matrix. Use the
//! same positions and units as the preview. No setup, lights or flash writes.
use super::{KEYS, Port, sensors};
use crate::protocols::{BUS, HidPort, calibrating};
use ngine_core::{
    analog::{Keys, Reader, Sample, Source},
    device::Error,
    hid::Collection,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Board {
    collection: Collection,
    instance: String,
}

pub(crate) fn source(collection: Collection, instance: String) -> Arc<dyn Source> {
    Arc::new(Board {
        collection,
        instance,
    })
}

impl Source for Board {
    fn note(&self) -> Option<&'static str> {
        Some(ngine_core::t!("analog.gamma"))
    }

    fn keys(&self) -> &[u8] {
        &KEYS
    }

    fn open(&self, keys: Keys) -> Result<Box<dyn Reader>, Error> {
        let selection = Selection::new(keys)?;
        let port = HidPort(self.collection.open(&self.instance)?);
        Ok(Box::new(Stream {
            port,
            selection,
            instance: self.instance.clone(),
        }))
    }
}

pub(super) struct Selection([Option<usize>; 10]);

impl Selection {
    pub(super) fn new(keys: Keys) -> Result<Self, Error> {
        let mut positions = [None; 10];
        for (place, key) in positions.iter_mut().zip(keys) {
            if key != 0 {
                *place = Some(sensors::position(key.into())?);
            }
        }
        if positions.iter().all(Option::is_none) {
            return Err(Error::Unavailable);
        }
        Ok(Self(positions))
    }

    pub(super) fn poll(&self, port: &mut dyn Port) -> Result<Sample, Error> {
        let mut sample = [0; 10];
        for half in 0..2 {
            if !self.0.iter().flatten().any(|&i| i / sensors::HALF == half) {
                continue;
            }
            let values = sensors::depths(port, half as u8 + 1)?;
            for (position, dst) in self.0.iter().zip(&mut sample) {
                let Some(i) = *position else { continue };
                if i / sensors::HALF != half {
                    continue;
                }
                let raw = values[i % sensors::HALF];
                let depth = u32::from(raw).min(sensors::FULL);
                *dst = ((depth * 65535 + sensors::FULL / 2) / sensors::FULL) as u16;
            }
        }
        Ok(sample)
    }
}

struct Stream {
    port: HidPort,
    selection: Selection,
    instance: String,
}

impl Reader for Stream {
    fn read(&mut self) -> Result<Option<Sample>, Error> {
        // Leave an opportunity for a waiting LED frame or settings request
        // between acquisitions. Never hold the bus for the life of a profile.
        std::thread::sleep(Duration::from_millis(1));
        let Ok(_turn) = BUS.try_lock() else {
            return Ok(None);
        };
        if calibrating(&self.instance) {
            return Ok(None);
        }
        let start = Instant::now();
        let data = self.selection.poll(&mut self.port)?;
        Ok((start.elapsed() < Duration::from_millis(35)).then_some(data))
    }
}
