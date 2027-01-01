//! ARM profile editing. Feature queries and output packets have separate
//! namespaces. Only the explicit Apply operation can write these messages.
mod advanced;
mod message;
mod overrides;
mod preview;
pub(crate) use advanced::demo;
pub(super) use advanced::reshape;
pub(super) use preview::{open, source};

use super::models::{COLUMNS, Lights, Model, Plan};
use super::protocol::{self, Command, Port, Wire};
use message::Message;
use ngine_core::device::{Error, Input, Magnetic, Setting, Settings, Unit};
use ngine_core::t;
use overrides::{Actuations, Groups};
use std::collections::{BTreeMap, BTreeSet};

const BAD: Error = Error::UnexpectedReply;

/// ARM stores fractions of the nominal Hall switch travel. An old bank may
/// still contain 8-bit fields after a firmware upgrade. Decode per value and
/// use the target firmware's format only for an explicitly edited field.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scale {
    Byte,
    High,
}

impl Scale {
    fn for_firmware(version: [u8; 3]) -> Self {
        if version >= [2, 13, 0] {
            Self::High
        } else {
            Self::Byte
        }
    }

    fn raw(self, value: u32) -> Result<u32, Error> {
        if !(1..=400).contains(&value) {
            return Err(BAD);
        }
        let level = (value * 16383 + 200) / 400;
        Ok(match self {
            Self::Byte => (level * 255 + 8191) / 16383,
            Self::High => 16384 | level,
        })
    }

    fn travel(self, value: u32) -> Input {
        let step = match self {
            Self::Byte => 10,
            Self::High => 5,
        };
        Input::range(value, 10..=400, step, Unit::Travel)
    }
}

fn distance(raw: u32) -> Result<u32, Error> {
    match raw {
        0..=255 => Ok(((raw * 40 + 127) / 255) * 10),
        16384..=32767 => Ok(((raw - 16384) * 400 + 8191) / 16383),
        _ => Err(BAD),
    }
}

fn flag(value: u32) -> Result<bool, Error> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(BAD),
    }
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
    trigger: Option<Trigger>,
    individual: Option<Actuations>,
    groups: Option<Groups>,
    global: Option<(Message, bool)>,
    advanced: Option<advanced::Bank>,
}

struct Changes {
    packets: Vec<Vec<u8>>,
    advanced: Option<advanced::Bank>,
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
        let trigger = Trigger::read(&values, true).ok();
        let scale = Scale::for_firmware(version);
        let individual = read_message(port, Command::Actuation, slot)
            .and_then(|message| Actuations::decode(message, scale))
            .ok();
        let groups = if let Some(trigger) = trigger
            && version >= [2, 10, 0]
        {
            let limit = if version >= [2, 13, 0] { 30 } else { 10 };
            read_message(port, Command::Trigger, slot)
                .and_then(|m| Groups::decode(m, limit, trigger, scale))
                .ok()
        } else {
            None
        };
        let global = read_message(port, Command::Global, 0).ok().and_then(|m| {
            m.child(1).ok()??;
            let debounce = flag(m.number(3).ok()?.unwrap_or(0)).ok()?;
            Some((m, debounce))
        });
        let advanced = if version >= [2, 5, 0] {
            advanced::Bank::read(port, slot).ok()
        } else {
            None
        };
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
        settings.notice = Some(t!("wooting.note.apply"));
        let scale = Scale::for_firmware(self.version);
        let travel = |value| scale.travel(value);
        settings = settings.with(Setting::ActuationPoint, travel(self.actuation));
        if let Some(trigger) = self.trigger {
            settings = settings
                .with(Setting::RapidTrigger, Input::Toggle(trigger.enabled))
                .with(Setting::RapidTriggerPress, travel(trigger.press));
        }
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
            if let (Some(groups), Some(trigger)) = (&self.groups, self.trigger) {
                let config = groups.value(matrix).unwrap_or(trigger);
                settings = settings
                    .with(k(Magnetic::Rapid), Input::Toggle(config.enabled))
                    .with(k(Magnetic::Press), travel(config.press))
                    .with(k(Magnetic::Release), travel(config.release))
                    .with(k(Magnetic::Continuous), Input::Toggle(config.continuous));
            }
        }
        if let Some(bank) = &self.advanced {
            settings = bank.describe(settings, &self.keys, self.version);
        }
        settings
    }

    fn changes(&self, before: &Settings, after: &Settings) -> Result<Changes, Error> {
        if ngine_core::device::switches::Review::changed(before, after)
            .is_some_and(|review| review.blocked())
        {
            return Err(Error::Unavailable);
        }
        let current = self.describe(Settings::new(
            ngine_core::device::Storage::Device,
            ngine_core::device::Origin::Device,
        ));
        let mut frames = vec![];
        let mut values = self.base.child(1)?.ok_or(BAD)?;
        let mut edited = false;
        let mut overrides = self.individual.clone();
        let mut keys = BTreeSet::new();
        let mut actions = BTreeSet::new();
        let mut points = false;
        let changes = after.changed_from(before);
        for &setting in &changes {
            if advanced::own(setting)
                && let Setting::Magnetic(id, _) = setting
            {
                actions.insert(id);
                continue;
            }
            if current.value(setting).is_none() || current.value(setting) != before.value(setting) {
                return Err(Error::ChangedMeanwhile);
            }
            let number =
                || Scale::for_firmware(self.version).raw(after.number(setting).ok_or(BAD)?);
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
                Setting::Magnetic(
                    key,
                    Magnetic::Rapid | Magnetic::Press | Magnetic::Release | Magnetic::Continuous,
                ) => {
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
        if points || changes.contains(&Setting::ActuationPoint) {
            // A new global point also affects all keys without an override.
            let base = after.number(Setting::ActuationPoint).ok_or(BAD)?;
            for (&id, &cell) in &self.keys {
                if let Some(second) = after.number(Setting::Magnetic(id, Magnetic::DksFull)) {
                    let start = overrides
                        .as_ref()
                        .and_then(|p| p.value(cell))
                        .unwrap_or(base);
                    if start >= second {
                        return Err(Error::Unavailable);
                    }
                }
            }
        }
        if points {
            frames.push(frame(0x15, flags, &overrides.ok_or(BAD)?.encode()?)?);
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
        let mut advanced = None;
        if !actions.is_empty() {
            let bank = self.advanced.as_ref().ok_or(Error::ChangedMeanwhile)?;
            if self.version < [2, 5, 0]
                || self.slot >= 4
                || current.details != before.details
                || before
                    .visible_controls()
                    .any(|(s, v)| advanced::own(s) && current.input(s) != Some(v))
                || current
                    .visible_controls()
                    .any(|(s, _)| advanced::own(s) && before.input(s).is_none())
            {
                return Err(Error::ChangedMeanwhile);
            }
            let next = bank.edit(&self.keys, actions, before, after, self.version)?;
            frames.extend(next.packets()?);
            advanced = Some(next);
        }
        Ok(Changes {
            packets: frames,
            advanced,
        })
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
    let Changes { packets, advanced } = profile.changes(before, after)?;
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
    if let Some(bank) = advanced {
        bank.commit(port, slot)?;
    }
    if protocol::active(port)? != slot {
        return Err(Error::NotConfirmed);
    }
    Ok(())
}
