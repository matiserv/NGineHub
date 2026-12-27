//! Kolory na żywo. Klawiatura trzyma je tylko w pamięci ulotnej i po chwili
//! ciszy sama wraca do zapisanego efektu, więc ostatnią klatkę powtarza
//! osobny wątek.

use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{RecvTimeoutError, Sender, channel},
    },
    thread,
    time::Duration,
};

use ngine_core::{
    config::Rgb,
    device::Error,
    lights::{Output, Shape},
    live::Frame,
    protocols::reports::Port,
};

use super::{Command, packet, turn};

/// Numery diod kolejnych klawiszy. Klawisze, których nie ma na wspólnym rysunku,
/// biorą kolor sąsiednich.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leds {
    /// Omnis i GK650K z blokiem numerycznym. Numery idą rzędami.
    Full,
    /// Thock V2 75%. Numery idą kolumnami.
    Compact,
}

#[rustfmt::skip]
const FULL: &[(u8, u8)] = &[
    (41, 0), (58, 2), (59, 3), (60, 4), (61, 5), (62, 6), (63, 7), (64, 8), (65, 9), (66, 10),
    (67, 11), (68, 12), (69, 13), (73, 14), (74, 15), (75, 16),
    (53, 21), (30, 22), (31, 23), (32, 24), (33, 25), (34, 26), (35, 27), (36, 28), (37, 29),
    (38, 30), (39, 31), (45, 32), (46, 33), (42, 34), (73, 35), (74, 36), (75, 37), (83, 38),
    (84, 39), (85, 40), (86, 41),
    (43, 42), (20, 43), (26, 44), (8, 45), (21, 46), (23, 47), (28, 48), (24, 49), (12, 50),
    (18, 51), (19, 52), (47, 53), (48, 54), (49, 55), (76, 56), (77, 57), (78, 58), (95, 59),
    (96, 60), (97, 61), (87, 62),
    (57, 63), (4, 64), (22, 65), (7, 66), (9, 67), (10, 68), (11, 69), (13, 70), (14, 71),
    (15, 72), (51, 73), (52, 74), (40, 76), (92, 80), (93, 81), (94, 82),
    (225, 84), (29, 86), (27, 87), (6, 88), (25, 89), (5, 90), (17, 91), (16, 92), (54, 93),
    (55, 94), (56, 95), (229, 97), (82, 99), (89, 101), (90, 102), (91, 103), (88, 104),
    (224, 105), (227, 106), (226, 107), (44, 111), (230, 115), (231, 116), (240, 117), (228, 118),
    (80, 119), (81, 120), (79, 121), (98, 123), (99, 124),
];

#[rustfmt::skip]
const COMPACT: &[(u8, u8)] = &[
    (41, 0), (58, 8), (59, 16), (60, 24), (61, 32), (62, 40), (63, 48), (64, 56), (65, 64),
    (66, 72), (67, 80), (68, 88), (69, 96), (73, 104),
    (53, 1), (30, 9), (31, 17), (32, 25), (33, 33), (34, 41), (35, 49), (36, 57), (37, 65),
    (38, 73), (39, 81), (45, 89), (46, 97), (42, 105), (73, 112),
    (43, 2), (20, 10), (26, 18), (8, 26), (21, 34), (23, 42), (28, 50), (24, 58), (12, 66),
    (18, 74), (19, 82), (47, 90), (48, 98), (49, 106), (76, 113),
    (57, 3), (4, 11), (22, 19), (7, 27), (9, 35), (10, 43), (11, 51), (13, 59), (14, 67),
    (15, 75), (51, 83), (52, 91), (40, 107), (75, 114),
    (225, 4), (29, 20), (27, 28), (6, 36), (25, 44), (5, 52), (17, 60), (16, 68), (54, 76),
    (55, 84), (56, 92), (229, 108), (82, 116), (78, 115),
    (224, 5), (227, 13), (226, 21), (44, 29), (230, 77), (231, 85), (228, 93), (80, 109),
    (81, 117), (79, 125),
];

const LEDS: usize = 126;
const COLOURS: usize = LEDS * 3;
type Colours = [u8; COLOURS];
/// Całe diody w jednym raporcie, tak jak wysyła je sprawdzona wtyczka.
const PART: usize = 48;
const PART_PAUSE: Duration = Duration::from_millis(2);
const KEEP_ALIVE: Duration = Duration::from_millis(200);

impl Leds {
    pub fn shape(self) -> Shape {
        Shape::Keys {
            full: self == Self::Full,
        }
    }

    const fn places(self) -> &'static [(u8, u8)] {
        match self {
            Self::Full => FULL,
            Self::Compact => COMPACT,
        }
    }

    fn colours(self, frame: &Frame) -> Colours {
        let mut colours = [0; COLOURS];
        for &(key, led) in self.places() {
            let Rgb(red, green, blue) = frame.key(key).unwrap_or_default();
            colours[usize::from(led) * 3..][..3].copy_from_slice(&[red, green, blue]);
        }
        colours
    }
}

struct Stream<P> {
    port: P,
    /// Ostatnia klatka, dopóki światła są nasze.
    shown: Option<Colours>,
}

impl<P: Port> Stream<P> {
    /// Na odpowiedzi nie czekamy, bo klatka trwałaby za długo.
    fn paint(&mut self) -> Result<(), Error> {
        let Some(colours) = &self.shown else {
            return Ok(());
        };
        let _turn = turn();
        for (part, offset) in colours.chunks(PART).zip((0..).step_by(PART)) {
            let length = part.len() as u8;
            let report = packet(Command::Colours, offset, length, part);
            self.port.send_output(&report)?;
            self.port.pause(PART_PAUSE);
        }
        Ok(())
    }

    fn release(&mut self) -> Result<(), Error> {
        if self.shown.take().is_none() {
            return Ok(());
        }
        let _turn = turn();
        self.port
            .send_output(&packet(Command::ColoursEnd, 0, 0, &[]))
    }
}

fn lock<P>(stream: &Mutex<Stream<P>>) -> MutexGuard<'_, Stream<P>> {
    stream.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Live<P: Port + Send + 'static> {
    stream: Arc<Mutex<Stream<P>>>,
    leds: Leds,
    /// Wątek kończy się, gdy zniknie ten nadawca.
    keeper: Option<Sender<()>>,
}

impl<P: Port + Send + 'static> Live<P> {
    pub fn new(port: P, leds: Leds) -> Self {
        let stream = Stream { port, shown: None };
        Self {
            stream: Arc::new(Mutex::new(stream)),
            leds,
            keeper: None,
        }
    }

    fn keep_alive(&mut self) {
        if self.keeper.is_some() {
            return;
        }
        let (keeper, end) = channel();
        let stream = Arc::clone(&self.stream);
        thread::spawn(move || {
            while end.recv_timeout(KEEP_ALIVE) == Err(RecvTimeoutError::Timeout) {
                let _frame = ngine_core::trace::streaming();
                // Błąd zgłosi następna klatka.
                let _ = lock(&stream).paint();
            }
        });
        self.keeper = Some(keeper);
    }
}

impl<P: Port + Send + 'static> Output for Live<P> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let colours = self.leds.colours(frame);
        let sent = {
            let mut stream = lock(&self.stream);
            stream.shown = Some(colours);
            stream.paint()
        };
        if sent.is_ok() {
            self.keep_alive();
        }
        sent
    }

    fn release(&mut self) -> Result<(), Error> {
        self.keeper = None;
        lock(&self.stream).release()
    }

    /// Autor wtyczki SignalRGB podaje 50 ms, a sama klatka zajmuje kilkanaście.
    fn pause(&self) -> Duration {
        Duration::from_millis(50)
    }
}

impl<P: Port + Send + 'static> Drop for Live<P> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::FakeKeyboard;
    use super::*;
    use ngine_core::keys::KEYS;
    use std::collections::HashSet;

    fn frame() -> Frame {
        Frame {
            keys: vec![(41, Rgb(1, 2, 3)), (79, Rgb(4, 5, 6))],
            zones: Vec::new(),
        }
    }

    fn sent(lights: &Live<FakeKeyboard>) -> Vec<super::super::Packet> {
        lock(&lights.stream).port.sent.clone()
    }

    #[test]
    fn a_frame_covers_every_led_and_touches_only_volatile_memory() {
        let mut lights = Live::new(FakeKeyboard::new(), Leds::Compact);
        lights.send(&frame()).unwrap();
        let packets = &sent(&lights)[..COLOURS.div_ceil(PART)];
        assert!(packets.iter().all(|packet| packet[3] == 0x12));
        let lengths: usize = packets.iter().map(|packet| usize::from(packet[4])).sum();
        assert_eq!(lengths, COLOURS);
        assert_eq!(packets[0][8..11], [1, 2, 3]);
        // Strzałka w prawo ma diodę 125.
        assert_eq!(packets[7][5..7], 336u16.to_le_bytes());
        assert_eq!(packets[7][8 + 39..][..3], [4, 5, 6]);
    }

    #[test]
    fn a_still_frame_is_repeated_until_the_lights_are_given_back() {
        let mut lights = Live::new(FakeKeyboard::new(), Leds::Full);
        lights.release().unwrap();
        assert!(sent(&lights).is_empty());
        lights.send(&frame()).unwrap();
        let once = COLOURS.div_ceil(PART);
        thread::sleep(KEEP_ALIVE * 3);
        assert!(sent(&lights).len() >= 2 * once);
        lights.release().unwrap();
        let after = sent(&lights);
        assert_eq!(after.last().unwrap()[3], 0x13);
        thread::sleep(KEEP_ALIVE * 2);
        assert_eq!(sent(&lights).len(), after.len());
    }

    #[test]
    fn every_led_has_a_drawn_key() {
        for leds in [Leds::Full, Leds::Compact] {
            let places = leds.places();
            let numbers: HashSet<_> = places.iter().map(|(_, led)| led).collect();
            assert_eq!(numbers.len(), places.len());
            assert!(numbers.iter().all(|led| usize::from(**led) < LEDS));
            for (hid, _) in places {
                assert!(KEYS.iter().any(|key| key.hid == *hid), "{hid}");
            }
        }
        for key in &KEYS {
            assert!(FULL.iter().any(|(hid, _)| *hid == key.hid), "{}", key.name);
        }
    }
}
