//! Wymiana raportów z klawiaturą i lista poleceń, które wolno jej wysłać.

use hidapi::HidDevice;

use crate::device::Error;
use crate::hid;

pub(super) const REPORT: usize = 32;
const REPLY_TIME_MS: i32 = 500;

pub type Report = [u8; REPORT];

pub(super) const GET_VERSION: u8 = 0x01;
pub(super) const GET_KEYBOARD_VALUE: u8 = 0x02;
pub(super) const LAYOUT_OPTIONS: u8 = 0x02;
pub(super) const GET_KEYCODE: u8 = 0x04;
pub(super) const SET_KEYCODE: u8 = 0x05;
pub(super) const SET_LIGHTING: u8 = 0x07;
pub(super) const GET_LIGHTING: u8 = 0x08;
pub(super) const SAVE_LIGHTING: u8 = 0x09;
pub(super) const LAYER_COUNT: u8 = 0x11;
pub(super) const GET_KEYMAP: u8 = 0x12;

/// Polecenia własne Vial. Tylko do odczytu.
pub(super) const VIAL: u8 = 0xfe;
pub(super) mod vial {
    pub const IDENTITY: u8 = 0x00;
    pub const DEFINITION_SIZE: u8 = 0x01;
    pub const DEFINITION: u8 = 0x02;
    pub const UNLOCK_STATUS: u8 = 0x05;
}

/// Wymiana jednego raportu, zastępowana w testach.
pub trait Port {
    fn exchange(&mut self, request: Report) -> Result<Report, Error>;
}

pub(super) struct HidPort(pub HidDevice);

impl Port for HidPort {
    fn exchange(&mut self, request: Report) -> Result<Report, Error> {
        if !is_allowed(&request) {
            return Err(Error::Unavailable);
        }
        let packet = [&[0][..], &request].concat();
        let mut reply = [0; REPORT];
        // Zaległe odpowiedzi należą do drugiego uchwytu.
        while matches!(self.0.read_timeout(&mut reply, 0), Ok(1..)) {}
        hid::send(&self.0, &packet, false).map_err(|_| Error::Unavailable)?;
        // Vial w odpowiedzi nie powtarza numeru polecenia.
        let repeats = request[0] != VIAL;
        match self.0.read_timeout(&mut reply, REPLY_TIME_MS) {
            Ok(REPORT) if !repeats || reply[0] == request[0] => Ok(reply),
            Ok(0) | Err(_) => Err(Error::Unavailable),
            Ok(_) => Err(Error::UnexpectedReply),
        }
    }
}

pub(super) fn request(start: &[u8]) -> Report {
    let mut report = [0; REPORT];
    report[..start.len()].copy_from_slice(start);
    report
}

/// Poza listą zostaje bootloader, kasowanie pamięci, makra i odblokowanie Vial.
fn is_allowed(request: &Report) -> bool {
    match request[0] {
        GET_KEYBOARD_VALUE => request[1] == LAYOUT_OPTIONS,
        SET_KEYCODE => is_harmless(u16::from_be_bytes([request[4], request[5]])),
        VIAL => matches!(
            request[1],
            vial::IDENTITY | vial::DEFINITION_SIZE | vial::DEFINITION | vial::UNLOCK_STATUS
        ),
        command => matches!(
            command,
            GET_VERSION
                | GET_KEYCODE
                | SET_LIGHTING
                | GET_LIGHTING
                | SAVE_LIGHTING
                | LAYER_COUNT
                | GET_KEYMAP
        ),
    }
}

/// Zwykłe klawisze i przełączanie warstw. Wśród pozostałych kodów są takie,
/// które po naciśnięciu uruchamiają bootloader albo kasują ustawienia.
pub(super) fn is_harmless(code: u16) -> bool {
    matches!(
        code,
        0..=0xff | 0x5100..=0x511f | 0x5220..=0x523f | 0x5260..=0x527f | 0x5300..=0x531f
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_that_erase_unlock_or_enter_the_bootloader_are_refused() {
        // 06 i 10 kasują klawisze i makra, 0A i 0B ustawienia i firmware.
        for command in [0x03, 0x06, 0x0a, 0x0b, 0x0f, 0x10, 0x13, 0x15, 0xff] {
            assert!(!is_allowed(&request(&[command])), "{command:02x}");
        }
        for command in [0x03, 0x04, 0x06, 0x07, 0x08, 0x09, 0x0b, 0x0c, 0x0d] {
            assert!(!is_allowed(&request(&[VIAL, command])), "fe {command:02x}");
        }
        assert!(!is_allowed(&request(&[GET_KEYBOARD_VALUE, 0x03])));
        assert!(is_allowed(&request(&[GET_KEYBOARD_VALUE, LAYOUT_OPTIONS])));
        assert!(is_allowed(&request(&[VIAL, vial::DEFINITION])));
    }

    #[test]
    fn dangerous_keycodes_cannot_be_assigned() {
        // Bootloader, restart i kasowanie w starej i nowej numeracji.
        for code in [0x5c00_u16, 0x5c01, 0x5cdf, 0x7c00, 0x7c01, 0x7c03, 0x7700] {
            let [high, low] = code.to_be_bytes();
            let packet = request(&[SET_KEYCODE, 0, 1, 2, high, low]);
            assert!(!is_allowed(&packet), "{code:04x}");
        }
        assert!(is_allowed(&request(&[SET_KEYCODE, 0, 1, 2, 0, 4])));
        assert!(is_allowed(&request(&[SET_KEYCODE, 0, 1, 2, 0x52, 0x21])));
    }
}
