//! ROCCAT Kone XP Air. Komendy profilu przechodzą przez raport 06.
//! Nie wysyłamy poleceń systemowych, parowania, resetu ani aktualizacji.
use super::{
    Debt, Family,
    settings::{XP_AIR, is_sealed, seal},
};
use ngine_core::{
    adapters::UsbInstance,
    device::{Battery, Error, Input, Origin, Profiles, Setting, Settings, Storage},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};
use std::time::Duration;

pub(super) const PLACE: Place = Place {
    interface: Some(2),
    usages: &[(0xff03, Some(0xff00))],
};
const SIZE: usize = 78;
const WAIT: Duration = Duration::from_millis(90);

pub struct Air {
    pub receiver: bool,
    pub instance: String,
}

pub(super) fn packet(target: u8, command: u8, op: u8, data: &[u8]) -> [u8; 30] {
    let mut report = [0; 30];
    report[..5].copy_from_slice(&[6, target, command, op, data.len() as u8]);
    report[5..5 + data.len()].copy_from_slice(data);
    report
}

fn reply(port: &mut dyn Port, target: u8, command: u8) -> Result<Vec<u8>, Error> {
    for _ in 0..8 {
        let response = port.feature(6, 30)?;
        if response.len() != 30 || response[..3] != [6, target, command] || response[4] > 25 {
            return Err(Error::UnexpectedReply);
        }
        match response[3] {
            0 => port.pause(Duration::from_millis(50)),
            8 => return Ok(response[5..5 + usize::from(response[4])].to_vec()),
            0x0c => return Err(Error::Asleep),
            _ => return Err(Error::UnexpectedReply),
        }
    }
    Err(Error::Asleep)
}

pub(super) fn check_link(port: &mut dyn Port) -> Result<(), Error> {
    for op in [4, 5] {
        port.send_feature(&packet(0, 0, op, &[]))?;
        port.pause(Duration::from_millis(50));
        let status = reply(port, 0, 0)?;
        if op == 5 && status.get(8) != Some(&1) {
            return Err(Error::Asleep);
        }
    }
    Ok(())
}

pub(super) fn status(port: &mut dyn Port, target: u8) -> Result<Vec<u8>, Error> {
    query(port, target, 0x44)
}

fn query(port: &mut dyn Port, target: u8, command: u8) -> Result<Vec<u8>, Error> {
    port.pause(WAIT);
    port.send_feature(&packet(target, command, 7, &[]))?;
    port.pause(WAIT);
    reply(port, target, command)
}

fn send(port: &mut dyn Port, target: u8, cmd: u8, data: &[u8], ack: bool) -> Result<(), Error> {
    port.send_feature(&packet(target, cmd, 6, data))?;
    port.pause(Duration::from_millis(80));
    if ack && status(port, target)?.first() != Some(&1) {
        return Err(Error::NotConfirmed);
    }
    Ok(())
}

fn profile(port: &mut dyn Port, target: u8) -> Result<Profiles, Error> {
    match query(port, target, 0x45)?.as_slice() {
        [active, count, ..] if active < count && *count <= 5 => Ok(Profiles {
            active: active + 1,
            count: *count,
        }),
        _ => Err(Error::UnexpectedReply),
    }
}

mod recovery;
fn raw_block(port: &mut dyn Port, target: u8, index: u8) -> Result<[u8; SIZE], Error> {
    let mut record = [0; SIZE];
    for (part, into) in record.chunks_mut(25).enumerate() {
        send(port, target, 0x46, &[part as u8, index], false)?;
        let bytes = query(port, target, 0x46)?;
        let source = bytes.get(..into.len()).ok_or(Error::UnexpectedReply)?;
        into.copy_from_slice(source);
    }
    Ok(record)
}
fn checked(record: [u8; SIZE], index: u8) -> Result<[u8; SIZE], Error> {
    if !is_sealed(&record, 6, SIZE)
        || record[2] != index
        || record[5] > 31
        || record[6] >= 5
        || record[5] & (1 << record[6]) == 0
        || record[27] > 1
        || record[29] > 3
    {
        return Err(Error::UnexpectedReply);
    }
    Ok(record)
}

fn write_block(port: &mut dyn Port, index: u8, report: &[u8; SIZE]) -> Result<(), Error> {
    for (part, bytes) in report.chunks(25).enumerate() {
        send(port, 0, 0x46, &[part as u8, index], true)?;
        send(port, 0, 0x46, bytes, true)?;
    }
    if raw_block(port, 0, index)? != *report {
        return Err(Error::NotConfirmed);
    }
    Ok(())
}

fn power(data: &[u8]) -> Result<Battery, Error> {
    match data {
        [_, state @ 0..=1, percent @ 0..=100, ..] => Ok(Battery {
            percent: *percent,
            // Zero oznacza obecność kabla, również przy pełnym akumulatorze.
            charging: if *state == 1 || *percent == 100 {
                Some(false)
            } else {
                None
            },
        }),
        _ => Err(Error::UnexpectedReply),
    }
}

impl Air {
    fn session<T>(
        &self,
        port: &mut dyn Port,
        action: impl FnOnce(&mut dyn Port, u8) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if self.receiver {
            check_link(port)?;
        }
        let target = u8::from(self.receiver);
        if Debt(self.instance.clone()).is_owed() {
            return action(port, target);
        }
        let result =
            send(port, target, 0x4e, &[1, 0, 0, 0xff], true).and_then(|_| action(port, target));
        let end = send(port, target, 0x4e, &[0, 0, 0, 0xff], false);
        result.and_then(|value| end.map(|_| value))
    }
}

impl Family for Air {
    fn open(&self, usb: &UsbInstance) -> Result<Box<dyn Port>, Error> {
        Ok(Box::new(PLACE.open(usb)?))
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        self.session(port, |port, target| {
            let profiles = profile(port, target)?;
            let index = profiles.active - 1;
            let report = raw_block(port, target, index)?;
            if checked(report, index).is_err() {
                if self.receiver || recovery::previous(&self.instance, index, &report).is_none() {
                    return Err(Error::UnexpectedReply);
                }
                let mut s = Settings::new(Storage::Device, Origin::Remembered)
                    .with(Setting::RestoreProfile, Input::Toggle(false));
                s.physical_profile = Some(profiles.active.into());
                s.notice = Some(t!("device.recovery_pending"));
                return Ok(s);
            }
            let mut s = XP_AIR.describe(&report, Settings::new(Storage::Device, Origin::Device))?;
            s.physical_profile = Some(profiles.active.into());
            if self.receiver {
                s.notice = Some(t!("roccat.xp_receiver"));
                let mut details = vec![(
                    t!("device.profile").into(),
                    format!("{} / {}", profiles.active, profiles.count),
                )];
                for (_, items) in s.topics() {
                    for (field, input) in items {
                        let value = match input {
                            Input::Toggle(true) => t!("roccat.enabled").to_string(),
                            Input::Toggle(false) => t!("device.off").to_string(),
                            Input::Range { value, unit, .. } => unit.format(*value),
                            Input::Choice { selected, options } => options
                                .iter()
                                .find(|c| c.value == *selected)
                                .map_or_else(|| selected.to_string(), |c| c.label.to_string()),
                            Input::Colour(_) => continue,
                        };
                        details.push((field.label(), value));
                    }
                }
                s.details = details;
                s.retain(|_| false);
            }
            if let Ok(power) = status(port, target).and_then(|data| power(&data)) {
                s.battery_percent = Some(power.percent);
                s.charging = power.charging;
            }
            Ok(s)
        })
    }

    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        // Periodic telemetry must not enter the profile programming session.
        if self.receiver {
            check_link(port)?;
        }
        power(&status(port, u8::from(self.receiver))?).map(Some)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        mouse::keep_active_stage(changed, draft)
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        if self.receiver {
            return Err(Error::Unavailable);
        }
        self.session(port, |port, target| {
            let profiles = profile(port, target)?;
            if before.physical_profile != Some(profiles.active.into()) {
                return Err(Error::ChangedMeanwhile);
            }
            let index = profiles.active - 1;
            let raw = raw_block(port, target, index)?;
            if before.is_on(Setting::RestoreProfile) == Some(false) {
                if after.is_on(Setting::RestoreProfile) != Some(true) || checked(raw, index).is_ok()
                {
                    return Err(Error::ChangedMeanwhile);
                }
                let previous = recovery::previous(&self.instance, index, &raw)
                    .ok_or(Error::ChangedMeanwhile)?;
                if profile(port, target)? != profiles {
                    return Err(Error::ChangedMeanwhile);
                }
                write_block(port, index, &previous)?;
                recovery::clear(&self.instance, index);
                return Ok(());
            }
            let original = checked(raw, index)?;
            let mut report = original;
            let now = XP_AIR.describe(&report, Settings::new(Storage::Device, Origin::Device))?;
            let changes = after.changed_from(before);
            if changes.is_empty() {
                return Ok(());
            }
            for item in changes {
                if now.value(item).is_none() || now.value(item) != before.value(item) {
                    return Err(Error::ChangedMeanwhile);
                }
                XP_AIR.apply(&mut report, item, after)?;
            }
            if report[5] & (1 << report[6]) == 0 {
                return Err(Error::NotConfirmed);
            }
            seal(&mut report);
            if profile(port, target)? != profiles {
                return Err(Error::ChangedMeanwhile);
            }
            recovery::save(&self.instance, index, &original, &report)?;
            let result = write_block(port, index, &report);
            if result.is_ok()
                || (profile(port, target) == Ok(profiles)
                    && raw_block(port, target, index)
                        .is_ok_and(|now| recovery::matches_update(&now, &original, &report))
                    && write_block(port, index, &original).is_ok())
            {
                recovery::clear(&self.instance, index);
            }
            result
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::{
        change,
        fake::{Fake, State},
    };
    use ngine_core::device::Value;
    fn respond(state: &mut State, p: &[u8]) {
        let mut reply = packet(p[1], p[2], 8, &[]);
        let mut data = vec![];
        match (p[2], p[3]) {
            (0, 5) => {
                data = vec![0; 9];
                data[8] = 1;
            }
            (0x44, 7) => data = vec![1, 1, 0],
            (0x45, 7) => data = vec![2, 5],
            (0x46, 6) if p[4] == 2 => {
                state.features.insert(1, vec![p[5]]);
            }
            (0x46, op) => {
                let offset = usize::from(state.features[&1][0]) * 25;
                let profile = state.features.get_mut(&2).unwrap();
                let end = SIZE.min(offset + 25);
                if op == 7 {
                    data = profile[offset..end].to_vec();
                } else {
                    profile[offset..end].copy_from_slice(&p[5..5 + usize::from(p[4])]);
                }
            }
            _ => {}
        }
        reply[4] = data.len() as u8;
        reply[5..5 + data.len()].copy_from_slice(&data);
        state.features.insert(6, reply.to_vec());
    }
    fn fake() -> Fake {
        let port = Fake::new(respond);
        let mut profile = vec![0; SIZE];
        profile[..7].copy_from_slice(&[6, 78, 2, 6, 6, 31, 0]);
        for pair in profile[7..27].as_chunks_mut::<2>().0 {
            pair.copy_from_slice(&400u16.to_le_bytes());
        }
        profile[32] = 255;
        profile[74] = 217;
        seal(&mut profile);
        port.0.borrow_mut().features.insert(2, profile);
        port
    }
    #[test]
    fn wired_changes_preserve_unknown_bytes_and_confirm_all_four_parts() {
        let mut port = fake();
        let family = Air {
            receiver: false,
            instance: "xp-cable".into(),
        };
        let result = change(
            &family,
            &mut port,
            &[(Setting::DpiStage(1), Value::Number(1200))],
        )
        .unwrap();
        assert_eq!(result.number(Setting::DpiStage(1)), Some(1200));
        let profile = &port.0.borrow().features[&2];
        assert_eq!(profile[74], 217);
        assert_eq!(profile[17..19], 1200u16.to_le_bytes());
        assert!(is_sealed(profile, 6, 78));
        let sent = port.sent();
        let writes: Vec<_> = sent
            .iter()
            .filter(|p| p[2] == 0x46 && p[3] == 6 && p[4] > 2)
            .map(|p| p[4])
            .collect();
        assert_eq!(writes, [25, 25, 25, 3]);
        assert!(sent.iter().all(|p| matches!(p[2], 0x44..=0x46 | 0x4e)));
        assert_eq!(sent.last().unwrap()[5..9], [0, 0, 0, 0xff]);
    }
    #[test]
    fn interruption_restores_the_original_or_offers_explicit_recovery() {
        for again in [false, true] {
            let mut port = fake();
            let original = port.0.borrow().features[&2].clone();
            let family = Air {
                receiver: false,
                instance: format!("xp-recovery-{again}"),
            };
            let before = family.read(&mut port).unwrap();
            let mut after = before.clone();
            assert!(after.set(Setting::DpiStage(1), Value::Number(1200)));
            {
                let mut state = port.0.borrow_mut();
                state.features.insert(9, vec![u8::from(again)]);
                state.react = Some(|state, p| {
                    respond(state, p);
                    if p[2] == 0x44 && state.features.remove(&11).is_some() {
                        state.features.get_mut(&6).unwrap()[5] = 0;
                    }
                    if p[2] == 0x46 && p[3] == 6 && p[4] == 25 && !state.features.contains_key(&10)
                    {
                        state.features.insert(10, vec![]);
                        state.features.insert(11, vec![]);
                        if state.features[&9][0] == 1 {
                            state.broken = true;
                        }
                    }
                });
            }
            assert!(family.write(&mut port, &before, &after).is_err());
            if again {
                port.0.borrow_mut().broken = false;
                port.0.borrow_mut().features.remove(&11);
                assert_ne!(port.0.borrow().features[&2], original);
                let read = family.read(&mut port).unwrap();
                assert_eq!(read.is_on(Setting::RestoreProfile), Some(false));
                let mut restore = read.clone();
                assert!(restore.set(
                    Setting::RestoreProfile,
                    ngine_core::device::Value::Toggle(true)
                ));
                family.write(&mut port, &read, &restore).unwrap();
            }
            assert_eq!(port.0.borrow().features[&2], original);
        }
    }
    #[test]
    fn polling_never_enters_software_mode() {
        for receiver in [false, true] {
            let mut port = fake();
            let mouse = Air {
                receiver,
                instance: "xp-power".into(),
            };
            assert_eq!(mouse.battery(&mut port).unwrap().unwrap().percent, 0);
            assert!(port.sent().iter().all(|p| matches!(p[2], 0 | 0x44)));
        }
    }

    #[test]
    fn receiver_can_read_zero_percent_but_cannot_write_profile() {
        let mut port = fake();
        let family = Air {
            receiver: true,
            instance: "xp-rx".into(),
        };
        let settings = family.read(&mut port).unwrap();
        assert_eq!(settings.battery_percent, Some(0));
        assert!(settings.is_empty());
        assert!(
            settings
                .details
                .iter()
                .any(|(label, value)| label == &Setting::DpiStage(1).label()
                    && value.contains("400"))
        );
        assert_eq!(
            family.write(&mut port, &settings, &settings),
            Err(Error::Unavailable)
        );
        assert!(
            port.sent()
                .iter()
                .all(|p| p[2] != 0x46 || p[3] != 6 || p[4] == 2)
        );
    }
    #[test]
    fn damaged_checksum_skips_write_and_returns_control() {
        let mut port = fake();
        port.0.borrow_mut().features.get_mut(&2).unwrap()[71] = 12;
        let family = Air {
            receiver: false,
            instance: "xp-bad".into(),
        };
        assert_eq!(family.read(&mut port), Err(Error::UnexpectedReply));
        assert_eq!(port.sent().last().unwrap()[5], 0);
    }
}
