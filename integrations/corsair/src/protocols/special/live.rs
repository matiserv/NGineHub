use super::{Error, Kind, Peer, Port, modern, turn};
use crate::protocols::Debt;
use ngine_core::{config::Rgb, lights::Output, live::Frame};
use std::time::{Duration, Instant};

const KEEPALIVE: Duration = Duration::from_secs(5);

pub(super) struct Live<P: Port> {
    port: P,
    peer: Peer,
    usb: u16,
    debt: Debt,
    rival: fn() -> bool,
    last: Option<Instant>,
    instance: String,
    pub(super) verified: Option<Instant>,
}

fn clipper(frame: &Frame) -> [u8; 413] {
    // Mapa US. Większość klawiszy używa numerów HID. Spacja ma trzy
    // fizyczne diody. Nieużywane pozycje i dwa bajty końcowe są zerowe.
    let mut image = [0; 413];
    for led in 0..137 {
        let key = match led {
            0 | 1 => 44,
            4..=49 | 51 | 52 | 54..=57 => led as u8,
            105..=111 => 224 + (led - 105) as u8,
            101 | 122 => 240,
            _ => continue,
        };
        let Rgb(r, g, b) = frame.key(key).unwrap_or_default();
        image[led * 3..led * 3 + 3].copy_from_slice(&[r, g, b]);
    }
    image
}

fn zone(frame: &Frame, i: usize) -> Rgb {
    frame.zones.get(i).copied().unwrap_or_default()
}

impl<P: Port> Live<P> {
    pub(super) fn new(port: P, peer: Peer, pid: u16, instance: &str, rival: fn() -> bool) -> Self {
        let debt = Debt(format!("corsair-extra-{instance}-{:?}", peer.identity()));
        Self {
            port,
            peer,
            usb: pid,
            debt,
            rival,
            last: None,
            instance: instance.to_owned(),
            verified: None,
        }
    }

    fn modern(&mut self, data: &[u8]) -> Result<(), Error> {
        modern::command(&mut self.port, self.peer.path, data).map(|_| ())
    }

    fn same_route(&mut self) -> Result<(), Error> {
        self.verified = None;
        if self.peer.path != 0 && modern::paired(&mut self.port, self.usb)? != self.peer {
            return Err(Error::ChangedMeanwhile);
        }
        self.verified = Some(Instant::now());
        Ok(())
    }

    fn begin(&mut self) -> Result<(), Error> {
        self.debt.owe();
        match self.peer.kind {
            Kind::Hs80 => {
                for (report, v) in [(0xc8, 0), (0xc8, 1), (0xc9, 0x64), (0xc9, 0x66)] {
                    self.port.send(report, &[v])?;
                }
                Ok(())
            }
            Kind::DarkCore => self.port.send(0, &[7, 4, 2]),
            Kind::Nightsword | Kind::Sabre3 | Kind::Clipper => {
                self.modern(&[1, 3, 0, 2])?;
                if self.peer.kind == Kind::Clipper {
                    self.modern(&[0x0d, 1, 0x22])
                } else {
                    self.modern(&[0x0d, 0, 1])
                }
            }
            _ => Err(Error::LightingUnavailable),
        }
    }

    fn paint(&mut self, frame: &Frame) -> Result<(), Error> {
        match self.peer.kind {
            Kind::Hs80 => {
                let Rgb(r, g, b) = zone(frame, 0);
                self.port.send(0xcb, &[3, 0x1c, r, 0x16, g, 0x17, b])
            }
            Kind::DarkCore => {
                for (i, (zone_id, kind)) in [(1, 3), (4, 5), (2, 4)].into_iter().enumerate() {
                    let Rgb(r, g, b) = zone(frame, i);
                    self.port.send(
                        0,
                        &[7, 0xaa, 0, 0, zone_id, 7, 0, 0, 100, r, g, b, r, g, b, kind],
                    )?;
                }
                Ok(())
            }
            Kind::Clipper => {
                let image = clipper(frame);
                let mut payload = Vec::with_capacity(image.len() + 6);
                payload.extend_from_slice(&(image.len() as u32).to_le_bytes());
                payload.extend_from_slice(&[0x12, 0]);
                payload.extend_from_slice(&image);
                for (i, chunk) in payload.chunks(59).enumerate() {
                    let opcode = if i == 0 { 6 } else { 7 };
                    self.modern(&[&[opcode, 1][..], chunk].concat())?;
                }
                Ok(())
            }
            Kind::Nightsword | Kind::Sabre3 => {
                let n = if self.peer.kind == Kind::Nightsword {
                    3
                } else {
                    1
                };
                let mut payload = vec![0; 6 + n * 3];
                payload[0] = 6;
                payload[2] = (n * 3) as u8;
                for i in 0..n {
                    let Rgb(r, g, b) = zone(frame, i);
                    payload[6 + i] = r;
                    payload[6 + n + i] = g;
                    payload[6 + 2 * n + i] = b;
                }
                self.modern(&payload)
            }
            _ => Err(Error::LightingUnavailable),
        }
    }

    fn restore(&mut self) -> Result<(), Error> {
        self.last = None;
        if !self.debt.is_owed() {
            return Ok(());
        }
        if !(self.rival)() {
            if let Err(e) = self.same_route() {
                if e == Error::ChangedMeanwhile {
                    self.debt.settle();
                }
                return Err(e);
            }
            match self.peer.kind {
                Kind::Hs80 => self.port.send(0xc8, &[0])?,
                Kind::DarkCore => self.port.send(0, &[7, 4, 1])?,
                _ => self.modern(&[1, 3, 0, 1])?,
            }
        }
        self.debt.settle();
        Ok(())
    }
}

impl<P: Port> Output for Live<P> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let _turn = turn(&self.instance);
        if (self.rival)() {
            self.last = None;
            self.debt.settle();
            return Err(Error::Unavailable);
        }
        if self.last.is_none()
            || self
                .verified
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.same_route()?;
        }
        let result = if self.last.is_none() {
            self.restore()?;
            self.begin().and_then(|_| self.paint(frame))
        } else if self.last.is_some_and(|t| t.elapsed() >= KEEPALIVE) && self.heartbeat() {
            self.modern(&[0x12]).and_then(|_| self.paint(frame))
        } else {
            self.paint(frame)
        };
        if result.is_ok() {
            self.last = Some(Instant::now());
        } else {
            let _ = self.restore();
        }
        result
    }

    fn refresh_at(&self) -> Option<Instant> {
        if self.heartbeat() {
            self.last.map(|t| t + KEEPALIVE)
        } else {
            None
        }
    }
    fn release(&mut self) -> Result<(), Error> {
        let _turn = turn(&self.instance);
        self.restore()
    }
}

impl<P: Port> Live<P> {
    fn heartbeat(&self) -> bool {
        matches!(
            self.peer.kind,
            Kind::Clipper | Kind::Nightsword | Kind::Sabre3
        )
    }
}

impl<P: Port> Drop for Live<P> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}
