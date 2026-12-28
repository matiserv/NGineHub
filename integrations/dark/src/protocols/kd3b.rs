//! KD3B rev.2 (195D:2061): tylko kolory klawiszy na żywo. Klatka to dwa raporty
//! wyjściowe `08 07`: czerwień z zielenią, potem niebieski. Tak samo wysyłają ją
//! OpenRGB i darkproject-kd3b-control, sprawdzony przez autora na klawiaturze.
//!
//! Profili w pamięci nie da się odczytać, więc ich nie ruszamy. Nie znamy też
//! polecenia, które kończy sterowanie z programu. Zostaje ostatnia klatka.

use ngine_core::{config::Rgb, device::Error, lights::Output, live::Frame};
use std::time::Duration;

use super::port::Port;

const REPORT_SIZE: usize = 256;
type Report = [u8; REPORT_SIZE];

const RED_AND_GREEN: [u8; 5] = [0x08, 0x07, 0, 0, 0];
const BLUE: [u8; 5] = [0x08, 0x07, 0, 1, 0];
/// Początek pierwszego i drugiego koloru w raporcie.
const FIRST: usize = 5;
const SECOND: usize = 107;

/// Kod HID klawisza ze wspólnego rysunku i miejsce diody w raporcie. Fn i Menu
/// leżą tam, gdzie prawy klawisz Windows i klawisz SteelSeries. Print Screen,
/// Scroll Lock i Pause na rysunku nie ma, więc biorą kolor klawiszy pod sobą.
#[rustfmt::skip]
const LEDS: [(u8, u8); 87] = [
    (41, 5), (58, 11), (59, 17), (60, 23), (61, 29), (62, 35), (63, 41), (64, 47), (65, 53),
    (66, 59), (67, 65), (68, 71), (69, 77), (73, 83), (74, 89), (75, 95),
    (53, 0), (30, 6), (31, 12), (32, 18), (33, 24), (34, 30), (35, 36), (36, 42), (37, 48),
    (38, 54), (39, 60), (45, 66), (46, 72), (42, 78), (73, 84), (74, 90), (75, 96),
    (43, 1), (20, 7), (26, 13), (8, 19), (21, 25), (23, 31), (28, 37), (24, 43), (12, 49),
    (18, 55), (19, 61), (47, 67), (48, 73), (49, 79), (76, 85), (77, 91), (78, 97),
    (57, 2), (4, 8), (22, 14), (7, 20), (9, 26), (10, 32), (11, 38), (13, 44), (14, 50),
    (15, 56), (51, 62), (52, 68), (40, 80),
    (225, 3), (29, 15), (27, 21), (6, 27), (25, 33), (5, 39), (17, 45), (16, 51), (54, 57),
    (55, 63), (56, 69), (229, 81), (82, 93),
    (224, 4), (227, 10), (226, 16), (44, 34), (230, 52), (231, 58), (240, 64), (228, 76),
    (80, 88), (81, 94), (79, 100),
];

pub struct Kd3b<P>(pub P);

fn reports(frame: &Frame) -> [Report; 2] {
    let mut reports = [[0; REPORT_SIZE]; 2];
    let [warm, blue_only] = &mut reports;
    warm[..5].copy_from_slice(&RED_AND_GREEN);
    blue_only[..5].copy_from_slice(&BLUE);
    for (key, place) in LEDS {
        let Rgb(red, green, blue) = frame.key(key).unwrap_or_default();
        let place = usize::from(place);
        warm[FIRST + place] = red;
        warm[SECOND + place] = green;
        blue_only[FIRST + place] = blue;
    }
    reports
}

impl<P: Port> Output for Kd3b<P> {
    /// Nikt nie sprawdził na tej klawiaturze szybszego tempa.
    fn pause(&self) -> Duration {
        Duration::from_millis(40)
    }

    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let mut reports = reports(frame).into_iter();
        reports.try_for_each(|report| self.0.send_output(&report))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::keys::KEYS;
    use std::collections::HashSet;

    #[derive(Default)]
    struct FakeKeyboard(Vec<Vec<u8>>);

    impl Port for FakeKeyboard {
        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            unreachable!()
        }

        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            self.0.push(report.to_vec());
            Ok(())
        }

        fn input(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn a_frame_is_two_live_reports_and_leaving_sends_nothing() {
        let mut lights = Kd3b(FakeKeyboard::default());
        lights
            .send(&Frame {
                keys: vec![(41, Rgb(1, 2, 3)), (79, Rgb(4, 5, 6))],
                zones: Vec::new(),
            })
            .unwrap();
        lights.release().unwrap();
        let mut warm = [0; REPORT_SIZE];
        warm[..2].copy_from_slice(&[0x08, 0x07]);
        let mut blue = warm;
        blue[3] = 1;
        // Esc ma miejsce 5, a strzałka w prawo 100.
        (warm[10], warm[112], blue[10]) = (1, 2, 3);
        (warm[105], warm[207], blue[105]) = (4, 5, 6);
        assert_eq!(lights.0.0, [warm, blue]);
        assert!(lights.pause() >= Duration::from_millis(40));
    }

    #[test]
    fn every_led_has_its_own_place_and_a_known_key() {
        let places: HashSet<_> = LEDS.iter().map(|(_, place)| place).collect();
        assert_eq!(places.len(), LEDS.len());
        assert!(
            places
                .iter()
                .all(|place| usize::from(**place) < SECOND - FIRST)
        );
        assert!(
            LEDS.iter()
                .all(|(hid, _)| KEYS.iter().any(|key| key.hid == *hid))
        );
    }
}
