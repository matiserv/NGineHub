//! Kolory na żywo. Żadne z tych poleceń nie zapisuje pamięci, a po oddaniu
//! świateł urządzenie wraca do profilu sprzętowego.

use std::time::Duration;

use ngine_core::{
    config::Rgb,
    device::Error,
    lights::{Output, Shape, Spot},
    live::Frame,
};

use super::{Channel, Command, Lamp, send};
use crate::protocols::{Debt, port::Port, turn};

/// Strefy jednego miejsca na myszy. Harpoon ma jedną diodę, której numer
/// źródła podają różnie, a mysz pomija strefy, których nie ma.
pub type Zone = (&'static [u8], Spot);

pub enum Leds {
    /// Bez diody poziomu czułości, bo jej kolor należy do myszy.
    Mouse(&'static [Zone]),
    K55,
    Keyboard {
        full: bool,
    },
    /// Diody w kolejności, w jakiej przyjmuje je urządzenie.
    Mousepad(&'static [Spot]),
    Stand(&'static [Spot]),
}

/// Kod HID i numer diody. Ta sama numeracja obowiązuje w K65, K70 i Strafe.
/// Klawisze, których nie ma na wspólnym rysunku, biorą kolor sąsiednich.
#[rustfmt::skip]
const KEYS: [(u8, u8); 114] = [
    (41, 0x00), (58, 0x0c), (59, 0x18), (60, 0x24), (61, 0x30), (62, 0x3c), (63, 0x48), (64, 0x54),
    (65, 0x60), (66, 0x6c), (67, 0x78), (68, 0x84), (69, 0x06),
    (53, 0x01), (30, 0x0d), (31, 0x19), (32, 0x25), (33, 0x31), (34, 0x3d), (35, 0x49), (36, 0x55),
    (37, 0x61), (38, 0x6d), (39, 0x79), (45, 0x85), (46, 0x07), (42, 0x1f),
    (43, 0x02), (20, 0x0e), (26, 0x1a), (8, 0x26), (21, 0x32), (23, 0x3e), (28, 0x4a), (24, 0x56),
    (12, 0x62), (18, 0x6e), (19, 0x7a), (47, 0x86), (48, 0x5a), (49, 0x66),
    (57, 0x03), (4, 0x0f), (22, 0x1b), (7, 0x27), (9, 0x33), (10, 0x3f), (11, 0x4b), (13, 0x57),
    (14, 0x63), (15, 0x6f), (51, 0x7b), (52, 0x87), (40, 0x72), (40, 0x7e),
    (225, 0x04), (225, 0x10), (29, 0x1c), (27, 0x28), (6, 0x34), (25, 0x40), (5, 0x4c), (17, 0x58),
    (16, 0x64), (54, 0x70), (55, 0x7c), (56, 0x88), (229, 0x4f),
    (224, 0x05), (227, 0x11), (226, 0x1d), (44, 0x35), (230, 0x59), (231, 0x65), (240, 0x71),
    (228, 0x5b),
    (73, 0x12), (74, 0x1e), (75, 0x2a), (73, 0x36), (74, 0x42), (75, 0x4e), (76, 0x2b), (77, 0x37),
    (78, 0x43), (82, 0x67), (80, 0x73), (81, 0x7f), (79, 0x8b),
    (83, 0x50), (84, 0x5c), (85, 0x68), (86, 0x74), (87, 0x80), (88, 0x8c), (95, 0x09), (96, 0x15),
    (97, 0x21), (92, 0x39), (93, 0x45), (94, 0x51), (89, 0x5d), (90, 0x69), (91, 0x75), (98, 0x81),
    (99, 0x8d),
    // Jasność, blokada i klawisze multimedialne.
    (68, 0x89), (69, 0x08), (86, 0x14), (83, 0x20), (84, 0x2c), (85, 0x38), (86, 0x44),
    (74, 0x7d),
];

/// Jedna barwa wszystkich klawiszy.
const PLANE: usize = 144;
const PART: usize = 60;
const PAUSE: Duration = Duration::from_millis(2);

impl Leds {
    pub fn shape(&self) -> Shape {
        match *self {
            Self::Mouse(zones) => Shape::zones(zones.iter().map(|(_, spot)| *spot)),
            Self::K55 => {
                use ngine_core::device::LightZone::{Left, Middle, Right};
                Shape::board(
                    ngine_core::lights::Board::FULL,
                    [(1., Left), (3., Middle), (5., Right)]
                        .map(|(x, name)| Spot::new(x / 6., 0.5).named(name)),
                )
            }
            Self::Keyboard { full } => Shape::Keys { full },
            Self::Mousepad(spots) | Self::Stand(spots) => Shape::zones(spots.iter().copied()),
        }
    }

    /// The original K55 needs software control for stable zone colours.
    /// We never replace the keyboard report map. Other keyboards only need
    /// the lighting command.
    fn take_over(&self) -> Vec<Command<'static>> {
        match self {
            Self::Mouse(_) => vec![
                Command::ButtonsToProgram,
                Command::LightsToProgram(Lamp::Mouse),
            ],
            Self::K55 => vec![
                Command::ButtonsToProgram,
                Command::LightsToProgram(Lamp::Keyboard),
            ],
            Self::Keyboard { .. } => vec![Command::LightsToProgram(Lamp::Keyboard)],
            Self::Mousepad(_) => vec![
                Command::ButtonsToProgram,
                Command::LightsToProgram(Lamp::Mousepad),
            ],
            Self::Stand(_) => vec![
                Command::ButtonsToProgram,
                Command::LightsToProgram(Lamp::Keyboard),
            ],
        }
    }

    fn paint(&self, port: &mut dyn Port, frame: &Frame) -> Result<(), Error> {
        let zone = |number: usize| frame.zones.get(number).copied().unwrap_or_default();
        match self {
            Self::K55 => {
                let rgb = [0, 1, 2].map(|i| {
                    let Rgb(r, g, b) = zone(i);
                    [r, g, b]
                });
                send(port, Command::ThreeZones(rgb))
            }
            Self::Mouse(zones) => {
                let places = zones.iter().enumerate().flat_map(|(index, (numbers, _))| {
                    let Rgb(r, g, b) = zone(index);
                    numbers.iter().map(move |number| [*number, r, g, b])
                });
                send(port, Command::Zones(&places.collect::<Vec<_>>()))
            }
            Self::Mousepad(spots) | Self::Stand(spots) => {
                let colours = (0..spots.len()).map(|index| {
                    let Rgb(r, g, b) = zone(index);
                    [r, g, b]
                });
                send(port, Command::Strip(&colours.collect::<Vec<_>>()))
            }
            Self::Keyboard { .. } => {
                type Pick = fn(Rgb) -> u8;
                let channels: [(Channel, Pick); 3] = [
                    (Channel::Red, |colour| colour.0),
                    (Channel::Green, |colour| colour.1),
                    (Channel::Blue, |colour| colour.2),
                ];
                for (channel, pick) in channels {
                    let mut plane = [0; PLANE];
                    for (key, led) in KEYS {
                        plane[usize::from(led)] = pick(frame.key(key).unwrap_or_default());
                    }
                    for (number, part) in (1..).zip(plane.chunks(PART)) {
                        send(port, Command::Part(number, part))?;
                        port.pause(PAUSE);
                    }
                    send(port, Command::ShowPart(channel))?;
                    port.pause(PAUSE);
                }
                Ok(())
            }
        }
    }
}

pub struct Live<P: Port> {
    port: P,
    debt: Debt,
    leds: &'static Leds,
    ours: bool,
    previous_zones: Option<[Rgb; 3]>,
    rival: fn() -> bool,
}

impl<P: Port> Live<P> {
    pub fn new(port: P, instance: &str, leds: &'static Leds) -> Self {
        Self {
            port,
            debt: Debt(instance.to_owned()),
            leds,
            ours: false,
            previous_zones: None,
            rival: crate::protocols::rival,
        }
    }

    fn paint(&mut self, frame: &Frame) -> Result<(), Error> {
        let zones = if matches!(self.leds, Leds::K55) {
            Some(<[Rgb; 3]>::try_from(frame.zones.as_slice()).map_err(|_| Error::UnexpectedReply)?)
        } else {
            None
        };
        if self.ours && zones.is_some() && self.previous_zones == zones {
            return Ok(());
        }
        if !self.ours {
            // Nawet przerwane przejęcie trzeba potem cofnąć.
            self.ours = true;
            self.debt.owe();
            for command in self.leds.take_over() {
                send(&mut self.port, command)?;
                self.port.pause(PAUSE);
            }
        }
        self.leds.paint(&mut self.port, frame)?;
        self.previous_zones = zones;
        Ok(())
    }

    /// Jednorazowe polecenie bywa gubione, gdy klawiatura jeszcze rysuje.
    fn give_back(&mut self) -> Result<(), Error> {
        const AGAIN: Duration = Duration::from_millis(30);
        self.ours = false;
        let first = send(&mut self.port, Command::ButtonsToHardware);
        self.port.pause(AGAIN);
        first.and(send(&mut self.port, Command::ButtonsToHardware))?;
        self.debt.settle();
        Ok(())
    }
}

impl<P: Port> Output for Live<P> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if (self.rival)() {
            // iCUE przejmuje urządzenie samo i nasze polecenie by mu przeszkodziło.
            self.ours = false;
            self.debt.settle();
            return Err(Error::Unavailable);
        }
        let _turn = turn(&self.debt.0);
        let sent = self.paint(frame);
        if sent.is_err() {
            let _ = self.give_back();
        }
        sent
    }

    fn release(&mut self) -> Result<(), Error> {
        if !self.debt.is_owed() || (self.rival)() {
            return Ok(());
        }
        let _turn = turn(&self.debt.0);
        self.give_back()
    }
}

impl<P: Port> Drop for Live<P> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::FakeDevice;
    use super::*;
    use ngine_core::keys::KEYS as DRAWN;
    use std::collections::HashSet;

    static MOUSE: Leds = Leds::Mouse(&[(&[1], Spot::new(0.5, 0.)), (&[2, 3], Spot::new(0.5, 1.))]);
    static PAD: Leds = Leds::Mousepad(&[Spot::new(0., 0.); 15]);
    static STAND: Leds = Leds::Stand(&[Spot::new(0., 0.); 9]);
    static BOARD: Leds = Leds::Keyboard { full: true };

    fn live(leds: &'static Leds) -> Live<FakeDevice> {
        let mut lights = Live::new(FakeDevice::default(), &Debt::fresh().0, leds);
        lights.rival = || false;
        lights
    }

    fn zones(count: u8) -> Frame {
        Frame {
            keys: Vec::new(),
            zones: (0..count).map(|n| Rgb(n + 1, n + 101, n + 201)).collect(),
        }
    }

    fn heads(lights: &Live<FakeDevice>) -> Vec<[u8; 5]> {
        let sent = lights.port.sent.iter();
        sent.map(|report| report[..5].try_into().unwrap()).collect()
    }

    #[test]
    fn a_mouse_is_taken_over_once_and_given_back_twice() {
        let mut lights = live(&MOUSE);
        lights.send(&zones(2)).unwrap();
        lights.send(&zones(2)).unwrap();
        lights.release().unwrap();
        lights.release().unwrap();
        assert_eq!(
            heads(&lights),
            [
                [0x07, 0x04, 0x02, 0, 0],
                [0x07, 0x05, 0x02, 0, 0x01],
                [0x07, 0x22, 3, 1, 1],
                [0x07, 0x22, 3, 1, 1],
                [0x07, 0x04, 0x01, 0, 0],
                [0x07, 0x04, 0x01, 0, 0],
            ]
        );
        let colours = &lights.port.sent[2][4..17];
        assert_eq!(colours, [1, 1, 101, 201, 2, 2, 102, 202, 3, 2, 102, 202, 0]);
    }

    #[test]
    fn lights_not_given_back_are_returned_by_the_next_handle() {
        let id = Debt::fresh().0;
        let open = |id: &str| {
            let mut lights = Live::new(FakeDevice::default(), id, &PAD);
            lights.rival = || false;
            lights
        };
        // Uchwyt zniknął, zanim oddał światła.
        let mut lost = open(&id);
        lost.send(&zones(15)).unwrap();
        std::mem::forget(lost);

        let mut next = open(&id);
        next.release().unwrap();
        next.release().unwrap();
        assert_eq!(heads(&next), [[0x07, 0x04, 0x01, 0, 0]; 2]);
        let mut other = open(&Debt::fresh().0);
        other.release().unwrap();
        assert!(heads(&other).is_empty());
    }

    #[test]
    fn the_pad_and_the_stand_differ_only_in_length_and_lamp() {
        for (leds, count, lamp) in [(&PAD, 15, 0x04), (&STAND, 9, 0x03)] {
            let mut lights = live(leds);
            lights.send(&zones(count)).unwrap();
            assert_eq!(
                heads(&lights),
                [
                    [0x07, 0x04, 0x02, 0, 0],
                    [0x07, 0x05, 0x02, 0, lamp],
                    [0x07, 0x22, count, 0, 1],
                ]
            );
            let last = 4 + usize::from(count - 1) * 3;
            assert_eq!(
                lights.port.sent[2][last..][..3],
                [count, 100 + count, 200 + count]
            );
        }
    }

    #[test]
    fn k55_streams_only_changed_colours_and_releases_control() {
        let mut lights = live(&Leds::K55);
        lights.send(&zones(3)).unwrap();
        lights.send(&zones(3)).unwrap();
        lights.release().unwrap();
        assert_eq!(
            heads(&lights),
            [
                [7, 4, 2, 0, 0],
                [7, 5, 2, 0, 3],
                [7, 0x25, 0, 0, 1],
                [7, 4, 1, 0, 0],
                [7, 4, 1, 0, 0]
            ]
        );
        let frame = &lights.port.sent[2];
        assert_eq!(&frame[4..13], &[1, 101, 201, 2, 102, 202, 3, 103, 203]);
        assert!(frame[13..].iter().all(|&b| b == 0));
    }

    #[test]
    fn a_keyboard_gets_each_colour_in_three_parts_and_keeps_its_keys() {
        let mut lights = live(&BOARD);
        lights
            .send(&Frame {
                // A ma diodę 0x0F, a Num . ostatnią używaną, 0x8D.
                keys: vec![(4, Rgb(1, 2, 3)), (99, Rgb(4, 5, 6))],
                zones: Vec::new(),
            })
            .unwrap();
        lights.release().unwrap();
        let mut expected = vec![[0x07, 0x05, 0x02, 0, 0x03]];
        for (channel, last) in [(1, 1), (2, 1), (3, 2)] {
            expected.extend([
                [0x7f, 1, 0x3c, 0, 0],
                [0x7f, 2, 0x3c, 0, 0],
                [0x7f, 3, 0x18, 0, 0],
                [0x07, 0x28, channel, 3, last],
            ]);
        }
        expected.extend([[0x07, 0x04, 0x01, 0, 0]; 2]);
        // Nie ma tu 07 04 02, które zabiera klawisze specjalne.
        assert_eq!(heads(&lights), expected);
        let sent = &lights.port.sent;
        assert_eq!(
            [sent[1], sent[5], sent[9]].map(|part| part[4 + 0x0f]),
            [1, 2, 3]
        );
        let last = 4 + 0x8d - 2 * PART;
        assert_eq!(
            [sent[3], sent[7], sent[11]].map(|part| part[last]),
            [4, 5, 6]
        );
    }

    #[test]
    fn hardware_effects_return_when_the_program_ends_but_never_under_icue() {
        struct Shared(std::rc::Rc<std::cell::RefCell<FakeDevice>>);
        impl Port for Shared {
            fn room(&self) -> usize {
                64
            }
            fn send(&mut self, number: u8, data: &[u8]) -> Result<(), Error> {
                self.0.borrow_mut().send(number, data)
            }
            fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
                Ok(None)
            }
            fn send_feature(&mut self, _: u8, _: &[u8]) -> Result<(), Error> {
                unreachable!()
            }
            fn feature(&mut self, _: u8) -> Result<Vec<u8>, Error> {
                unreachable!()
            }
            fn pause(&mut self, _: Duration) {}
        }
        for (rival, restored) in [(false, 2), (true, 0)] {
            let device = std::rc::Rc::default();
            let mut lights = Live::new(Shared(std::rc::Rc::clone(&device)), &Debt::fresh().0, &PAD);
            lights.rival = || false;
            lights.send(&zones(15)).unwrap();
            if rival {
                lights.rival = || true;
                assert_eq!(lights.send(&zones(15)), Err(Error::Unavailable));
            }
            drop(lights);
            let device = device.borrow();
            let back = device.sent.iter().filter(|r| r[..3] == [0x07, 0x04, 0x01]);
            assert_eq!(back.count(), restored);
        }
    }

    #[test]
    fn every_led_belongs_to_one_drawn_key() {
        let leds: HashSet<_> = KEYS.iter().map(|(_, led)| led).collect();
        assert_eq!(leds.len(), KEYS.len());
        assert!(leds.iter().all(|led| usize::from(**led) < PLANE));
        for key in &DRAWN {
            assert!(KEYS.iter().any(|(hid, _)| *hid == key.hid), "{}", key.name);
        }
        for (hid, _) in KEYS {
            assert!(DRAWN.iter().any(|key| key.hid == hid), "{hid}");
        }
    }
}
