//! Polecenia Wooting. Starsze klawiatury mają raporty bez numeru, a nowsze
//! numerowane. Znaczenie poleceń jest to samo. Opis: docs/review-wooting.md.

use std::time::{Duration, Instant};

use ngine_core::{config::Rgb, device::Error};

use crate::models::{COLUMNS, ROWS};

mod v1;

/// Rozmowa z klawiaturą. Testy podstawiają klawiaturę w pamięci.
pub trait Port {
    fn wire(&self) -> Wire;
    fn max_output(&self) -> usize {
        257
    }
    /// Polecenie razem z numerem raportu.
    fn command(&mut self, report: &[u8; 8]) -> Result<(), Error>;
    /// Kolory razem z numerem raportu.
    fn colours(&mut self, report: &[u8]) -> Result<(), Error>;
    /// `None` oznacza, że w podanym czasie nic nie przyszło.
    fn receive(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error>;
    fn pause(&mut self, time: Duration);
}

/// Kształt raportów. Wynika ze strony HID i długości podanej przez Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    Legacy {
        full: bool,
    },
    Plain {
        /// Te modele biorą kolory w czterech raportach po 64 bajty.
        small: bool,
    },
    Numbered,
}

/// Zwykłe zapytania Feature i polecenia do pamięci roboczej.
/// Zapis AKC jest dostępny wyłącznie w osobnej ścieżce Apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Version = 1,
    V1Active = 5,
    V1LoadColours = 7,
    V1Digital = 12,
    ProfileCount = 9,
    ActiveProfile = 11,
    ActivateProfile = 23,
    RefreshColours = 29,
    ResetColours = 32,
    Begin = 33,
    ReloadProfile = 38,
    Keyboard = 0x27,
    Actuation = 0x31,
    Global = 0x33,
    Advanced = 0x34,
    ProfileName = 55,
    Trigger = 0x3d,
}

const MARK: u8 = 0xda;
const RAW_COLOURS: u8 = 11;
/// Tyle czeka na odpowiedź biblioteka producenta.
const PATIENCE: Duration = Duration::from_secs(1);
/// Klawiatura wczytuje profil z pamięci, zanim odpowie na następne polecenie.
const SETTLING: Duration = Duration::from_millis(100);

impl Wire {
    fn magic(self) -> u8 {
        match self {
            Self::Legacy { .. } | Self::Plain { .. } => 0xd0,
            Self::Numbered => 0xd1,
        }
    }

    /// Dane odpowiedzi, o ile to odpowiedź na to polecenie.
    fn payload(self, report: &[u8], command: u8) -> Option<Result<&[u8], Error>> {
        const REFUSED: u8 = 0x66;
        let start = match self {
            Self::Legacy { .. } | Self::Plain { .. } => report,
            Self::Numbered => report.get(1..)?,
        };
        let (head, rest) = start.split_first_chunk::<4>()?;
        if head[..3] != [self.magic(), MARK, command] {
            return None;
        }
        if head[3] == REFUSED {
            return Some(Err(Error::UnexpectedReply));
        }
        if self == Wire::Numbered && head[3] != 0x88 {
            return Some(Err(Error::UnexpectedReply));
        }
        let (length, data) = match (self, rest) {
            (Self::Legacy { .. }, _) if report.len() == 128 => {
                if head[3] != 0x88 || v1::crc(&report[..126]).to_le_bytes() != report[126..] {
                    return Some(Err(Error::UnexpectedReply));
                }
                return Some(Ok(&report[4..126]));
            }
            (Self::Plain { .. }, [length, data @ ..]) => (u16::from(*length), data),
            (Self::Numbered, [low, high, data @ ..]) => (u16::from_le_bytes([*low, *high]), data),
            _ => return None,
        };
        // Never patch a truncated settings message.
        if self == Wire::Numbered && data.len() < usize::from(length) {
            return Some(Err(Error::UnexpectedReply));
        }
        if self == Wire::Numbered && command == Command::ActiveProfile as u8 {
            // Profile index is followed by its namespace on newer firmware.
            // Linked and onboard profiles can share the same index.
            if !(1..=2).contains(&length) || (length == 2 && data[1] != 0) {
                return Some(Err(Error::ChangedMeanwhile));
            }
            return Some(Ok(&data[..1]));
        }
        Some(Ok(&data[..data.len().min(length.into())]))
    }
}

/// Wysyła polecenie i czeka na jego odpowiedź. Klawiatura wtrąca czasem własne
/// powiadomienia, na przykład o zmianie profilu.
pub fn ask(port: &mut dyn Port, command: Command, slot: u8) -> Result<Vec<u8>, Error> {
    let allowed = match port.wire() {
        Wire::Legacy { .. } => match command {
            Command::V1Active | Command::V1Digital | Command::Begin | Command::ResetColours => {
                slot == 0
            }
            Command::V1LoadColours | Command::ActivateProfile => slot < 4,
            _ => false,
        },
        wire if matches!(
            command,
            Command::Version
                | Command::Global
                | Command::Keyboard
                | Command::Actuation
                | Command::Trigger
                | Command::Advanced
        ) =>
        {
            wire == Wire::Numbered && slot < 8
        }
        _ => !matches!(
            command,
            Command::V1Active | Command::V1Digital | Command::V1LoadColours
        ),
    };
    if !allowed {
        return Err(Error::Unavailable);
    }
    exchange(port, command as u8, slot, 0)
}

pub(super) fn advanced_part(port: &mut dyn Port, slot: u8, start: u8) -> Result<Vec<u8>, Error> {
    if port.wire() != Wire::Numbered || slot >= 4 || start >= 40 {
        return Err(Error::Unavailable);
    }
    exchange(port, Command::Advanced as u8, slot, start)
}

/// Only after staging the complete advanced-key table on the active bank.
pub(super) fn save_advanced(port: &mut dyn Port, slot: u8) -> Result<(), Error> {
    if port.wire() != Wire::Numbered || slot >= 4 || active(port)? != slot {
        return Err(Error::ChangedMeanwhile);
    }
    exchange(port, 0x35, slot, 0).map(|_| ())
}

fn exchange(port: &mut dyn Port, command: u8, slot: u8, start_item: u8) -> Result<Vec<u8>, Error> {
    // Zaległe raporty należą do wcześniejszych poleceń.
    const MOST_WAITING: usize = 64;
    for _ in 0..MOST_WAITING {
        if port.receive(Duration::ZERO)?.is_none() {
            break;
        }
    }
    let wire = port.wire();
    let number = u8::from(wire == Wire::Numbered);
    port.command(&[number, wire.magic(), MARK, command, slot, 0, start_item, 0])?;
    let start = Instant::now();
    while let Some(left) = PATIENCE.checked_sub(start.elapsed()) {
        let Some(report) = port.receive(left)? else {
            break;
        };
        if let Some(data) = wire.payload(&report, command) {
            return data.map(<[u8]>::to_vec);
        }
    }
    Err(Error::Unavailable)
}

/// Cała siatka w jednej klatce. Tylko pamięć robocza, bez odpowiedzi.
pub fn send_colours(port: &mut dyn Port, grid: &[Rgb; ROWS * COLUMNS]) -> Result<(), Error> {
    const SMALL: usize = 64;
    const ROOM: usize = 256;
    /// Raport z tym numerem jest najkrótszym, w którym mieszczą się kolory.
    const NUMBERED: u8 = 5;
    let wire = port.wire();
    let (number, size) = match wire {
        Wire::Legacy { full } => return v1::send(port, grid, full),
        Wire::Plain { small: true } => (0, SMALL),
        Wire::Plain { small: false } => (0, ROOM),
        Wire::Numbered => (NUMBERED, ROOM),
    };
    let mut data = vec![wire.magic(), MARK, RAW_COLOURS];
    data.extend(grid.iter().flat_map(|colour| packed(*colour).to_le_bytes()));
    data.resize(ROOM, 0);
    data.chunks(size)
        .try_for_each(|part| port.colours(&[&[number], part].concat()))
}

/// Pięć bitów czerwieni, sześć zieleni i pięć niebieskiego.
fn packed(Rgb(red, green, blue): Rgb) -> u16 {
    let [red, green, blue] = [red, green, blue].map(u16::from);
    (red >> 3) << 11 | (green >> 2) << 5 | blue >> 3
}

/// Numer aktywnego profilu i ich liczba. Profile liczymy tu od zera.
pub fn profiles(port: &mut dyn Port) -> Result<Option<(u8, u8)>, Error> {
    const MOST: u8 = 8;
    let count = match port.wire() {
        Wire::Legacy { .. } => 4,
        Wire::Plain { .. } => match ask(port, Command::ProfileCount, 0) {
            Ok(data) => data.first().copied().unwrap_or_default(),
            Err(Error::UnexpectedReply) => return Ok(None),
            Err(error) => return Err(error),
        },
        // Nowsze modele odmawiają podania liczby. Puste miejsce nie ma nazwy.
        Wire::Numbered => {
            let mut count = 0;
            while count < MOST {
                match ask(port, Command::ProfileName, count) {
                    Ok(name) if !name.is_empty() => count += 1,
                    Ok(_) | Err(Error::UnexpectedReply) => break,
                    Err(error) => return Err(error),
                }
            }
            count
        }
    };
    let active = active(port)?;
    Ok(((1..=MOST).contains(&count) && active < count).then_some((active, count)))
}

pub fn active(port: &mut dyn Port) -> Result<u8, Error> {
    let command = if matches!(port.wire(), Wire::Legacy { .. }) {
        Command::V1Active
    } else {
        Command::ActiveProfile
    };
    let data = ask(port, command, 0)?;
    data.first().copied().ok_or(Error::UnexpectedReply)
}

/// Zmienia profil tylko do odłączenia zasilania. `is_live`: światłami steruje
/// teraz program, więc nie wracamy do kolorów klawiatury.
pub fn activate(port: &mut dyn Port, profile: u8, is_live: bool) -> Result<(), Error> {
    if matches!(port.wire(), Wire::Legacy { .. }) {
        if profile >= 4 {
            return Err(Error::EmptyProfile);
        }
        if is_live {
            ask(port, Command::ResetColours, 0)?;
        }
        let changed = ask(port, Command::ActivateProfile, profile)
            .and_then(|_| ask(port, Command::V1LoadColours, profile));
        if is_live {
            ask(port, Command::Begin, 0)?;
        }
        changed?;
        port.pause(SETTLING);
        return if active(port)? == profile {
            Ok(())
        } else {
            Err(Error::NotConfirmed)
        };
    }
    ask(port, Command::Begin, 0)?;
    ask(port, Command::ActivateProfile, profile)?;
    port.pause(SETTLING);
    ask(port, Command::ReloadProfile, profile)?;
    port.pause(SETTLING);
    if !is_live {
        ask(port, Command::ResetColours, 0)?;
        ask(port, Command::RefreshColours, profile)?;
    }
    match active(port)? == profile {
        true => Ok(()),
        false => Err(Error::NotConfirmed),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    /// Klawiatura z czterema profilami. Uchwyty dzielą jej stan.
    #[derive(Clone)]
    pub struct Fake(pub Rc<RefCell<State>>);

    pub struct State {
        pub wire: Wire,
        pub active: u8,
        pub commands: Vec<[u8; 8]>,
        pub colours: Vec<Vec<u8>>,
        pub is_silent: bool,
        waiting: VecDeque<Vec<u8>>,
    }

    pub fn fake(wire: Wire) -> Fake {
        Fake(Rc::new(RefCell::new(State {
            wire,
            active: 1,
            commands: Vec::new(),
            colours: Vec::new(),
            is_silent: false,
            waiting: VecDeque::new(),
        })))
    }

    impl Fake {
        /// Same numery wysłanych poleceń.
        pub fn sent(&self) -> Vec<u8> {
            let mut state = self.0.borrow_mut();
            state.commands.drain(..).map(|report| report[3]).collect()
        }
    }

    impl Port for Fake {
        fn wire(&self) -> Wire {
            self.0.borrow().wire
        }

        fn command(&mut self, report: &[u8; 8]) -> Result<(), Error> {
            let mut state = self.0.borrow_mut();
            state.commands.push(*report);
            if state.is_silent {
                return Ok(());
            }
            let (command, slot) = (report[3], report[4]);
            let is_numbered = state.wire == Wire::Numbered;
            let mut status = 0x88;
            let data: Vec<u8> = match command {
                9 if is_numbered => {
                    status = 0x66;
                    vec![0; 4]
                }
                9 => vec![4],
                5 | 11 => vec![state.active, 0],
                12 => vec![55],
                23 => {
                    state.active = slot;
                    vec![]
                }
                55 if slot < 4 => vec![0x0a, 1, b'A' + slot],
                _ => vec![],
            };
            let length = data.len() as u8;
            let mut reply = match is_numbered {
                true => vec![1, 0xd1, 0xda, command, status, length, 0],
                false => vec![0xd0, 0xda, command, status, length],
            };
            if matches!(state.wire, Wire::Legacy { .. }) {
                reply.truncate(4);
            }
            reply.extend(data);
            // Resztę bufora dopełniają zera, a przed odpowiedzią bywa wtręt.
            reply.resize(
                if matches!(state.wire, Wire::Legacy { .. }) {
                    128
                } else {
                    33
                },
                0,
            );
            if matches!(state.wire, Wire::Legacy { .. }) {
                let sum = v1::crc(&reply[..126]);
                reply[126..].copy_from_slice(&sum.to_le_bytes());
            }
            let mut notice = reply.clone();
            notice[if is_numbered { 3 } else { 2 }] = 99;
            state.waiting.extend([notice, reply]);
            Ok(())
        }

        fn colours(&mut self, report: &[u8]) -> Result<(), Error> {
            self.0.borrow_mut().colours.push(report.to_vec());
            Ok(())
        }

        fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.0.borrow_mut().waiting.pop_front())
        }

        fn pause(&mut self, _: Duration) {}
    }

    const SMALL: Wire = Wire::Plain { small: true };
    const LARGE: Wire = Wire::Plain { small: false };

    /// Wszystkie polecenia ze spisu, które zapisują pamięć, resetują klawiaturę,
    /// wyłączają klawisze albo zmieniają tryb skanowania.
    #[test]
    fn ordinary_feature_queries_cannot_save_reset_or_update() {
        use Command::*;
        let allowed = [
            Version,
            Keyboard,
            Actuation,
            Trigger,
            Global,
            Advanced,
            V1Active,
            V1Digital,
            V1LoadColours,
            ProfileCount,
            ActiveProfile,
            ActivateProfile,
            RefreshColours,
            ResetColours,
            Begin,
            ReloadProfile,
            ProfileName,
        ];
        for forbidden in [2, 8, 21, 22, 25, 42, 43, 44, 45, 46, 47, 53] {
            assert!(allowed.iter().all(|command| *command as u8 != forbidden));
        }
    }

    #[test]
    fn both_wires_report_the_same_profiles() {
        for wire in [SMALL, LARGE, Wire::Numbered] {
            let mut keyboard = fake(wire);
            assert_eq!(profiles(&mut keyboard), Ok(Some((1, 4))));
        }
    }

    #[test]
    fn a_new_profile_brings_its_own_lights_unless_the_program_is_painting() {
        let mut keyboard = fake(Wire::Numbered);
        activate(&mut keyboard, 3, false).unwrap();
        let first = keyboard.0.borrow().commands[1];
        assert_eq!(first, [1, 0xd1, 0xda, 23, 3, 0, 0, 0]);
        assert_eq!(keyboard.sent(), [33, 23, 38, 32, 29, 11]);
        activate(&mut keyboard, 0, true).unwrap();
        assert_eq!(keyboard.sent(), [33, 23, 38, 11]);
        assert_eq!(keyboard.0.borrow().active, 0);
    }

    #[test]
    fn a_silent_keyboard_ends_with_an_error() {
        let mut keyboard = fake(LARGE);
        keyboard.0.borrow_mut().is_silent = true;
        assert_eq!(profiles(&mut keyboard), Err(Error::Unavailable));
    }

    #[test]
    fn damaged_replies_are_not_read_past_their_end() {
        let command = Command::ActiveProfile as u8;
        for report in [&[][..], &[0xd0], &[0xd0, 0xda, 11], &[1, 0xd1, 0xda, 11]] {
            assert!(LARGE.payload(report, command).is_none());
            assert!(Wire::Numbered.payload(report, command).is_none());
        }
        // Długość większa niż raport oddaje tylko to, co przyszło.
        let long = [0xd0, 0xda, 11, 0x88, 200, 3];
        assert_eq!(LARGE.payload(&long, command), Some(Ok(&long[5..])));
    }

    #[test]
    fn frames_have_the_length_the_model_expects() {
        let mut grid = [Rgb::default(); ROWS * COLUMNS];
        grid[0] = Rgb(255, 0, 0);
        grid[1] = Rgb(0, 255, 255);
        let mut sizes = Vec::new();
        for wire in [SMALL, LARGE, Wire::Numbered] {
            let mut keyboard = fake(wire);
            send_colours(&mut keyboard, &grid).unwrap();
            let sent = keyboard.0.borrow().colours.clone();
            let magic = wire.magic();
            assert_eq!(sent[0][1..8], [magic, 0xda, 11, 0, 0xf8, 0xff, 0x07]);
            sizes.push((sent.len(), sent[0].len(), sent[0][0]));
        }
        assert_eq!(sizes, [(4, 65, 0), (1, 257, 0), (1, 257, 5)]);
    }
}
