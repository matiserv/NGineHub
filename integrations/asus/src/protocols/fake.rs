//! Urządzenia w pamięci dla testów. Żaden test nie dotyka prawdziwego HID.

use std::{collections::VecDeque, time::Duration};

use ngine_core::{device::Error, protocols::reports::Port};

/// Zwraca kolejne raporty z listy, niezależnie od pytań.
pub struct Script {
    replies: VecDeque<Option<Vec<u8>>>,
    pub sent: Vec<Vec<u8>>,
}

impl Script {
    pub fn new(replies: impl IntoIterator<Item = Option<Vec<u8>>>) -> Self {
        Self {
            replies: replies.into_iter().collect(),
            sent: Vec::new(),
        }
    }
}

/// Urządzenie, które pamięta ustawienia. Dostaje polecenie bez numeru raportu
/// i zwraca same dane, a powtórzenie początku polecenia dokłada `Fake`.
pub trait Memory {
    /// `None` oznacza odmowę.
    fn answer(&mut self, command: &[u8]) -> Option<Vec<u8>>;
}

pub struct Fake<M> {
    pub memory: M,
    pub sent: Vec<Vec<u8>>,
    waiting: VecDeque<Vec<u8>>,
}

impl<M: Memory> Fake<M> {
    pub fn new(memory: M) -> Self {
        Self {
            memory,
            sent: Vec::new(),
            waiting: VecDeque::new(),
        }
    }

    /// Wysłane zmiany i zapisy, bez pytań.
    pub fn changes(&self) -> Vec<&[u8]> {
        self.sent
            .iter()
            .map(|report| &report[1..])
            .filter(|command| {
                !matches!(command[..2], [0x12 | 0x23 | 0x25 | 0xa0, _] | [0x41, 0x20])
            })
            .collect()
    }
}

impl<M: Memory> Port for Fake<M> {
    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        self.sent.push(report.to_vec());
        let reply = match self.memory.answer(&report[1..]) {
            Some(data) => [&report[1..5], &data].concat(),
            None => vec![0xff, 0xaa],
        };
        self.waiting.push_back(match report[0] {
            0 => reply,
            number => [&[number], &reply[..]].concat(),
        });
        Ok(())
    }

    fn input(&mut self, _: u8, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        Ok((!wait.is_zero())
            .then(|| self.waiting.pop_front())
            .flatten())
    }

    fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
        unreachable!("ASUS nie używa raportów Feature")
    }

    fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
        unreachable!("ASUS nie używa raportów Feature")
    }

    fn pause(&mut self, _: Duration) {}
}

impl Port for Script {
    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        self.sent.push(report.to_vec());
        Ok(())
    }

    fn input(&mut self, _: u8, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        if wait.is_zero() {
            return Ok(None);
        }
        Ok(self.replies.pop_front().flatten())
    }

    fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
        unreachable!("ASUS nie używa raportów Feature")
    }

    fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
        unreachable!("ASUS nie używa raportów Feature")
    }

    fn pause(&mut self, _: Duration) {}
}
