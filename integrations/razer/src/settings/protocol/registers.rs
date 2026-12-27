//! Przełączniki i regulacja jasności o różnych adresach zależnie od połączenia.
//! Każdy zapis wymaga wcześniejszego odczytu tego samego pola.
use super::{Fault, Opcode, Reply, Session, confirm, optional};
use ngine_core::{
    device::{Choice, Error, Input, LightZone, Setting, Settings, Unit},
    t,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Field {
    pub setting: Setting,
    tx: u8,
    opcode: Opcode,
    selector: &'static [u8],
}

pub(super) fn blade(pid: u16) -> bool {
    matches!(pid,0x024b|0x026e|0x028b|0x029e..=0x02a0|0x02b6..=0x02b8|0x02c5..=0x02c7|0x02e0|0x02e1)
}

pub(super) fn fields(pid: u16, bank: u8) -> Vec<Field> {
    use Setting::*;
    let mut list = Vec::new();
    let mut add = |setting, tx, opcode, selector| {
        list.push(Field {
            setting,
            tx,
            opcode,
            selector,
        })
    };
    match pid {
        0x011f => add(GameIndicator, 255, (3, 0), &[1, 8]),
        0x020d => {
            let zone = LightZone::Extra(1);
            add(Brightness, 255, (3, 3), &[1, 5]);
            add(ZonePower(zone), 255, (3, 0), &[1, 5]);
            add(ZoneColour(zone), 255, (3, 1), &[1, 5]);
            add(ZoneEffect(zone), 255, (3, 2), &[1, 5]);
        }
        0x004d => {
            add(Brightness, 255, (3, 3), &[1, 4]);
            add(ZoneBrightness(LightZone::Wheel), 255, (3, 3), &[1, 1]);
            for (zone, selector) in [
                (LightZone::Logo, &[1, 4][..]),
                (LightZone::Wheel, &[1, 1][..]),
            ] {
                add(ZonePower(zone), 255, (3, 0), selector);
                add(ZoneColour(zone), 255, (3, 1), selector);
                add(ZoneEffect(zone), 255, (3, 2), selector);
            }
        }
        0x0032 | 0x0033 => {
            add(ZonePower(LightZone::Wheel), 255, (3, 0), &[1, 1]);
            add(ZoneBrightness(LightZone::Wheel), 255, (3, 3), &[1, 1]);
        }
        0x00cf => add(AutomaticPairing, 31, (0, 0x55), &[]),
        0x0111 | 0x0113 | 0x0201 => {
            add(Brightness, 255, (3, 3), &[1, 5]);
            add(ProfileLight(1), 255, (3, 0), &[1, 12]);
            add(ProfileLight(2), 255, (3, 0), &[1, 13]);
            add(ProfileLight(3), 255, (3, 0), &[1, 14]);
        }
        0x00e2 | 0x00e3 => {
            const BANKS: [[u8; 1]; 5] = [[1], [2], [3], [4], [5]];
            if let Some(slot) = BANKS.get(usize::from(bank.saturating_sub(1))) {
                add(SmartDimming, 31, (7, 0x13), slot);
            }
        }
        0x0249 | 0x024f | 0x0277 | 0x027b => add(
            Brightness,
            if pid == 0x027b { 0x9f } else { 31 },
            (15, 4),
            &[1, 5],
        ),
        0x0250 | 0x0251 | 0x02c2 | 0x02c4 => add(
            Brightness,
            if pid == 0x02c2 { 0x9f } else { 31 },
            (15, 4),
            &[1, 0],
        ),
        0x028e => add(Brightness, 31, (3, 3), &[1, 5]),
        0x02c9 | 0x02cc => add(
            SwitchGaming,
            if pid == 0x02c9 { 0x9f } else { 31 },
            (2, 2),
            &[],
        ),
        _ if blade(pid) => {
            add(Brightness, 31, (3, 3), &[1, 5]);
            add(
                LidLogo,
                31,
                (3, 0),
                if matches!(pid, 0x02e0 | 0x02e1) {
                    &[1, 4]
                } else {
                    &[0, 4]
                },
            );
        }
        _ => {}
    }
    match pid {
        0x02c2 | 0x02da => add(FunctionRow, 0x9f, (2, 0x28), &[]),
        0x02c4 => add(FunctionRow, 31, (2, 0x28), &[]),
        0x02c5..=0x02c7 => add(FunctionRow, 255, (2, 6), &[0]),
        0x02e0 | 0x02e1 => add(FunctionRow, 255, (2, 6), &[1]),
        _ => {}
    }
    list
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Value {
    field: Field,
    raw: u8,
    // Drugi bajt Smart Dimming należy do tego samego pola co przełącznik.
    level: u8,
}

impl Field {
    fn read(self, session: &mut Session) -> Reply<Value> {
        let mut query = [0; 5];
        let count = self.selector.len();
        query[..count].copy_from_slice(self.selector);
        let len = match self.setting {
            Setting::ZoneColour(_) => 5,
            Setting::SwitchGaming => 4,
            Setting::SmartDimming => 3,
            _ => count + 1,
        };
        let (class, op) = self.opcode;
        let reply = session.get(self.tx, (class, op | 0x80), &query[..len], len)?;
        if reply[..count] != *self.selector {
            return Err(Fault::Refused);
        }
        let mut value = Value {
            field: self,
            raw: reply[count],
            level: 0,
        };
        match self.setting {
            Setting::Brightness | Setting::ZoneBrightness(_) => {}
            Setting::ZoneColour(_) => {
                value.raw = match reply[2..5] {
                    [0, 255, 0] => 1,
                    [0, 0, 255] => 2,
                    [0, 255, 255] => 3,
                    _ => return Err(Fault::Refused),
                };
            }
            Setting::ZoneEffect(_) => {
                if !matches!(value.raw, 0 | 2) {
                    return Err(Fault::Refused);
                }
            }
            Setting::SwitchGaming => {
                value.raw = match reply[..4] {
                    [0, 20, 0, 40] => 1,
                    [1, 20, 25, 40] => 0,
                    _ => return Err(Fault::Refused),
                }
            }
            Setting::SmartDimming if value.raw <= 1 && reply[2] <= 2 => value.level = reply[2],
            Setting::SmartDimming => return Err(Fault::Refused),
            _ if value.raw > 1 => return Err(Fault::Refused),
            _ => {}
        }
        Ok(value)
    }
}

impl Value {
    fn inverted(self) -> bool {
        self.field.opcode == (2, 6)
    }
    pub fn describe(self, mut settings: Settings) -> Settings {
        let key = self.field.setting;
        if matches!(
            key,
            Setting::SwitchGaming | Setting::FunctionRow | Setting::LidLogo
        ) {
            settings.maybe_forgotten.push(key);
        }
        if key == Setting::SmartDimming {
            settings = settings.with(
                Setting::IdleBrightness,
                Input::range(u32::from(2 - self.level) * 25, 0..=50, 25, Unit::Percent),
            );
        }
        let input = if matches!(key, Setting::ZoneColour(_)) {
            Input::choice(
                self.raw.into(),
                &Choice::list(&[(1, "#00FF00"), (2, "#0000FF"), (3, "#00FFFF")]),
            )
        } else if matches!(key, Setting::ZoneEffect(_)) {
            Input::choice(
                self.raw.into(),
                &Choice::list(&[
                    (0, t!("device.light.static")),
                    (2, t!("device.light.breathing")),
                ]),
            )
        } else if matches!(key, Setting::Brightness | Setting::ZoneBrightness(_)) {
            Input::range(
                (u32::from(self.raw) * 100 + 127) / 255,
                0..=100,
                1,
                Unit::Percent,
            )
        } else {
            Input::Toggle((self.raw != 0) ^ self.inverted())
        };
        settings.with(key, input)
    }
    pub fn apply(&mut self, before: &Settings, after: &Settings) {
        let key = self.field.setting;
        let changed = |s| before.value(s) != after.value(s);
        if key == Setting::SmartDimming
            && changed(Setting::IdleBrightness)
            && let Some(n @ (0 | 25 | 50)) = after.number(Setting::IdleBrightness)
        {
            self.level = 2 - n as u8 / 25;
        }
        if !changed(key) {
            return;
        }
        if matches!(key, Setting::ZoneColour(_) | Setting::ZoneEffect(_)) {
            if let Some(n) = after.number(key).and_then(|n| u8::try_from(n).ok()) {
                self.raw = n;
            }
        } else if matches!(key, Setting::Brightness | Setting::ZoneBrightness(_)) {
            if let Some(n @ 0..=100) = after.number(key) {
                self.raw = ((n * 255 + 50) / 100) as u8;
            }
        } else if let Some(on) = after.is_on(key) {
            self.raw = u8::from(on ^ self.inverted());
        }
    }
    pub fn write(self, session: &mut Session) -> Reply<()> {
        let mut bytes = self.field.selector.to_vec();
        match self.field.setting {
            Setting::SwitchGaming => bytes.extend(if self.raw == 1 {
                [0, 20, 0, 40]
            } else {
                [1, 20, 25, 40]
            }),
            Setting::SmartDimming => bytes.extend([self.raw, self.level]),
            Setting::ZoneColour(_) => bytes.extend(match self.raw {
                1 => [0, 255, 0],
                2 => [0, 0, 255],
                3 => [0, 255, 255],
                _ => return Err(Fault::Refused),
            }),
            Setting::ZoneEffect(_) if !matches!(self.raw, 0 | 2) => return Err(Fault::Refused),
            _ => bytes.push(self.raw),
        }
        session.set(self.field.tx, self.field.opcode, &bytes)?;
        confirm(&self, || self.field.read(session))
    }
}
pub(super) fn read(pid: u16, bank: u8, session: &mut Session) -> Result<Vec<Value>, Error> {
    let mut result = Vec::new();
    for field in fields(pid, bank) {
        result.extend(optional(field.read(session))?);
    }
    Ok(result)
}
