//! Bateria przez RACE, protokół układów Airoha w słuchawkach bezprzewodowych.
//! Sam odczyt poziomu. O ładowaniu odpowiedź nic nie mówi.

use std::time::Duration;

use super::reports::{Place, Port};
use crate::device::Error;

pub const PLACE: Place = Place {
    interface: None,
    usages: &[(0xff13, Some(1))],
};

/// Kolekcja ma jeden rozmiar raportu w obie strony, razem z numerem.
pub const LENGTH: usize = 62;
const REQUEST: u8 = 6;
const REPLY: u8 = 7;

/// Nagłówek RACE to rodzaj, typ odpowiedzi i długość. Bierzemy tylko pełną
/// odpowiedź bez błędu, więc krótki pakiet nie pożyczy bajtów z dopełnienia.
fn level(stream: &[u8]) -> Option<u8> {
    let mut remaining = stream;
    while let [5, opcode, lo, hi, tail @ ..] = remaining {
        let length = usize::from(u16::from_le_bytes([*lo, *hi]));
        let payload = tail.get(..length)?;
        if *opcode == 0x5d
            && let [0xd6, 12, 0, _, level @ 0..=100, ..] = payload
        {
            return Some(*level);
        }
        remaining = &tail[length..];
    }
    None
}

fn request() -> [u8; LENGTH] {
    let mut packet = [0; LENGTH];
    let command = [0xd6, 12, 0];
    packet[0] = REQUEST;
    packet[1] = (command.len() + 4) as u8;
    packet[2] = 0x80;
    packet[3..7].copy_from_slice(&[5, 0x5a, command.len() as u8, 0]);
    packet[7..10].copy_from_slice(&command);
    packet
}

fn receive(port: &mut dyn Port) -> Option<Vec<u8>> {
    let packet = port.fetch_input(REPLY, LENGTH).ok()?;
    (packet.len() == LENGTH).then_some(packet)
}

/// Odbiornik nie wysyła odpowiedzi sam i potrafi oddawać tę samą także po
/// odświeżeniu. Nowy pakiet ma pierwszeństwo. Niezmieniony liczy się dopiero
/// po drugim pytaniu i tylko wtedy, gdy mieści całą odpowiedź.
pub fn battery(port: &mut dyn Port) -> Result<u8, Error> {
    let mut previous = receive(port);
    for attempt in 0..2 {
        port.send_output(&request())?;
        let mut frame = Vec::new();
        let mut repeated = None;
        for _ in 0..7 {
            port.pause(Duration::from_millis(55));
            let Some(packet) = receive(port) else {
                repeated = None;
                continue;
            };
            if packet[0] != REPLY || packet[1] == 0 {
                repeated = None;
                continue;
            }
            let bytes = packet
                .get(3..3 + usize::from(packet[1]))
                .ok_or(Error::UnexpectedReply)?;
            if previous.as_ref() == Some(&packet) {
                repeated = level(bytes);
                continue;
            }
            repeated = None;
            frame.extend_from_slice(bytes);
            if let Some(level) = level(&frame) {
                return Ok(level);
            }
            previous = Some(packet);
        }
        if attempt == 1
            && let Some(level) = repeated
        {
            return Ok(level);
        }
    }
    Err(Error::Asleep)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Skrzynka odbiornika: kolejne odczyty, a po nich wciąż ten sam pakiet.
    struct Dongle {
        packets: Vec<Vec<u8>>,
        rest: Vec<u8>,
        sent: usize,
    }

    impl Port for Dongle {
        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            panic!("only output reports")
        }
        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            panic!("only input reports")
        }
        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report.len(), LENGTH);
            assert_eq!(report[..10], [6, 7, 128, 5, 90, 3, 0, 214, 12, 0]);
            assert!(report[10..].iter().all(|&byte| byte == 0));
            self.sent += 1;
            Ok(())
        }
        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            panic!("the reply has to be fetched")
        }
        fn fetch_input(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
            assert_eq!((id, length), (REPLY, LENGTH));
            Ok(match self.packets.is_empty() {
                true => self.rest.clone(),
                false => self.packets.remove(0),
            })
        }
        fn pause(&mut self, _: Duration) {}
    }

    fn report(bytes: &[u8]) -> Vec<u8> {
        let mut report = vec![0xff; LENGTH];
        report[0] = 7;
        report[1] = bytes.len() as u8;
        report[3..3 + bytes.len()].copy_from_slice(bytes);
        report
    }

    fn asked(packets: &[Vec<u8>], rest: Vec<u8>) -> (Result<u8, Error>, usize) {
        let mut dongle = Dongle {
            packets: packets.to_vec(),
            rest,
            sent: 0,
        };
        let level = battery(&mut dongle);
        (level, dongle.sent)
    }

    #[test]
    fn one_query_skips_stale_frames_and_combines_fragments() {
        let stale = report(&[5, 0x5d, 5, 0, 0xd6, 12, 0, 1, 56]);
        let first = report(&[5, 0x5b, 2, 0, 10, 12, 5, 0x5d, 5]);
        let packets = [
            stale.clone(),
            stale.clone(),
            stale.clone(),
            first.clone(),
            first,
            report(&[0, 0xd6, 12, 0, 1, 83]),
        ];
        assert_eq!(asked(&packets, report(&[])), (Ok(83), 1));
        assert_eq!(asked(&[], stale), (Ok(56), 2));
        assert_eq!(asked(&[], report(&[])), (Err(Error::Asleep), 2));
        let zero = report(&[5, 0x5d, 5, 0, 0xd6, 12, 0, 1, 0]);
        assert_eq!(asked(&[], zero).0, Ok(0));
    }

    /// Nagrania z Audeze Maxwell 2 (51%) i z odbiornika AKG N9 Hybrid (50%).
    #[test]
    fn recorded_replies_hold_an_acknowledgement_and_the_level() {
        for level in [0x33, 0x32] {
            let reply = [
                5, 0x5b, 3, 0, 0xd6, 12, 0, 5, 0x5d, 5, 0, 0xd6, 12, 0, 0, level,
            ];
            let packets = [report(&[]), report(&[]), report(&reply)];
            assert_eq!(asked(&packets, report(&[])), (Ok(level), 1));
        }
    }

    #[test]
    fn rejects_other_commands_invalid_percentages_and_status_errors() {
        for data in [
            [0xd6, 12, 0, 1, 101],
            [0xd6, 11, 0, 1, 55],
            [0xd6, 12, 1, 1, 21],
        ] {
            let mut packet = vec![5, 0x5d, 5, 0];
            packet.extend(data);
            assert_eq!(level(&packet), None);
        }
    }
}
