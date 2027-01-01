//! Wymiana raportów z klawiaturą i lista poleceń, które wolno jej wysłać.

use crate::device::Error;
use crate::hid::{self, HidDevice};

pub(super) const REPORT: usize = 32;
const REPLY_TIME_MS: i32 = 500;
/// Uchwyt otwarty w trakcie animacji zbiera odpowiedzi na jej klatki. Więcej
/// niż dwie pełne kolejki systemu to już strumień bez końca.
const QUEUED: usize = 128;
/// Spóźniona klatka zatrzymałaby animację, a zaraz i tak będzie następna.
const RADIO_FRAME_MS: i32 = 200;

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
pub(super) const GET_ENCODER: u8 = 0x14;
pub(super) const SET_ENCODER: u8 = 0x15;
pub(super) const MACRO_COUNT: u8 = 0x0c;
pub(super) const MACRO_SIZE: u8 = 0x0d;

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

pub(super) struct HidPort {
    device: HidDevice,
    is_keychron: bool,
    reply_ms: i32,
}

impl HidPort {
    pub fn new(device: HidDevice) -> Self {
        Self {
            device,
            is_keychron: false,
            reply_ms: REPLY_TIME_MS,
        }
    }

    /// Dopuszcza też własne polecenia marki.
    pub fn for_keychron(self, is_keychron: bool) -> Self {
        Self {
            is_keychron,
            ..self
        }
    }

    pub(super) fn for_travel(self) -> Self {
        Self {
            is_keychron: true,
            reply_ms: 6,
            ..self
        }
    }

    pub fn for_frames(self, is_radio: bool) -> Self {
        let reply_ms = if is_radio {
            RADIO_FRAME_MS
        } else {
            self.reply_ms
        };
        Self { reply_ms, ..self }
    }
}

/// Keychron's vendor channel is separate from the generic VIA allow-list.
/// Only one selected switch may be modified. No reset or calibration.
fn keychron(request: &Report) -> bool {
    if request[0] == 0xa7 {
        // Same grupy A7 używa też przywracania ustawień fabrycznych (11).
        const SLOWEST: u8 = 6;
        return match request[1] {
            0x01 | 0x0d => request[2..].iter().all(|&b| b == 0),
            0x0e => {
                request[2..4].iter().all(|&level| level <= SLOWEST)
                    && request[4..].iter().all(|&b| b == 0)
            }
            _ => false,
        };
    }
    // Z czym sparowano odbiornik.
    if request[0] == 0xb2 {
        return request[1..].iter().all(|&b| b == 0);
    }
    if request[0] != 0xa9 {
        return false;
    }
    match request[1] {
        1 | 0x10 | 0x50 => request[2..].iter().all(|&b| b == 0),
        0x11 | 0x1f => request[2] < 16 && request[3..].iter().all(|&b| b == 0),
        0x12 => request[2] < 16 && (1..=26).contains(&request[5]),
        0x14 => {
            request[2] < 16
                && matches!(request[3], 1 | 2)
                && request[7] == 0
                && request[8..].iter().map(|b| b.count_ones()).sum::<u32>() == 1
        }
        0x30 => request[2] < 8 && request[3] < 24 && request[4..].iter().all(|&b| b == 0),
        _ => false,
    }
}

impl Port for HidPort {
    fn exchange(&mut self, request: Report) -> Result<Report, Error> {
        if !(is_allowed(&request) || self.is_keychron && keychron(&request)) {
            return Err(Error::Unavailable);
        }
        let packet = [&[0][..], &request].concat();
        let mut reply = [0; REPORT];
        // Zaległe odpowiedzi należą do drugiego uchwytu.
        let preview = request[..2] == [0xa9, 0x30];
        let read = |reply: &mut Report, timeout| {
            if preview {
                self.device.read_key_travel(reply, timeout)
            } else {
                self.device.read_timeout(reply, timeout)
            }
        };
        for n in 0..=QUEUED {
            if !matches!(read(&mut reply, 0), Ok(1..)) {
                break;
            }
            if n == QUEUED {
                return Err(Error::Unavailable);
            }
        }
        hid::send(&self.device, &packet, false).map_err(|_| Error::Unavailable)?;
        // Vial w odpowiedzi nie powtarza numeru polecenia.
        let repeats = request[0] != VIAL;
        match read(&mut reply, self.reply_ms) {
            Ok(REPORT) if !repeats || reply[0] == request[0] => {
                if matches!(
                    request[0],
                    GET_KEYCODE | SET_KEYCODE | GET_KEYMAP | GET_ENCODER | SET_ENCODER
                ) && request[1..4] != reply[1..4]
                {
                    return Err(Error::UnexpectedReply);
                }
                Ok(reply)
            }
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

/// Poza listą zostaje bootloader, kasowanie pamięci, treść makr i odblokowanie Vial.
fn is_allowed(request: &Report) -> bool {
    match request[0] {
        GET_KEYBOARD_VALUE => request[1] == LAYOUT_OPTIONS,
        SET_KEYCODE => is_harmless(u16::from_be_bytes([request[4], request[5]])),
        GET_ENCODER | SET_ENCODER => {
            request[1] < 32
                && request[2] < 8
                && request[3] <= 1
                && (request[0] == GET_ENCODER
                    || is_harmless(u16::from_be_bytes([request[4], request[5]])))
        }
        MACRO_SIZE | MACRO_COUNT => request[1..].iter().all(|&b| b == 0),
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
    fn he_travel_must_target_a_single_switch() {
        let mut report = request(&[0xa9, 0x14, 0, 2, 15, 2, 3, 0]);
        assert!(!keychron(&report));
        report[10] = 4;
        assert!(keychron(&report));
        assert!(!is_allowed(&report));
        report[20] = 1;
        assert!(!keychron(&report));
        for op in [0x1d, 0x1e, 0x40, 0x51] {
            assert!(!keychron(&request(&[0xa9, op])));
        }
    }

    #[test]
    fn only_polling_and_pairing_are_open_in_the_shared_keychron_groups() {
        for packet in [
            &[0xa7, 0x01][..],
            &[0xa7, 0x0d],
            &[0xa7, 0x0e, 6, 3],
            &[0xb2],
        ] {
            assert!(keychron(&request(packet)));
            assert!(!is_allowed(&request(packet)));
        }
        assert!(!keychron(&request(&[0xa7, 0x0e, 7, 0])));
        assert!(!keychron(&request(&[0xa7, 0x0e, 0, 7])));
        assert!(!keychron(&request(&[0xa7, 0x0e, 0, 0, 1])));
        // 11 przywraca ustawienia fabryczne, a 06, 0C i 10 zmieniają inne rzeczy.
        for op in [0x00, 0x04, 0x06, 0x0a, 0x0c, 0x10, 0x11, 0x13, 0x22, 0x31] {
            assert!(!keychron(&request(&[0xa7, op])), "{op:02x}");
        }
        // BA uruchamia aktualizację firmware'u.
        assert!(!keychron(&request(&[0xba])));
    }

    #[test]
    fn commands_that_erase_unlock_or_enter_the_bootloader_are_refused() {
        // 06 i 10 kasują klawisze i makra, 0A i 0B ustawienia i firmware.
        for command in [0x03, 0x06, 0x0a, 0x0b, 0x0f, 0x10, 0x13, 0xff] {
            assert!(!is_allowed(&request(&[command])), "{command:02x}");
        }
        assert!(!is_allowed(&request(&[SET_ENCODER, 0, 0, 0, 0x7c, 0x00])));
        assert!(!is_allowed(&request(&[SET_ENCODER, 0, 8, 1, 0, 4])));
        assert!(!is_allowed(&request(&[SET_ENCODER, 0, 1, 2, 0, 4])));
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
