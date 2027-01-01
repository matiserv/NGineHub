//! ARM advanced keys. The firmware stages an entire table, including other
//! layers and key types. Never construct that table from the visible keys alone.
mod dks;
#[cfg(test)]
mod tests;

use super::{
    BAD, Error, Input, Magnetic, Message, Port, Scale, Setting, Settings, Unit, flag, frame,
    protocol,
};
use ngine_core::{
    device::{
        Choice, SnapPair, key_name,
        switches::{all_timings, custom_pairs},
    },
    i18n::source_label,
    protocols::onboard::functions::{self, DKS, NONE},
};
use std::collections::{BTreeMap, BTreeSet};

type Keys = BTreeMap<u16, u32>;
const CAPACITY: usize = 40;
const CHUNK: usize = 10;
const SOCD: u16 = 2; // local function selector, not a wire tag
const DKS_DEPTH: [u8; 3] = [2, 9, 0];
const SOCD_FROM: [u8; 3] = [2, 9, 1];

/// Isolated sample for the hub preview. No USB identity or open port.
pub(crate) fn demo() -> Settings {
    use ngine_core::device::{Origin, Storage, Stroke, Value};
    let keys = super::matrix(0x1320).expect("known preview model");
    let travel = |value| Scale::High.travel(value);
    let mut settings =
        Settings::new(Storage::Device, Origin::Device).with(Setting::ActuationPoint, travel(120));
    settings.details.push(("FW".into(), "2.13.0".into()));
    for &id in keys.keys() {
        settings = settings.with(Setting::Magnetic(id, Magnetic::Actuation), travel(120));
    }
    let saved = Bank::default().describe(settings, &keys, [2, 13, 0]);
    let mut demo = saved.clone();
    for (id, kind) in [(4, SOCD), (26, DKS)] {
        demo.set(function(id), Value::Number(kind.into()));
        demo = reshape(&saved, function(id), demo);
    }
    for (part, value) in [(Stroke::Key, 225), (Stroke::Moment, 0x7c)] {
        demo.set(
            Setting::Magnetic(26, Magnetic::Dks(2, part)),
            Value::Number(value),
        );
    }
    demo.details[1].1 = "1".into();
    demo.details[2].1 = "1".into();
    demo
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Bank {
    header: Message,
    items: Vec<Message>,
}

fn position(item: &Message) -> Result<(u32, u32), Error> {
    let address = item.number(8)?.ok_or(BAD)?;
    let layer = item.number(9)?.ok_or(BAD)?;
    if address >= 192 {
        return Err(BAD);
    }
    Ok((address, layer))
}

fn kind(item: &Message) -> Result<u32, Error> {
    let mut tag = None;
    for field in 1..=5 {
        if item.child(field)?.is_some() && tag.replace(field).is_some() {
            return Err(BAD);
        }
    }
    tag.ok_or(BAD)
}

fn paired(body: &Message) -> Result<u32, Error> {
    body.number(1)?.filter(|&key| key < 192).ok_or(BAD)
}

fn validate(items: &[Message]) -> Result<(), Error> {
    if items.len() > CAPACITY {
        return Err(Error::NoRoom);
    }
    let mut seen = BTreeSet::new();
    for item in items {
        let pos = position(item)?;
        if !seen.insert(pos) {
            return Err(BAD);
        }
        let tag = kind(item)?;
        if matches!(tag, 4 | 5) {
            let other = paired(&item.child(tag)?.ok_or(BAD)?)?;
            if !seen.insert((other, pos.1)) {
                return Err(BAD);
            }
        }
    }
    Ok(())
}

pub(super) fn own(s: Setting) -> bool {
    matches!(
        s,
        Setting::Magnetic(
            _,
            Magnetic::Function
                | Magnetic::Dks(..)
                | Magnetic::DksFull
                | Magnetic::Socd
                | Magnetic::SocdPartner
                | Magnetic::SocdBottom
        )
    )
}

fn key_for(keys: &Keys, address: u32) -> Option<u16> {
    keys.iter()
        .find_map(|(&k, &cell)| (cell == address).then_some(k))
}

fn function(id: u16) -> Setting {
    Setting::Magnetic(id, Magnetic::Function)
}

fn selector(value: u16, socd: bool) -> Input {
    let mut options = vec![
        (NONE.into(), source_label!("device.magnetic.none")),
        (DKS.into(), "DKS"),
    ];
    if socd {
        options.push((SOCD.into(), "SOCD"))
    }
    Input::choice(value.into(), &Choice::list(&options))
}

fn with_dks(mut state: Settings, id: u16, extra: &functions::Extra, full: Option<u32>) -> Settings {
    let mode = state.input(function(id)).cloned().expect("DKS selector");
    state = dks::page().describe(state.without(function(id)), id as u8, DKS, extra);
    state = all_timings(state, id);
    state = state.without(function(id)).with(function(id), mode);
    // The sample and the live adapter both attach the numeric firmware version
    // to the draft. Recheck the firmware from HID before encoding any changes.
    let has_depth = state.details.iter().any(|(label, fw)| {
        label == "FW"
            && fw
                .strip_prefix("2.")
                .and_then(|v| v.split_once('.'))
                .and_then(|(minor, _)| minor.parse::<u8>().ok())
                .is_some_and(|minor| minor >= DKS_DEPTH[1])
    });
    if has_depth
        && let Some(Input::Range {
            value: start,
            step,
            max,
            ..
        }) = state
            .input(Setting::Magnetic(id, Magnetic::Actuation))
            .cloned()
    {
        let value = full.unwrap_or_else(|| 360.max(start + step));
        state = state.with(
            Setting::Magnetic(id, Magnetic::DksFull),
            Input::range(value, 2 * step..=max - step, step, Unit::Travel),
        );
    }
    state
}

fn with_socd(mut state: Settings, id: u16, existing: Option<(u16, u32, bool)>) -> Settings {
    let choices: Vec<_> = state
        .visible_controls()
        .filter_map(|(setting, _)| {
            let Setting::Magnetic(k, Magnetic::Function) = setting else {
                return None;
            };
            (k != id).then(|| (u32::from(k), key_name(k as u8)))
        })
        .collect();
    let preferred = SnapPair::ALL
        .iter()
        .find(|p| p.keys().contains(&(id as u8)))
        .and_then(|p| p.keys().into_iter().find(|&k| u16::from(k) != id))
        .map(u32::from);
    let reserved: BTreeSet<_> = custom_pairs(&state).flatten().collect();
    let available = |code: u32| {
        !reserved.contains(&(code as u16))
            && state.number(function(code as u16)) == Some(NONE.into())
            && choices.iter().any(|&(n, _)| n == code)
    };
    let target = existing
        .map(|v| u32::from(v.0))
        .or_else(|| preferred.filter(|&k| available(k)))
        .or_else(|| choices.iter().map(|v| v.0).find(|&k| available(k)))
        .or_else(|| choices.first().map(|c| c.0));
    let Some(target) = target else { return state };
    let modes = Choice::list(&[
        (0, source_label!("device.socd.both")),
        (1, source_label!("device.snap.neither")),
        (2, source_label!("via.socd.first")),
        (3, source_label!("via.socd.second")),
        (4, source_label!("device.snap.last")),
    ]);
    let field = |item| Setting::Magnetic(id, item);
    state = state
        .with(
            field(Magnetic::SocdPartner),
            Input::choice(target, &Choice::list(&choices)),
        )
        .with(
            field(Magnetic::Socd),
            Input::choice(existing.map_or(4, |v| v.1), &modes),
        )
        .with(
            field(Magnetic::SocdBottom),
            Input::Toggle(existing.is_some_and(|v| v.2)),
        );
    state
}

/// Shape a draft without reading HID. When switching back to the original
/// function, recover the original fields rather than their defaults.
pub(crate) fn reshape(stored: &Settings, changed: Setting, mut draft: Settings) -> Settings {
    let Setting::Magnetic(id, parameter) = changed else {
        return draft;
    };
    let full = Setting::Magnetic(id, Magnetic::DksFull);
    if matches!(parameter, Magnetic::Actuation | Magnetic::DksFull)
        && let (
            Some(first),
            Some(Input::Range {
                value: second,
                max,
                step,
                ..
            }),
        ) = (
            draft.number(Setting::Magnetic(id, Magnetic::Actuation)),
            draft.input(full).cloned(),
        )
        && first >= second
    {
        draft.set(
            full,
            ngine_core::device::Value::Number((first + step).min(max)),
        );
    }
    if parameter != Magnetic::Function {
        return draft;
    }
    draft.retain(
        |s| !matches!(s,Setting::Magnetic(k,f) if id==k && f!=Magnetic::Function && own(s)),
    );
    if draft.number(changed) == stored.number(changed) {
        for (setting, input) in stored.switch(id).filter(|(s, _)| *s != changed && own(*s)) {
            draft = draft.with(setting, input.clone());
        }
        return draft;
    }
    match draft.number(changed) {
        Some(n) if n == u32::from(DKS) => {
            with_dks(draft, id, &dks::page().fresh(id as u8, DKS), None)
        }
        Some(n) if n == u32::from(SOCD) => with_socd(draft, id, None),
        _ => draft,
    }
}

impl Bank {
    pub(super) fn read(port: &mut dyn Port, slot: u8) -> Result<Self, Error> {
        let mut bank = Self::default();
        let mut total = None;
        loop {
            let offset = bank.items.len();
            let bytes = protocol::advanced_part(port, slot, offset as u8)?;
            if offset == 0 && bytes.is_empty() {
                return Ok(bank);
            }
            let mut page = Message::parse(&bytes)?;
            let entries = page.children(1)?;
            let start = page.number(2)?.unwrap_or(0) as usize;
            let count = page.number(3)?.ok_or(BAD)? as usize;
            if start != offset
                || count > CAPACITY
                || total.is_some_and(|old| old != count)
                || entries.len() > CHUNK
                || offset + entries.len() > count
                || (count > offset && entries.is_empty())
            {
                return Err(BAD);
            }
            for tag in 1..=3 {
                page.remove(tag)
            }
            if offset == 0 {
                bank.header = page
            } else if bank.header != page {
                return Err(BAD);
            }
            bank.items.extend(entries);
            if bank.items.len() == count {
                break;
            }
            total = Some(count);
        }
        validate(&bank.items)?;
        Ok(bank)
    }

    pub(super) fn describe(&self, mut state: Settings, keys: &Keys, version: [u8; 3]) -> Settings {
        for (name, tag) in [("DKS", 1), ("SOCD", 5)] {
            let count = self
                .items
                .iter()
                .filter(|item| kind(item) == Ok(tag))
                .count();
            state.details.push((name.into(), count.to_string()));
        }
        if version < [2, 5, 0] {
            return state;
        }
        let mut enabled: BTreeSet<_> = keys
            .keys()
            .copied()
            .filter(|&id| dks::page().keys.contains(&(id as u8)))
            .collect();
        let mut pairs = Vec::new();
        let mut actions = Vec::new();
        for item in &self.items {
            let Ok((cell, 0)) = position(item) else {
                continue;
            };
            let owner = key_for(keys, cell).filter(|k| enabled.contains(k));
            let Ok(tag) = kind(item) else { continue };
            let Ok(Some(payload)) = item.child(tag) else {
                continue;
            };
            let partner = if matches!(tag, 4 | 5) {
                paired(&payload).ok().and_then(|n| key_for(keys, n))
            } else {
                None
            };
            if let Some(key) = owner {
                if tag == 1
                    && let Ok((extra, full)) = dks::decode(&payload)
                    && full.is_none_or(|n| (1..400).contains(&n))
                {
                    actions.push((key, extra, full));
                    continue;
                }
                if tag == 5
                    && version >= SOCD_FROM
                    && let Some(other) = partner
                    && enabled.contains(&other)
                    && let Ok(Some(mode @ 0..=4)) = payload.number(2)
                    && let Ok(bottom) = payload.number(3).and_then(|n| flag(n.unwrap_or(0)))
                {
                    pairs.push((key, (other, mode, bottom)));
                    continue;
                }
                enabled.remove(&key);
            }
            if let Some(other) = partner {
                enabled.remove(&other);
            }
        }
        for &id in &enabled {
            let mode = if actions.iter().any(|v| v.0 == id) {
                DKS
            } else if pairs.iter().any(|v| v.0 == id) {
                SOCD
            } else {
                NONE
            };
            state = state.with(
                function(id),
                selector(mode, version >= SOCD_FROM && enabled.len() > 1),
            );
        }
        for (id, extra, full) in actions {
            state = with_dks(state, id, &extra, full)
        }
        for (id, pair) in pairs {
            state = with_socd(state, id, Some(pair))
        }
        state
    }

    pub(super) fn edit(
        &self,
        keys: &Keys,
        ids: BTreeSet<u16>,
        saved: &Settings,
        draft: &Settings,
        version: [u8; 3],
    ) -> Result<Self, Error> {
        let mut next = self.clone();
        for id in ids {
            let address = *keys.get(&id).ok_or(BAD)?;
            let index = next
                .items
                .iter()
                .position(|item| position(item) == Ok((address, 0)));
            let mut item = if let Some(i) = index {
                next.items.remove(i)
            } else {
                let mut new = Message::default();
                new.add(8, address);
                new.add(9, 0);
                new
            };
            let old = saved.number(function(id)).ok_or(Error::ChangedMeanwhile)?;
            if index.is_some() != (old != 0) {
                return Err(Error::ChangedMeanwhile);
            }
            let mode = draft.number(function(id)).ok_or(Error::Unavailable)?;
            let (field, body) = if mode == 0 {
                continue;
            } else if mode == u32::from(DKS) {
                let body = item.child(1)?.unwrap_or_default();
                if version < DKS_DEPTH
                    && draft
                        .number(Setting::Magnetic(id, Magnetic::DksFull))
                        .is_some()
                {
                    return Err(Error::Unavailable);
                }
                (
                    1,
                    dks::encode(body, id, saved, draft, Scale::for_firmware(version))?,
                )
            } else if mode == u32::from(SOCD) && version >= SOCD_FROM {
                let number = |field| draft.number(Setting::Magnetic(id, field)).ok_or(BAD);
                let partner = u16::try_from(number(Magnetic::SocdPartner)?).map_err(|_| BAD)?;
                let priority = number(Magnetic::Socd)?;
                if partner == id
                    || priority > 4
                    || draft.number(function(partner)) != Some(NONE.into())
                {
                    return Err(Error::Unavailable);
                }
                let mut body = item.child(5)?.unwrap_or_default();
                body.set(1, *keys.get(&partner).ok_or(BAD)?);
                body.set(2, priority);
                body.set(
                    3,
                    u32::from(
                        draft
                            .is_on(Setting::Magnetic(id, Magnetic::SocdBottom))
                            .ok_or(BAD)?,
                    ),
                );
                (5, body.ordered())
            } else {
                return Err(Error::OtherModel);
            };
            item.remove(1);
            item.remove(5);
            item.append(field, &body);
            next.items
                .insert(index.unwrap_or(next.items.len()), item.ordered());
        }
        validate(&next.items)?;
        Ok(next)
    }

    pub(super) fn packets(&self) -> Result<Vec<Vec<u8>>, Error> {
        // Wootility stages the active table with flags zero. The separate
        // Feature save names the destination slot only after all pages.
        if self.items.is_empty() {
            if self.header != Message::default() {
                return Err(Error::Unavailable);
            }
            return Ok(vec![frame(0x18, 0, &Message::default())?]);
        }
        self.items
            .chunks(CHUNK)
            .enumerate()
            .map(|(page, items)| {
                let mut message = self.header.clone();
                for item in items {
                    message.append(1, item)
                }
                message.add(2, (page * CHUNK) as u32);
                message.add(3, self.items.len() as u32);
                frame(0x18, 0, &message.ordered())
            })
            .collect()
    }

    pub(super) fn commit(&self, port: &mut dyn Port, slot: u8) -> Result<(), Error> {
        protocol::save_advanced(port, slot)?;
        port.pause(std::time::Duration::from_millis(35));
        if protocol::active(port)? != slot || Self::read(port, slot)? != *self {
            return Err(Error::NotConfirmed);
        }
        Ok(())
    }
}
