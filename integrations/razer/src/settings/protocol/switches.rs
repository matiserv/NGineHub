//! Ustawienia, które mieszczą się w jednym lub dwóch bajtach: tryb gry,
//! rolka, uśpienie i bateria.

use ngine_core::device::{Battery, Error};

use super::{Fault, Opcode, Reply, Session, confirm};

/// Sprzętowy tryb gry klawiatury, sterowany jak dioda numer 8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameMode {
    pub transaction: u8,
    /// Zero oznacza stan, który znika po odłączeniu.
    pub bank: u8,
}

impl GameMode {
    const READ: Opcode = (3, 0x80);
    const WRITE: Opcode = (3, 0x00);
    const LED: u8 = 8;

    pub fn is_stored(self) -> bool {
        self.bank != 0
    }

    pub fn read(self, session: &mut Session) -> Reply<bool> {
        let query = [self.bank, Self::LED, 0];
        match session.get(self.transaction, Self::READ, &query, 3)? {
            [_, Self::LED, state @ (0 | 1), ..] => Ok(state == 1),
            _ => Err(Fault::Broken(Error::UnexpectedReply)),
        }
    }

    pub fn write(self, on: bool, session: &mut Session) -> Reply<()> {
        let command = [self.bank, Self::LED, u8::from(on)];
        session.set(self.transaction, Self::WRITE, &command)?;
        confirm(&on, || self.read(session))
    }
}

/// Przełącznik rolki zapisywany w pamięci myszy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wheel {
    FreeSpin,
    Acceleration,
    SmartReel,
}

impl Wheel {
    const TRANSACTION: u8 = 0x1f;

    fn read_opcode(self) -> Opcode {
        let (class, write) = self.write_opcode();
        (class, write | 0x80)
    }

    fn write_opcode(self) -> Opcode {
        match self {
            Self::FreeSpin => (2, 0x14),
            Self::Acceleration => (2, 0x16),
            Self::SmartReel => (2, 0x17),
        }
    }

    pub fn read(self, bank: u8, session: &mut Session) -> Reply<bool> {
        match session.get(Self::TRANSACTION, self.read_opcode(), &[bank, 0], 2)?[1] {
            state @ (0 | 1) => Ok(state == 1),
            _ => Err(Fault::Refused),
        }
    }

    pub fn write(self, bank: u8, on: bool, session: &mut Session) -> Reply<()> {
        let command = [bank, u8::from(on)];
        session.set(Self::TRANSACTION, self.write_opcode(), &command)?;
        confirm(&on, || self.read(bank, session))
    }
}

const READ_BATTERY: Opcode = (7, 0x80);

/// Poziom 0 jest poprawny po udanej odpowiedzi z właściwym selektorem.
/// Status TIMED_OUT rozpoznaje urządzenie uśpione niezależnie od poziomu.
pub fn battery_reading(transaction: u8, session: &mut Session) -> Reply<Battery> {
    let first = sample(transaction, session)?;
    // A receiver waking from sleep can return a successful but empty
    // payload. Keep an actual zero only after a second complete exchange.
    if first.percent == 0 {
        return sample(transaction, session);
    }
    Ok(first)
}

fn sample(transaction: u8, session: &mut Session) -> Reply<Battery> {
    if matches!(transaction, 0 | 0x80) {
        let state = session.get(transaction, (7, 0x84), &[0, 0], 2)?;
        let value = session.get(transaction + 1, READ_BATTERY, &[0, 0], 2)?;
        if state[0] != 0 || !matches!(state[1], 0 | 1 | 4..=6) || value[0] != 0 {
            return Err(super::Fault::Refused);
        }
        return Ok(Battery {
            percent: (u16::from(value[1]) * 100 / 255) as u8,
            charging: Some(matches!(state[1], 1 | 4 | 5)),
        });
    }
    let response = session.get(transaction, READ_BATTERY, &[0, 0], 2)?;
    if response[0] != 0 {
        return Err(Fault::Refused);
    }
    Ok(Battery {
        percent: ((u32::from(response[1]) * 100 + 127) / 255) as u8,
        charging: None,
    })
}

/// Czas do uśpienia w sekundach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sleep {
    pub transaction: u8,
}

impl Sleep {
    const READ: Opcode = (7, 0x83);
    const WRITE: Opcode = (7, 0x03);

    pub fn read(self, session: &mut Session) -> Reply<u16> {
        let reply = session.get(self.transaction, Self::READ, &[0, 0], 2)?;
        Ok(u16::from_be_bytes([reply[0], reply[1]]))
    }

    pub fn write(self, seconds: u16, session: &mut Session) -> Reply<()> {
        session.set(self.transaction, Self::WRITE, &seconds.to_be_bytes())?;
        confirm(&seconds, || self.read(session))
    }
}

/// Próg ostrzeżenia o baterii. Bajt 255 oznacza 100%.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LowBattery {
    pub read: u8,
    pub write: u8,
    pub padded: bool,
}

impl LowBattery {
    const READ: Opcode = (7, 0x81);
    const WRITE: Opcode = (7, 0x01);

    pub fn read(self, session: &mut Session) -> Reply<u8> {
        if self.padded {
            let d = session.get(self.read, Self::READ, &[0; 2], 2)?;
            if d[1] != 0 || d[0] < 12 {
                return Err(Fault::Refused);
            }
            return Ok(d[0]);
        }
        Ok(session.get(self.read, Self::READ, &[0], 1)?[0])
    }

    pub fn write(self, level: u8, session: &mut Session) -> Reply<()> {
        session.set(
            self.write,
            Self::WRITE,
            &[level, 0][..if self.padded { 2 } else { 1 }],
        )?;
        confirm(&level, || self.read(session))
    }
}
