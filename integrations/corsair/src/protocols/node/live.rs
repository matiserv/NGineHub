use std::{
    collections::HashSet,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use ngine_core::{config::Rgb, device::Error, lights::Output, live::Frame};

use super::guard;
use crate::protocols::{Debt, port::Port, turn};

#[cfg(test)]
mod tests;

const PART: usize = 50;
const REFRESH: Duration = Duration::from_secs(5);
const FLUSH: [u8; 2] = [0x33, 0xff];

struct Channel {
    length: usize,
    debt: Debt,
}

static BUSY: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

pub(super) struct Live<P: Port> {
    port: P,
    instance: String,
    channels: Vec<Channel>,
    rival: fn() -> bool,
    last: Option<Instant>,
    previous: Vec<Rgb>,
}

impl<P: Port> Live<P> {
    pub(super) fn new(
        port: P,
        instance: &str,
        lengths: Vec<usize>,
        rival: fn() -> bool,
    ) -> Result<Self, Error> {
        // Commander PRO ma 63 bajty danych, część urządzeń zgłasza 64.
        if !matches!(port.room(), 63 | 64) {
            return Err(Error::Unavailable);
        }
        let instance = instance.to_lowercase();
        if !BUSY
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(instance.clone())
        {
            return Err(Error::Unavailable);
        }
        let channels = lengths
            .into_iter()
            .enumerate()
            .map(|(i, length)| Channel {
                length,
                debt: Debt(format!("{instance}/node/{i}")),
            })
            .collect();
        Ok(Self {
            port,
            instance,
            channels,
            rival,
            last: None,
            previous: Vec::new(),
        })
    }

    fn exchange(&mut self, data: &[u8]) -> Result<(), Error> {
        if (self.rival)() {
            return Err(Error::Unavailable);
        }
        let _access = guard()?;
        // Odpowiedź nie zawiera numeru polecenia. Opróżniamy kolejkę m.in.
        // z odpowiedzi na pomiary innych programów obserwujących Commander PRO.
        for stale in 0..=32 {
            if self.port.receive(Duration::ZERO)?.is_none() {
                break;
            }
            if stale == 32 {
                return Err(Error::Unavailable);
            }
        }
        // Po pierwszej próbie przejęcia trzeba zwrócić kanał nawet w razie
        // zgubienia odpowiedzi. Samo czekanie na dostęp nic nie zmienia.
        if self.last.is_none()
            && let [0x38, channel, 2] = data
        {
            self.channels[usize::from(*channel)].debt.owe();
        }
        let mut packet = [0u8; 64];
        packet[..data.len()].copy_from_slice(data);
        self.port.send(0, &packet[..self.port.room()])?;
        let reply = self
            .port
            .receive(Duration::from_millis(200))?
            .ok_or(Error::Unavailable)?;
        match reply.as_slice() {
            [0, ..] if reply.len() == 16 => Ok(()),
            [0, 0, ..] if reply.len() == 17 => Ok(()),
            _ => Err(Error::UnexpectedReply),
        }
    }

    fn paint(&mut self, frame: &Frame) -> Result<(), Error> {
        let total = self.channels.iter().map(|c| c.length).sum::<usize>();
        if !frame.keys.is_empty() || frame.zones.len() != total {
            return Err(Error::UnexpectedReply);
        }
        if total == 0 {
            return Ok(());
        }
        // Po długiej przerwie, np. po uśpieniu, wyślij też kolory. Przy
        // zwykłym podtrzymaniu połączenia wystarczy odświeżenie obrazu.
        if self
            .last
            .is_some_and(|t| (REFRESH..2 * REFRESH).contains(&t.elapsed()))
            && self.previous == frame.zones
        {
            self.exchange(&FLUSH)?;
            self.last = Some(Instant::now());
            return Ok(());
        }
        let mut rest = frame.zones.as_slice();
        for i in 0..self.channels.len() {
            let channel = &self.channels[i];
            if channel.length == 0 {
                continue;
            }
            let (colors, tail) = rest.split_at(channel.length);
            rest = tail;
            self.exchange(&[0x38, i as u8, 2])?;
            self.colors(i as u8, colors)?;
            self.exchange(&FLUSH)?;
        }
        self.previous.clone_from(&frame.zones);
        self.last = Some(Instant::now());
        Ok(())
    }

    fn colors(&mut self, channel: u8, colors: &[Rgb]) -> Result<(), Error> {
        for (page, group) in colors.chunks(PART).enumerate() {
            let mut reports = [[0u8; 5 + PART]; 3];
            for (j, &Rgb(r, g, b)) in group.iter().enumerate() {
                reports[0][5 + j] = r;
                reports[1][5 + j] = g;
                reports[2][5 + j] = b;
            }
            for (component, report) in reports.iter_mut().enumerate() {
                report[..5].copy_from_slice(&[
                    0x32,
                    channel,
                    (page * PART) as u8,
                    group.len() as u8,
                    component as u8,
                ]);
                self.exchange(report)?;
            }
        }
        Ok(())
    }

    fn restore(&mut self) -> Result<(), Error> {
        self.last = None;
        if !self.channels.iter().any(|c| c.debt.is_owed()) {
            return Ok(());
        }
        if !(self.rival)() {
            // Próba na każdym z przejętych wyjść nawet po błędzie pierwszego.
            let mut result = Ok(());
            for i in 0..self.channels.len() {
                if self.channels[i].debt.is_owed() {
                    result = result.and(self.exchange(&[0x38, i as u8, 1]));
                }
            }
            result.and(self.exchange(&FLUSH))?;
        }
        // Przy działającym iCUE lub zewnętrznym OpenRGB nie wolno wymuszać
        // efektu sprzętowego, nawet przy zamykaniu i po utracie odpowiedzi.
        for channel in &self.channels {
            channel.debt.settle();
        }
        Ok(())
    }
}

impl<P: Port> Output for Live<P> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let _turn = turn(&self.instance);
        if self.last.is_none() {
            self.restore()?;
        }
        let result = self.paint(frame);
        if result.is_err() {
            let _ = self.restore();
        }
        result
    }

    fn refresh_at(&self) -> Option<Instant> {
        self.last.map(|last| last + REFRESH)
    }

    fn release(&mut self) -> Result<(), Error> {
        let _turn = turn(&self.instance);
        self.restore()
    }
}

impl<P: Port> Drop for Live<P> {
    fn drop(&mut self) {
        let _ = self.release();
        BUSY.lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.instance);
    }
}
