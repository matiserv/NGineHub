//! Small, read-only status protocols. No mode unlocks or profile writes.
//! `polling` adds the report rate where its source confirmed it.
use super::{Family, sheet};
use ngine_core::{
    device::{Battery, Error, Identity, Setting as S, Settings},
    protocols::reports::{Place, Port},
    t,
};
use std::time::Duration;
/// A flag marks the wireless receiver. A number is the USB product ID.
#[derive(Clone, Copy)]
pub enum Status {
    Beken,
    Delux(bool),
    Sora(bool),
    Incott(bool),
    Rapoo(u16),
    Finalmouse(bool),
    Keychron(u16),
    WlMouse,
    M5,
    Redragon(u16),
    Mirage(bool),
}
fn delux(reply: &[u8]) -> Result<Settings, Error> {
    if reply.len() < 22
        || reply[..5] != [12, 1, 32, 0, 1]
        || reply[8..12] != *b"M802"
        || reply[15] != 0x70
    {
        return Err(Error::OtherModel);
    }
    if reply[21] != 1 {
        return Err(Error::Asleep);
    }
    let (active, count) = (reply[16] >> 4, reply[16] & 15);
    if !(1..=6).contains(&count) || !(1..=count).contains(&active) {
        return Err(Error::UnexpectedReply);
    }
    let mut s = sheet((reply[18] <= 100).then_some(Battery {
        percent: reply[18],
        charging: match reply[19] {
            0 | 2 => Some(false),
            1 => Some(true),
            _ => None,
        },
    }));
    s.identity = Identity::Own("M802".into());
    s.own_name = Some("Delux M800 Pro");
    s.details
        .push((S::ActiveDpiStage.label(), format!("{active} / {count}")));
    s.details.push(("M802".into(), "PAW3370".into()));
    Ok(s)
}
pub(super) fn mirage(port: &mut dyn Port, op: u8) -> Result<Vec<u8>, Error> {
    port.send_feature(&[5, op, 0, 0, 0, 0, 0, 0])?;
    port.pause(Duration::from_millis(40));
    let r = port.feature(5, 8)?;
    if r.len() < 4 || r[..2] != [5, op] {
        return Err(Error::UnexpectedReply);
    }
    Ok(r)
}
fn keychron_status(r: &[u8], radio: bool) -> Result<Settings, Error> {
    if r.len() < 52 || r[..2] != [0xb4, 6] {
        return Err(Error::UnexpectedReply);
    }
    let data = &r[1..];
    let position = usize::from(data[2 + usize::from(radio)] & 15);
    let count = match data[16] {
        0 => 5,
        1..=5 => data[16] as usize,
        _ => return Err(Error::UnexpectedReply),
    };
    if position >= count {
        return Err(Error::UnexpectedReply);
    }
    let offset = 5 + position * 2;
    let dpi = u16::from_le_bytes([data[offset], data[offset + 1]]);
    // Reject empty/sleep reports even when the charge byte happens to be zero.
    if !(50..=40000).contains(&dpi) {
        return Err(Error::Asleep);
    }
    let percent = data[19] & 127;
    let mut s = sheet((percent <= 100).then_some(Battery {
        percent,
        charging: Some(data[19] & 128 != 0),
    }));
    s.details.push((
        S::ActiveDpiStage.label(),
        format!("{} / {count} · {dpi} DPI", position + 1),
    ));
    Ok(s)
}
/// `query` is the command followed by its arguments.
pub(super) fn keychron_request(
    port: &mut dyn Port,
    out: u8,
    query: &[u8],
) -> Result<Vec<u8>, Error> {
    let mut cmd = vec![0; if out == 0xb3 { 64 } else { 21 }];
    cmd[0] = out;
    cmd[1..=query.len()].copy_from_slice(query);
    port.send_output(&cmd)?;
    for _ in 0..6 {
        let Some(r) = port.input(out + 1, Duration::from_millis(220))? else {
            continue;
        };
        if r.starts_with(&[out + 1, query[0]]) {
            return Ok(r);
        }
    }
    Err(Error::Asleep)
}
/// One 17-byte Compx exchange at memory address zero. The reply repeats the
/// command. Notifications and busy replies are skipped.
pub(super) fn compx(port: &mut dyn Port, op: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
    let mut q = [0; 17];
    q[..2].copy_from_slice(&[8, op]);
    q[5] = data.len() as u8;
    q[6..6 + data.len()].copy_from_slice(data);
    q[16] = q[..16]
        .iter()
        .fold(0x55, |left: u8, b| left.wrapping_sub(*b));
    port.send_feature(&q)?;
    for _ in 0..4 {
        let Some(r) = port.input(9, Duration::from_millis(100))? else {
            continue;
        };
        if r.len() == 17
            && r[..3] == [9, op, 0]
            && r.iter().copied().fold(0u8, u8::wrapping_add) == 0x55
        {
            return Ok(r);
        }
    }
    Err(Error::Asleep)
}
fn keychron(port: &mut dyn Port, pid: u16) -> Result<Settings, Error> {
    if pid == 0xd029 {
        let r = keychron_request(port, 0xb5, &[3])?;
        let count = *r.get(2).ok_or(Error::UnexpectedReply)? as usize;
        let entries = r.get(3..3 + 5 * count).ok_or(Error::UnexpectedReply)?;
        let mut linked = entries.as_chunks::<5>().0.iter().filter(|row| row[4] == 1);
        let row = linked.next().ok_or(Error::Asleep)?;
        if linked.next().is_some() || row[2..4] != [0x60, 0xd0] {
            return Err(Error::OtherModel);
        }
    }
    if matches!(pid, 0xd029 | 0xd060 | 0xd048 | 0xd049) {
        return keychron_status(&keychron_request(port, 0xb3, &[6])?, pid == 0xd029);
    }
    if port.feature_size(0x51) != Some(21) {
        return Err(Error::OtherModel);
    }
    let mut q = [0; 21];
    q[..2].copy_from_slice(&[0x51, 6]);
    port.send_feature(&q)?;
    for _ in 0..4 {
        port.pause(Duration::from_millis(50));
        let r = port.feature(0x51, 21)?;
        if r.len() != 21 || r[..2] != [0x51, 6] {
            continue;
        }
        if r[4..6] != [0x34, 0x34] || r[6..8] != pid.to_le_bytes() {
            return Err(Error::OtherModel);
        }
        if r[11] > 100 {
            return Err(Error::UnexpectedReply);
        }
        return Ok(sheet(Some(Battery {
            percent: r[11],
            charging: match r[12] & 3 {
                0 | 2 => Some(false),
                1 => Some(true),
                _ => None,
            },
        })));
    }
    Err(Error::Asleep)
}

#[derive(Default)]
struct FinalStatus {
    charge: Option<u8>,
    charging: Option<bool>,
    dpi: Option<u16>,
    rate: Option<u16>,
    voltage: Option<u16>,
}
impl FinalStatus {
    fn ingest(&mut self, report: &[u8], id: u8) {
        if report.len() < 4 || report[0] != id || report[1] as usize != report[3] as usize + 2 {
            return;
        }
        let Some(payload) = report.get(4..4 + report[3] as usize) else {
            return;
        };
        match (report[2], payload) {
            (3 | 16, &[lo, hi, ..]) => {
                self.dpi = Some(u16::from_le_bytes([lo, hi])).filter(|&v| v > 0)
            }
            (4 | 17, &[lo, hi, ..]) => {
                self.rate =
                    Some(u16::from_le_bytes([lo, hi])).filter(|&v| (125..=8000).contains(&v))
            }
            (5, &[lo, hi, ..]) => {
                self.voltage =
                    Some(u16::from_le_bytes([lo, hi])).filter(|&v| (2000..=5000).contains(&v))
            }
            (37, &[v @ 0..=2, ..]) => self.charging = Some(v == 1),
            (38, &[v @ 0..=100, lo, hi, ..]) => {
                self.charge = Some(v);
                self.voltage =
                    Some(u16::from_le_bytes([lo, hi])).filter(|&v| (2000..=5000).contains(&v));
            }
            _ => {}
        }
    }
    fn finish(&self) -> Result<Settings, Error> {
        let mut s = sheet(self.charge.map(|percent| Battery {
            percent,
            charging: self.charging,
        }));
        if let Some(value) = self.dpi {
            s.details.push(("DPI".into(), value.to_string()))
        }
        if let Some(value) = self.rate {
            s.details
                .push((S::PollingRate.label(), format!("{value} Hz")))
        }
        if let Some(value) = self.voltage {
            s.details.push(("mV".into(), value.to_string()))
        }
        if s.details.is_empty() && self.charge.is_none() {
            return Err(Error::Asleep);
        }
        Ok(s)
    }
}

fn finalmouse(port: &mut dyn Port, slx: bool) -> Result<Settings, Error> {
    let mut cmd = [0; 64];
    let id = if slx { 1 } else { 4 };
    // Request current telemetry. No flash, LED changes or profile switching.
    cmd[..4].copy_from_slice(&[id, 2, 0xe0, 0]);
    port.send_output(&cmd)?;
    let mut status = FinalStatus::default();
    for _ in 0..32 {
        let Some(r) = port.input(id + 1, Duration::from_millis(120))? else {
            break;
        };
        status.ingest(&r, id + 1);
        if status.charge.is_some()
            && status.charging.is_some()
            && status.dpi.is_some()
            && status.rate.is_some()
        {
            break;
        }
    }
    status.finish()
}

impl Family for Status {
    fn place(&self) -> Place {
        match self {
            Self::Finalmouse(true) => Place {
                interface: None,
                usages: &[(0xff00, None)],
            },
            Self::Finalmouse(false) => Place {
                interface: None,
                usages: &[(0xff00, Some(1))],
            },
            Self::WlMouse => Place {
                interface: None,
                usages: &[(0xffff, None), (0xff00, None), (0xff01, None)],
            },
            Self::Keychron(0xd029 | 0xd060 | 0xd048 | 0xd049) => Place {
                interface: None,
                usages: &[(0xffc1, Some(1))],
            },
            Self::Keychron(_) => Place {
                interface: None,
                usages: &[(0x8c, Some(1))],
            },
            Self::Rapoo(_) => Place {
                interface: None,
                usages: &[(0xff00, Some(2))],
            },
            Self::Incott(_) => Place {
                interface: None,
                usages: &[(0xff05, None)],
            },
            Self::M5 => Place {
                interface: Some(3),
                usages: &[(0xff0a, Some(1))],
            },
            Self::Redragon(_) => Place {
                interface: None,
                usages: &[(0xff02, Some(2)), (0xff01, Some(1))],
            },
            Self::Beken => Place {
                interface: Some(2),
                usages: &[(0xa, Some(0))],
            },
            _ => Place {
                interface: Some(1),
                usages: &[(0xff00, Some(1))],
            },
        }
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        match self {
            Self::Keychron(pid) => keychron(port, *pid),
            Self::WlMouse => super::lamzu::wl_power(port),
            Self::Finalmouse(slx) => finalmouse(port, *slx),
            Self::Incott(_) => {
                let r = port
                    .input(9, Duration::from_millis(300))?
                    .ok_or(Error::Asleep)?;
                if r.len() < 8 || r[0] != 9 || r[3] != 4 || r[2] >> 4 >= 6 || r[1] & 127 > 100 {
                    return Err(Error::UnexpectedReply);
                }
                let mut s = sheet(Some(Battery {
                    percent: r[1] & 127,
                    charging: Some(r[1] & 128 != 0),
                }));
                s.details
                    .push((S::ActiveDpiStage.label(), ((r[2] >> 4) + 1).to_string()));
                Ok(s)
            }
            Self::Rapoo(_) => {
                let r = port
                    .input(7, Duration::from_millis(300))?
                    .ok_or(Error::Asleep)?;
                if r.len() < 9 || r[0] != 7 || r[8] > 100 {
                    return Err(Error::UnexpectedReply);
                }
                Ok(sheet(Some(Battery {
                    percent: r[8],
                    charging: None,
                })))
            }
            Self::M5 => {
                let mut cmd = [0; 65];
                cmd[1..5].copy_from_slice(&[1, 0, 129, 1]);
                cmd[64] = 30;
                port.send_output(&cmd)?;
                let r = port
                    .input(0, Duration::from_millis(300))?
                    .ok_or(Error::Asleep)?;
                if r.len() != 64
                    || r.iter().copied().fold(0u8, u8::wrapping_add) != 161
                    || r[0] != 1
                    || r[6..10] != [21, 25, 8, 8]
                {
                    return Err(Error::OtherModel);
                }
                if r[4] != 1 {
                    return Err(Error::Asleep);
                }
                if r[3] != 1 || r[11] > 100 || r[2] & 127 < 15 {
                    return Err(Error::UnexpectedReply);
                }
                let mut s = sheet(Some(Battery {
                    percent: r[11],
                    charging: match r[10] {
                        0 => Some(false),
                        1 => Some(true),
                        _ => None,
                    },
                }));
                s.identity = Identity::Own("1915:0808".into());
                s.own_name = Some("Darmoshark M5 V2");
                s.details.push((
                    S::ActiveDpiStage.label(),
                    format!(
                        "{} · {} DPI",
                        u16::from(r[13]) + 1,
                        u16::from_le_bytes([r[14], r[15]])
                    ),
                ));
                Ok(s)
            }
            Self::Redragon(_) => {
                if port.feature_size(8) != Some(17) {
                    return Err(Error::OtherModel);
                }
                let r = compx(port, 4, &[])?;
                let n = r[6] & 127;
                if n > 10 || r[5] == 0 && r[6] == 0 && r[7] == 0 {
                    return Err(Error::UnexpectedReply);
                }
                Ok(sheet(Some(Battery {
                    percent: n * 10,
                    charging: Some(r[6] & 128 != 0 || r[7] == 1),
                })))
            }
            Self::Sora(radio) => {
                if port.feature_size(12) != Some(33) {
                    return Err(Error::OtherModel);
                }
                let mut q = [0; 33];
                q[..5].copy_from_slice(&[12, 1, 32, 0, 81]);
                port.send_feature(&q)?;
                port.pause(Duration::from_millis(30));
                let r = port.feature(12, 33)?;
                if r.len() < 22 || r[..5] != q[..5] || r[8..12] != *b"M108" || r[15] != 149 {
                    return Err(Error::OtherModel);
                }
                // The cable does not use this link byte.
                if *radio && r[21] != 1 {
                    return Err(Error::Asleep);
                }
                let mut s = sheet((r[18] <= 100 && r[19] != 1).then_some(Battery {
                    percent: r[18],
                    charging: Some(false),
                }));
                if r[19] == 1 {
                    s.charging = Some(true);
                    s.details.push(("USB".into(), t!("aim.charging").into()))
                }
                let at = if r[16] >> 4 == 0 {
                    r[16] & 15
                } else {
                    r[16] >> 4
                };
                if (1..=6).contains(&at) {
                    s.details.push((S::ActiveDpiStage.label(), at.to_string()))
                }
                s.identity = Identity::Own("M108".into());
                s.own_name = Some("Ninjutso Sora V1");
                Ok(s)
            }
            Self::Beken => {
                let Some(r) = port.input(3, Duration::from_millis(400))? else {
                    return Err(Error::Asleep);
                };
                let name = match r.as_slice() {
                    [3, 32, 64, 1, 0..=100, ..] => "Delux M600 Pro",
                    [3, 85, 64, 1, 0..=100, ..] => "Attack Shark X11",
                    _ => return Err(Error::OtherModel),
                };
                let mut s = sheet(Some(Battery {
                    percent: r[4],
                    charging: None,
                }));
                s.own_name = Some(name);
                s.identity = Identity::Own(format!("beken:{}", r[1]));
                Ok(s)
            }
            Self::Delux(_) => {
                if port.feature_size(12) != Some(33) {
                    return Err(Error::OtherModel);
                }
                let mut q = [0; 33];
                q[..5].copy_from_slice(&[12, 1, 32, 0, 1]);
                port.send_feature(&q)?;
                port.pause(Duration::from_millis(30));
                delux(&port.feature(12, 33)?)
            }
            Self::Mirage(radio) => {
                if port.feature_size(5) != Some(8) || port.feature_size(8) != Some(520) {
                    return Err(Error::OtherModel);
                }
                if mirage(port, 1)?.get(2..6) != Some(b"2945") {
                    return Err(Error::OtherModel);
                }
                if *radio && mirage(port, 0x80)?[2] != 1 {
                    return Err(Error::Asleep);
                }
                let r = mirage(port, 0x90)?;
                let mut s = match (*radio, r[2], r[3]) {
                    (true, 17, percent @ 0..=100) => sheet(Some(Battery {
                        percent,
                        charging: None,
                    })),
                    (false, 16, 2) => sheet(Some(Battery {
                        percent: 100,
                        charging: Some(false),
                    })),
                    (false, 16, 1) => {
                        let mut x = sheet(None);
                        x.charging = Some(true);
                        x.details.push(("USB".into(), t!("aim.charging").into()));
                        x
                    }
                    _ => return Err(Error::UnexpectedReply),
                };
                s.details.push(("Firmware ID".into(), "2945".into()));
                Ok(s)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finalmouse_checks_both_lengths_and_does_not_convert_voltage_to_percent() {
        let mut state = FinalStatus::default();
        for r in [
            &[5, 4, 5, 2, 0xa0, 15][..],
            &[5, 5, 38, 3, 44],
            &[5, 4, 38, 3, 99, 0, 15],
            &[2, 5, 38, 3, 77, 0, 15],
        ] {
            state.ingest(r, 5)
        }
        assert_eq!(state.finish().unwrap().battery_percent, None);
        state.ingest(&[5, 5, 38, 3, 0, 0, 14], 5);
        assert_eq!(state.finish().unwrap().battery_percent, Some(0));
    }
    #[test]
    fn keychron_ignores_empty_status_and_selects_the_active_link() {
        let mut r = [0; 64];
        r[..2].copy_from_slice(&[0xb4, 6]);
        assert_eq!(keychron_status(&r, false), Err(Error::Asleep));
        r[4] = 1;
        r[8..10].copy_from_slice(&1500u16.to_le_bytes());
        r[20] = 128;
        let s = keychron_status(&r, true).unwrap();
        assert_eq!((s.battery_percent, s.charging), (Some(0), Some(true)));
        assert_eq!(keychron_status(&r, false), Err(Error::Asleep));
    }
    #[test]
    fn zero_does_not_mean_missing_and_sleep_is_not_a_measurement() {
        let mut r = [0; 33];
        r[..5].copy_from_slice(&[12, 1, 32, 0, 1]);
        r[8..12].copy_from_slice(b"M802");
        r[15] = 112;
        r[16] = 0x14;
        r[21] = 1;
        assert_eq!(delux(&r).unwrap().battery_percent, Some(0));
        r[18] = 255;
        assert_eq!(delux(&r).unwrap().battery_percent, None);
        r[21] = 0;
        assert_eq!(delux(&r), Err(Error::Asleep));
        r[8] = 65;
        assert_eq!(delux(&r), Err(Error::OtherModel));
    }
}
