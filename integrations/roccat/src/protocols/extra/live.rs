use super::{AIR_DELAY, Error, Port, Product, xp_air};
use crate::protocols::{Debt, in_turn};
use ngine_core::{config::Rgb, lights::Output, live::Frame};
use std::time::{Duration, Instant};

pub(super) struct Live {
    product: Product,
    port: Box<dyn Port>,
    debt: Debt,
    rival: fn() -> bool,
    last: Option<Instant>,
    heartbeat: Option<Instant>,
}

fn colour(frame: &Frame, n: usize) -> [u8; 3] {
    let Rgb(r, g, b) = frame.zones.get(n).copied().unwrap_or_default();
    [r, g, b]
}

impl Live {
    pub(super) fn new(
        product: Product,
        port: Box<dyn Port>,
        instance: &str,
        rival: fn() -> bool,
    ) -> Self {
        Self {
            product,
            port,
            debt: Debt(instance.to_owned()),
            rival,
            last: None,
            heartbeat: None,
        }
    }

    fn mouse(&self) -> Option<(u8, bool)> {
        match self.product {
            Product::XpCable => Some((0, true)),
            Product::XpReceiver => Some((1, true)),
            Product::BurstCable => Some((0, false)),
            Product::BurstReceiver => Some((1, false)),
            _ => None,
        }
    }

    fn output(&mut self, raw: &[u8]) -> Result<(), Error> {
        if (self.rival)() {
            return Err(Error::Unavailable);
        }
        let (offset, size) = match self.product {
            Product::EloUsb => (0, 17),
            Product::EloAir | Product::SynAir => (1, 65),
            Product::Torch => (1, 6),
            _ => return Err(Error::OtherModel),
        };
        let mut packet = vec![0; size];
        packet[offset..offset + raw.len()].copy_from_slice(raw);
        self.port.send_output(&packet)?;
        match self.product {
            Product::EloAir => self.port.pause(AIR_DELAY),
            Product::EloUsb => self.port.pause(Duration::from_millis(40)),
            Product::Torch if raw.len() == 2 => self.port.pause(Duration::from_millis(100)),
            Product::Torch if !raw.is_empty() => self.port.pause(Duration::from_millis(7)),
            _ => {}
        }
        Ok(())
    }

    fn take(&mut self) -> Result<(), Error> {
        self.debt.owe();
        if let Some((target, xp)) = self.mouse() {
            if target == 1 && xp {
                xp_air::check_link(&mut *self.port)?;
            }
            self.port
                .send_feature(&xp_air::packet(target, 0x4e, 6, &[1, 1, 1, 0xff]))?;
            self.port.pause(Duration::from_millis(80));
            if xp && xp_air::status(&mut *self.port, target)?.first() != Some(&1) {
                return Err(Error::NotConfirmed);
            }
            return Ok(());
        }
        match self.product {
            Product::Dock => self.port.send_feature(&[1, 0xff, 0xff, 0, 0]),
            Product::Torch => {
                self.output(&[0x80, 0x80])?;
                self.output(&[0x80, 2])?;
                self.output(&[0x80, 2])?;
                self.output(&[])
            }
            Product::EloAir | Product::EloUsb => {
                self.output(&[0xff, 2])?;
                if self.product == Product::EloAir {
                    self.output(&[0xff, 3, 0, 1, 0, 1])?;
                } else {
                    self.output(&[0xff, 3, 0, 1])?;
                }
                self.output(&[0xff, 4])?;
                self.output(&[0xff, 1])
            }
            Product::SynAir => {
                let mut init = [0xff; 18];
                init[..9].copy_from_slice(&[0xfe, 1, 0, 0, 0, 9, 8, 2, 0]);
                self.output(&init)?;
                self.output(&[0xfe, 2, 0, 0, 1])?;
                self.heartbeat = Some(Instant::now());
                Ok(())
            }
            _ => Err(Error::OtherModel),
        }
    }

    fn paint(&mut self, frame: &Frame) -> Result<(), Error> {
        if let Some((target, xp)) = self.mouse() {
            let mut payload = vec![0; if xp { 21 } else { 12 }];
            let skip = if xp { 3 } else { 0 };
            if xp && target == 0 {
                payload[..3].copy_from_slice(b"mpa");
            }
            for i in 0..if xp { 5 } else { 4 } {
                let from = skip + i * 3;
                payload[from..from + 3].copy_from_slice(&colour(frame, i));
            }
            self.port
                .send_feature(&xp_air::packet(target, 0x4d, 6, &payload))?;
            if !xp && target == 1 {
                self.port
                    .send_feature(&xp_air::packet(target, 0x44, 7, &[]))?;
            }
            return Ok(());
        }
        let [r, g, b] = colour(frame, 0);
        match self.product {
            Product::Dock => {
                let mut data = [0xff; 17];
                data[0] = 3;
                for i in 0..4 {
                    data[1 + 4 * i..4 + 4 * i].copy_from_slice(&colour(frame, i));
                }
                self.port.send_feature(&data)
            }
            Product::EloUsb | Product::EloAir => self.output(&[0xff, 4, 0, 0, r, g, b]),
            Product::Torch => {
                self.output(&[0x80, r >> 3, (r >> 6) | (g >> 2), (g >> 7) | (b >> 2)])?;
                self.output(&[])
            }
            Product::SynAir => {
                if self.refresh() {
                    self.output(&[0xfe, 4])?;
                    self.heartbeat = Some(Instant::now());
                }
                let [r2, g2, b2] = colour(frame, 1);
                self.output(&[0xfe, 3, 0, 0, r, g, b, r2, g2, b2])
            }
            _ => Err(Error::OtherModel),
        }
    }

    fn stop(&mut self) -> Result<(), Error> {
        self.last = None;
        self.heartbeat = None;
        if !self.debt.is_owed() {
            return Ok(());
        }
        if !(self.rival)() {
            if let Some((target, _)) = self.mouse() {
                self.port
                    .send_feature(&xp_air::packet(target, 0x4e, 6, &[0, 0, 0, 0xff]))?;
            } else {
                // Brak komendy przywrócenia profilu. Zostawiamy czarną klatkę.
                self.paint(&Frame::default())?;
            }
        }
        self.debt.settle();
        Ok(())
    }
}

impl Output for Live {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        in_turn(&self.debt.0.clone(), || {
            if (self.rival)() {
                self.stop()?;
                return Err(Error::Unavailable);
            }
            if self.product == Product::EloAir
                && let Some(last) = self.last
                && last.elapsed() < AIR_DELAY
            {
                self.port.pause(AIR_DELAY.saturating_sub(last.elapsed()));
            }
            let sent = if self.last.is_none() {
                self.stop()?;
                self.take().and_then(|_| self.paint(frame))
            } else {
                self.paint(frame)
            };
            if sent.is_ok() {
                self.last = Some(Instant::now());
            } else {
                let _ = self.stop();
            }
            sent
        })
    }

    fn refresh_at(&self) -> Option<Instant> {
        self.heartbeat.map(|t| t + Duration::from_secs(8))
    }

    fn release(&mut self) -> Result<(), Error> {
        in_turn(&self.debt.0.clone(), || self.stop())
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.release();
    }
}
