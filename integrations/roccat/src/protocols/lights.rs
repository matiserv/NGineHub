//! Kolory na żywo. Urządzenie oddaje diody programowi, dostaje gotowe klatki,
//! a po zwolnieniu wraca do własnego efektu. Żadne z tych poleceń nie zapisuje
//! pamięci. Modele bez znanego polecenia zwolnienia nie mają tu wpisu.

use std::time::Duration;

use ngine_core::{
    adapters::UsbInstance,
    config::Rgb,
    device::{Error, LightZone},
    lights::{Board as Size, Output, Shape, Spot},
    live::Frame,
    protocols::reports::{Place, Port},
};

use super::{
    Debt, in_turn,
    keyboards::{Board, ryos},
    settings::{NEWER, OLDER},
};

pub enum Picture {
    /// Strefy w kolejności urządzenia i raport, który je opisuje.
    Zones(&'static [Spot], fn(&[Rgb]) -> Vec<u8>),
    /// To samo na rysunku klawiatury, gdy dioda obejmuje kilka klawiszy.
    Strips(&'static [Spot], fn(&[Rgb]) -> Vec<u8>),
    /// Klatki idą osobnym interfejsem.
    Board(Place, &'static Board),
    Ryos,
    RyosMono(bool),
}

pub struct Leds {
    pub control: Place,
    /// Puste, gdy sama klatka przejmuje diody.
    pub take: &'static [u8],
    pub give_back: &'static [u8],
    pub picture: Picture,
}

const TAKE: &[u8] = &[0x0e, 0x06, 0x01, 0x01, 0x00, 0xff];
const GIVE_BACK: &[u8] = &[0x0e, 0x06, 0x01, 0x00, 0x00, 0xff];

const WHEEL_SPOT: Spot = Spot::new(0.5, 0.1).named(LightZone::Wheel);
const LOGO_SPOT: Spot = Spot::new(0.5, 0.8).named(LightZone::Logo);

const fn newer(spots: &'static [Spot], encode: fn(&[Rgb]) -> Vec<u8>) -> Leds {
    Leds {
        control: NEWER,
        take: TAKE,
        give_back: GIVE_BACK,
        picture: Picture::Zones(spots, encode),
    }
}

pub static WHEEL: Leds = newer(&[WHEEL_SPOT], three_lights);
pub static PURE_ULTRA: Leds = Leds {
    control: Place {
        interface: Some(2),
        ..OLDER
    },
    take: TAKE,
    give_back: GIVE_BACK,
    picture: Picture::Zones(&[LOGO_SPOT], three_lights),
};
pub static WHEEL_AND_LOGO: Leds = newer(&[WHEEL_SPOT, LOGO_SPOT], three_lights);
pub static SIDES: Leds = newer(
    &[
        Spot::new(0.25, 0.3).named(LightZone::Left),
        Spot::new(0.75, 0.3).named(LightZone::Right),
    ],
    three_lights,
);

/// Dioda Kone XP na siatce 11 na 5, jaką podaje SignalRGB.
const fn xp(column: u8, row: u8) -> Spot {
    Spot::new(column as f32 / 10., row as f32 / 4.)
}

pub static KONE_XP: Leds = newer(
    &[
        xp(0, 0),
        xp(0, 4),
        xp(1, 0),
        xp(1, 4),
        xp(2, 0),
        xp(2, 4),
        xp(3, 0),
        xp(3, 4),
        xp(4, 2),
        xp(6, 2),
        xp(7, 0),
        xp(7, 4),
        xp(8, 0),
        xp(8, 4),
        xp(9, 0),
        xp(9, 4),
        xp(10, 0),
        xp(10, 4),
        xp(5, 0).named(LightZone::Wheel),
        xp(5, 2),
    ],
    twenty_lights,
);

/// Dioda Kone AIMO na siatce 7 na 5.
const fn aimo(column: u8, row: u8) -> Spot {
    Spot::new(column as f32 / 6., row as f32 / 4.)
}

pub static KONE_AIMO: Leds = Leds {
    control: OLDER,
    take: TAKE,
    give_back: GIVE_BACK,
    picture: Picture::Zones(
        &[
            aimo(3, 0).named(LightZone::Wheel),
            aimo(1, 1),
            aimo(2, 2),
            aimo(1, 3),
            aimo(2, 4),
            aimo(5, 1),
            aimo(4, 2),
            aimo(5, 3),
            aimo(4, 4),
            aimo(0, 2),
            aimo(6, 2),
        ],
        eleven_lights,
    ),
};

pub static KONE_EMP: Leds = Leds {
    control: OLDER,
    take: &[0x11, 0x03, 0x01],
    give_back: &[0x11, 0x03, 0x00],
    picture: Picture::Zones(
        &[
            Spot::new(0., 0.5).named(LightZone::Left),
            Spot::new(1., 0.5).named(LightZone::Right),
        ],
        |colours| report(&[0x12, 0x08], colours, 2, &[], &[]),
    ),
};

/// Program może podać tym myszom tylko jeden kolor dla wszystkich diod.
pub static ONE_COLOUR: Leds = Leds {
    control: OLDER,
    take: &[],
    give_back: &[
        0x10, 0x10, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    picture: Picture::Zones(&[Spot::new(0.5, 0.5)], |colours| {
        // Jedynki włączają stały kolor, a trzy oznacza obie diody. Bajty FF
        // zostawiają w spokoju Easy-Shift i Easy-Aim.
        const HEAD: &[u8] = &[0x10, 0x10, 0xff, 0xff, 0xff, 1, 3, 0, 1, 1];
        let colour = colours.first().copied().unwrap_or_default();
        report(HEAD, &[colour; 2], 2, &[], &[])
    }),
};

pub static SENSE_AIMO: Leds = Leds {
    control: Place {
        interface: Some(0),
        usages: &[(0xff01, Some(1))],
    },
    take: &[0x01, 0xff, 0, 0, 0],
    give_back: &[0x01, 0, 0, 0, 0],
    picture: Picture::Zones(
        &[
            Spot::new(0., 0.5).named(LightZone::Left),
            Spot::new(1., 0.5).named(LightZone::Right),
        ],
        |colours| report(&[0x03], colours, 2, &[0xff], &[]),
    ),
};

/// Środek paska, gdy pierwszy klawisz rzędu cyfr zajmuje miejsce od 0 do 1.
const fn strip(middle: f32) -> Spot {
    Spot::new(middle / Size::FULL.columns, 0.5)
}

pub static HORDE_AIMO: Leds = Leds {
    control: Place {
        interface: Some(1),
        usages: &[(0x000b, None)],
    },
    take: &[0x13, 0x08, 0x01, 0, 0, 0, 0, 0],
    give_back: &[0x13, 0x08, 0, 0, 0, 0, 0, 0],
    // Paski mają szerokość 3, 4, 4, 4 i 3 klawiszy, a ostatni leży pod
    // blokiem numerycznym.
    picture: Picture::Strips(
        &[
            strip(1.5),
            strip(5.),
            strip(9.),
            strip(13.),
            strip(16.75),
            strip(20.5),
        ],
        |colours| report(&[0x18, 0x18, 0, 0], colours, 6, &[], &[0, 0]),
    ),
};

/// Nagłówek, `count` kolorów z dopiskiem za każdym i zakończenie.
fn report(head: &[u8], colours: &[Rgb], count: usize, after: &[u8], tail: &[u8]) -> Vec<u8> {
    let mut report = head.to_vec();
    for number in 0..count {
        let Rgb(r, g, b) = colours.get(number).copied().unwrap_or_default();
        report.extend([r, g, b]);
        report.extend(after);
    }
    report.extend(tail);
    report
}

fn three_lights(colours: &[Rgb]) -> Vec<u8> {
    report(&[0x0d, 0x0b], colours, 3, &[], &[])
}

/// Czwarty bajt to osobna bursztynowa dioda, której nie używamy.
fn eleven_lights(colours: &[Rgb]) -> Vec<u8> {
    report(&[0x0d, 0x2e], colours, 11, &[0], &[])
}

/// Trzy ostatnie bajty działają jak jasność każdej barwy.
fn twenty_lights(colours: &[Rgb]) -> Vec<u8> {
    report(&[0x0d, 0x7a], colours, 20, &[0xff; 3], &[])
}

impl Leds {
    pub fn shape(&self) -> Shape {
        match self.picture {
            Picture::Zones(spots, _) => Shape::zones(spots.iter().copied()),
            Picture::Strips(spots, _) => Shape::board(Size::FULL, spots.iter().copied()),
            Picture::Board(_, board) => board.shape(),
            Picture::Ryos => Shape::Keys { full: true },
            Picture::RyosMono(full) => Shape::Keys { full },
        }
    }

    pub fn open(&'static self, usb: &UsbInstance) -> Result<Live, Error> {
        let stream: Option<Box<dyn Port>> = match self.picture {
            Picture::Board(place, _) => Some(Box::new(place.open(usb)?)),
            _ => None,
        };
        let mut control = Box::new(self.control.open(usb)?);
        if matches!(self.picture, Picture::RyosMono(_)) {
            super::ryos::current(&mut *control)?;
        }
        Ok(Live::new(self, &usb.id, control, stream))
    }
}

pub struct Live {
    leds: &'static Leds,
    debt: Debt,
    control: Box<dyn Port>,
    stream: Option<Box<dyn Port>>,
    ours: bool,
    /// Wersja programu w klawiaturze, od której zależy zapis klatki.
    firmware: u8,
}

impl Live {
    fn new(
        leds: &'static Leds,
        instance: &str,
        control: Box<dyn Port>,
        stream: Option<Box<dyn Port>>,
    ) -> Self {
        Self {
            leds,
            debt: Debt(instance.to_owned()),
            control,
            stream,
            ours: false,
            firmware: 0,
        }
    }

    fn take(&mut self) -> Result<(), Error> {
        if let Picture::Board(_, board) = self.leds.picture {
            self.firmware = board.firmware(&mut *self.control)?;
        }
        // Nawet przerwane przejęcie trzeba potem cofnąć.
        self.ours = true;
        self.debt.owe();
        if !self.leds.take.is_empty() {
            self.command(self.leds.take)?;
            self.control.pause(Duration::from_millis(30));
        }
        Ok(())
    }

    fn paint(&mut self, frame: &Frame) -> Result<(), Error> {
        if !self.ours {
            self.take()?;
        }
        match self.leds.picture {
            Picture::Zones(_, encode) | Picture::Strips(_, encode) => {
                self.control.send_feature(&encode(&frame.zones))
            }
            Picture::Ryos => self.control.send_feature(&ryos(frame)),
            Picture::RyosMono(full) => self.command(&super::keyboards::ryos_mono(frame, full)),
            Picture::Board(_, board) => {
                let stream = self.stream.as_mut().ok_or(Error::Unavailable)?;
                for packet in board.packets(frame, self.firmware) {
                    stream.send_output(&packet)?;
                    stream.pause(Duration::from_millis(1));
                }
                Ok(())
            }
        }
    }

    fn command(&mut self, report: &[u8]) -> Result<(), Error> {
        if matches!(self.leds.picture, Picture::RyosMono(_)) {
            super::ryos::checked(&mut *self.control, report)
        } else {
            self.control.send_feature(report)
        }
    }

    fn give_back(&mut self) -> Result<(), Error> {
        self.ours = false;
        self.command(self.leds.give_back)?;
        self.debt.settle();
        Ok(())
    }
}

impl Output for Live {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        in_turn(&self.debt.0.clone(), || {
            let sent = self.paint(frame);
            if sent.is_err() && self.debt.is_owed() {
                let _ = self.give_back();
            }
            sent
        })
    }

    fn release(&mut self) -> Result<(), Error> {
        if !self.debt.is_owed() {
            return Ok(());
        }
        in_turn(&self.debt.0.clone(), || self.give_back())
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        catalog::MODELS,
        protocols::{fake::Fake, settings::checksum},
    };

    fn live(leds: &'static Leds, instance: &str) -> (Live, Fake, Fake) {
        let (control, stream) = (Fake::default(), Fake::default());
        control
            .0
            .borrow_mut()
            .features
            .insert(0x09, vec![9, 9, 100, 0, 0, 0, 0, 0, 0]);
        let live = Live::new(
            leds,
            instance,
            Box::new(control.clone()),
            Some(Box::new(stream.clone())),
        );
        (live, control, stream)
    }

    fn colours(count: u8) -> Vec<Rgb> {
        (1..=count).map(|n| Rgb(n, 100 + n, 200 + n)).collect()
    }

    fn zones(count: u8) -> Frame {
        Frame {
            keys: Vec::new(),
            zones: colours(count),
        }
    }

    #[test]
    fn lights_are_taken_once_and_given_back_once() {
        let (mut lights, control, _) = live(&WHEEL_AND_LOGO, "roccat-once");
        lights.send(&zones(2)).unwrap();
        lights.send(&zones(2)).unwrap();
        lights.release().unwrap();
        lights.release().unwrap();
        let frame = vec![0x0d, 0x0b, 1, 101, 201, 2, 102, 202, 0, 0, 0];
        assert_eq!(
            control.sent(),
            [TAKE.to_vec(), frame.clone(), frame, GIVE_BACK.to_vec()]
        );
    }

    #[test]
    fn a_lost_handle_leaves_the_debt_to_the_next_one() {
        let (mut lost, ..) = live(&SIDES, "roccat-lost");
        lost.send(&zones(2)).unwrap();
        std::mem::forget(lost);
        let (next, control, _) = live(&SIDES, "roccat-lost");
        drop(next);
        assert_eq!(control.sent(), [GIVE_BACK]);
        let (other, control, _) = live(&SIDES, "roccat-other");
        drop(other);
        assert!(control.sent().is_empty());
    }

    #[test]
    fn a_failed_return_is_tried_again() {
        let (mut lights, control, _) = live(&SENSE_AIMO, "roccat-retry");
        lights.send(&zones(2)).unwrap();
        control.0.borrow_mut().broken = true;
        assert!(lights.send(&zones(2)).is_err());
        control.0.borrow_mut().broken = false;
        lights.release().unwrap();
        assert_eq!(control.sent().last().unwrap(), &[1, 0, 0, 0, 0]);
    }

    #[test]
    fn frames_have_the_length_each_model_expects() {
        let lengths = [
            (&WHEEL, 1, 11),
            (&SIDES, 2, 11),
            (&KONE_XP, 20, 122),
            (&KONE_AIMO, 11, 46),
            (&KONE_EMP, 2, 8),
            (&ONE_COLOUR, 1, 16),
            (&SENSE_AIMO, 2, 9),
            (&HORDE_AIMO, 6, 24),
        ];
        for (leds, count, length) in lengths {
            let (Picture::Zones(spots, encode) | Picture::Strips(spots, encode)) = leds.picture
            else {
                panic!("to są strefy");
            };
            assert_eq!(spots.len(), usize::from(count));
            assert!(spots.iter().all(|spot| (0. ..=1.).contains(&spot.x)));
            let frame = encode(&colours(count));
            assert_eq!(frame.len(), length);
            // Za mało kolorów daje czarne diody, a nie błąd.
            assert_eq!(encode(&[]).len(), length);
        }
        let kone = eleven_lights(&colours(11));
        assert_eq!(kone[..7], [0x0d, 46, 1, 101, 201, 0, 2]);
        let kova = ONE_COLOUR.give_back;
        assert_eq!((kova.len(), kova[5]), (16, 0));
    }

    /// Lista dozwolonych poleceń. Zapis profili, makra, kalibracja, reset
    /// i aktualizacja mają inne numery raportów.
    #[test]
    fn live_colours_never_use_a_report_that_writes_memory() {
        const ALLOWED: [u8; 10] = [0x01, 0x03, 0x0d, 0x0e, 0x10, 0x11, 0x12, 0x13, 0x15, 0x18];
        for model in MODELS {
            let Some(leds) = model.leds() else { continue };
            let (mut lights, control, stream) = live(leds, &format!("roccat-{:04x}", model.pid));
            let control_state = control.0.clone();
            if matches!(leds.picture, Picture::RyosMono(_)) {
                control_state.borrow_mut().features.insert(4, vec![4, 1, 0]);
            }
            control_state
                .borrow_mut()
                .features
                .insert(0x0f, vec![0x0f, 8, 100, 0, 0, 0, 0, 0]);
            let frame = Frame {
                keys: vec![(4, Rgb(1, 2, 3))],
                zones: colours(50),
            };
            lights.send(&frame).unwrap();
            drop(lights);
            for sent in control.sent() {
                assert!(ALLOWED.contains(&sent[0]), "{} {sent:02x?}", model.name);
                if matches!(leds.picture, Picture::RyosMono(_)) {
                    assert!(matches!(
                        sent.as_slice(),
                        [0x13, 8, 0..=1, 0, 0, 0, 0, 0] | [0x18, 20, 0, ..]
                    ));
                }
                // Raport 11 ma też inne znaczenie, ale tylko z długością 13.
                assert!(sent[0] != 0x11 || sent.len() == 3);
                // Te same numery z inną długością zapisują światła w pamięci.
                assert!(sent[0] != 0x0d || [11, 46, 122].contains(&sent.len()));
            }
            for sent in stream.sent() {
                assert_eq!((sent[0], sent.len()), (0, 65), "{}", model.name);
            }
            assert_eq!(control.sent().last().unwrap(), leds.give_back);
        }
    }

    #[test]
    fn ryos_gets_a_sealed_frame() {
        let frame = ryos(&Frame::default());
        assert_eq!(frame.len(), 232);
        assert_eq!(frame[230..], checksum(&frame[..230]));
    }
}
