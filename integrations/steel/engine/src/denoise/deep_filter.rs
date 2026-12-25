//! DeepFilterNet3 na procesorze. Model jest wbudowany w program.

use anyhow::{Result, ensure};
use df::tract::{DfParams, DfTract, RuntimeParams};
use ndarray::Array2;

use super::{Engine, HOP};

pub struct DeepFilter {
    model: DfTract,
    noisy: Array2<f32>,
    clean: Array2<f32>,
    strength: f32,
}

// SAFETY: `DfTract` nie dzieli danych z innymi wątkami, a po przekazaniu
// używa go tylko wątek, który go dostał.
unsafe impl Send for DeepFilter {}

impl DeepFilter {
    pub fn new(channels: usize) -> Result<Self> {
        let params = RuntimeParams::default_with_ch(channels);
        let model = DfTract::new(DfParams::default(), &params)?;
        ensure!(
            model.sr == 48_000 && model.hop_size == HOP,
            "model pracuje w innym formacie: {} Hz, {} próbek",
            model.sr,
            model.hop_size
        );
        let mut filter = Self {
            model,
            noisy: Array2::zeros((channels, HOP)),
            clean: Array2::zeros((channels, HOP)),
            strength: -1.0,
        };
        filter.set_strength(1.0);
        // Pierwsza ramka przygotowuje bufory i trwa dłużej od następnych.
        filter.process(&mut vec![[1e-3; HOP]; channels])?;
        Ok(filter)
    }
}

impl Engine for DeepFilter {
    fn process(&mut self, planes: &mut [[f32; HOP]]) -> Result<()> {
        for (mut row, plane) in self.noisy.rows_mut().into_iter().zip(planes.iter()) {
            for (slot, x) in row.iter_mut().zip(plane) {
                *slot = x.clamp(-0.999, 0.999);
            }
        }
        self.model
            .process(self.noisy.view(), self.clean.view_mut())?;
        for (row, plane) in self.clean.rows().into_iter().zip(planes) {
            for (slot, x) in plane.iter_mut().zip(row) {
                *slot = *x;
            }
        }
        Ok(())
    }

    fn set_strength(&mut self, strength: f32) {
        if strength != self.strength {
            self.strength = strength;
            // Pełna siła znosi limit; niższa zostawia część tła.
            let limit = if strength >= 0.99 {
                100.0
            } else {
                40.0 * strength
            };
            self.model.set_atten_lim(limit);
        }
    }
}
