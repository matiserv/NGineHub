//! MCHOSE GLW. Read the actual factory map for every connection instead of
//! sharing a key-number table between models or with the QHW family.
use super::*;
use ngine_core::{
    config::Rgb,
    device::{Profiles, key_name},
};
use std::collections::{BTreeMap, BTreeSet};

fn transfer(
    bus: &mut dyn Link,
    cmd: u8,
    at: usize,
    size: usize,
    data: &[u8],
) -> Result<Vec<u8>, Error> {
    if size > 56 || (!data.is_empty() && data.len() != size) || at > 65535 {
        return Err(BAD);
    }
    let mut packet = [0u8; 64];
    packet[0] = 0x55;
    packet[1] = cmd;
    packet[4] = size as u8;
    packet[5..7].copy_from_slice(&(at as u16).to_le_bytes());
    packet[8..8 + data.len()].copy_from_slice(data);
    packet[3] = packet[4..].iter().copied().fold(0, u8::wrapping_add);
    let response = bus.exchange(&packet)?;
    if response.len() != 64 || response[..3] != [0xaa, cmd, 0] || response[5..8] != packet[5..8] {
        return Err(BAD);
    }
    let got = usize::from(response[4]);
    if got > size
        || (got != size && cmd != 3)
        || response[3]
            != response[4..8 + got]
                .iter()
                .copied()
                .fold(0, u8::wrapping_add)
    {
        return Err(BAD);
    }
    if !data.is_empty() && response[8..8 + size] != *data {
        return Err(Error::NotConfirmed);
    }
    Ok(response[8..8 + got].to_vec())
}

fn read(bus: &mut dyn Link, cmd: u8, base: usize, len: usize) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::with_capacity(len);
    for at in (0..len).step_by(56) {
        bytes.extend(transfer(bus, cmd, base + at, (len - at).min(56), &[])?);
    }
    Ok(bytes)
}

fn update(bus: &mut dyn Link, cmd: u8, base: usize, old: &[u8], new: &[u8]) -> Result<(), Error> {
    if old == new {
        return Ok(());
    }
    let write = match cmd {
        4 => 14,
        5 => 6,
        0xa0 => 0xa1,
        10 => 11,
        _ => return Err(BAD),
    };
    if old.len() < 56 || old.len() != new.len() || read(bus, cmd, base, old.len())? != old {
        return Err(Error::ChangedMeanwhile);
    }
    for start in (0..old.len()).step_by(56) {
        let at = start.min(old.len() - 56);
        let section = &new[at..at + 56];
        if old[at..at + 56] != *section {
            transfer(bus, write, base + at, 56, section)?;
        }
    }
    if read(bus, cmd, base, old.len())? != new {
        return Err(Error::NotConfirmed);
    }
    Ok(())
}

fn identity(bus: &mut dyn Link) -> Result<u16, Error> {
    let info = read(bus, 3, 0, 56)?;
    let chip = info.get(22..).ok_or(BAD)?.split(|&x| x == 0).next();
    if chip != Some(&b"GL8KH-PRO"[..]) {
        return Err(Error::OtherModel);
    }
    let version = u16::from_le_bytes([info[0], info[1]]);
    if version == 0 || version == 65535 {
        return Err(BAD);
    }
    Ok(version)
}

fn order(bus: &mut dyn Link) -> Result<Vec<u8>, Error> {
    let data = read(bus, 4, 0, 56)?;
    let mut indices = data[2..6].to_vec();
    indices.sort_unstable();
    if indices != [0, 1, 2, 3] || !(1..=4).contains(&data[1]) || data[0] >= data[1] {
        return Err(BAD);
    }
    Ok(data)
}

pub(super) fn profile(bus: &mut dyn Link, number: u8) -> Result<(), Error> {
    identity(bus)?;
    let before = order(bus)?;
    if !(1..=before[1]).contains(&number) {
        return Err(Error::EmptyProfile);
    }
    let mut next = before.clone();
    next[0] = number - 1;
    update(bus, 4, 0, &before, &next)
}

fn keys(data: &[u8]) -> BTreeMap<u16, usize> {
    let mut keys = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    for (slot, key) in data.as_chunks::<3>().0.iter().take(128).enumerate() {
        if let [0x10, 0, hid] = key
            && key_name(*hid) != "?"
        {
            let id = u16::from(*hid);
            if keys.insert(id, slot).is_some() {
                ambiguous.insert(id);
            }
        }
    }
    keys.retain(|id, _| !ambiguous.contains(id));
    keys
}

fn scale(code: u8) -> Option<u32> {
    match code & 3 {
        0 => Some(1),
        1 => Some(2),
        2 => Some(10),
        _ => None,
    }
}

fn distance(record: &[u8], offset: usize) -> u32 {
    1 + u32::from(record[offset]) + 256 * u32::from(record[offset + 1] & 1)
}

fn replace(record: &mut [u8], offset: usize, steps: u32) -> Result<(), Error> {
    if !(1..=512).contains(&steps) {
        return Err(BAD);
    }
    let raw = steps - 1;
    record[offset] = raw as u8;
    record[offset + 1] = (record[offset + 1] & !1) | ((raw >> 8) as u8);
    Ok(())
}

fn add_key(mut current: Settings, id: u16, r: &[u8]) -> Settings {
    let field = |f| Setting::Magnetic(id, f);
    let actuation = distance(r, 2);
    if r[0] >> 4 != 10 || r[1] & 15 > 2 || !(10..=340).contains(&actuation) {
        return current;
    }
    current = current
        .with(
            field(Magnetic::Actuation),
            Input::range(actuation, 10..=340, 1, Unit::Travel),
        )
        .with(field(Magnetic::Rapid), Input::Toggle(r[1] & 15 != 0))
        .with(field(Magnetic::Continuous), Input::Toggle(r[1] & 15 == 2));
    for (i, speed, dead, shift) in [
        (4, Magnetic::Press, Magnetic::Top, 3),
        (6, Magnetic::Release, Magnetic::Bottom, 1),
    ] {
        let edge = u32::from(r[i + 1] >> 1);
        if edge <= 50 {
            current = current.with(field(dead), Input::range(edge, 0..=50, 1, Unit::Travel));
        }
        if let Some(scale) = scale(r[3] >> shift) {
            let steps = distance(r, i);
            let max = if scale == 1 { 340 } else { 500 };
            if (2..=max).contains(&steps) && steps.is_multiple_of(scale) {
                current = current.with(
                    field(speed),
                    Input::range(
                        steps / scale,
                        2u32.div_ceil(scale)..=max / scale,
                        1,
                        Unit::Travel,
                    ),
                );
            }
        }
    }
    current
}

fn patch_key(id: u16, field: Magnetic, record: &mut [u8], after: &Settings) -> Result<(), Error> {
    let k = |field| Setting::Magnetic(id, field);
    let number = || after.number(k(field)).ok_or(BAD);
    match field {
        Magnetic::Actuation => replace(record, 2, number()?)?,
        Magnetic::Press => replace(record, 4, number()? * scale(record[3] >> 3).ok_or(BAD)?)?,
        Magnetic::Release => replace(record, 6, number()? * scale(record[3] >> 1).ok_or(BAD)?)?,
        Magnetic::Top | Magnetic::Bottom => {
            let i = if field == Magnetic::Top { 5 } else { 7 };
            record[i] = (record[i] & 1) | ((number()? as u8) << 1);
        }
        Magnetic::Rapid | Magnetic::Continuous => {
            let on = after.is_on(k(Magnetic::Rapid)).ok_or(BAD)?;
            let full = after.is_on(k(Magnetic::Continuous)).ok_or(BAD)?;
            if !on && full && field == Magnetic::Continuous {
                return Err(BAD);
            }
            record[1] = (record[1] & 0xf0) | if on { 1 + u8::from(full) } else { 0 };
        }
        _ => return Err(BAD),
    }
    Ok(())
}

pub(super) fn settings(bus: &mut dyn Link, change: Change<'_>) -> Result<Settings, Error> {
    let version = identity(bus)?;
    let table = order(bus)?;
    let bank = table[2 + usize::from(table[0])];
    let index = usize::from(bank);
    let config = read(bus, 5, 64 * index, 64)?;
    let keys = keys(&read(bus, 7, 0, 512)?);
    if keys.is_empty() {
        return Err(Error::OtherModel);
    }
    let ranges = read(bus, 0xa0, 1024 * index, 1024)?;
    let colors = read(bus, 10, 512 * index, 512)?;
    let mut state = Settings::new(Storage::Device, Origin::Device);
    state.profiles = Some(Profiles {
        active: table[0] + 1,
        count: table[1],
    });
    state.physical_profile = Some(bank.into());
    state.details.push(("FW".into(), format!("{version:x}")));
    if let Some(rate) = match config[4] & 15 {
        1 => Some(8000),
        2 => Some(4000),
        3 => Some(2000),
        4 => Some(1000),
        _ => None,
    } {
        state = state.with(Setting::PollingRate, Input::choice(rate, &rates()));
    }
    for (bit, key) in [
        (1, Setting::LockWindowsKey),
        (2, Setting::LockAltTab),
        (4, Setting::LockAltF4),
    ] {
        state = state.with(key, Input::Toggle(config[6] & bit != 0));
    }
    state = state.with(
        Setting::Debounce,
        Input::range((config[7] >> 5).into(), 0..=7, 1, Unit::Level),
    );
    if config[9] <= 100 && config[10] <= 4 {
        state = state
            .with(
                Setting::Brightness,
                Input::range(config[9].into(), 0..=100, 1, Unit::Percent),
            )
            .with(
                Setting::Speed,
                Input::range((4 - config[10]).into(), 0..=4, 1, Unit::Level),
            )
            .with(
                Setting::Colour(1),
                Input::Colour(Rgb(config[14], config[15], config[16])),
            );
    }
    for (&id, &slot) in &keys {
        state = add_key(state, id, &ranges[slot * 8..slot * 8 + 8]);
        let pos = slot * 3;
        state = state.with(
            Setting::KeyColour(id as u8),
            Input::Colour(Rgb(colors[pos], colors[pos + 1], colors[pos + 2])),
        );
    }
    if order(bus)? != table {
        return Err(Error::ChangedMeanwhile);
    }
    let Some((before, after)) = change else {
        return Ok(state);
    };
    if !state.same_profile(before) {
        return Err(Error::ChangedMeanwhile);
    }
    let (mut new_cfg, mut new_travel, mut new_colors) =
        (config.clone(), ranges.clone(), colors.clone());
    for s in after.changed_from(before) {
        if state.value(s) != before.value(s) || state.value(s).is_none() {
            return Err(Error::ChangedMeanwhile);
        }
        let value = || after.number(s).ok_or(BAD);
        match s {
            Setting::Magnetic(id, field) => {
                let at = keys.get(&id).ok_or(BAD)? * 8;
                patch_key(id, field, &mut new_travel[at..at + 8], after)?;
            }
            Setting::PollingRate => {
                new_cfg[4] = (config[4] & 0xf0)
                    | match value()? {
                        8000 => 1,
                        4000 => 2,
                        2000 => 3,
                        1000 => 4,
                        _ => return Err(BAD),
                    }
            }
            Setting::LockWindowsKey | Setting::LockAltTab | Setting::LockAltF4 => {
                let mask = if s == Setting::LockWindowsKey {
                    1
                } else if s == Setting::LockAltTab {
                    2
                } else {
                    4
                };
                if after.is_on(s).ok_or(BAD)? {
                    new_cfg[6] |= mask;
                } else {
                    new_cfg[6] &= !mask;
                }
            }
            Setting::Brightness => new_cfg[9] = value()? as u8,
            Setting::Speed => new_cfg[10] = 4 - value()? as u8,
            Setting::Debounce => new_cfg[7] = (config[7] & 31) | ((value()? as u8) << 5),
            Setting::Colour(1) | Setting::KeyColour(_) => {
                let Rgb(r, g, b) = after.colour(s).ok_or(BAD)?;
                if let Setting::KeyColour(id) = s {
                    let at = keys.get(&u16::from(id)).ok_or(BAD)? * 3;
                    new_colors[at..at + 3].copy_from_slice(&[r, g, b]);
                } else {
                    new_cfg[14..17].copy_from_slice(&[r, g, b]);
                }
            }
            _ => return Err(BAD),
        }
    }
    for (command, old, new) in [
        (5, &config, &new_cfg),
        (0xa0, &ranges, &new_travel),
        (10, &colors, &new_colors),
    ] {
        if old != new {
            if order(bus)? != table {
                return Err(Error::ChangedMeanwhile);
            }
            update(bus, command, index * old.len(), old, new)?;
        }
    }
    settings(bus, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editing_one_threshold_preserves_precision_dead_zones_and_other_flags() {
        let mut record = [0xa3, 0xe2, 0x80, 0x2e, 0x22, 0x4c, 0x77, 0x6a];
        let original = record;
        replace(&mut record, 4, 300).unwrap();
        assert_eq!(distance(&record, 4), 300);
        assert_eq!(record[5] >> 1, original[5] >> 1);
        assert_eq!(record[..4], original[..4]);
        assert_eq!(record[6..], original[6..]);
    }
    #[test]
    fn ambiguous_factory_usages_do_not_alias_other_slots() {
        let source = [16, 0, 5, 16, 0, 8, 16, 0, 5, 0xf0, 0, 9];
        assert_eq!(keys(&source), BTreeMap::from([(8, 1)]));
    }
}
