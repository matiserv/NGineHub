//! Huntsman V3. The analog profile is always the volatile working copy.
//! Never switch device mode, select a stored slot or address the wildcard key.
use super::{Fault, Reply, Session, confirm, optional};
use ngine_core::{
    device::{Error, Input, Magnetic, Setting, Settings, Unit},
    keys::KEYS,
};

pub(crate) mod axes;

const TENTH: u16 = 1638;

pub(super) fn supported(pid: u16) -> bool {
    matches!(
        pid,
        0x02a6 | 0x02a7 | 0x02b0 | 0x02cf | 0x02d0 | 0x02d8 | 0x02e5 | 0x02e6
    )
}

/// Translate the hub's physical ANSI rows. These IDs are unrelated to the
/// addresses of the corresponding LEDs. Omit regional keys and Fn.
fn keys(pid: u16) -> Vec<(u8, u8)> {
    let full = matches!(pid, 0x0266 | 0x02a6 | 0x02cf);
    let mini = matches!(pid, 0x0282 | 0x02b0 | 0x02d1 | 0x02e4);
    let mut col = [0; 6];
    let mut keys = Vec::new();
    for key in KEYS {
        let n = &mut col[usize::from(key.row)];
        let x = *n;
        *n += 1;
        let id = match key.hid {
            41 => 110,
            58..=69 if !mini => key.hid + 54,
            73..=78 if !mini => 75 + (key.hid - 73) % 3 * 5 + (key.hid - 73) / 3,
            79..=82 if !mini => [89, 79, 84, 83][usize::from(key.hid - 79)],
            83..=86 if full => 90 + (key.hid - 83) * 5,
            87 if full => 106,
            88 if full => 108,
            89..=97 if full => 93 + (key.hid - 89) % 3 * 5 - (key.hid - 89) / 3,
            98..=99 if full => 99 + (key.hid - 98) * 5,
            58..=99 | 240 => continue,
            42 => 15,
            40 => 43,
            225 => 44,
            229 => 57,
            224 => 58,
            227 => 127,
            226 => 60,
            44 => 61,
            230 => 62,
            228 => 64,
            _ => match key.row {
                1 => 1 + x,
                2 => 16 + x,
                3 => 30 + x,
                4 => 45 + x,
                _ => continue,
            },
        };
        keys.push((key.hid, id));
    }
    keys
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Threshold {
    hid: u8,
    id: u8,
    max: u16,
    data: Data,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Data {
    Actuation { release: u16, press: u16 },
    Trigger { enabled: bool, up: u16, down: u16 },
}

fn decode(bytes: &[u8], max: u16) -> Option<Data> {
    let valid = |v: u16, limit| v != 0 && v <= limit && v.is_multiple_of(TENTH);
    let [a, b, c, d] = bytes.get(bytes.len().checked_sub(4)?..)? else {
        return None;
    };
    let first = u16::from_be_bytes([*a, *b]);
    let second = u16::from_be_bytes([*c, *d]);
    match bytes {
        [_, _, _, _] if first <= max && valid(second, max) => Some(Data::Actuation {
            release: first,
            press: second,
        }),
        [flag @ 0..=1, _, _, _, _] if valid(first, 10 * TENTH) && valid(second, 10 * TENTH) => {
            Some(Data::Trigger {
                enabled: *flag == 1,
                up: first,
                down: second,
            })
        }
        _ => None,
    }
}

fn group(session: &mut Session, keys: &[(u8, u8)], max: u16, rapid: bool) -> Reply<Vec<Threshold>> {
    let width = if rapid { 6 } else { 5 };
    if keys.is_empty() || keys.len() > 13 || keys.iter().any(|&(_, id)| id == 0 || id == 255) {
        return Err(Fault::Refused);
    }
    let mut query = vec![0, 0];
    query.extend(keys.iter().map(|&(_, id)| id));
    let expected = 2 + width * keys.len();
    let (size, data) =
        session.get_sized(31, (2, if rapid { 0x9a } else { 0x99 }), &query, expected)?;
    if size != expected || data[..2] != [0, 0] {
        return Err(Fault::Refused);
    }
    let mut out = vec![];
    for (&(hid, id), chunk) in keys.iter().zip(data[2..size].chunks_exact(width)) {
        if chunk[0] != id {
            return Err(Fault::Refused);
        }
        if let Some(data) = decode(&chunk[1..], max) {
            out.push(Threshold { hid, id, max, data });
        }
    }
    Ok(out)
}

pub(super) fn read(pid: u16, session: &mut Session) -> Result<Vec<Threshold>, Error> {
    if !supported(pid) {
        return Ok(vec![]);
    }
    let max = TENTH * if pid == 0x02e6 { 28 } else { 36 };
    let keys = keys(pid);
    let mut thresholds = vec![];
    for rapid in [false, true] {
        for batch in keys.chunks(13) {
            let Some(values) = optional(group(session, batch, max, rapid))? else {
                break;
            };
            thresholds.extend(values);
        }
    }
    Ok(thresholds)
}

impl Threshold {
    fn key(&self, field: Magnetic) -> Setting {
        Setting::Magnetic(self.hid.into(), field)
    }

    pub(super) fn describe(&self, mut settings: Settings) -> Settings {
        let mut add = |field, input| {
            let key = self.key(field);
            settings.maybe_forgotten.push(key);
            (key, input)
        };
        let range = |value: u16, limit: u16| {
            Input::range(
                u32::from(value / TENTH) * 10,
                10..=u32::from(limit / TENTH) * 10,
                10,
                Unit::Travel,
            )
        };
        let items = match self.data {
            Data::Actuation { press, .. } => vec![add(Magnetic::Actuation, range(press, self.max))],
            Data::Trigger { enabled, up, down } => vec![
                add(Magnetic::Rapid, Input::Toggle(enabled)),
                add(Magnetic::Release, range(up, 10 * TENTH)),
                add(Magnetic::Press, range(down, 10 * TENTH)),
            ],
        };
        for (key, input) in items {
            settings = settings.with(key, input);
        }
        settings
    }

    pub(super) fn apply(&mut self, settings: &Settings) {
        let value = |field, limit: u16, old| {
            settings
                .number(self.key(field))
                .filter(|v| *v >= 10 && v.is_multiple_of(10) && *v <= u32::from(limit / TENTH) * 10)
                .map_or(old, |v| v as u16 / 10 * TENTH)
        };
        self.data = match self.data {
            Data::Actuation { press, release } => Data::Actuation {
                press: value(Magnetic::Actuation, self.max, press),
                release,
            },
            Data::Trigger { enabled, up, down } => Data::Trigger {
                enabled: settings.is_on(self.key(Magnetic::Rapid)).unwrap_or(enabled),
                up: value(Magnetic::Release, 10 * TENTH, up),
                down: value(Magnetic::Press, 10 * TENTH, down),
            },
        };
    }

    pub(super) fn write(&self, session: &mut Session) -> Reply<()> {
        if matches!(self.id, 0 | 255) {
            return Err(Fault::Refused);
        }
        let mut cmd = vec![0, 0, self.id];
        let (op, first, second) = match self.data {
            Data::Actuation { release, press } => (0x19, release, press),
            Data::Trigger { enabled, up, down } => {
                cmd.push(u8::from(enabled));
                (0x1a, up, down)
            }
        };
        cmd.extend(first.to_be_bytes());
        cmd.extend(second.to_be_bytes());
        session.set(31, (2, op), &cmd)?;
        confirm(self, || {
            group(session, &[(self.hid, self.id)], self.max, op == 0x1a)?
                .pop()
                .ok_or(Fault::Refused)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::protocol::{Report, Transport, checksum};

    #[test]
    fn analog_keys_are_unique_and_the_mini_has_no_navigation_cluster() {
        for pid in [
            0x02a6, 0x02a7, 0x02b0, 0x02cf, 0x02d0, 0x02d8, 0x02e5, 0x02e6,
        ] {
            let keys = keys(pid);
            let ids: std::collections::BTreeSet<_> = keys.iter().map(|&(_, id)| id).collect();
            assert_eq!(ids.len(), keys.len());
            assert!(
                keys.contains(&(26, 18)) && keys.contains(&(4, 31)) && keys.contains(&(29, 46))
            );
            assert_eq!(keys.contains(&(82, 83)), pid != 0x02b0);
            assert!(!ids.contains(&255));
        }
    }

    struct Echo(Vec<u8>);
    impl Transport for Echo {
        fn exchange(&mut self, request: &Report) -> Result<Report, Error> {
            let mut r = *request;
            r[0] = 2;
            if request[7] == 0x1a {
                self.0 = request[8..16].to_vec();
            } else {
                assert_eq!(request[7], 0x9a);
                r[5] = 8;
                r[8..16].copy_from_slice(&self.0);
            }
            r[88] = checksum(&r);
            Ok(r)
        }
    }
    #[test]
    fn changing_one_distance_preserves_the_flag_and_the_other_distance_in_ram() {
        let mut device = Echo(vec![]);
        let mut value = Threshold {
            hid: 26,
            id: 18,
            max: 36 * TENTH,
            data: Data::Trigger {
                enabled: false,
                up: 2 * TENTH,
                down: TENTH,
            },
        };
        let mut settings = value.describe(Settings::new(
            ngine_core::device::Storage::Device,
            ngine_core::device::Origin::Device,
        ));
        assert!(settings.set(
            value.key(Magnetic::Press),
            ngine_core::device::Value::Number(80)
        ));
        value.apply(&settings);
        value
            .write(&mut Session {
                device: &mut device,
            })
            .unwrap();
        assert_eq!(&device.0[..4], &[0, 0, 18, 0]);
        assert_eq!(device.0[4..6], (2 * TENTH).to_be_bytes());
        assert_eq!(device.0[6..8], (8 * TENTH).to_be_bytes());
        value.id = 255;
        assert_eq!(
            value.write(&mut Session {
                device: &mut device
            }),
            Err(Fault::Refused)
        );
    }
}
