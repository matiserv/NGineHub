//! Steam Controller z 2015 i 2026 roku. Steam rozmawia z padem przez tę samą
//! kolekcję, dlatego niczego tu nie wysyłamy: pad sam podaje stan i baterię.
//! Opis i źródła: docs/review-pads.md.

use std::time::{Duration, Instant};

use ngine_core::{
    adapters::UsbInstance,
    device::{Battery, Connection, Error, Origin, Settings, Storage},
    gamepad::{Button, Buttons, Gamepad, Live, Marks, State, Tilt},
    protocols::reports::{HidPort, Place, Port},
};

/// Włączony pad wysyła stan co kilka milisekund.
const QUIET: Duration = Duration::from_millis(400);
/// Raport baterii przychodzi co około 2,5 sekundy.
const BATTERY: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Model z 2015 roku za odbiornikiem.
    First,
    /// Model z 2026 roku na kablu.
    Second,
    /// Ten sam model za krążkiem, który mieści cztery pady.
    Puck,
}

impl Kind {
    /// Odbiornik ma osobny interfejs dla każdego pada.
    fn slots(self) -> &'static [Place] {
        const fn slot(interface: Option<i32>, usage: Option<u16>) -> Place {
            Place {
                interface,
                usages: match usage {
                    Some(_) => &[(0xff00, Some(1))],
                    None => &[(0xff00, None)],
                },
            }
        }
        match self {
            Self::First => {
                const {
                    &[
                        slot(Some(1), None),
                        slot(Some(2), None),
                        slot(Some(3), None),
                        slot(Some(4), None),
                    ]
                }
            }
            Self::Second => const { &[slot(None, Some(1))] },
            Self::Puck => {
                const {
                    &[
                        slot(Some(2), Some(1)),
                        slot(Some(3), Some(1)),
                        slot(Some(4), Some(1)),
                        slot(Some(5), Some(1)),
                    ]
                }
            }
        }
    }

    fn hear(self, report: &[u8]) -> Heard {
        match self {
            Self::First => first(report),
            Self::Second | Self::Puck => second(report),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Heard {
    Battery(Battery),
    State(State),
    /// Odbiornik mówi, że pad się rozłączył.
    Gone,
    Other,
}

fn word(report: &[u8], place: usize) -> i16 {
    i16::from_le_bytes([report[place], report[place + 1]])
}

fn tilt(report: &[u8], place: usize) -> Option<Tilt> {
    let axis = |value: i16| (f32::from(value) / 32767.).max(-1.);
    Some(Tilt {
        x: axis(word(report, place)),
        y: -axis(word(report, place + 2)),
    })
}

fn pressed(report: &[u8], bits: &[(Button, usize, u8)]) -> Buttons {
    bits.iter()
        .filter(|(_, byte, bit)| report[*byte] & bit != 0)
        .map(|(button, ..)| *button)
        .collect()
}

const FIRST: [(Button, usize, u8); 14] = [
    (Button::RightTrigger, 8, 0x01),
    (Button::LeftTrigger, 8, 0x02),
    (Button::RightShoulder, 8, 0x04),
    (Button::LeftShoulder, 8, 0x08),
    (Button::North, 8, 0x10),
    (Button::East, 8, 0x20),
    (Button::West, 8, 0x40),
    (Button::South, 8, 0x80),
    (Button::Select, 9, 0x10),
    (Button::Home, 9, 0x20),
    (Button::Start, 9, 0x40),
    (Button::PaddleLeft, 9, 0x80),
    (Button::PaddleRight, 10, 0x01),
    (Button::LeftStick, 10, 0x40),
];

/// Raporty bez numeru: `01 00 rodzaj długość`.
fn first(report: &[u8]) -> Heard {
    if report.len() < 24 || report[..2] != [1, 0] {
        return Heard::Other;
    }
    match report[2] {
        1 => {
            // Gałka i lewy panel dzielą jedno miejsce. Bit mówi, co to jest.
            let is_pad = report[10] & 0x08 != 0;
            let stick = match is_pad {
                true => Some(Tilt::default()),
                false => tilt(report, 16),
            };
            Heard::State(State {
                sticks: [stick, None],
                triggers: [11, 12].map(|place| Some(f32::from(report[place]) / 255.)),
                buttons: pressed(report, &FIRST),
            })
        }
        3 if report[4] == 1 => Heard::Gone,
        // Baterie AA się nie ładują, a zero woltów to pusty raport.
        4 if report[14] <= 100 && word(report, 12) != 0 => Heard::Battery(Battery {
            percent: report[14],
            charging: Some(false),
        }),
        _ => Heard::Other,
    }
}

const SECOND: [(Button, usize, u8); 22] = [
    (Button::South, 2, 0x01),
    (Button::East, 2, 0x02),
    (Button::West, 2, 0x04),
    (Button::North, 2, 0x08),
    (Button::Capture, 2, 0x10),
    (Button::RightStick, 2, 0x20),
    (Button::Start, 2, 0x40),
    (Button::PaddleRight, 2, 0x80),
    (Button::LowerRight, 3, 0x01),
    (Button::RightShoulder, 3, 0x02),
    (Button::Down, 3, 0x04),
    (Button::Right, 3, 0x08),
    (Button::Left, 3, 0x10),
    (Button::Up, 3, 0x20),
    (Button::Select, 3, 0x40),
    (Button::LeftStick, 3, 0x80),
    (Button::Home, 4, 0x01),
    (Button::PaddleLeft, 4, 0x02),
    (Button::LowerLeft, 4, 0x04),
    (Button::LeftShoulder, 4, 0x08),
    (Button::RightTrigger, 4, 0x80),
    (Button::LeftTrigger, 5, 0x08),
];

fn second(report: &[u8]) -> Heard {
    match report {
        [0x42 | 0x45 | 0x47, rest @ ..] if rest.len() >= 17 => Heard::State(State {
            sticks: [tilt(report, 10), tilt(report, 14)],
            triggers: [6, 8]
                .map(|place| Some((f32::from(word(report, place)) / 32767.).clamp(0., 1.))),
            buttons: pressed(report, &SECOND),
        }),
        [0x43, state @ (1 | 2 | 4), percent @ 0..=100, rest @ ..] if rest.len() >= 12 => {
            Heard::Battery(Battery {
                percent: *percent,
                charging: Some(*state == 2),
            })
        }
        [0x79 | 0x46, 1, ..] => Heard::Gone,
        _ => Heard::Other,
    }
}

pub struct Steam {
    pub kind: Kind,
    pub usb: UsbInstance,
}

impl Steam {
    /// Pierwszy interfejs, na którym odzywa się włączony pad.
    fn open(&self) -> Result<HidPort, Error> {
        let mut failure = Error::Unavailable;
        for place in self.kind.slots() {
            let mut port = match place.open(&self.usb) {
                Ok(port) => port,
                Err(error) => {
                    failure = error;
                    continue;
                }
            };
            failure = Error::Asleep;
            if is_awake(self.kind, &mut port)? {
                return Ok(port);
            }
        }
        Err(failure)
    }
}

fn is_awake(kind: Kind, port: &mut dyn Port) -> Result<bool, Error> {
    let deadline = Instant::now() + QUIET;
    while Instant::now() < deadline {
        match port.stream(&[], QUIET)?.map(|report| kind.hear(&report)) {
            Some(Heard::State(_) | Heard::Battery(_)) => return Ok(true),
            Some(Heard::Gone) | None => return Ok(false),
            Some(Heard::Other) => {}
        }
    }
    Ok(false)
}

fn battery(kind: Kind, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
    let id = match kind {
        Kind::First => 0,
        Kind::Second | Kind::Puck => 0x43,
    };
    let is_battery = |report: &[u8]| matches!(kind.hear(report), Heard::Battery(_));
    let report = port.matching(id, BATTERY, &is_battery)?;
    Ok(report.and_then(|report| match kind.hear(&report) {
        Heard::Battery(battery) => Some(battery),
        _ => None,
    }))
}

impl Connection for Steam {
    fn gamepad(&self) -> Option<&dyn Gamepad> {
        Some(self)
    }

    fn read(&self) -> Result<Settings, Error> {
        let battery = self.battery()?;
        let mut settings = Settings::new(Storage::UntilReconnected, Origin::Device);
        settings.battery_percent = battery.map(|battery| battery.percent);
        settings.charging = battery.and_then(|battery| battery.charging);
        Ok(settings)
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        battery(self.kind, &mut self.open()?)
    }

    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }
}

impl Gamepad for Steam {
    fn marks(&self) -> Marks {
        Marks::Letters
    }

    fn buttons(&self) -> Buttons {
        let bits: &[_] = match self.kind {
            Kind::First => &FIRST,
            Kind::Second | Kind::Puck => &SECOND,
        };
        bits.iter().map(|(button, ..)| *button).collect()
    }

    fn watch(&self) -> Result<Box<dyn Live>, Error> {
        Ok(Box::new(Watch(self.kind, self.open()?)))
    }
}

struct Watch(Kind, HidPort);

impl Live for Watch {
    fn state(&mut self) -> Result<Option<State>, Error> {
        let report = self.1.stream(&[], Duration::from_millis(50))?;
        match report.map(|report| self.0.hear(&report)) {
            Some(Heard::State(state)) => Ok(Some(state)),
            Some(Heard::Gone) => Err(Error::Asleep),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn padded(length: usize, start: &[u8]) -> Vec<u8> {
        let mut report = start.to_vec();
        report.resize(length, 0);
        report
    }

    fn known(percent: u8, is_charging: bool) -> Heard {
        Heard::Battery(Battery {
            percent,
            charging: Some(is_charging),
        })
    }

    #[test]
    fn the_new_pad_reports_its_own_battery() {
        assert_eq!(second(&padded(15, &[0x43, 1, 0x5f])), known(95, false));
        assert_eq!(second(&padded(64, &[0x43, 4, 0x64])), known(100, false));
        assert_eq!(second(&padded(15, &[0x43, 2, 0x30])), known(48, true));
        for bad in [&[0x43, 1, 0x65][..], &[0x43, 3, 0x50], &[0x43]] {
            assert_eq!(second(&padded(15, bad)), Heard::Other);
        }
        assert_eq!(second(&[0x43, 1, 0x5f]), Heard::Other);
        assert_eq!(second(&[0x79, 1]), Heard::Gone);
        assert_eq!(second(&[]), Heard::Other);
    }

    #[test]
    fn the_old_pad_reports_its_own_battery() {
        let status = |volts: u16, percent| {
            let mut report = padded(64, &[1, 0, 4, 11]);
            report[12..14].copy_from_slice(&volts.to_le_bytes());
            report[14] = percent;
            first(&report)
        };
        assert_eq!(status(2850, 74), known(74, false));
        assert_eq!(status(2850, 101), Heard::Other);
        assert_eq!(status(0, 0), Heard::Other);
        assert_eq!(first(&padded(64, &[1, 0, 3, 1, 1])), Heard::Gone);
        assert_eq!(first(&padded(64, &[1, 0, 3, 1, 2])), Heard::Other);
        assert_eq!(first(&[1, 0, 1]), Heard::Other);
    }

    #[test]
    fn sticks_and_triggers_of_both_pads() {
        let mut report = padded(54, &[0x42, 9, 0x21, 0x02, 0x06, 0x08]);
        report[6..8].copy_from_slice(&32767_i16.to_le_bytes());
        report[10..12].copy_from_slice(&(-32768_i16).to_le_bytes());
        report[16..18].copy_from_slice(&32767_i16.to_le_bytes());
        let Heard::State(state) = second(&report) else {
            panic!("to jest stan pada")
        };
        assert_eq!(state.triggers, [Some(1.), Some(0.)]);
        assert_eq!(state.sticks[0].unwrap().x, -1.);
        assert_eq!(state.sticks[1].unwrap().y, -1.);
        let expected = [
            Button::South,
            Button::RightStick,
            Button::RightShoulder,
            Button::PaddleLeft,
            Button::LowerLeft,
            Button::LeftTrigger,
        ];
        assert_eq!(state.buttons, expected.into_iter().collect());

        let mut report = padded(64, &[1, 0, 1, 0x3c]);
        (report[8], report[12]) = (0x80, 255);
        report[16..18].copy_from_slice(&32767_i16.to_le_bytes());
        let Heard::State(state) = first(&report) else {
            panic!("to jest stan pada")
        };
        assert_eq!(state.sticks[0].unwrap().x, 1.);
        assert_eq!(state.sticks[1], None);
        assert_eq!(state.triggers, [Some(0.), Some(1.)]);
        // Palec na lewym panelu to nie ruch gałki.
        report[10] = 0x08;
        let Heard::State(state) = first(&report) else {
            panic!("to jest stan pada")
        };
        assert_eq!(state.sticks[0], Some(Tilt::default()));
    }
}
