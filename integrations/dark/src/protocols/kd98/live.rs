//! Kolory klawiszy KD98A na żywo. Polecenie `20` zapowiada osiem stron po 16
//! wpisów {dioda, R, G, B}, a `02` je zamyka. Klawiatura zapomina je po
//! odłączeniu, co potwierdził autor zgłoszenia 3951 w OpenRGB.
//!
//! Do zapisanego efektu wraca tylko przez ponowny zapis, dlatego po oddaniu
//! świateł zostaje ostatnia klatka.

use std::time::Duration;

use ngine_core::{config::Rgb, device::Error, lights::Output, live::Frame};

use super::{END, Page, command, send};
use crate::protocols::{port::Port, turn};

const LIVE: u8 = 0x20;
const PAGES: usize = 8;
const PAGE: usize = size_of::<Page>();
const DELAY: Duration = Duration::from_millis(1);

/// Kod HID klawisza i numer diody w klawiaturze o nazwie USB `KD98`. Klawisz
/// Fn leży w miejscu prawego klawisza Windows.
#[rustfmt::skip]
pub(super) const LEDS: [(u8, u8); 98] = [
    (41, 1), (58, 2), (59, 3), (60, 4), (61, 5), (62, 6), (63, 7), (64, 8), (65, 9), (66, 10),
    (67, 11), (68, 12), (69, 13), (76, 119), (73, 116), (75, 118), (78, 121),
    (53, 19), (30, 20), (31, 21), (32, 22), (33, 23), (34, 24), (35, 25), (36, 26), (37, 27),
    (38, 28), (39, 29), (45, 30), (46, 31), (42, 103), (83, 32), (84, 33), (85, 34), (86, 122),
    (43, 37), (20, 38), (26, 39), (8, 40), (21, 41), (23, 42), (28, 43), (24, 44), (12, 45),
    (18, 46), (19, 47), (47, 48), (48, 49), (49, 67), (95, 50), (96, 51), (97, 52), (87, 123),
    (57, 55), (4, 56), (22, 57), (7, 58), (9, 59), (10, 60), (11, 61), (13, 62), (14, 63),
    (15, 64), (51, 65), (52, 66), (40, 85), (92, 68), (93, 69), (94, 70),
    (225, 73), (29, 74), (27, 75), (6, 76), (25, 77), (5, 78), (17, 79), (16, 80), (54, 81),
    (55, 82), (56, 83), (229, 84), (82, 101), (89, 86), (90, 87), (91, 88), (88, 106),
    (224, 91), (227, 92), (226, 93), (44, 94), (230, 95), (231, 96), (228, 98), (80, 99),
    (81, 100), (79, 102), (98, 104), (99, 105),
];

pub struct Live<P>(pub P);

fn stream(port: &mut dyn Port, frame: &Frame) -> Result<(), Error> {
    let mut data = [0; PAGES * PAGE];
    for (entry, (key, led)) in data.as_chunks_mut().0.iter_mut().zip(LEDS) {
        let Rgb(red, green, blue) = frame.key(key).unwrap_or_default();
        *entry = [led, red, green, blue];
    }
    command(port, LIVE, PAGES as u8, DELAY)?;
    let (pages, _) = data.as_chunks();
    pages.iter().try_for_each(|page| send(port, page, DELAY))
}

impl<P: Port> Output for Live<P> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let _turn = turn();
        let sent = stream(&mut self.0, frame);
        // Zamykamy także przerwaną klatkę, żeby klawiatura nie czekała na resztę.
        let closed = command(&mut self.0, END, 0, DELAY);
        sent.and(closed)
    }

    /// Źródło czeka 33 ms po każdej klatce, a jej wysłanie trwa kilkanaście.
    fn pause(&self) -> Duration {
        Duration::from_millis(50)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::keys::KEYS;
    use std::collections::HashSet;

    #[derive(Default)]
    struct FakeKeyboard {
        sent: Vec<Page>,
        reply: Option<Page>,
        refuses: Option<u8>,
    }

    impl Port for FakeKeyboard {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!((report.len(), report[0]), (PAGE + 1, 0));
            let page: Page = report[1..].try_into().unwrap();
            let mut reply = page;
            reply[3] = if self.refuses == Some(page[1]) { 9 } else { 1 };
            self.reply = Some(reply);
            self.sent.push(page);
            Ok(())
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            Ok([&[0], &self.reply.unwrap()[..]].concat())
        }

        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn input(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn a_frame_has_eight_pages_between_the_volatile_commands() {
        let mut lights = Live(FakeKeyboard::default());
        lights
            .send(&Frame {
                keys: vec![(41, Rgb(1, 2, 3)), (99, Rgb(4, 5, 6))],
                zones: Vec::new(),
            })
            .unwrap();
        lights.release().unwrap();
        // Zapis potrzebowałby jeszcze poleceń 18, 13 albo 23 i F0.
        let sent = &lights.0.sent;
        assert_eq!(sent.len(), 10);
        assert_eq!(sent[0][..9], [0x04, 0x20, 0, 0, 0, 0, 0, 0, 8]);
        assert_eq!(sent[1][..8], [1, 1, 2, 3, 2, 0, 0, 0]);
        // Ostatni z 98 klawiszy zajmuje drugi wpis siódmej strony.
        assert_eq!(sent[7][..12], [104, 0, 0, 0, 105, 4, 5, 6, 0, 0, 0, 0]);
        assert_eq!(sent[8], [0; PAGE]);
        assert_eq!(sent[9][..9], [0x04, 0x02, 0, 0, 0, 0, 0, 0, 0]);
        assert!(lights.pause() >= Duration::from_millis(50));
    }

    #[test]
    fn a_refused_frame_is_closed_without_sending_colours() {
        let mut lights = Live(FakeKeyboard {
            refuses: Some(LIVE),
            ..Default::default()
        });
        assert!(lights.send(&Frame::default()).is_err());
        let codes: Vec<_> = lights.0.sent.iter().map(|page| page[1]).collect();
        assert_eq!(codes, [LIVE, END]);
    }

    #[test]
    fn every_led_belongs_to_one_known_key() {
        let keys: HashSet<_> = LEDS.iter().map(|(key, _)| key).collect();
        let leds: HashSet<_> = LEDS.iter().map(|(_, led)| led).collect();
        assert_eq!((keys.len(), leds.len()), (LEDS.len(), LEDS.len()));
        assert!(
            keys.iter()
                .all(|hid| KEYS.iter().any(|key| key.hid == **hid))
        );
    }
}
