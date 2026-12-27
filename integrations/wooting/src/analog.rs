//! ARM profile editing. Feature queries and output packets have separate
//! namespaces. Only the explicit Apply operation can write these messages.
mod message;
mod overrides;
mod preview;
pub(super) use preview::open;

use super::models::{COLUMNS, Lights, Model, Plan};
use super::protocol::{self, Command, Port, Wire};
use message::Message;
use ngine_core::device::{Error, Input, Magnetic, Setting, Settings, Unit};
use ngine_core::t;
use overrides::{Actuations, Groups};
use std::collections::{BTreeMap, BTreeSet};

const BAD: Error = Error::UnexpectedReply;

fn distance(raw: u32) -> Result<u32, Error> {
    if !(16384..=32768).contains(&raw) {
        return Err(BAD);
    }
    Ok(((raw - 16384) * 100 + 2048) / 4096)
}

fn raw(value: u32) -> Result<u32, Error> {
    if !(1..=400).contains(&value) {
        return Err(BAD);
    }
    Ok(16384 + (value * 4096 + 50) / 100)
}

fn flag(value: u32) -> Result<bool, Error> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(BAD),
    }
}

fn travel(value: u32) -> Input {
    Input::range(value, 1..=400, 1, Unit::Travel)
}

fn read_message(port: &mut dyn Port, command: Command, slot: u8) -> Result<Message, Error> {
    Message::parse(&protocol::ask(port, command, slot)?)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Trigger {
    enabled: bool,
    press: u32,
    release: u32,
    continuous: bool,
}

impl Trigger {
    fn read(value: &Message, base: bool) -> Result<Self, Error> {
        let (primary, secondary) = if base { (4, 8) } else { (1, 2) };
        let press = distance(value.number(primary)?.ok_or(BAD)?)?;
        let release = match value.number(secondary)? {
            None | Some(0) => press,
            Some(raw) => distance(raw)?,
        };
        if press == 0 || release == 0 {
            return Err(BAD);
        }
        Ok(Self {
            enabled: !base || flag(value.number(3)?.unwrap_or(0))?,
            press,
            release,
            continuous: if base {
                !flag(value.number(7)?.unwrap_or(0))?
            } else {
                flag(value.number(3)?.unwrap_or(0))?
            },
        })
    }
}

fn matrix(pid: u16) -> Result<BTreeMap<u16, u32>, Error> {
    let Some(Lights::Board(plan)) = Model::find(0x31e3, pid).map(|m| m.lights) else {
        return Err(Error::OtherModel);
    };
    if !matches!(plan, Plan::Sixty | Plan::Eighty | Plan::Full)
        || !matches!(
            pid & !15,
            0x1230 | 0x1310 | 0x1320 | 0x1340 | 0x1400 | 0x1410
        )
    {
        return Err(Error::OtherModel);
    }
    // The lighting map already identifies the physical legend. A wide key
    // can span several LEDs but has only one switch at its primary cell.
    let mut keys = BTreeMap::new();
    for lamp in plan.lamps() {
        if let (Some(key), Some(&cell)) = (lamp.spot.key, lamp.cells.first()) {
            let address = ((cell / COLUMNS) << 5) | (cell % COLUMNS);
            if keys.insert(key.into(), address as u32).is_some() {
                return Err(Error::Ambiguous);
            }
        }
    }
    Ok(keys)
}

pub(super) struct Profile {
    slot: u8,
    version: [u8; 3],
    keys: BTreeMap<u16, u32>,
    base: Message,
    actuation: u32,
    trigger: Trigger,
    individual: Option<Actuations>,
    groups: Option<Groups>,
    global: Option<(Message, bool)>,
    advanced: Option<(usize, usize)>,
}

impl Profile {
    pub fn read(port: &mut dyn Port, pid: u16, slot: u8) -> Result<Self, Error> {
        if port.wire() != Wire::Numbered || slot >= 8 {
            return Err(Error::OtherModel);
        }
        let keys = matrix(pid)?;
        let firmware = protocol::ask(port, Command::Version, 0)?;
        let version = *firmware.first_chunk::<3>().ok_or(BAD)?;
        if version[0] != 2 || version[1] < 2 {
            return Err(Error::OtherModel);
        }
        let base = read_message(port, Command::Keyboard, slot)?;
        let values = base.child(1)?.ok_or(BAD)?;
        let actuation = distance(values.number(1)?.ok_or(BAD)?)?;
        if actuation == 0 {
            return Err(BAD);
        }
        let trigger = Trigger::read(&values, true)?;
        let individual = read_message(port, Command::Actuation, slot)
            .and_then(Actuations::decode)
            .ok();
        let groups = if version >= [2, 10, 0] {
            let limit = if version >= [2, 13, 0] { 30 } else { 10 };
            read_message(port, Command::Trigger, slot)
                .and_then(|m| Groups::decode(m, limit, trigger))
                .ok()
        } else {
            None
        };
        let global = read_message(port, Command::Global, 0).ok().and_then(|m| {
            m.child(1).ok()??;
            let debounce = flag(m.number(3).ok()?.unwrap_or(0)).ok()?;
            Some((m, debounce))
        });
        let advanced = read_message(port, Command::Advanced, slot)
            .ok()
            .and_then(|m| {
                let items = m.children(1).ok()?;
                if m.number(3).ok()?? as usize != items.len() {
                    return None;
                }
                let mut dks = 0;
                let mut socd = 0;
                for item in &items {
                    dks += usize::from(item.child(1).ok()?.is_some());
                    socd += usize::from(item.child(5).ok()?.is_some());
                }
                Some((dks, socd))
            });
        if protocol::active(port)? != slot {
            return Err(Error::ChangedMeanwhile);
        }
        Ok(Self {
            slot,
            version,
            keys,
            base,
            actuation,
            trigger,
            individual,
            groups,
            global,
            advanced,
        })
    }

    pub fn describe(&self, mut settings: Settings) -> Settings {
        let [major, minor, patch] = self.version;
        settings
            .details
            .push(("FW".into(), format!("{major}.{minor}.{patch}")));
        if let Some((dks, socd)) = self.advanced {
            settings.details.push(("DKS".into(), dks.to_string()));
            settings.details.push(("SOCD".into(), socd.to_string()));
        }
        settings.notice = Some(t!("wooting.note.apply"));
        settings = settings
            .with(Setting::ActuationPoint, travel(self.actuation))
            .with(Setting::RapidTrigger, Input::Toggle(self.trigger.enabled))
            .with(Setting::RapidTriggerPress, travel(self.trigger.press));
        if let Some((_, debounce)) = &self.global {
            settings = settings.with(Setting::Debounce, Input::Toggle(*debounce));
        }
        for (&key, &matrix) in &self.keys {
            let k = |field| Setting::Magnetic(key, field);
            if let Some(overrides) = &self.individual {
                settings = settings.with(
                    k(Magnetic::Actuation),
                    travel(overrides.value(matrix).unwrap_or(self.actuation)),
                );
            }
            if let Some(groups) = &self.groups {
                let config = groups.value(matrix).unwrap_or(self.trigger);
                settings = settings
                    .with(k(Magnetic::Rapid), Input::Toggle(config.enabled))
                    .with(k(Magnetic::Press), travel(config.press))
                    .with(k(Magnetic::Release), travel(config.release))
                    .with(k(Magnetic::Continuous), Input::Toggle(config.continuous));
            }
        }
        settings
    }

    fn changes(&self, before: &Settings, after: &Settings) -> Result<Vec<Vec<u8>>, Error> {
        let current = self.describe(Settings::new(
            ngine_core::device::Storage::Device,
            ngine_core::device::Origin::Device,
        ));
        let mut frames = vec![];
        let mut values = self.base.child(1)?.ok_or(BAD)?;
        let mut edited = false;
        let mut overrides = self.individual.clone();
        let mut keys = BTreeSet::new();
        let mut points = false;
        let changes = after.changed_from(before);
        for &setting in &changes {
            if current.value(setting).is_none() || current.value(setting) != before.value(setting) {
                return Err(Error::ChangedMeanwhile);
            }
            let number = || raw(after.number(setting).ok_or(BAD)?);
            let toggle = || after.is_on(setting).map(u32::from).ok_or(BAD);
            match setting {
                Setting::ActuationPoint => {
                    values.set(1, number()?);
                    edited = true;
                }
                Setting::RapidTrigger => {
                    values.set(3, toggle()?);
                    edited = true;
                }
                Setting::RapidTriggerPress => {
                    values.set(4, number()?);
                    edited = true;
                }
                Setting::Debounce => {
                    let mut global = self.global.as_ref().ok_or(BAD)?.0.clone();
                    global.set(3, toggle()?);
                    frames.push(frame(0x17, 0, &global)?);
                }
                Setting::Magnetic(key, Magnetic::Actuation) => {
                    let value = after.number(setting).ok_or(BAD)?;
                    overrides.as_mut().ok_or(BAD)?.set(
                        *self.keys.get(&key).ok_or(BAD)?,
                        value,
                        after.number(Setting::ActuationPoint).ok_or(BAD)?,
                    )?;
                    points = true;
                }
                Setting::Magnetic(key, _) => {
                    keys.insert(key);
                }
                _ => return Err(Error::OtherModel),
            }
        }
        let flags = (self.slot << 1) | 1;
        if edited {
            let mut message = self.base.clone();
            message.remove(1);
            message.append(1, &values);
            frames.push(frame(0x11, flags, &message)?);
        }
        if points {
            frames.push(frame(0x15, flags, &overrides.ok_or(BAD)?.encode())?);
        }
        if !keys.is_empty() {
            let mut groups = self.groups.clone().ok_or(BAD)?;
            for key in keys {
                let k = |field| Setting::Magnetic(key, field);
                for field in [
                    Magnetic::Rapid,
                    Magnetic::Press,
                    Magnetic::Release,
                    Magnetic::Continuous,
                ] {
                    if before.value(k(field)) != current.value(k(field)) {
                        return Err(Error::ChangedMeanwhile);
                    }
                }
                let config = Trigger {
                    enabled: after.is_on(k(Magnetic::Rapid)).ok_or(BAD)?,
                    press: after.number(k(Magnetic::Press)).ok_or(BAD)?,
                    release: after.number(k(Magnetic::Release)).ok_or(BAD)?,
                    continuous: after.is_on(k(Magnetic::Continuous)).ok_or(BAD)?,
                };
                if !config.enabled
                    && [Magnetic::Press, Magnetic::Release, Magnetic::Continuous]
                        .iter()
                        .any(|field| changes.contains(&k(*field)))
                {
                    return Err(Error::Unavailable);
                }
                groups.set(*self.keys.get(&key).ok_or(BAD)?, config)?;
            }
            frames.push(frame(0x1d, flags, &groups.encode()?)?);
        }
        Ok(frames)
    }
}

fn frame(command: u8, flags: u8, value: &Message) -> Result<Vec<u8>, Error> {
    let data = value.bytes();
    let (id, size) = match data.len() {
        0..=26 => (1, 32),
        27..=56 => (2, 62),
        57..=248 => (3, 254),
        249..=504 => (4, 510),
        505..=1016 => (5, 1022),
        1017..=2040 => (6, 2046),
        _ => return Err(Error::Unavailable),
    };
    let mut report = vec![id, 0xd1, 0xda, command, flags];
    report.extend((data.len() as u16).to_le_bytes());
    report.extend(data);
    report.resize(size + 1, 0);
    Ok(report)
}

pub(super) fn write(
    port: &mut dyn Port,
    pid: u16,
    before: &Settings,
    after: &Settings,
) -> Result<(), Error> {
    let slot = before
        .profiles
        .ok_or(Error::EmptyProfile)?
        .active
        .checked_sub(1)
        .ok_or(BAD)?;
    if !before.same_profile(after) || protocol::active(port)? != slot {
        return Err(Error::ChangedMeanwhile);
    }
    let profile = Profile::read(port, pid, slot)?;
    let packets = profile.changes(before, after)?;
    if packets.iter().any(|p| p.len() > port.max_output()) {
        return Err(Error::Unavailable);
    }
    for report in packets {
        if protocol::active(port)? != slot {
            return Err(Error::ChangedMeanwhile);
        }
        port.colours(&report)?;
        port.pause(std::time::Duration::from_millis(35));
    }
    if protocol::active(port)? != slot {
        return Err(Error::NotConfirmed);
    }
    Ok(())
}
