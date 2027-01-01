//! MAD68 HE uses the VIA usage pair, but its vendor channel has different
//! commands. Never infer editable magnetic ranges from a zero limits reply.
pub(crate) mod axes;
use super::*;
use ngine_core::{config::Rgb, device::key_name};

fn query(bus: &mut dyn Link, data: &[u8], echo: usize) -> Result<Vec<u8>, Error> {
    let response = bus.exchange(data)?;
    if response.len() != 32 || response[..echo] != data[..echo] {
        return Err(BAD);
    }
    Ok(response)
}
fn number(data: &[u8], offset: usize) -> u32 {
    u16::from_be_bytes([data[offset], data[offset + 1]]).into()
}
fn limit(data: &[u8], at: usize, raw: u32) -> Option<Input> {
    let (max, min, step) = (number(data, at), number(data, at + 2), number(data, at + 4));
    if min == 0
        || max > 5000
        || max <= min
        || step == 0
        || !(min..=max).contains(&raw)
        || [min, max, step, raw].iter().any(|n| n % 10 != 0)
        || !(raw - min).is_multiple_of(step)
    {
        return None;
    }
    Some(Input::range(
        raw / 10,
        min / 10..=max / 10,
        step / 10,
        Unit::Travel,
    ))
}

fn version(bus: &mut dyn Link) -> Result<Vec<u8>, Error> {
    let protocol = query(bus, &[1], 1)?;
    if number(&protocol, 1) != 9 {
        return Err(Error::OtherModel);
    }
    let version = query(bus, &[2, 0x96, 0], 3)?;
    if version[5..7] == [0, 0] {
        return Err(Error::OtherModel);
    }
    Ok(version)
}

fn base_map(bus: &mut dyn Link) -> Result<Vec<u8>, Error> {
    let mut map = vec![];
    for offset in (0..150).step_by(28) {
        let length = (150 - offset).min(28);
        let bytes = query(bus, &[0x12, 0, offset as u8, length as u8], 4)?;
        map.extend_from_slice(&bytes[4..4 + length]);
    }
    Ok(map)
}

pub(super) fn settings(bus: &mut dyn Link, change: Change<'_>) -> Result<Settings, Error> {
    let version = version(bus)?;
    let mut state = Settings::new(Storage::Device, Origin::Device);
    state
        .details
        .push(("FW".into(), format!("{:x}.{:02x}", version[5], version[6])));
    let sleep = query(bus, &[2, 0x96, 0x26], 3)?;
    let light = query(bus, &[8, 0x41], 2)?;
    let rate = query(bus, &[2, 0x96, 0x46], 3)?;
    if let Some(hz) = [8000, 4000, 2000, 1000].get(rate[3] as usize) {
        state
            .details
            .push((Setting::PollingRate.label(), format!("{hz} Hz")));
    }
    state = state
        .with(
            Setting::PowerSaveMinutes,
            Input::range(sleep[3].into(), 0..=255, 1, Unit::MinutesOrOff),
        )
        .with(
            Setting::Colour(1),
            Input::Colour(Rgb(light[5], light[6], light[7])),
        )
        .with(Setting::RandomColour, Input::Toggle(light[9] != 0));
    let map = base_map(bus)?;
    let limits = query(bus, &[2, 0x96, 0x24], 3)?;
    let mut writes = vec![];
    let changed = change.map(|(b, a)| a.changed_from(b)).unwrap_or_default();
    for (index, code) in map.as_chunks::<2>().0.iter().enumerate() {
        let [0, key] = *code else {
            continue;
        };
        if key_name(key) == "?" || map.as_chunks::<2>().0.iter().filter(|k| *k == code).count() != 1
        {
            continue;
        }
        let (row, col) = ((index / 15) as u8, (index % 15) as u8);
        let travel = query(bus, &[2, 0x96, 3, row, col], 5)?;
        let rt = query(bus, &[2, 0x96, 7, row, col], 5)?;
        let k = |field| Setting::Magnetic(u16::from(key), field);
        let raw = number(&travel, 5);
        if let Some(point) = limit(&limits, 3, raw) {
            state = state.with(k(Magnetic::Actuation), point);
        } else if raw > 0 && raw <= 5000 && matches!(key, 4 | 7 | 22 | 26 | 20 | 41) {
            state.details.push((
                k(Magnetic::Actuation).label(),
                format!("{} mm", ngine_core::i18n::decimal(raw as f32 / 1000., 3)),
            ));
        }
        if let (Some(press), Some(release)) = (
            limit(&limits, 9, number(&rt, 8)),
            limit(&limits, 9, number(&rt, 6)),
        ) && rt[5] <= 1
        {
            state = state
                .with(k(Magnetic::Rapid), Input::Toggle(rt[5] == 1))
                .with(k(Magnetic::Press), press)
                .with(k(Magnetic::Release), release);
        }
        if let Some((_, after)) = change {
            let field = |f| -> Result<[u8; 2], Error> {
                Ok(((after.number(k(f)).ok_or(BAD)? * 10) as u16).to_be_bytes())
            };
            if changed.contains(&k(Magnetic::Actuation)) {
                let mut packet = vec![3, 0x96, 3, row, col];
                packet.extend(field(Magnetic::Actuation)?);
                writes.push(packet);
            }
            if [Magnetic::Rapid, Magnetic::Press, Magnetic::Release]
                .into_iter()
                .any(|f| changed.contains(&k(f)))
            {
                let mut packet = vec![
                    3,
                    0x96,
                    7,
                    row,
                    col,
                    u8::from(after.is_on(k(Magnetic::Rapid)).ok_or(BAD)?),
                ];
                packet.extend(field(Magnetic::Release)?);
                packet.extend(field(Magnetic::Press)?);
                writes.push(packet);
            }
        }
    }
    let Some((before, after)) = change else {
        return Ok(state);
    };
    if changed
        .iter()
        .any(|s| state.value(*s).is_none() || before.value(*s) != state.value(*s))
    {
        return Err(Error::ChangedMeanwhile);
    }
    if changed.contains(&Setting::PowerSaveMinutes) {
        writes.push(vec![
            3,
            0x96,
            0x26,
            after.number(Setting::PowerSaveMinutes).ok_or(BAD)? as u8,
        ]);
    }
    if changed.contains(&Setting::Colour(1)) || changed.contains(&Setting::RandomColour) {
        let Rgb(r, g, b) = after.colour(Setting::Colour(1)).ok_or(BAD)?;
        let rainbow = after.is_on(Setting::RandomColour).ok_or(BAD)?;
        writes.push(vec![
            7,
            0x41,
            light[2],
            0,
            light[4],
            r,
            g,
            b,
            light[8],
            rainbow.into(),
        ]);
    }
    for write in writes {
        query(bus, &write, if write[0] == 3 { 3 } else { 2 })?;
    }
    settings(bus, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_travel_or_rapid_write_without_valid_limits() {
        assert!(limit(&[0; 32], 3, 100).is_none());
        assert!(limit(&[0x0d, 0x48, 0, 100, 0, 50], 0, 150).is_some());
        assert!(limit(&[0x0d, 0x48, 0, 100, 0, 50], 0, 135).is_none());
    }
}
