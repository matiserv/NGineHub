//! Wspólna część rodzin, z których czytamy tylko baterię.

use std::time::Duration;

use ngine_core::{
    device::{Battery, Error},
    protocols::reports::Port,
};

/// `None` oznacza raport, który nie jest odpowiedzią.
pub type Answer<T> = Option<Result<T, Error>>;

pub fn level(percent: u8, charging: Option<bool>) -> Result<Battery, Error> {
    match percent {
        0..=100 => Ok(Battery { percent, charging }),
        _ => Err(Error::UnexpectedReply),
    }
}

/// Zero oznacza urządzenie, które śpi albo jeszcze nie podało poziomu.
pub fn known_level(percent: u8, charging: Option<bool>) -> Result<Battery, Error> {
    match percent {
        0 => Err(Error::Asleep),
        _ => level(percent, charging),
    }
}

/// 0 oznacza pracę na baterii, 1 ładowanie, a 2 pełną baterię na kablu.
pub fn state(code: u8) -> Option<bool> {
    match code {
        0 | 2 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, byte| sum.wrapping_add(*byte))
}

pub fn padded(length: usize, bytes: &[u8]) -> Vec<u8> {
    let mut report = bytes.to_vec();
    report.resize(length, 0);
    report
}

/// Pomija ruch myszy, klawisze i powiadomienia. Cisza oznacza urządzenie,
/// które śpi albo jest wyłączone.
pub fn wait<T>(
    port: &mut dyn Port,
    id: u8,
    patience: Duration,
    parse: impl Fn(&[u8]) -> Answer<T>,
) -> Result<T, Error> {
    for _ in 0..16 {
        let Some(report) = port.input(id, patience)? else {
            break;
        };
        if let Some(answer) = parse(&report) {
            return answer;
        }
    }
    Err(Error::Asleep)
}
