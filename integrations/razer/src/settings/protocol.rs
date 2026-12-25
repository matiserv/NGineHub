//! Polecenia ustawień potwierdzone dla konkretnych urządzeń USB.
//! Numer raportu HID jest dodawany dopiero w warstwie transportu.

pub(super) mod buttons;
pub(super) mod memory;
mod models;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Feature {
    Mouse { max_dpi: u16 },
    Stages { max_dpi: u16 },
    Button { layout: buttons::Layout, slot: u8 },
    Game { storage: u8 },
    Onboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Collection {
    NagaV3,
    Interface(i32),
    Mouse,
    Keyboard,
    Consumer,
    Desktop,
    BlackWidowV4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Polling {
    None,
    Standard { read: u8, write: u8 },
    Extended { save: u8, max: u16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Model {
    pub feature: Feature,
    pub polling: Polling,
    pub wait_ms: u64,
    transaction: u8,
    collection: Collection,
}

impl Model {
    pub fn accepts(self, interface: i32, page: u16, usage: u16) -> bool {
        let endpoint = (interface, page, usage);
        match self.collection {
            // Tam, gdzie sterownik podaje wyłącznie numer interfejsu,
            // warstwa USB wymaga dokładnie jednej kolekcji na tym MI.
            Collection::Interface(mi) => interface == mi,
            Collection::NagaV3 => (page, usage) == (1, 3),
            Collection::Mouse => endpoint == (0, 1, 2),
            Collection::Keyboard => endpoint == (2, 1, 2),
            Collection::Consumer => endpoint == (3, 0x0c, 1),
            Collection::Desktop => endpoint == (3, 1, 0),
            // Firmware starszy niż 1.5 zgłasza inną kolekcję na tym samym MI.
            Collection::BlackWidowV4 => matches!(endpoint, (3, 1, 0) | (3, 0x0c, 1)),
        }
    }

    fn valid(self, state: State) -> bool {
        match (self.feature, state) {
            (Feature::Mouse { max_dpi }, State::Mouse { dpi, hz }) => {
                dpi.into_iter().all(|v| (100..=max_dpi).contains(&v)) && self.polling.valid(hz)
            }
            (Feature::Stages { max_dpi }, State::Stages(stages)) => stages.valid(max_dpi),
            (Feature::Button { layout, slot }, State::Button(assignment)) => {
                assignment.valid(layout, slot)
            }
            (Feature::Game { .. }, State::Game(_)) => true,
            (Feature::Onboard, State::Onboard(snapshot)) => snapshot.valid(),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    Mouse { dpi: [u16; 2], hz: Option<u16> },
    Stages(memory::Stages),
    Button(buttons::Assignment),
    Game(bool),
    Onboard(memory::Snapshot),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Error {
    FirstProfile,
    Unavailable,
    Ambiguous,
    Invalid,
    Changed,
    Unconfirmed,
}

pub(super) type Report = [u8; 90];
pub(super) trait Transport {
    fn exchange(&mut self, request: &Report) -> Result<Report, Error>;
}

fn checksum(packet: &Report) -> u8 {
    packet[2..88].iter().fold(0, |sum, byte| sum ^ byte)
}

/// Każde polecenie zmieniające stan wymaga poprawnej odpowiedzi oraz
/// niezależnego odczytu. Nie ponawiamy zapisu po utracie odpowiedzi.
struct Session<'a, T> {
    model: Model,
    device: &'a mut T,
}

impl<T: Transport> Session<'_, T> {
    fn command(&mut self, class: u8, op: u8, data: &[u8]) -> Result<Report, Error> {
        self.command_with_size(class, op, data, data.len())
    }

    fn command_with_size(
        &mut self,
        class: u8,
        op: u8,
        data: &[u8],
        reply_size: usize,
    ) -> Result<Report, Error> {
        let mut request = [0; 90];
        request[1] = match (self.model.polling, class, op) {
            (Polling::Standard { read, .. }, 0, 0x85) => read,
            (Polling::Standard { write, .. }, 0, 0x05) => write,
            (Polling::Extended { save, .. }, 0, 0x40) if data[0] == 1 => save,
            (Polling::Extended { .. }, 0, 0xc0 | 0x40) => 0x1f,
            _ => self.model.transaction,
        };
        request[5..8].copy_from_slice(&[data.len() as u8, class, op]);
        request[8..8 + data.len()].copy_from_slice(data);
        request[88] = checksum(&request);
        let response = self.device.exchange(&request)?;
        // Status 2 oznacza sukces. Sprawdzamy też numer transakcji, brak
        // kolejnych pakietów, protokół, długość i oba identyfikatory komendy.
        // Potwierdzenie zapisu nie musi zawierać kopii argumentów. Samo
        // potwierdzenie nigdy nie zastępuje odczytu bieżącego ustawienia.
        let length_ok = response[5] == request[5]
            || usize::from(response[5]) == reply_size
            || (op & 0x80 == 0 && response[5] == 0);
        if response[0] != 2
            || response[1..5] != request[1..5]
            || !length_ok
            || response[6..8] != request[6..8]
            || response[88] != checksum(&response)
        {
            return Err(Error::Invalid);
        }
        Ok(response)
    }

    fn polling(&mut self) -> Result<Option<u16>, Error> {
        let hz = match self.model.polling {
            Polling::None => return Ok(None),
            Polling::Standard { .. } => match self.command(0, 0x85, &[0])?[8] {
                divisor @ (1 | 2 | 8) => 1000 / u16::from(divisor),
                _ => return Err(Error::Invalid),
            },
            Polling::Extended { .. } => match self.command_with_size(0, 0xc0, &[0], 2)?[9] {
                divisor @ (1 | 2 | 4 | 8 | 16 | 64) => 8000 / u16::from(divisor),
                _ => return Err(Error::Invalid),
            },
        };
        Ok(Some(hz))
    }

    fn set_polling(&mut self, hz: u16) -> Result<(), Error> {
        match self.model.polling {
            Polling::None => return Err(Error::Invalid),
            Polling::Standard { .. } => {
                self.command(0, 0x05, &[(1000 / hz) as u8])?;
            }
            Polling::Extended { .. } => {
                // Na tej rodzinie sterownik najpierw ustawia wartość roboczą.
                // Przed drugim poleceniem potwierdzamy ją niezależnym odczytem.
                let divisor = (8000 / hz) as u8;
                self.command(0, 0x40, &[0, divisor])?;
                if self.polling()? != Some(hz) {
                    return Err(Error::Unconfirmed);
                }
                self.command(0, 0x40, &[1, divisor])?;
            }
        }
        Ok(())
    }

    fn read(&mut self) -> Result<State, Error> {
        let state = match self.model.feature {
            Feature::Mouse { .. } => {
                let info = self.command(0x04, 0x85, &[0; 7])?;
                let x = u16::from_be_bytes([info[9], info[10]]);
                let y = u16::from_be_bytes([info[11], info[12]]);
                let hz = self.polling()?;
                State::Mouse { dpi: [x, y], hz }
            }
            Feature::Stages { max_dpi } => {
                State::Stages(self.read_stages(1, max_dpi)?.ok_or(Error::Invalid)?)
            }
            Feature::Button { layout, slot } => State::Button(self.read_button(layout, slot)?),
            Feature::Game { storage } => {
                let info = self.command(0x03, 0x80, &[storage, 0x08, 0])?;
                if info[9] != 0x08 || info[10] > 1 {
                    return Err(Error::Invalid);
                }
                State::Game(info[10] == 1)
            }
            Feature::Onboard => State::Onboard(self.read_memory()?),
        };
        self.model
            .valid(state)
            .then_some(state)
            .ok_or(Error::Invalid)
    }

    fn apply(&mut self, before: State, desired: State) -> Result<State, Error> {
        match (before, desired) {
            (State::Button(_), State::Button(new)) => self.write_button(new)?,
            (State::Stages(_), State::Stages(stages)) => {
                self.command(4, 6, &stages.bytes(1))?;
            }
            (State::Onboard(old), State::Onboard(new)) => {
                return self.write_memory(old, new).map(State::Onboard);
            }
            (
                State::Mouse {
                    dpi: old,
                    hz: old_hz,
                },
                State::Mouse { dpi, hz },
            ) => {
                if old != dpi {
                    let [xh, xl] = dpi[0].to_be_bytes();
                    let [yh, yl] = dpi[1].to_be_bytes();
                    self.command(0x04, 0x05, &[1, xh, xl, yh, yl, 0, 0])?;
                    if self.read()? != (State::Mouse { dpi, hz: old_hz }) {
                        return Err(Error::Unconfirmed);
                    }
                }
                if old_hz == hz {
                    return Ok(desired);
                }
                self.set_polling(hz.ok_or(Error::Invalid)?)?;
            }
            (State::Game(_), State::Game(enabled)) => {
                let Feature::Game { storage } = self.model.feature else {
                    return Err(Error::Invalid);
                };
                self.command(0x03, 0x00, &[storage, 0x08, u8::from(enabled)])?;
            }
            _ => return Err(Error::Invalid),
        }
        if self.read()? != desired {
            return Err(Error::Unconfirmed);
        }
        Ok(desired)
    }
}

pub(super) fn run(
    device: &mut impl Transport,
    model: Model,
    change: Option<(State, State)>,
) -> Result<State, Error> {
    let mut session = Session { model, device };
    let Some((before, desired)) = change else {
        return session.read();
    };
    if !model.valid(before) || !model.valid(desired) {
        return Err(Error::Invalid);
    }
    if let (Feature::Button { layout, .. }, State::Button(old), State::Button(new)) =
        (model.feature, before, desired)
        && (!old.compatible(new) || !old.editable(layout) || !new.editable(layout))
    {
        return Err(Error::Invalid);
    }
    if let (State::Onboard(old), State::Onboard(new)) = (before, desired)
        && old != new
    {
        old.check_edit(new)?;
    }
    if let (State::Stages(old), State::Stages(new)) = (before, desired)
        && !old.same_layout(new)
    {
        return Err(Error::Invalid);
    }
    // Pokrętło, przycisk DPI albo inna aplikacja mogły zmienić ustawienia.
    if session.read()? != before {
        return Err(Error::Changed);
    }
    if before == desired {
        return Ok(before);
    }
    session
        .apply(before, desired)
        .map_err(|_| Error::Unconfirmed)
}

#[cfg(test)]
mod tests;
