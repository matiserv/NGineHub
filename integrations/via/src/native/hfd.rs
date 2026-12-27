//! AULA MINI60HE MAX. The receiver has shorter packets and needs pacing.
//! These are profile writes, never live RGB frames.
use super::*;
use ngine_core::{config::Rgb, keys::KEYS, t};
use std::{sync::Arc, thread, time::Duration};

const INFO: u8 = 0x10;
const GAME: u8 = 0x11;
const BASE: u8 = 0x12;
const LIGHT: u8 = 0x13;
const CUSTOM: u8 = 0x14;
const FN: u8 = 0x16;
const TRAVEL: u8 = 0x17;

fn size(command: u8) -> Result<usize, Error> {
    match command {
        INFO | GAME => Ok(56),
        LIGHT => Ok(16),
        BASE | FN | CUSTOM => Ok(512),
        TRAVEL => Ok(1024),
        _ => Err(BAD),
    }
}

struct Hfd<'a> {
    link: &'a mut dyn Link,
    wireless: bool,
}

impl Hfd<'_> {
    fn block(&mut self, command: u8, write: Option<&[u8]>) -> Result<Vec<u8>, Error> {
        let length = size(command)?;
        if write.is_some_and(|p| command == INFO || p.len() != length) {
            return Err(BAD);
        }
        let code = command + if write.is_some() { 16 } else { 0 };
        let chunk = if self.wireless { 24 } else { 56 };
        let mut block = vec![];
        for offset in (0..length).step_by(chunk) {
            let count = (length - offset).min(chunk);
            let [lo, hi] = (offset as u16).to_le_bytes();
            let mut request = vec![
                0xaa,
                code,
                count as u8,
                lo,
                hi,
                0,
                u8::from(offset + count == length),
                0,
            ];
            if let Some(page) = write {
                request.extend_from_slice(&page[offset..offset + count]);
            }
            request.resize(8 + chunk, 0);
            self.link.send(&request)?;
            let mut reply = self.link.receive()?;
            for _ in 0..4 {
                if reply.first() != Some(&0xfa) {
                    break;
                }
                reply = self.link.receive()?;
            }
            if reply.len() != chunk + 8 || reply[0] != 0x55 || reply[1..5] != request[1..5] {
                return Err(BAD);
            }
            block.extend_from_slice(&reply[8..8 + count]);
            if self.wireless {
                thread::sleep(Duration::from_millis(26));
            }
        }
        Ok(block)
    }

    fn identity(&mut self) -> Result<Vec<u8>, Error> {
        let info = self.block(INFO, None)?;
        if info[4..6] != [0x45, 0x0c]
            || !matches!(&info[6..8], [0xa1, 0x80] | [0xfc, 0xfe])
            || info[8..10] != [0x53, 1]
        {
            return Err(Error::OtherModel);
        }
        Ok(info)
    }

    fn persist(&mut self, command: u8, before: &[u8], after: &[u8]) -> Result<(), Error> {
        if before == after {
            return Ok(());
        }
        self.identity()?;
        if self.block(command, None)? != before {
            return Err(Error::ChangedMeanwhile);
        }
        self.block(command, Some(after))?;
        if command == CUSTOM {
            thread::sleep(Duration::from_millis(300));
        }
        if self.block(command, None)? != after {
            return Err(Error::NotConfirmed);
        }
        Ok(())
    }
}

fn key(record: &[u8]) -> Option<u8> {
    match *record {
        [2, 0, id, 0] if KEYS.iter().any(|key| key.hid == id && id != 240) => Some(id),
        _ => None,
    }
}

fn number(record: &[u8], index: usize) -> u32 {
    u16::from_le_bytes([record[index], record[index + 1]]).into()
}

fn thresholds(mut settings: Settings, slot: u8, record: &[u8]) -> Settings {
    let actuation = number(record, 2);
    if record[0] == 0 || !(10..=380).contains(&actuation) {
        return settings;
    }
    let k = |field| Setting::Magnetic(256 + u16::from(slot), field);
    settings = settings.with(
        k(Magnetic::Actuation),
        Input::range(actuation, 10..=380, 1, Unit::Travel),
    );
    let (a, b) = (number(record, 4), number(record, 6));
    if (a, b) == (0, 0) || ((2..=200).contains(&a) && (2..=200).contains(&b)) {
        let range = |n| Input::range(if n == 0 { 10 } else { n }, 2..=200, 1, Unit::Travel);
        settings = settings
            .with(k(Magnetic::Rapid), Input::Toggle(a != 0))
            .with(k(Magnetic::Continuous), Input::Toggle(record[1] & 1 == 1))
            .with(k(Magnetic::Press), range(a))
            .with(k(Magnetic::Release), range(b));
    }
    settings
}

fn patch_travel(
    before: &Settings,
    after: &Settings,
    id: u16,
    field: Magnetic,
    record: &mut [u8],
) -> Result<(), Error> {
    let k = |field| Setting::Magnetic(id, field);
    let num = |field| after.number(k(field)).ok_or(BAD);
    let set =
        |r: &mut [u8], at: usize, n: u32| r[at..at + 2].copy_from_slice(&(n as u16).to_le_bytes());
    match field {
        Magnetic::Actuation => set(record, 2, num(field)?),
        Magnetic::Continuous => {
            record[1] = (record[1] & !1) | u8::from(after.is_on(k(field)).ok_or(BAD)?)
        }
        Magnetic::Rapid | Magnetic::Press | Magnetic::Release => {
            for (at, f) in [(4, Magnetic::Press), (6, Magnetic::Release)] {
                if before.number(k(f))
                    != Some(if number(record, at) == 0 {
                        10
                    } else {
                        number(record, at)
                    })
                    && number(record, at) != num(f)?
                {
                    return Err(Error::ChangedMeanwhile);
                }
                let speed = if after.is_on(k(Magnetic::Rapid)) == Some(true) {
                    num(f)?
                } else {
                    if field != Magnetic::Rapid {
                        return Err(Error::Unavailable);
                    }
                    0
                };
                set(record, at, speed);
            }
        }
        _ => return Err(BAD),
    }
    Ok(())
}

pub(super) fn settings(
    link: &mut dyn Link,
    wireless: bool,
    change: Change<'_>,
) -> Result<Settings, Error> {
    let mut bus = Hfd { link, wireless };
    let info = bus.identity()?;
    let game = bus.block(GAME, None)?;
    let light = bus.block(LIGHT, None)?;
    let custom = bus.block(CUSTOM, None)?;
    let base = bus.block(BASE, None)?;
    let fn_keys = bus.block(FN, None)?;
    let travel = bus.block(TRAVEL, None)?;
    let mut state = Settings::new(Storage::Device, Origin::Device);
    state.details.push(("FW".into(), "1.53".into()));
    state.notice = Some(t!("via.aula.custom"));
    if wireless && info[17] <= 100 {
        state.battery_percent = Some(info[17]);
        state.charging = Some(info[18] != 0);
    }
    let locks = [
        Setting::LockWindowsKey,
        Setting::LockAltTab,
        Setting::LockAltF4,
    ];
    for (bit, s) in locks.into_iter().enumerate() {
        state = state.with(s, Input::Toggle(game[1] & (1 << bit) != 0));
    }
    for (s, index) in [
        (Setting::MacLayout, 6),
        (Setting::StabilityMode, 11),
        (Setting::AutoCalibration, 14),
    ] {
        if game[index] < 2 {
            state = state.with(s, Input::Toggle(game[index] != 0));
        }
    }
    for (s, index) in [(Setting::TopDeadZone, 8), (Setting::BottomDeadZone, 9)] {
        if game[index] <= 100 {
            state = state.with(
                s,
                Input::range(game[index].into(), 0..=100, 1, Unit::Travel),
            );
        }
    }
    if game[3] <= 30 {
        state = state.with(
            Setting::PowerSaveMinutes,
            Input::range(game[3].into(), 0..=30, 1, Unit::MinutesOrOff),
        );
    }
    if game[5] <= 6 {
        let rates = Choice::list(&[
            (0, "125 Hz"),
            (1, "250 Hz"),
            (2, "500 Hz"),
            (3, "1000 Hz"),
            (4, "2000 Hz"),
            (5, "4000 Hz"),
            (6, "8000 Hz"),
        ]);
        state = state.with(Setting::PollingRate, Input::choice(game[5].into(), &rates));
    }
    if !(1..=20).contains(&light[0]) || light[9] > 5 || light[10] > 5 {
        return Err(BAD);
    }
    state = state
        .with(
            Setting::Effect,
            Input::range(light[0].into(), 1..=20, 1, Unit::Level),
        )
        .with(
            Setting::Brightness,
            Input::range(light[9].into(), 0..=5, 1, Unit::Level),
        )
        .with(
            Setting::Speed,
            Input::range(light[10].into(), 0..=5, 1, Unit::Level),
        )
        .with(
            Setting::Colour(1),
            Input::Colour(Rgb(light[1], light[2], light[3])),
        )
        .with(Setting::RandomColour, Input::Toggle(light[8] != 0));
    let choices: Arc<[Choice]> = KEYS
        .iter()
        .filter(|k| k.hid != 240)
        .map(|k| Choice {
            value: k.hid.into(),
            label: ngine_core::device::key_name(k.hid),
        })
        .collect();
    let priorities = Choice::list(&[
        (1, t!("via.socd.first")),
        (2, t!("via.socd.second")),
        (3, t!("via.socd.last")),
        (4, t!("via.socd.cancel")),
    ]);
    for (index, entry) in base.as_chunks::<4>().0.iter().enumerate() {
        let slot = index as u8;
        if entry[0] == 11 && (1..=4).contains(&entry[1]) {
            state = state.with(
                Setting::Magnetic(256 + u16::from(slot), Magnetic::Socd),
                Input::choice(entry[1].into(), &priorities),
            );
        }
        let Some(id) = key(entry) else { continue };
        state = state.with(
            Setting::MatrixKey(0, 0, slot),
            Input::choice(id.into(), &choices),
        );
        if let Some(other) = key(&fn_keys[index * 4..index * 4 + 4]) {
            state = state.with(
                Setting::MatrixKey(1, 0, slot),
                Input::choice(other.into(), &choices),
            );
        }
        let pixel = &custom[index * 4..index * 4 + 4];
        state = state.with(
            Setting::MatrixColour(0, slot),
            Input::Colour(Rgb(pixel[1], pixel[2], pixel[3])),
        );
        state = thresholds(state, slot, &travel[index * 8..index * 8 + 8]);
    }
    let Some((before, after)) = change else {
        return Ok(state);
    };
    let mut next = game.clone();
    let mut effect = light.clone();
    let mut rgb = custom.clone();
    let mut main = base.clone();
    let mut secondary = fn_keys.clone();
    let mut limits = travel.clone();
    for setting in after.changed_from(before) {
        if state.value(setting).is_none() || state.value(setting) != before.value(setting) {
            return Err(Error::ChangedMeanwhile);
        }
        let value = || {
            after
                .number(setting)
                .ok_or(BAD)
                .and_then(|v| u8::try_from(v).map_err(|_| BAD))
        };
        let flag = || after.is_on(setting).map(u8::from).ok_or(BAD);
        match setting {
            Setting::PowerSaveMinutes => next[3] = value()?,
            Setting::PollingRate => next[5] = value()?,
            Setting::MacLayout => next[6] = flag()?,
            Setting::TopDeadZone => next[8] = value()?,
            Setting::BottomDeadZone => next[9] = value()?,
            Setting::StabilityMode => next[11] = flag()?,
            Setting::AutoCalibration => next[14] = flag()?,
            Setting::Effect => effect[0] = value()?,
            Setting::RandomColour => effect[8] = flag()?,
            Setting::Brightness => effect[9] = value()?,
            Setting::Speed => effect[10] = value()?,
            Setting::Colour(1) | Setting::MatrixColour(..) => {
                let Rgb(r, g, b) = after.colour(setting).ok_or(BAD)?;
                let target = if let Setting::MatrixColour(_, slot) = setting {
                    &mut rgb[usize::from(slot) * 4..]
                } else {
                    &mut effect[..]
                };
                target[1..4].copy_from_slice(&[r, g, b]);
            }
            Setting::MatrixKey(layer, _, slot) => {
                let map = if layer == 0 {
                    &mut main
                } else {
                    &mut secondary
                };
                let code = value()?;
                if key(&[2, 0, code, 0]).is_none() {
                    return Err(BAD);
                }
                map[usize::from(slot) * 4 + 2] = code;
            }
            Setting::Magnetic(id, Magnetic::Socd) => main[usize::from(id - 256) * 4 + 1] = value()?,
            Setting::Magnetic(id, field) => {
                let offset = usize::from(id - 256) * 8;
                patch_travel(before, after, id, field, &mut limits[offset..offset + 8])?;
            }
            _ => {
                let bit = locks.iter().position(|k| *k == setting).ok_or(BAD)?;
                next[1] = (next[1] & !(1 << bit)) | (flag()? << bit);
            }
        }
    }
    for (command, old, new) in [
        (GAME, &game, &next),
        (CUSTOM, &custom, &rgb),
        (LIGHT, &light, &effect),
        (BASE, &base, &main),
        (FN, &fn_keys, &secondary),
        (TRAVEL, &travel, &limits),
    ] {
        bus.persist(command, old, new)?;
    }
    settings(link, wireless, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    #[test]
    fn altering_activation_preserves_switch_type_flags_and_both_trigger_edges() {
        let mut record = [5, 0xa3, 150, 0, 12, 0, 20, 0];
        let before = thresholds(Settings::new(Storage::Device, Origin::Device), 2, &record);
        let mut after = before.clone();
        assert!(after.set(
            Setting::Magnetic(258, Magnetic::Actuation),
            Value::Number(380)
        ));
        patch_travel(&before, &after, 258, Magnetic::Actuation, &mut record).unwrap();
        assert_eq!(record, [5, 0xa3, 124, 1, 12, 0, 20, 0]);
    }
    #[test]
    fn protected_and_modified_bindings_are_not_replaced() {
        for code in [[0x0d, 0, 4, 0], [0xaf, 0, 4, 0], [2, 1, 4, 0], [2, 0, 4, 1]] {
            assert!(key(&code).is_none());
        }
        assert_eq!(key(&[2, 0, 4, 0]), Some(4));
    }
}
