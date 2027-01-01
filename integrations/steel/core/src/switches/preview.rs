//! Apex Pro TKL 2023 / Gen 3. Read one on-board file as a template.
//! Never send file creation, erase, validation or profile-selection commands.
//! Live overlays expire when the panel reads a different template.
use super::{PAIRS, Pair, SENSORS, table};
use crate::{
    boards::PROFILES,
    packet::Packet,
    settings::{ApexPreview, Reading, Values, Wire},
};
use ngine_core::{
    device::{
        Choice, Error, Identity, Input, Magnetic, Origin, Profiles, Setting, Settings, Storage,
        Unit, Value,
    },
    t,
};
use std::time::Duration;

const FILE_BYTES: usize = 12_500;
const BLOCK: usize = 500;
const CHECK: usize = 12_320;
const FEATURE: usize = 644;
const REPORT: usize = 64;
const SCHEMA: usize = 1080;
const PRIMARY: usize = 1084;
const SECOND: usize = 1306;
const AXIS: usize = 70;
const MODE: usize = 1446;
const SENSE: usize = 1516;
const PAIR_TABLE: usize = 2650;
const TAP: usize = 2700;

fn word(file: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        file[offset..offset + 4]
            .try_into()
            .expect("fixed file size"),
    )
}

// STM32 CRC peripheral, input is a sequence of little-endian 32-bit words.
fn checksum(file: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for offset in (0..CHECK).step_by(4) {
        crc ^= word(file, offset);
        for _ in 0..32 {
            let polynomial = if crc & 0x80000000 == 0 { 0 } else { 0x04c11db7 };
            crc = (crc << 1) ^ polynomial;
        }
    }
    crc
}

struct File {
    bank: u8,
    pid: u16,
    data: Vec<u8>,
}
impl File {
    fn read(wire: &mut dyn Wire, pid: u16, bank: u8) -> Result<Self, Error> {
        if !matches!(pid, 0x1628 | 0x1642)
            || !(1..=PROFILES).contains(&bank)
            || !wire.apex_channel(pid)
        {
            return Err(Error::Unavailable);
        }
        let mut data = vec![0; FILE_BYTES];
        for (page, out) in data.as_chunks_mut::<BLOCK>().0.iter_mut().enumerate() {
            let mut query = [0; 9];
            query[..3].copy_from_slice(&[0x83, 1, 0x80 + bank - 1]);
            query[3..5].copy_from_slice(&(BLOCK as u16).to_le_bytes());
            query[5..].copy_from_slice(&((page * BLOCK) as u32).to_le_bytes());
            wire.send(&Packet::feature(0, query).padded(FEATURE))?;
            wire.pause(Duration::from_millis(10));
            let r = wire.apex_reply()?;
            let payload = r.strip_prefix(&[0]).unwrap_or(&r);
            if payload.first() != Some(&0x83) || payload.len() > FEATURE {
                return Err(Error::UnexpectedReply);
            }
            // Byte 1 is variable, including FF on the last chunk.
            out.copy_from_slice(payload.get(2..2 + BLOCK).ok_or(Error::UnexpectedReply)?);
        }
        if checksum(&data) != word(&data, CHECK) || !(4..=8).contains(&word(&data, SCHEMA)) {
            return Err(Error::UnexpectedReply);
        }
        Ok(Self { bank, pid, data })
    }
    fn source(&self) -> String {
        format!(
            "apex:{:04x}:{}:{:08x}",
            self.pid,
            self.bank,
            word(&self.data, CHECK)
        )
    }
    fn secondary(&self) -> bool {
        self.pid == 0x1628
    }
    fn supports_pairs(&self) -> bool {
        self.secondary() && word(&self.data, SCHEMA) == 8
    }
    fn pairs(&self) -> Vec<Pair> {
        if !self.supports_pairs() {
            return Vec::new();
        }
        let mut seen = [false; 256];
        let mut pairs = Vec::with_capacity(PAIRS);
        for slot in 0..PAIRS {
            let at = PAIR_TABLE + slot * 5;
            let [a, b, mode] = [self.data[at], self.data[at + 1], self.data[at + 2]];
            if [a, b, mode] != [0; 3] {
                if !matches!(mode, 0..=3 | 128) {
                    return Vec::new();
                }
                for key in [a, b] {
                    if !SENSORS.contains(&key)
                        || std::mem::replace(&mut seen[usize::from(key)], true)
                    {
                        return Vec::new();
                    }
                }
            }
            pairs.push([a, b, mode])
        }
        pairs
    }
    fn reading(&self) -> Result<Reading, Error> {
        let levels = &table(self.pid).ok_or(Error::Unavailable)?.levels;
        let mut values = Values::default();
        for (i, key) in SENSORS.into_iter().enumerate() {
            let setting = |field| Setting::Magnetic(u16::from(key), field);
            for (field, offset) in [
                (Magnetic::Actuation, PRIMARY),
                (Magnetic::Secondary, SECOND),
            ] {
                if offset == SECOND && !self.secondary() {
                    continue;
                }
                let pair = [self.data[offset + i], self.data[offset + AXIS + i]];
                if let Some(position) = levels.iter().position(|v| *v == pair) {
                    values.set(setting(field), Value::Number(10 * (position as u32 + 1)))
                }
            }
            // Never replace Key Guard or other unrepresented modes with off.
            if let mode @ (0 | 2) = self.data[MODE + i] {
                values.set(setting(Magnetic::Rapid), Value::Toggle(mode == 2));
            }
            if let raw @ 1..=40 = self.data[SENSE + i] {
                values.set(setting(Magnetic::Press), Value::Number(raw.into()))
            }
        }
        let pairs = self.pairs();
        if self.supports_pairs() && self.data[TAP] <= 1 {
            values.set(Setting::RapidTap, Value::Toggle(self.data[TAP] == 1));
        }
        for &[a, _, mode] in &pairs {
            if a != 0 {
                values.set(
                    Setting::Magnetic(a.into(), Magnetic::Socd),
                    Value::Number(mode.into()),
                );
            }
        }
        if values.is_empty() {
            return Err(Error::UnexpectedReply);
        }
        Ok(Reading {
            values,
            profile: Some(self.bank),
            apex: Some(ApexPreview {
                source: self.source(),
                schema: word(&self.data, SCHEMA) as u8,
                pairs,
                ..Default::default()
            }),
            ..Default::default()
        })
    }

    fn keys(&self, field: Magnetic, wanted: &Values) -> Result<Packet, Error> {
        let mut frame = vec![0x38, 0, SENSORS.len() as u8];
        frame[1] = match field {
            Magnetic::Actuation | Magnetic::Secondary => 0x61,
            Magnetic::Rapid => 0x62,
            Magnetic::Press => 0x65,
            _ => return Err(Error::Unavailable),
        };
        let secondary = field == Magnetic::Secondary;
        if secondary && !self.secondary() {
            return Err(Error::Unavailable);
        }
        if frame[1] == 0x61 {
            frame.push(if secondary { 2 } else { 0 })
        }
        let levels = &table(self.pid).ok_or(Error::Unavailable)?.levels;
        for (i, key) in SENSORS.into_iter().enumerate() {
            frame.push(key);
            let option = Setting::Magnetic(u16::from(key), field);
            match field {
                Magnetic::Actuation | Magnetic::Secondary => {
                    let at = if secondary { SECOND } else { PRIMARY };
                    let mut pair = [self.data[at + i], self.data[at + AXIS + i]];
                    if let Some(travel) = wanted.number(option) {
                        if !(10..=400).contains(&travel) || !travel.is_multiple_of(10) {
                            return Err(Error::UnexpectedReply);
                        }
                        pair = *levels
                            .get((travel / 10 - 1) as usize)
                            .ok_or(Error::UnexpectedReply)?;
                    }
                    frame.extend(pair);
                }
                Magnetic::Rapid => {
                    let code = wanted
                        .is_on(option)
                        .map_or(self.data[MODE + i], |active| if active { 2 } else { 0 });
                    frame.push(code);
                }
                Magnetic::Press => {
                    let raw = wanted
                        .number(option)
                        .unwrap_or_else(|| self.data[SENSE + i].into());
                    frame.push(u8::try_from(raw).map_err(|_| Error::UnexpectedReply)?);
                }
                _ => return Err(Error::Unavailable),
            }
        }
        Ok(Packet::feature(0, frame).padded(FEATURE))
    }
    fn rapid_pairs(&self, wanted: &Values) -> Result<Packet, Error> {
        let pairs = self.pairs();
        if pairs.len() != PAIRS {
            return Err(Error::Unavailable);
        }
        let mut result = vec![0x38, 0x67, PAIRS as u8];
        for (slot, [a, b, mode]) in pairs.into_iter().enumerate() {
            let mode = wanted
                .number(Setting::Magnetic(a.into(), Magnetic::Socd))
                .unwrap_or(mode.into());
            if !matches!(mode, 0..=3 | 128) {
                return Err(Error::UnexpectedReply);
            }
            result.extend([slot as u8, a, b, mode as u8, 0, 0]);
        }
        Ok(Packet::write(0, result).padded(REPORT))
    }
}

const GLOBALS: [(Setting, Magnetic); 3] = [
    (Setting::ActuationPoint, Magnetic::Actuation),
    (Setting::RapidTrigger, Magnetic::Rapid),
    (Setting::RapidTriggerPress, Magnetic::Press),
];

/// A global control changes the represented switches, leaving raw modes
/// such as Key Guard intact. The global control is never a separate packet.
pub(super) fn reshape(changed: Setting, mut draft: Settings) -> Settings {
    if let Some((_, field)) = GLOBALS.into_iter().find(|&(key, _)| key == changed)
        && let Some(value) = draft.value(changed)
    {
        for key in SENSORS {
            draft.set(Setting::Magnetic(key.into(), field), value);
        }
    }
    draft
}

pub(super) fn describe(r: &Reading, preview: &ApexPreview) -> Settings {
    let mut s = Settings::new(Storage::UntilReconnected, Origin::Device);
    s.identity = Identity::Own(preview.source.clone());
    s.profiles = r.profile.map(|active| Profiles {
        active,
        count: PROFILES,
    });
    s.notice = Some(t!("steel.apex.preview"));
    s.details
        .push(("Apex".into(), format!("v{}", preview.schema)));
    let modes = Choice::list(&[
        (0, "0"),
        (1, "1"),
        (2, "2"),
        (3, "3"),
        (128, t!("steel.apex.both")),
    ]);
    for (setting, stored) in r.values.iter() {
        let value = preview.applied.get(setting).unwrap_or(stored);
        let input = match (setting, value) {
            (Setting::Magnetic(_, Magnetic::Actuation | Magnetic::Secondary), Value::Number(n)) => {
                Input::range(n, 10..=400, 10, Unit::Travel)
            }
            (Setting::Magnetic(_, Magnetic::Press), Value::Number(n)) => {
                Input::range(n, 1..=40, 1, Unit::Level)
            }
            (Setting::Magnetic(_, Magnetic::Socd), Value::Number(n)) => Input::choice(n, &modes),
            (Setting::Magnetic(_, Magnetic::Rapid) | Setting::RapidTap, Value::Toggle(flag)) => {
                Input::Toggle(flag)
            }
            _ => continue,
        };
        s = s.with(setting, input);
        if value != stored {
            s.persisted.push((setting, stored));
            s.not_reported.push(setting);
        }
    }
    for (all, field) in GLOBALS {
        let readings = SENSORS
            .iter()
            .filter_map(|&id| s.value(Setting::Magnetic(id.into(), field)))
            .collect::<Vec<_>>();
        let input = match super::most_common(&readings) {
            Some(Value::Toggle(enabled)) => Input::Toggle(enabled),
            Some(Value::Number(raw)) if field == Magnetic::Press => {
                Input::range(raw, 1..=40, 1, Unit::Level)
            }
            Some(Value::Number(raw)) => Input::range(raw, 10..=400, 10, Unit::Travel),
            _ => continue,
        };
        s = s.with(all, input);
    }
    for &[a, b, _] in &preview.pairs {
        if a == 0 {
            continue;
        }
        s.socd_pairs.push([a.into(), b.into()]);
        let label = format!("{} + {}", Magnetic::key(a.into()), Magnetic::key(b.into()));
        if let Some(mode) = s.number(Setting::Magnetic(a.into(), Magnetic::Socd)) {
            let name = if mode == 128 {
                t!("steel.apex.both").to_string()
            } else {
                mode.to_string()
            };
            s.details
                .push((label, format!("{} · {name}", t!("steel.apex.mode"))));
        }
    }
    s
}
pub(crate) fn load(wire: &mut dyn Wire, pid: u16, bank: u8) -> Result<Reading, Error> {
    File::read(wire, pid, bank)?.reading()
}

pub(crate) fn apply(
    wire: &mut dyn Wire,
    pid: u16,
    bank: u8,
    source: &str,
    wanted: &Values,
    changed: &[Setting],
) -> Result<Reading, Error> {
    let file = File::read(wire, pid, bank)?;
    if file.source() != source {
        return Err(Error::ChangedMeanwhile);
    }
    let mut r = file.reading()?;
    let preview = r.apex.as_ref().ok_or(Error::Unavailable)?;
    let mut check = describe(&r, preview);
    let mut overlay = Values::default();
    for (setting, value) in wanted.iter() {
        if check.value(setting).is_none()
            || !check.set(setting, value)
            || check.value(setting) != Some(value)
        {
            return Err(Error::UnexpectedReply);
        }
        if r.values.get(setting).is_some_and(|v| v != value) {
            overlay.set(setting, value);
        }
    }
    let mut frames = Vec::new();
    let mut fields = std::collections::BTreeSet::new();
    for &setting in changed {
        if wanted.get(setting).is_none() {
            return Err(Error::UnexpectedReply);
        }
        match setting {
            Setting::Magnetic(_, field) => {
                fields.insert(field);
            }
            Setting::RapidTap => {}
            Setting::ActuationPoint | Setting::RapidTrigger | Setting::RapidTriggerPress => {}
            _ => return Err(Error::Unavailable),
        }
    }
    // A profile may contain unknown or disabled sensors. Preserve all their
    // raw bytes. Only send complete tables whose changes passed validation.
    for field in fields {
        frames.push(if field == Magnetic::Socd {
            file.rapid_pairs(wanted)?
        } else {
            file.keys(field, wanted)?
        });
    }
    if changed.contains(&Setting::RapidTap) {
        let on = wanted
            .is_on(Setting::RapidTap)
            .ok_or(Error::UnexpectedReply)?;
        frames.push(Packet::write(0, [0x38, 0x66, u8::from(on)]).padded(REPORT));
    }
    if !changed.is_empty() && frames.is_empty() {
        return Err(Error::Unavailable);
    }
    for frame in frames {
        wire.send(&frame)?;
    }
    r.apex.as_mut().expect("parsed metadata").applied = overlay;
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Action, Adjustable, perform};
    struct Demo {
        image: Vec<u8>,
        sent: Vec<Packet>,
        ready: bool,
        prefix: bool,
        pid: u16,
    }
    impl Demo {
        fn new(pid: u16) -> Self {
            let mut image = vec![0; FILE_BYTES];
            image[SCHEMA] = 8;
            let levels = &table(pid).unwrap().levels;
            for i in 0..SENSORS.len() {
                for (offset, slot) in [(PRIMARY, 10), (SECOND, 23)] {
                    image[i + offset] = levels[slot][0];
                    image[i + offset + AXIS] = levels[slot][1];
                }
                image[MODE + i] = 2;
                image[SENSE + i] = 6;
            }
            image[MODE + 6] = 3;
            image[PAIR_TABLE..PAIR_TABLE + 3].copy_from_slice(&[4, 7, 3]);
            image[PAIR_TABLE + 15..PAIR_TABLE + 18].copy_from_slice(&[26, 22, 0x80]);
            let mut result = Self {
                image,
                sent: Vec::new(),
                ready: false,
                prefix: true,
                pid,
            };
            result.seal();
            result
        }
        fn seal(&mut self) {
            let check = checksum(&self.image);
            self.image[CHECK..CHECK + 4].copy_from_slice(&check.to_le_bytes());
        }
    }
    impl Wire for Demo {
        fn send(&mut self, p: &Packet) -> Result<(), Error> {
            // The profile upload and validation paths must never be reached.
            assert!(matches!(p.bytes[0], 0x83 | 0x38));
            self.ready = false;
            self.sent.push(p.clone());
            Ok(())
        }
        fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(None)
        }
        fn release(&self) -> u16 {
            0
        }
        fn pause(&mut self, d: Duration) {
            self.ready = d >= Duration::from_millis(10)
        }
        fn apex_channel(&self, pid: u16) -> bool {
            pid == self.pid
        }
        fn apex_reply(&mut self) -> Result<Vec<u8>, Error> {
            assert!(self.ready);
            let request = self.sent.last().unwrap();
            assert!(request.feature && request.raw().len() == 645);
            let offset = word(&request.bytes, 5) as usize;
            let mut result = vec![0x83, if offset == 12000 { 255 } else { 0 }];
            if self.prefix {
                result.insert(0, 0)
            }
            result.extend(&self.image[offset..offset + 500]);
            Ok(result)
        }
    }
    fn key(hid: u8, field: Magnetic) -> Setting {
        Setting::Magnetic(hid.into(), field)
    }
    #[test]
    fn read_profiles_without_selecting_or_erasing_memory() {
        assert_eq!(checksum(&vec![0; FILE_BYTES]), 0x2b76bc30);
        for pid in [0x1628, 0x1642] {
            let model = super::super::find(pid).unwrap();
            let mut wire = Demo::new(pid);
            wire.prefix = pid == 0x1628;
            let r = perform(model, &mut wire, &Action::SelectProfile(5)).unwrap();
            let s = model.describe(&r);
            assert_eq!(s.profiles.unwrap().active, 5);
            assert_eq!(s.number(key(26, Magnetic::Actuation)), Some(110));
            assert_eq!(
                s.number(key(26, Magnetic::Secondary)),
                (pid == 0x1628).then_some(240)
            );
            assert_eq!(s.value(Setting::RapidTap).is_some(), pid == 0x1628);
            assert_eq!(wire.sent.len(), 25);
            assert!(
                wire.sent
                    .iter()
                    .all(|p| p.bytes[..5] == [0x83, 1, 0x84, 0xf4, 1])
            );
            assert!(load(&mut wire, pid, 0).is_err());
            assert!(load(&mut wire, pid, 6).is_err());
            assert_eq!(wire.sent.len(), 25);
        }
        for pid in [0x1630, 0x1632] {
            let mut wire = Demo::new(pid);
            assert!(load(&mut wire, pid, 1).is_err());
            assert!(wire.sent.is_empty());
        }
    }

    #[test]
    fn rejected_crc_or_source_change_never_sends_a_live_frame() {
        let mut wire = Demo::new(0x1628);
        let first = load(&mut wire, 0x1628, 1).unwrap();
        wire.image[333] ^= 1;
        assert_eq!(load(&mut wire, 0x1628, 1), Err(Error::UnexpectedReply));
        wire.seal();
        assert_eq!(
            apply(
                &mut wire,
                0x1628,
                1,
                &first.apex.unwrap().source,
                &first.values,
                &[Setting::RapidTap]
            ),
            Err(Error::ChangedMeanwhile)
        );
        wire.image[SCHEMA] = 9;
        wire.seal();
        assert_eq!(load(&mut wire, 0x1628, 1), Err(Error::UnexpectedReply));
        assert!(wire.sent.iter().all(|p| p.bytes[0] == 0x83));
    }

    #[test]
    fn live_second_layer_preserves_the_others_and_tap_uses_output() {
        let model = super::super::find(0x1628).unwrap();
        let mut wire = Demo::new(0x1628);
        let r = perform(model, &mut wire, &Action::Read).unwrap();
        let before = model.describe(&r);
        let mut after = before.clone();
        let w = key(26, Magnetic::Secondary);
        assert!(after.set(w, Value::Number(320)));
        assert!(after.set(key(4, Magnetic::Socd), Value::Number(1)));
        assert!(after.set(Setting::RapidTap, Value::Toggle(true)));
        let apply = Action::ApexLive {
            bank: 1,
            source: r.apex.unwrap().source,
            wanted: Values::of(&after),
            changed: after.changed_from(&before),
        };
        wire.sent.clear();
        let result = perform(model, &mut wire, &apply).unwrap();
        let shown = model.describe(&result);
        assert_eq!(shown.number(w), Some(320));
        assert_eq!(shown.stored_value(w), Some(Value::Number(240)));
        assert_eq!(wire.sent.len(), 28);
        let live = &wire.sent[25..];
        assert_eq!(live[0].bytes[..4], [0x38, 0x61, 68, 2]);
        let records = &live[0].bytes[4..4 + 68 * 3];
        let levels = &table(0x1628).unwrap().levels;
        for &[key, high, low] in records.as_chunks::<3>().0 {
            assert_eq!([high, low], levels[if key == 26 { 31 } else { 23 }]);
        }
        assert_eq!(live[1].bytes[..9], [0x38, 0x67, 10, 0, 4, 7, 1, 0, 0]);
        assert_eq!(live[1].bytes[21..27], [3, 26, 22, 128, 0, 0]);
        assert!(live[1..].iter().all(|p| !p.feature && p.raw().len() == 65));
        assert_eq!(live[2].bytes[..3], [0x38, 0x66, 1]);
    }
    #[test]
    fn old_schema_does_not_expose_pairs_or_flatten_key_guard() {
        let mut wire = Demo::new(0x1628);
        wire.image[SCHEMA] = 7;
        wire.seal();
        let model = super::super::find(0x1628).unwrap();
        let first = load(&mut wire, 0x1628, 2).unwrap();
        let mut s = model.describe(&first);
        assert_eq!(s.value(Setting::RapidTap), None);
        assert_eq!(s.value(key(SENSORS[6], Magnetic::Rapid)), None);
        assert!(s.set(Setting::RapidTrigger, Value::Toggle(false)));
        s = model.reshape(Setting::RapidTrigger, s);
        let packet = File::read(&mut wire, 0x1628, 2)
            .unwrap()
            .keys(Magnetic::Rapid, &Values::of(&s))
            .unwrap();
        assert_eq!(packet.bytes[4 + 2 * 6], 3);
        assert_eq!(packet.bytes[4 + 2 * 7], 0);
    }
}
