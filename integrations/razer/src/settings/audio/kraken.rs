//! Kraken V3 Pro receiver, USB CDC MI_04. The cable (052D) is never opened.
//! Only one outstanding operation, no heartbeat or periodic colour writes.
use ngine_core::device::{Battery, Error};
#[cfg(windows)]
mod serial;
#[cfg(windows)]
pub(super) use serial::Port;

type Command = [u8; 28];
type Payload = [u8; 21];
#[cfg(test)]
pub(crate) fn features() -> Vec<String> {
    [
        "Windows CDC",
        "battery",
        "Sidetone",
        "SleepTime",
        "Haptics",
        "RGB (write only)",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

fn path_matches(path: &str) -> bool {
    path.to_ascii_lowercase()
        .starts_with(r"\\?\usb#vid_1532&pid_052c&mi_04#")
}
fn sum(data: &[u8]) -> u8 {
    data.iter().fold(0u8, |n, b| n.wrapping_add(*b))
}
fn command(op: u8, write: bool, values: &[u8]) -> Command {
    let mut packet = [0; 28];
    packet[..7].copy_from_slice(&[1, 243, 255, 24, 2, if write { 33 } else { 32 }, op]);
    packet[7..7 + values.len()].copy_from_slice(values);
    if op == 64 {
        packet[27] = sum(&packet[7..27]).wrapping_neg();
    }
    packet
}

/// HCI events can be fragmented or batched. Consume event boundaries, not
/// arbitrary byte offsets inside a malformed payload.
fn reply(sent: &Command, bytes: &mut Vec<u8>) -> Result<Option<Payload>, Error> {
    while bytes.len() >= 3 {
        if bytes[0] != 4 {
            return Err(Error::UnexpectedReply);
        }
        let length = 3 + usize::from(bytes[2]);
        if length > bytes.len() {
            return Ok(None);
        }
        let event: Vec<_> = bytes.drain(..length).collect();
        if event == [4, 255, 1, 233] {
            return Err(Error::Asleep);
        }
        if event.len() != 31 || event[..6] != [4, 14, 28, 1, 243, 255] || event[7..10] != sent[4..7]
        {
            continue;
        }
        let data: Payload = event[10..].try_into().unwrap();
        if sent[6] == 64 && data[0] != sent[7] {
            continue;
        }
        if event[6] != 0
            || (sent[6] == 64 && (data[1] != 1 || sum(&data) != 0))
            || (sent[6] != 64 && sent[5] == 33 && data[..20] != sent[7..27])
        {
            return Err(Error::NotConfirmed);
        }
        return Ok(Some(data));
    }
    Ok(None)
}
fn battery(data: Payload) -> Result<Battery, Error> {
    if !matches!(data[0], 1 | 5) || data[3] > 100 {
        return Err(Error::UnexpectedReply);
    }
    Ok(Battery {
        percent: data[3],
        charging: Some(data[0] == 5),
    })
}
fn sleep(data: &[u8]) -> Result<u32, Error> {
    let seconds = u16::from_le_bytes([data[1], data[2]]);
    if data[0] > 1 || !(900..=3600).contains(&seconds) || !seconds.is_multiple_of(60) {
        return Err(Error::UnexpectedReply);
    }
    Ok(u32::from(seconds / 60) * u32::from(data[0]))
}
fn sleep_write(current: &[u8], minutes: u32) -> Result<[u8; 3], Error> {
    sleep(current)?;
    if minutes == 0 {
        return Ok([0, current[1], current[2]]);
    }
    if !(15..=60).contains(&minutes) {
        return Err(Error::UnexpectedReply);
    }
    let [a, b] = (minutes as u16 * 60).to_le_bytes();
    Ok([1, a, b])
}
#[test]
fn serial_scope_and_partial_events() {
    assert!(path_matches(r"\\?\USB#VID_1532&PID_052C&MI_04#id"));
    assert!(!path_matches(r"\\?\USB#VID_1532&PID_052C&MI_03#id"));
    assert!(!path_matches(r"\\?\USB#VID_1532&PID_052D&MI_04#id"));
    let req = command(64, false, &[139]);
    assert_eq!(sum(&req[7..]), 0);
    let mut pending = vec![4, 255, 1, 232, 4, 14, 28, 1, 243, 255, 0, 2, 32, 64, 139];
    assert_eq!(reply(&req, &mut pending), Ok(None));
    pending.extend([1, 1, 1, 3]);
    pending.resize(31, 0);
    assert_eq!(reply(&req, &mut pending.clone()), Err(Error::NotConfirmed));
    pending[30] = sum(&pending[10..30]).wrapping_neg();
    assert_eq!(reply(&req, &mut pending).unwrap().unwrap()[4], 3);
    assert_eq!(reply(&req, &mut vec![4, 255, 1, 233]), Err(Error::Asleep));
}
#[test]
fn preserve_zero_and_disabled_timeout() {
    let mut data = [0; 21];
    assert!(battery(data).is_err());
    data[0] = 1;
    assert_eq!(battery(data).unwrap().percent, 0);
    data[0] = 5;
    assert_eq!(battery(data).unwrap().charging, Some(true));
    assert_eq!(sleep_write(&[1, 132, 3], 0).unwrap(), [0, 132, 3]);
    assert_eq!(sleep_write(&[0, 132, 3], 60).unwrap(), [1, 16, 14]);
    assert!(sleep_write(&[0, 132, 3], 14).is_err());
}
