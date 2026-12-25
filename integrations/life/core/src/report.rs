//! Raport wejściowy: osie i przyciski G29 w trybie natywnym.

use serde::{Deserialize, Serialize};

/// Długość raportu bez jego numeru.
pub const LENGTH: usize = 12;

/// Przyciski w kolejności bitów, od czwartego bitu raportu.
pub const BUTTONS: [&str; 25] = [
    "Krzyżyk",
    "Kwadrat",
    "Kółko",
    "Trójkąt",
    "Łopatka prawa",
    "Łopatka lewa",
    "R2",
    "L2",
    "Share",
    "Options",
    "R3",
    "L3",
    "Bieg 1",
    "Bieg 2",
    "Bieg 3",
    "Bieg 4",
    "Bieg 5",
    "Bieg 6",
    "Bieg wsteczny",
    "Plus",
    "Minus",
    "Pokrętło w prawo",
    "Pokrętło w lewo",
    "Enter",
    "PS",
];

/// Kierunki krzyżaka, od góry zgodnie z ruchem wskazówek zegara.
pub const DIRECTIONS: [&str; 8] = [
    "góra",
    "góra i prawo",
    "prawo",
    "dół i prawo",
    "dół",
    "dół i lewo",
    "lewo",
    "góra i lewo",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// Położenie kierownicy: 0 to lewy opór, 65535 prawy.
    pub wheel: u16,
    /// Wciśnięcie pedałów: 0 puszczony, 255 do końca.
    pub gas: u8,
    pub brake: u8,
    pub clutch: u8,
    /// Wciśnięte przyciski, bity w kolejności `BUTTONS`.
    pub buttons: u32,
    /// Numer w `DIRECTIONS`.
    pub direction: Option<u8>,
}

impl Report {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let bytes = bytes.first_chunk::<LENGTH>()?;
        let bits = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let direction = bytes[0] & 0x0f;
        Some(Self {
            wheel: u16::from_le_bytes([bytes[4], bytes[5]]),
            // Kierownica podaje pedały odwrotnie: 255 to puszczony.
            gas: 255 - bytes[6],
            brake: 255 - bytes[7],
            clutch: 255 - bytes[8],
            buttons: bits >> 4 & ((1 << BUTTONS.len()) - 1),
            direction: (direction < 8).then_some(direction),
        })
    }

    /// Kąt w stopniach: ujemny w lewo, dodatni w prawo.
    pub fn angle(&self, range: u16) -> f32 {
        (f32::from(self.wheel) / f32::from(u16::MAX) - 0.5) * f32::from(range)
    }

    pub fn pressed(&self) -> impl Iterator<Item = &'static str> {
        let buttons = self.buttons;
        BUTTONS
            .iter()
            .enumerate()
            .filter(move |(n, _)| buttons >> n & 1 == 1)
            .map(|(_, name)| ngine_core::i18n::label(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nic nie wciśnięte, kierownica na środku.
    const IDLE: [u8; LENGTH] = [0x08, 0, 0, 0, 0xff, 0x7f, 0xff, 0xff, 0xff, 0x80, 0x80, 0];

    #[test]
    fn idle_wheel_reads_as_zero() {
        let report = Report::parse(&IDLE).unwrap();
        assert_eq!((report.gas, report.brake, report.clutch), (0, 0, 0));
        assert_eq!((report.buttons, report.direction), (0, None));
        assert!(report.angle(900).abs() < 0.01);
    }

    #[test]
    fn stops_are_half_of_the_range_away() {
        let mut bytes = IDLE;
        bytes[4..6].copy_from_slice(&[0, 0]);
        assert_eq!(Report::parse(&bytes).unwrap().angle(900), -450.0);
        bytes[4..6].copy_from_slice(&[0xff, 0xff]);
        assert_eq!(Report::parse(&bytes).unwrap().angle(540), 270.0);
    }

    #[test]
    fn button_names_match_their_bits() {
        let names = |bytes: [u8; 4]| {
            let mut report = IDLE;
            report[..4].copy_from_slice(&bytes);
            Report::parse(&report)
                .unwrap()
                .pressed()
                .collect::<Vec<_>>()
        };
        assert_eq!(names([0x18, 0, 0, 0]), [ngine_core::t!("life.keys.cross")]);
        assert_eq!(
            names([0x88, 0, 0, 0]),
            [ngine_core::t!("life.keys.triangle")]
        );
        assert_eq!(
            names([0x08, 0x03, 0, 0]),
            [
                ngine_core::t!("life.keys.right_paddle"),
                ngine_core::t!("life.keys.left_paddle")
            ]
        );
        assert_eq!(
            names([0x08, 0x80, 0x40, 0]),
            ["L3", ngine_core::t!("life.keys.reverse")]
        );
        assert_eq!(names([0x08, 0, 0x80, 0x1f])[0], "Plus");
        assert_eq!(names([0x08, 0, 0x80, 0x1f])[5], "PS");
    }

    #[test]
    fn direction_is_separate_from_buttons() {
        let mut bytes = IDLE;
        bytes[0] = 0x26;
        let report = Report::parse(&bytes).unwrap();
        assert_eq!(
            report.direction.map(|d| DIRECTIONS[d as usize]),
            Some("lewo")
        );
        assert_eq!(
            report.pressed().collect::<Vec<_>>(),
            [ngine_core::t!("life.keys.square")]
        );
    }

    #[test]
    fn short_report_is_refused() {
        assert_eq!(Report::parse(&IDLE[..11]), None);
    }
}
