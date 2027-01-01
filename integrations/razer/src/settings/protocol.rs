//! Polecenia ustawień potwierdzone dla konkretnych urządzeń USB.
//! Opis bajtów i źródła są w docs/razer-settings.md.

mod analog;
pub(crate) use analog::axes;
mod buttons;
mod describe;
pub(crate) mod historic;
mod lighting;
pub(crate) mod live;
pub(crate) mod matrix;
mod memory;
mod models;
pub(super) mod numbered;
pub(crate) mod probes;
mod profiles;
mod registers;
mod sensitivity;
mod switches;
mod tracking;
pub(crate) mod turret;

use ngine_core::device::Error;

pub(super) use describe::reshape;
pub(super) use memory::{battery, read, select_profile, write};
pub(super) use models::Model;
pub(super) use sensitivity::Shift;

/// Raport bez numeru HID. Dopisuje go warstwa transportu.
pub(super) type Report = [u8; 90];

pub(super) trait Transport {
    fn exchange(&mut self, request: &Report) -> Result<Report, Error>;
}

/// Klasa i numer polecenia. Najstarszy bit numeru oznacza odczyt.
type Opcode = (u8, u8);

mod status {
    pub const BUSY: u8 = 1;
    pub const DONE: u8 = 2;
    pub const FAILED: u8 = 3;
    pub const TIMED_OUT: u8 = 4;
    pub const UNSUPPORTED: u8 = 5;
}

/// Tyle razy pytamy ponownie, gdy urządzenie jest zajęte albo podaje jeszcze
/// starą wartość. Dotyczy wyłącznie odczytu, zapisu nigdy nie ponawiamy.
const READ_ATTEMPTS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    /// Urządzenie odpowiada, ale nie zna polecenia albo podaje nieznane dane.
    /// Panel pomija wtedy to jedno ustawienie.
    Refused,
    /// Rozmowa się nie powiodła, więc przerywamy całą operację.
    Broken(Error),
}

type Reply<T> = Result<T, Fault>;

/// Odmowa oznacza brak funkcji. Pozostałe błędy przerywają odczyt.
fn optional<T>(reply: Reply<T>) -> Result<Option<T>, Error> {
    match reply {
        Ok(value) => Ok(Some(value)),
        Err(Fault::Refused) => Ok(None),
        Err(Fault::Broken(error)) => Err(error),
    }
}

fn checksum(report: &Report) -> u8 {
    report[2..88].iter().fold(0, |sum, byte| sum ^ byte)
}

struct Session<'a> {
    device: &'a mut dyn Transport,
}

impl Session<'_> {
    /// Zwraca 80 bajtów argumentów odpowiedzi. `reply_size` to liczba bajtów,
    /// które urządzenie może podać zamiast długości pytania.
    fn get(
        &mut self,
        transaction: u8,
        opcode: Opcode,
        arguments: &[u8],
        reply_size: usize,
    ) -> Reply<[u8; 80]> {
        let (_, reply) = self.get_sized(transaction, opcode, arguments, reply_size)?;
        Ok(reply)
    }

    /// Podaje też długość zgłoszoną przez urządzenie.
    fn get_sized(
        &mut self,
        transaction: u8,
        opcode: Opcode,
        arguments: &[u8],
        reply_size: usize,
    ) -> Reply<(usize, [u8; 80])> {
        self.get_fitting(transaction, opcode, arguments, |size, _| size == reply_size)
    }

    /// Dla odpowiedzi, których długość wynika z ich treści.
    fn get_fitting(
        &mut self,
        transaction: u8,
        opcode: Opcode,
        arguments: &[u8],
        fits: impl Fn(usize, &[u8; 80]) -> bool,
    ) -> Reply<(usize, [u8; 80])> {
        let mut failure = Error::Unavailable;
        for _ in 0..READ_ATTEMPTS {
            let reply = match self.exchange(transaction, opcode, arguments) {
                // Wspólne RGB używa tego samego raportu, więc mogła to być
                // odpowiedź na jego polecenie.
                Err(Fault::Broken(Error::UnexpectedReply)) => {
                    failure = Error::UnexpectedReply;
                    continue;
                }
                reply => reply?,
            };
            match reply[0] {
                status::DONE => {
                    let size = usize::from(reply[5]);
                    let data = reply[8..88].try_into().unwrap();
                    if size != arguments.len() && !fits(size, &data) {
                        return Err(Fault::Refused);
                    }
                    return Ok((size, data));
                }
                status::BUSY => {}
                other => return Err(refusal(other)),
            }
        }
        Err(Fault::Broken(failure))
    }

    /// Potwierdzenie nie dowodzi zmiany. Wynik sprawdza osobny odczyt.
    /// Część urządzeń wykonuje polecenie, choć zgłasza, że jest zajęta.
    fn set(&mut self, transaction: u8, opcode: Opcode, arguments: &[u8]) -> Reply<()> {
        match self.exchange(transaction, opcode, arguments)?[0] {
            status::DONE | status::BUSY => Ok(()),
            other => Err(refusal(other)),
        }
    }

    fn exchange(&mut self, transaction: u8, opcode: Opcode, arguments: &[u8]) -> Reply<Report> {
        let mut request = [0; 90];
        request[1] = transaction;
        request[5..8].copy_from_slice(&[arguments.len() as u8, opcode.0, opcode.1]);
        request[8..8 + arguments.len()].copy_from_slice(arguments);
        request[88] = checksum(&request);
        let reply = self.device.exchange(&request).map_err(Fault::Broken)?;
        // Odpowiedź musi dotyczyć tego pytania: ten sam numer transakcji,
        // brak kolejnych pakietów, to samo polecenie i poprawna suma.
        let belongs = reply[1..5] == request[1..5] && reply[6..8] == request[6..8];
        if !belongs || reply[88] != checksum(&reply) {
            return Err(Fault::Broken(Error::UnexpectedReply));
        }
        Ok(reply)
    }
}

fn refusal(code: u8) -> Fault {
    match code {
        status::FAILED | status::UNSUPPORTED => Fault::Refused,
        // Odbiornik odpowiada tak, gdy mysz lub klawiatura śpi.
        status::TIMED_OUT => Fault::Broken(Error::Asleep),
        _ => Fault::Broken(Error::UnexpectedReply),
    }
}

/// Część urządzeń przez chwilę podaje poprzednią wartość.
fn confirm<T: PartialEq>(wanted: &T, mut read: impl FnMut() -> Reply<T>) -> Reply<()> {
    for _ in 0..READ_ATTEMPTS {
        if read()? == *wanted {
            return Ok(());
        }
    }
    Err(Fault::Broken(Error::NotConfirmed))
}

#[cfg(test)]
mod tests;
