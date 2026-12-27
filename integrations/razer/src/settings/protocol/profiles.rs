//! Profile w pamięci urządzenia. Numer 0 to widok bieżących ustawień i nigdy
//! nie jest celem zapisu.

use ngine_core::device::Error;

use super::{Fault, Opcode, Reply, Session};

const TRANSACTION: u8 = 0x1f;
const COUNT: Opcode = (5, 0x80);
const ASSIGNED: Opcode = (5, 0x81);
const ACTIVE: Opcode = (5, 0x84);
const SELECT: Opcode = (5, 0x04);
/// Tyle miejsc na profile zgłaszają obsługiwane myszy.
const CAPACITY: u8 = 5;

/// Skąd wziąć numer pamięci, do której trafiają ustawienia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bank {
    First,
    /// Odczytujemy wybrany profil bez przełączania lub tworzenia profili.
    Selected(u8),
    /// Mysz z profilami. Panel pozwala też przełączyć profil.
    ActiveProfile,
    /// Klawiatura pokazuje zmianę tylko w aktywnym profilu.
    ActiveKeyboardProfile,
}

impl Bank {
    pub fn number(self, session: &mut Session) -> Reply<u8> {
        match self {
            Self::First => Ok(1),
            Self::Selected(tx) => match session.get(tx, ACTIVE, &[0], 1)?[0] {
                slot @ 1..=CAPACITY => Ok(slot),
                _ => Err(Fault::Refused),
            },
            Self::ActiveProfile => active(session, &[]),
            Self::ActiveKeyboardProfile => active(session, &[0]),
        }
    }
}

/// Zajęte profile. Mogą nie być kolejne, na przykład 1 i 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profiles {
    pub active: u8,
    assigned: [bool; CAPACITY as usize],
}

impl Profiles {
    pub fn read(session: &mut Session) -> Reply<Self> {
        let assigned = assigned(session)?;
        let active = active(session, &[])?;
        let profiles = Self { active, assigned };
        match profiles.contains(active) {
            true => Ok(profiles),
            false => Err(Fault::Broken(Error::UnexpectedReply)),
        }
    }

    pub fn contains(self, number: u8) -> bool {
        (1..=CAPACITY).contains(&number) && self.assigned[usize::from(number - 1)]
    }

    pub fn highest(self) -> u8 {
        (1..=CAPACITY)
            .rev()
            .find(|number| self.contains(*number))
            .unwrap_or(1)
    }

    pub fn select(self, number: u8, session: &mut Session) -> Reply<()> {
        if !self.contains(number) {
            return Err(Fault::Broken(Error::EmptyProfile));
        }
        session.set(TRANSACTION, SELECT, &[number])?;
        super::confirm(&number, || active(session, &[]))
    }
}

/// Myszy i klawiatury różnią się tu długością pytania.
fn active(session: &mut Session, query: &[u8]) -> Reply<u8> {
    let number = session.get(TRANSACTION, ACTIVE, query, 1)?[0];
    match (1..=CAPACITY).contains(&number) {
        true => Ok(number),
        false => Err(Fault::Broken(Error::UnexpectedReply)),
    }
}

fn assigned(session: &mut Session) -> Reply<[bool; CAPACITY as usize]> {
    let unexpected = Err(Fault::Broken(Error::UnexpectedReply));
    let count = usize::from(session.get(TRANSACTION, COUNT, &[], 1)?[0]);
    if !(1..=usize::from(CAPACITY)).contains(&count) {
        return unexpected;
    }
    let reply = session.get(TRANSACTION, ASSIGNED, &[], 1 + count)?;
    if reply[0] != CAPACITY {
        return unexpected;
    }
    let mut assigned = [false; CAPACITY as usize];
    for number in &reply[1..=count] {
        if !(1..=CAPACITY).contains(number) || assigned[usize::from(number - 1)] {
            return unexpected;
        }
        assigned[usize::from(number - 1)] = true;
    }
    Ok(assigned)
}
