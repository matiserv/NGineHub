//! M484. Both makes share a receiver ID. A transaction starts with both
//! identification pages and aborts on the first mismatch or missing answer.
use super::*;
use ngine_core::config::Rgb;
pub(super) const REDRAGON: &str = "Redragon K721WRB";
pub(super) const WRAITH: &str = "Wraith W75 V1";

fn identify(bus: &mut dyn Link) -> Result<&'static str, Error> {
    bus.send(&[0x0d])?;
    let mut pages = [String::new(), String::new()];
    for _ in 0..2 {
        let report = bus.receive()?;
        if report.len() != 63 || report[..3] != [13, 0, 0] || report[4] != 50 {
            return Err(BAD);
        }
        let page = pages.get_mut(report[3] as usize).ok_or(BAD)?;
        if !page.is_empty() {
            return Err(BAD);
        }
        let data = report[5..55].split(|&b| b == 0).next().ok_or(BAD)?;
        *page = std::str::from_utf8(data).map_err(|_| BAD)?.to_owned();
    }
    match (pages[0].as_str(), pages[1].as_str()) {
        ("M484,22,KB,FR,7272USZAXNHJHERGB,V1_13_00", "Aug 19 2024,13:42:28") => Ok(REDRAGON),
        ("M484,22,KB,ML,GM081XHERGB,V1.13.12", "Apr  9 2025,14:22:32") => Ok(WRAITH),
        _ => Err(Error::OtherModel),
    }
}

fn query(bus: &mut dyn Link, request: &[u8]) -> Result<Vec<u8>, Error> {
    let response = bus.exchange(request)?;
    if response.len() != 63 || response[..4] != [request[0], 0, 0, 0] {
        return Err(BAD);
    }
    Ok(response)
}

fn register(bus: &mut dyn Link, selector: u8, extra: &[u8], length: u8) -> Result<Vec<u8>, Error> {
    let mut request = vec![0x21, 0, 0, 0, if selector == 9 { 1 } else { 24 }, selector];
    request.extend(extra);
    let response = query(bus, &request)?;
    if response[4..6] != [length, selector] {
        return Err(BAD);
    }
    Ok(response[6..].to_vec())
}

fn switches(name: &str) -> Vec<(u16, u8)> {
    // Positions explicitly identified on both revisions. The Redragon knob
    // occupies the Wraith Delete slot, so never treat it as a Hall switch.
    let mut result = vec![(41, 0), (26, 46), (4, 68), (22, 69), (7, 70), (40, 80)];
    if name == WRAITH {
        result.extend([(76, 15), (74, 37), (75, 59), (78, 81)]);
    } else {
        result.extend([(73, 37), (76, 59), (75, 81), (78, 103)]);
    }
    result
}

pub(super) fn settings(bus: &mut dyn Link, change: Change<'_>) -> Result<Settings, Error> {
    let name = identify(bus)?;
    let status = query(bus, &[1])?;
    let limits = register(bus, 4, &[], 2)?;
    if status[18] & 1 != 0
        || limits[0] != 40
        || limits[3] != 0
        || !matches!(limits[1], 0 | 10)
        || limits[4] > 40
    {
        return Err(BAD);
    }
    let min = limits[4].max(1);
    let mut state = Settings::new(Storage::Device, Origin::Device);
    state.own_name = Some(name);
    let rate = register(bus, 9, &[], 2)?[0];
    let filter = register(bus, 10, &[0], 2)?[0];
    if !matches!(rate, 1 | 2 | 4 | 8) || filter > 7 {
        return Err(BAD);
    }
    state = state
        .with(
            Setting::PollingRate,
            Input::choice(u32::from(rate) * 1000, &rates()),
        )
        .with(
            Setting::Debounce,
            Input::range(filter.into(), 0..=7, 1, Unit::Level),
        );
    let modes = query(bus, &[10])?;
    let list = modes.get(5..5 + usize::from(modes[4])).ok_or(BAD)?;
    let [effects @ .., 0xa5, 0x5a, max_speed, max_light] = list else {
        return Err(BAD);
    };
    let lights = query(bus, &[7, 1])?;
    if lights[4] != 12 {
        return Err(BAD);
    }
    let mut fields = lights[5..17].to_vec();
    if !effects.contains(&fields[0]) || fields[1] > *max_light || fields[2] > *max_speed {
        return Err(BAD);
    }
    state = state
        .with(
            Setting::Brightness,
            Input::range(fields[1].into(), 0..=(*max_light).into(), 1, Unit::Level),
        )
        .with(
            Setting::Colour(1),
            Input::Colour(Rgb(fields[3], fields[4], fields[5])),
        );
    if fields[0] != 0 && fields[0] != 12 {
        state = state.with(
            Setting::Speed,
            Input::range(fields[2].into(), 0..=(*max_speed).into(), 1, Unit::Level),
        );
    }
    let changed = change.map(|(b, a)| a.changed_from(b)).unwrap_or_default();
    let mut writes = vec![];
    for (key, index) in switches(name) {
        let row = index / 22;
        let col = index % 22;
        let report = register(bus, 5, &[row, col], 4)?;
        let mode = report[0];
        if !matches!(mode, 0 | 12 | 13)
            || report[5..9] != [0; 4]
            || !(min..=40).contains(&report[1])
            || report[1] != report[2]
        {
            continue;
        }
        let k = |field| Setting::Magnetic(key, field);
        let input = |value: u8, first: u8, last: u8| {
            Input::range(
                u32::from(value) * 10,
                u32::from(first) * 10..=u32::from(last) * 10,
                10,
                Unit::Travel,
            )
        };
        state = state
            .with(k(Magnetic::Actuation), input(report[1], min, 40))
            .with(k(Magnetic::Rapid), Input::Toggle(mode != 0));
        if mode != 0 && (1..=20).contains(&report[3]) && (1..=20).contains(&report[4]) {
            state = state
                .with(k(Magnetic::Press), input(report[3], 1, 20))
                .with(k(Magnetic::Release), input(report[4], 1, 20));
        }
        if let Some((_, after)) = change
            && changed
                .iter()
                .any(|s| matches!(s,Setting::Magnetic(id,_) if *id==key))
        {
            let mut request = vec![0x21, 0, 0, 0, 24, mode];
            request.resize(28, 0);
            request[6 + col as usize] = 1 << row;
            request.extend(&report[1..9]);
            for field in [Magnetic::Actuation, Magnetic::Press, Magnetic::Release] {
                if !changed.contains(&k(field)) {
                    continue;
                }
                let steps = (after.number(k(field)).ok_or(BAD)? / 10) as u8;
                match field {
                    Magnetic::Actuation if (min..=40).contains(&steps) => {
                        request[28..30].fill(steps)
                    }
                    Magnetic::Press | Magnetic::Release
                        if (1..=20).contains(&steps)
                            && after.is_on(k(Magnetic::Rapid)) == Some(true) =>
                    {
                        request[5] = 13;
                        request[30 + usize::from(field == Magnetic::Release)] = steps;
                    }
                    _ => return Err(BAD),
                }
            }
            if changed.contains(&k(Magnetic::Rapid)) {
                request[5] = if after.is_on(k(Magnetic::Rapid)) == Some(true) {
                    13
                } else {
                    0
                };
            }
            writes.push(request);
        }
    }
    let Some((before, after)) = change else {
        return Ok(state);
    };
    if state.own_name != before.own_name
        || changed.iter().any(|s| state.value(*s) != before.value(*s))
    {
        return Err(Error::ChangedMeanwhile);
    }
    if changed.contains(&Setting::PollingRate) {
        let hz = after.number(Setting::PollingRate).ok_or(BAD)?;
        if !matches!(hz, 1000 | 2000 | 4000 | 8000) {
            return Err(BAD);
        }
        writes.push(vec![0x21, 0, 0, 0, 0, 9, 1, (hz / 1000) as u8]);
    }
    if changed.contains(&Setting::Debounce) {
        let level = after
            .number(Setting::Debounce)
            .filter(|n| *n <= 7)
            .ok_or(BAD)?;
        writes.push(vec![0x21, 0, 0, 0, 24, 10, 1, level as u8]);
    }
    if changed
        .iter()
        .any(|s| matches!(s, Setting::Brightness | Setting::Speed | Setting::Colour(1)))
    {
        fields[1] = after.number(Setting::Brightness).ok_or(BAD)? as u8;
        if let Some(value) = after.number(Setting::Speed) {
            fields[2] = value as u8;
        }
        let Rgb(r, g, b) = after.colour(Setting::Colour(1)).ok_or(BAD)?;
        fields[3..6].copy_from_slice(&[r, g, b]);
        let mut request = vec![7, 0, 0, 0, 14];
        request.extend(&fields);
        if matches!(fields[0], 4 | 15) && matches!(fields[9], 6 | 7) {
            request[14] -= 6;
        }
        request.extend([0, 0]);
        writes.push(request);
    }
    for packet in writes {
        let reply = query(bus, &packet)?;
        if packet[0] == 0x21 && reply[4..6] != [1, 0] {
            return Err(Error::NotConfirmed);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        if packet[0] == 7 && query(bus, &[7, 1])?[5..17] != fields {
            return Err(Error::NotConfirmed);
        }
    }
    settings(bus, None)
}
