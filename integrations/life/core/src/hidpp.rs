//! HID++ 2.0: pytania i odpowiedzi urządzeń Logitech, bez dostępu do sprzętu.
//!
//! Urządzenie ma tabelę funkcji. Funkcję zna się po stałym numerze, na przykład
//! `0x0001`, a woła po miejscu w tabeli tego konkretnego urządzenia.

pub const SHORT: u8 = 0x10;
pub const LONG: u8 = 0x11;
/// Tak odpowiadają niektóre nowsze kierownice, nawet na długie pytania.
const VERY_LONG: u8 = 0x12;
const VERY_LONG_LENGTH: usize = 64;
/// Długie pakiety razem z numerem raportu.
pub const LONG_LENGTH: usize = 20;
/// Urządzenie na kablu. Bezprzewodowe za odbiornikiem mają numery 1–6.
pub const WIRED: u8 = 0xff;

/// Nasz znak w pakietach, żeby odróżnić swoje odpowiedzi od cudzych.
const SOFTWARE: u8 = 0x0a;
const ERROR: u8 = 0xff;
/// Błąd w starszym zapisie HID++ 1.0.
const OLD_ERROR: u8 = 0x8f;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    pub device: u8,
    /// Miejsce w tabeli funkcji urządzenia.
    pub index: u8,
    pub function: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Data([u8; 16]),
    /// Urządzenie odmówiło i podało numer powodu.
    Refused(u8),
}

impl Call {
    /// Długi pakiet, a gdy parametry się w nim nie mieszczą, to bardzo długi.
    pub fn packet(self, parameters: &[u8]) -> Vec<u8> {
        let (kind, length) = if parameters.len() + 4 > LONG_LENGTH {
            (VERY_LONG, VERY_LONG_LENGTH)
        } else {
            (LONG, LONG_LENGTH)
        };
        let mut packet = vec![0; length];
        packet[..4].copy_from_slice(&[kind, self.device, self.index, self.last()]);
        packet[4..4 + parameters.len()].copy_from_slice(parameters);
        packet
    }

    /// Krótki pakiet, w którym mieszczą się trzy parametry. G305 X tylko w nim
    /// przyjmuje koniec zapisu i wybór profilu.
    pub fn short_packet(self, parameters: &[u8]) -> [u8; 7] {
        let mut packet = [0; 7];
        packet[..4].copy_from_slice(&[SHORT, self.device, self.index, self.last()]);
        packet[4..4 + parameters.len()].copy_from_slice(parameters);
        packet
    }

    /// Odpowiedź na to wywołanie albo `None`, gdy pakiet dotyczy czegoś innego.
    pub fn answer(self, packet: &[u8]) -> Option<Answer> {
        let (head, rest) = packet.split_at_checked(4)?;
        if !matches!(head[0], SHORT | LONG | VERY_LONG) || head[1] != self.device {
            return None;
        }
        if head[2..] == [self.index, self.last()] {
            // Urwany raport nie może zmienić brakujących bajtów w zera.
            let expected = match head[0] {
                SHORT => 7,
                LONG => LONG_LENGTH,
                _ => VERY_LONG_LENGTH,
            };
            if packet.len() < expected {
                return None;
            }
            let mut data = [0; 16];
            let count = rest.len().min(data.len());
            data[..count].copy_from_slice(&rest[..count]);
            return Some(Answer::Data(data));
        }
        let failed = matches!(head[2], ERROR | OLD_ERROR)
            && (head[3], *rest.first()?) == (self.index, self.last());
        failed.then(|| Answer::Refused(rest.get(1).copied().unwrap_or(0)))
    }

    fn last(self) -> u8 {
        self.function << 4 | SOFTWARE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALL: Call = Call {
        device: WIRED,
        index: 3,
        function: 1,
    };

    #[test]
    fn packet_carries_the_call_and_parameters() {
        let packet = CALL.packet(&[0x12, 0x34]);
        assert_eq!(
            (packet.len(), &packet[..7]),
            (20, &[0x11, 0xff, 3, 0x1a, 0x12, 0x34, 0][..])
        );
        let packet = CALL.packet(&[7; 60]);
        assert_eq!((packet.len(), packet[0], packet[63]), (64, 0x12, 7));
        assert_eq!(CALL.short_packet(&[0, 3]), [0x10, 0xff, 3, 0x1a, 0, 3, 0]);
    }

    #[test]
    fn only_our_answer_is_taken() {
        assert_eq!(
            CALL.answer(&[0x10, 0xff, 3, 0x1a, 7, 8, 9])
                .map(|a| match a {
                    Answer::Data(data) => data[..4].to_vec(),
                    Answer::Refused(_) => vec![],
                }),
            Some(vec![7, 8, 9, 0])
        );
        // Zdarzenie od urządzenia, inny program, inne urządzenie, urwany pakiet.
        for other in [
            [0x11, 0xff, 3, 0x10, 0],
            [0x11, 0xff, 3, 0x1c, 0],
            [0x11, 1, 3, 0x1a, 0],
        ] {
            assert_eq!(CALL.answer(&other), None);
        }
        assert_eq!(CALL.answer(&[0x11, 0xff]), None);
        assert_eq!(CALL.answer(&[0x11, 0xff, 3, 0x1a, 7, 8, 9]), None);
        assert_eq!(CALL.answer(&[0x10, 0xff, 3, 0x1a]), None);
    }

    #[test]
    fn refusals_are_recognised_in_both_versions() {
        assert_eq!(
            CALL.answer(&[0x11, 0xff, 0xff, 3, 0x1a, 5]),
            Some(Answer::Refused(5))
        );
        assert_eq!(
            CALL.answer(&[0x10, 0xff, 0x8f, 3, 0x1a, 9, 0]),
            Some(Answer::Refused(9))
        );
        assert_eq!(CALL.answer(&[0x11, 0xff, 0xff, 4, 0x1a, 5]), None);
    }
}
