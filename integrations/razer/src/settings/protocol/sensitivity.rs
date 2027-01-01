//! Czułość, poziomy DPI i częstotliwość odpytywania.

use ngine_core::device::Error;

use super::{Fault, Opcode, Reply, Session, confirm};
use super::{Model, Transport, optional, profiles::Bank};

const READ_DPI: Opcode = (4, 0x85);
const WRITE_DPI: Opcode = (4, 0x05);
const READ_STAGES: Opcode = (4, 0x86);
const WRITE_STAGES: Opcode = (4, 0x06);
const MAX_STAGES: usize = 5;
pub const MIN_DPI: u16 = 100;

/// Czułość w osi poziomej i pionowej.
pub type Dpi = [u16; 2];

/// Bieżąca czułość, niezależna od tabeli poziomów.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurrentDpi {
    pub transaction: u8,
    /// Starsze myszy podają wartość tylko z pamięci 1.
    pub read_bank: u8,
}

impl CurrentDpi {
    pub fn read(self, session: &mut Session) -> Reply<Dpi> {
        let query = [self.read_bank, 0, 0, 0, 0, 0, 0];
        let reply = session.get(self.transaction, READ_DPI, &query, 7)?;
        Ok(axes(&reply[1..5]))
    }

    pub fn write(self, dpi: Dpi, session: &mut Session) -> Reply<()> {
        let [[xh, xl], [yh, yl]] = dpi.map(u16::to_be_bytes);
        session.set(self.transaction, WRITE_DPI, &[1, xh, xl, yh, yl, 0, 0])?;
        confirm(&dpi, || self.read(session))
    }
}

fn axes(bytes: &[u8]) -> Dpi {
    [
        u16::from_be_bytes([bytes[0], bytes[1]]),
        u16::from_be_bytes([bytes[2], bytes[3]]),
    ]
}

/// NOSTORE scalar DPI uses a different address from a settings-panel write.
/// Only USB variants with documented live write and readback are listed.
/// See docs/dpi-shift.md for the model-specific protocol evidence.
pub struct Shift {
    model: Model,
    profile: u8,
    levels: Stages,
    original: Dpi,
    requested: Dpi,
}

impl Shift {
    const TX: u8 = 0x1f;
    const LIVE: u8 = 0;

    pub fn range(model: Model) -> Option<std::ops::RangeInclusive<u16>> {
        matches!(model.pid, 0x0060 | 0x0064 | 0x00cb | 0x00ea).then_some(MIN_DPI..=model.max_dpi)
    }

    fn profile(model: Model, session: &mut Session) -> Reply<u8> {
        match model.pid {
            // This receiver also exposes an active profile number.
            0x00ea => Bank::ActiveProfile.number(session),
            _ => model.bank.number(session),
        }
    }

    fn levels(model: Model, session: &mut Session) -> Reply<Stages> {
        Stages::read(
            StageTable::Fixed(Self::TX),
            Self::LIVE,
            model.max_dpi,
            session,
        )
    }

    fn current(session: &mut Session) -> Reply<Dpi> {
        let data = session.get(Self::TX, READ_DPI, &[0; 7], 7)?;
        if data[0] != Self::LIVE || data[5..7] != [0, 0] {
            return Err(Fault::Broken(Error::UnexpectedReply));
        }
        Ok(axes(&data[1..5]))
    }

    fn send(dpi: Dpi, session: &mut Session) -> Result<(), Error> {
        let [[xh, xl], [yh, yl]] = dpi.map(u16::to_be_bytes);
        let sent = session.set(Self::TX, WRITE_DPI, &[Self::LIVE, xh, xl, yh, yl, 0, 0]);
        if let Err(Fault::Refused) = sent {
            return Err(Error::Unavailable);
        }
        // A missing SET response does not imply the sensor was unchanged.
        optional(confirm(&dpi, || Self::current(session)))?.ok_or(Error::NotConfirmed)
    }

    pub fn press(
        device: &mut dyn Transport,
        model: Model,
        dpi: u16,
        held: impl Fn() -> bool,
    ) -> Result<Option<Self>, Error> {
        let range = Self::range(model).ok_or(Error::Unavailable)?;
        if !range.contains(&dpi) || !held() {
            return Ok(None);
        }
        let session = &mut Session { device };
        let profile = optional(Self::profile(model, session))?.ok_or(Error::Unavailable)?;
        let levels = optional(Self::levels(model, session))?.ok_or(Error::Unavailable)?;
        let original = optional(Self::current(session))?.ok_or(Error::Unavailable)?;
        let requested = [((dpi + 25) / 50) * 50; 2];
        if original == requested || !original.iter().all(|d| range.contains(d)) || !held() {
            return Ok(None);
        }
        Self::send(requested, session)?;
        Ok(Some(Self {
            model,
            profile,
            levels,
            original,
            requested,
        }))
    }

    pub fn release(self, device: &mut dyn Transport) -> Result<(), Error> {
        let session = &mut Session { device };
        if optional(Self::profile(self.model, session))? == Some(self.profile)
            && optional(Self::levels(self.model, session))? == Some(self.levels)
            && optional(Self::current(session))? == Some(self.requested)
        {
            Self::send(self.original, session)?;
        }
        Ok(())
    }
}

/// Transakcja i format tabeli poziomów. Transakcja może się różnić od
/// bieżącej czułości.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageTable {
    /// Zawsze pięć miejsc i numery poziomów podane przez mysz.
    Fixed(u8),
    /// Zapis kończy się na ostatnim używanym poziomie i liczy je od zera.
    Listed(u8),
}

impl StageTable {
    fn read(self, bank: u8, session: &mut Session) -> Reply<[u8; 80]> {
        let mut query = [0; 80];
        query[0] = bank;
        match self {
            Self::Fixed(transaction) => session.get(transaction, READ_STAGES, &query[..38], 38),
            Self::Listed(transaction) => {
                // Mysz podaje całą tabelę albo same używane wiersze.
                let used = |reply: &[u8; 80]| TABLE_HEADER + usize::from(reply[2]) * ROW;
                let fits = |size: usize, reply: &[u8; 80]| size == 38 || size == used(reply);
                let (_, reply) = session.get_fitting(transaction, READ_STAGES, &query, fits)?;
                Ok(reply)
            }
        }
    }
}

fn counts_from_zero(rows: &[Stage]) -> bool {
    (0..).zip(rows).all(|(number, row)| row.token == number)
}

const TABLE_HEADER: usize = 3;
const ROW: usize = 7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stage {
    /// Numer nadany przez mysz. Nie musi zaczynać się od 1.
    token: u8,
    dpi: Dpi,
}

/// Cała tabela poziomów. Zapisujemy ją tylko w układzie podanym przez mysz.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stages {
    active: usize,
    rows: Vec<Stage>,
}

impl Stages {
    pub fn read(table: StageTable, bank: u8, max_dpi: u16, session: &mut Session) -> Reply<Self> {
        let reply = table.read(bank, session)?;
        if reply[0] != bank {
            return Err(Fault::Broken(Error::UnexpectedReply));
        }
        let mut stages = Self::decode(&reply[1..38], max_dpi).ok_or(Fault::Refused)?;
        if let StageTable::Listed(_) = table {
            stages.number_rows_from(1);
        }
        Ok(stages)
    }

    fn number_rows_from(&mut self, first: u8) {
        for (number, row) in (first..).zip(&mut self.rows) {
            row.token = number;
        }
    }

    pub fn write(
        &self,
        table: StageTable,
        bank: u8,
        max_dpi: u16,
        session: &mut Session,
    ) -> Reply<()> {
        match table {
            StageTable::Fixed(transaction) => {
                session.set(transaction, WRITE_STAGES, &self.encode(bank))?;
            }
            StageTable::Listed(transaction) => {
                let mut stages = self.clone();
                stages.number_rows_from(0);
                let used = TABLE_HEADER + stages.count() * ROW;
                session.set(transaction, WRITE_STAGES, &stages.encode(bank)[..used])?;
            }
        }
        confirm(self, || Self::read(table, bank, max_dpi, session))
    }

    /// Tabela z danymi o nieznanym znaczeniu nie trafia do edytora.
    fn decode(data: &[u8], max_dpi: u16) -> Option<Self> {
        let count = usize::from(data[1]);
        let mut rows: Vec<_> = data[2..].as_chunks::<7>().0.iter().collect();
        if !(1..=MAX_STAGES).contains(&count) || rows.iter().any(|row| row[5..] != [0, 0]) {
            return None;
        }
        let unused = rows.split_off(count);
        if unused.iter().any(|row| row.iter().any(|byte| *byte != 0)) {
            return None;
        }
        let rows: Vec<_> = rows
            .iter()
            .map(|row| Stage {
                token: row[0],
                dpi: axes(&row[1..5]),
            })
            .collect();
        let active = match data[0] {
            // Przy wierszach liczonych od zera aktywny poziom liczy się od 1.
            number @ 1.. if counts_from_zero(&rows) => usize::from(number) - 1,
            token => rows.iter().position(|row| row.token == token)?,
        };
        let stages = Self { active, rows };
        stages.is_consistent(max_dpi).then_some(stages)
    }

    fn is_consistent(&self, max_dpi: u16) -> bool {
        let unique = self
            .rows
            .iter()
            .enumerate()
            .all(|(i, row)| self.rows[..i].iter().all(|other| other.token != row.token));
        let in_range = self
            .rows
            .iter()
            .flat_map(|row| row.dpi)
            .all(|dpi| (MIN_DPI..=max_dpi).contains(&dpi));
        unique && in_range && self.active < self.count()
    }

    fn encode(&self, bank: u8) -> [u8; 38] {
        let mut data = [0; 38];
        let active = match counts_from_zero(&self.rows) {
            true => self.active as u8 + 1,
            false => self.rows[self.active].token,
        };
        data[..3].copy_from_slice(&[bank, active, self.rows.len() as u8]);
        for (bytes, row) in data[3..].as_chunks_mut::<7>().0.iter_mut().zip(&self.rows) {
            bytes[0] = row.token;
            bytes[1..3].copy_from_slice(&row.dpi[0].to_be_bytes());
            bytes[3..5].copy_from_slice(&row.dpi[1].to_be_bytes());
        }
        data
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn uses_all_rows(&self) -> bool {
        self.rows.len() == MAX_STAGES
    }

    pub fn active(&self) -> usize {
        self.active
    }

    pub fn activate(&mut self, index: usize) {
        self.active = index;
    }

    pub fn dpi(&self, index: usize) -> Dpi {
        self.rows[index].dpi
    }

    pub fn set_dpi(&mut self, index: usize, dpi: Dpi) {
        self.rows[index].dpi = dpi;
    }
}

/// Trzy formaty odpytywania. Numery transakcji zależą od modelu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Polling {
    /// Nie ma bajtu pamięci, więc trwałość zapisu nie jest znana.
    Standard {
        read: u8,
        write: u8,
    },
    Extended {
        transaction: u8,
        /// Transakcja trwałego zapisu. `None`, gdy źródła jej nie podają.
        save: Option<u8>,
        /// Długość pytania różni się między modelami.
        query: &'static [u8],
        rates: &'static [u16],
    },
    /// Odbiornik Basilisk V4 HyperSpeed.
    Receiver,
    Turret(u8),
}

pub const UP_TO_1000: &[u16] = &[125, 500, 1000];
pub const WITH_250: &[u16] = &[125, 250, 500, 1000];
pub const UP_TO_8000: &[u16] = &[125, 500, 1000, 2000, 4000, 8000];
pub const ALL_RATES: &[u16] = &[125, 250, 500, 1000, 2000, 4000, 8000];

impl Polling {
    pub fn for_slot(self, bank: u8) -> Self {
        match self {
            Self::Turret(_) => Self::Turret(bank),
            _ => self,
        }
    }
    const READ_STANDARD: Opcode = (0, 0x85);
    const WRITE_STANDARD: Opcode = (0, 0x05);
    const READ_EXTENDED: Opcode = (0, 0xc0);
    const WRITE_EXTENDED: Opcode = (0, 0x40);
    const READ_RECEIVER: Opcode = (0, 0x8e);
    const WRITE_RECEIVER: Opcode = (0, 0x0e);
    const RECEIVER_TRANSACTION: u8 = 0x1f;

    pub fn rates(self) -> &'static [u16] {
        match self {
            Self::Standard { .. } | Self::Receiver | Self::Turret(_) => UP_TO_1000,
            Self::Extended { rates, .. } => rates,
        }
    }

    /// Czy źródła opisują zapis, który przetrwa odłączenie.
    pub fn is_stored(self) -> bool {
        matches!(self, Self::Extended { save: Some(_), .. } | Self::Turret(_))
    }

    pub fn read(self, session: &mut Session) -> Reply<u16> {
        // Bajt odpowiedzi to dzielnik najwyższej częstotliwości formatu.
        let (highest, divisor) = match self {
            Self::Turret(slot) => {
                let reply = session.get(0, Self::READ_RECEIVER, &[slot, 0], 2)?;
                if reply[0] != slot {
                    return Err(Fault::Refused);
                }
                (1000, reply[1])
            }
            Self::Standard { read, .. } => {
                (1000, session.get(read, Self::READ_STANDARD, &[0], 1)?[0])
            }
            Self::Extended {
                transaction, query, ..
            } => (
                8000,
                session.get(transaction, Self::READ_EXTENDED, query, 2)?[1],
            ),
            Self::Receiver => {
                let transaction = Self::RECEIVER_TRANSACTION;
                let reply = session.get(transaction, Self::READ_RECEIVER, &[1, 0], 2)?;
                (1000, reply[1])
            }
        };
        let divisor = u16::from(divisor);
        match divisor.is_power_of_two() && highest / divisor >= 125 {
            true => Ok(highest / divisor),
            false => Err(Fault::Refused),
        }
    }

    pub fn write(self, hertz: u16, session: &mut Session) -> Reply<()> {
        if !self.rates().contains(&hertz) {
            return Err(Fault::Refused);
        }
        match self {
            Self::Turret(slot) => {
                session.set(0, Self::WRITE_RECEIVER, &[slot, (1000 / hertz) as u8])?;
            }
            Self::Standard { write, .. } => {
                let divisor = (1000 / hertz) as u8;
                session.set(write, Self::WRITE_STANDARD, &[divisor])?;
            }
            Self::Extended {
                transaction, save, ..
            } => {
                let divisor = (8000 / hertz) as u8;
                session.set(transaction, Self::WRITE_EXTENDED, &[0, divisor])?;
                if let Some(save) = save {
                    // Do pamięci trafia tylko wartość, którą mysz już przyjęła.
                    confirm(&hertz, || self.read(session))?;
                    session.set(save, Self::WRITE_EXTENDED, &[1, divisor])?;
                }
            }
            Self::Receiver => {
                let divisor = (1000 / hertz) as u8;
                let transaction = Self::RECEIVER_TRANSACTION;
                session.set(transaction, Self::WRITE_RECEIVER, &[1, divisor])?;
            }
        }
        confirm(&hertz, || self.read(session))
    }
}
