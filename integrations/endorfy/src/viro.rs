//! Odczyt baterii przez RACE. Brak zapisu ustawień i danych o ładowaniu.
//! Ograniczony do odbiornika o znanym układzie raportów, patrz docs/coverage-extra.md.
use ngine_core::{
    adapters::UsbInstance,
    device::{Connection, Error, Origin, Settings, Storage},
    hid,
};
use std::{sync::Mutex, time::Duration};

pub(super) struct Viro(pub UsbInstance);

type Report = [u8; 62];

fn matches(i: &hid::Interface, usb: &UsbInstance) -> bool {
    !usb.id.is_empty()
        && i.instance.as_deref() == Some(&usb.id)
        && (i.vid, i.pid) == (0x3738, 0x0072)
        && (usb.vid, usb.pid) == (i.vid, i.pid)
        && (i.usage_page, i.usage, i.shape.input, i.shape.output) == (0xff13, 1, 62, 62)
        && i.shape.reports.contains(&('i', 7))
        && i.shape.reports.contains(&('o', 6))
}

impl Connection for Viro {
    fn read(&self) -> Result<Settings, Error> {
        static BUS: Mutex<()> = Mutex::new(());
        let _held = BUS.lock().unwrap_or_else(|e| e.into_inner());
        let mut candidates = hid::survey().into_iter().filter(|i| matches(i, &self.0));
        let path = candidates.next().ok_or(Error::Unavailable)?.path;
        if candidates.next().is_some() {
            return Err(Error::OtherModel);
        }
        let device = hid::open_instance_path(&path, &self.0.id).map_err(|_| Error::Unavailable)?;
        #[cfg(windows)]
        let request =
            hid::Requests::open_checked(&path, Some(&self.0.id)).map_err(|_| Error::Unavailable)?;
        let receive = || {
            let mut input = [0; 62];
            input[0] = 7;
            #[cfg(windows)]
            request.input(&mut input).ok()?;
            #[cfg(target_os = "linux")]
            if device.get_input_report(&mut input).ok()? != input.len() {
                return None;
            }
            Some(input)
        };
        let level = query(
            receive,
            |output| hid::send(&device, &output, false).map_err(|_| Error::Unavailable),
            std::thread::sleep,
        )?;
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.battery_percent = Some(level);
        Ok(settings)
    }

    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }
}

// RACE packet header (type, response, size LE) inside the HID payload.
// Match only a complete status-success reply. A short packet never borrows
// padding bytes from the rest of the 62-byte HID report.
fn battery_frame(stream: &[u8]) -> Option<u8> {
    let mut remaining = stream;
    while let [5, opcode, lo, hi, tail @ ..] = remaining {
        let length = usize::from(u16::from_le_bytes([*lo, *hi]));
        let payload = tail.get(..length)?;
        if *opcode == 0x5d
            && let [0xd6, 12, 0, _, level @ 0..=100, ..] = payload
        {
            return Some(*level);
        }
        remaining = &tail[length..];
    }
    None
}

fn battery_request() -> Report {
    let mut packet = [0; 62];
    let command = [0xd6, 12, 0];
    packet[0] = 6;
    packet[1] = (command.len() + 4) as u8;
    packet[2] = 0x80;
    packet[3..7].copy_from_slice(&[5, 0x5a, command.len() as u8, 0]);
    packet[7..10].copy_from_slice(&command);
    packet
}

fn query(
    mut receive: impl FnMut() -> Option<Report>,
    mut send: impl FnMut(Report) -> Result<(), Error>,
    delay: impl Fn(Duration),
) -> Result<u8, Error> {
    // GET_INPUT_REPORT can keep returning the same mailbox after a successful
    // refresh. Give a changed packet priority. A stable reply must recur after
    // two independent requests and be complete in a single report.
    let mut previous = receive();
    for attempt in 0..2 {
        send(battery_request())?;
        let mut frame = Vec::new();
        let mut repeated = None;
        for _ in 0..7 {
            delay(Duration::from_millis(55));
            let Some(packet) = receive() else {
                repeated = None;
                continue;
            };
            if packet[0] != 7 || packet[1] == 0 {
                repeated = None;
                continue;
            }
            let bytes = packet
                .get(3..3 + usize::from(packet[1]))
                .ok_or(Error::UnexpectedReply)?;
            if previous.replace(packet) == Some(packet) {
                repeated = battery_frame(bytes);
                continue;
            }
            repeated = None;
            frame.extend_from_slice(bytes);
            if let Some(level) = battery_frame(&frame) {
                return Ok(level);
            }
        }
        if attempt == 1
            && let Some(level) = repeated
        {
            return Ok(level);
        }
    }
    Err(Error::Asleep)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn report(bytes: &[u8]) -> Report {
        let mut r = [0xff; 62];
        r[0] = 7;
        r[1] = bytes.len() as u8;
        r[3..3 + bytes.len()].copy_from_slice(bytes);
        r
    }

    #[test]
    fn one_query_skips_stale_frames_and_combines_fragments() {
        let stale = report(&[5, 0x5d, 5, 0, 0xd6, 12, 0, 1, 56]);
        let first = report(&[5, 0x5b, 2, 0, 10, 12, 5, 0x5d, 5]);
        let mut data = [
            stale,
            stale,
            stale,
            first,
            first,
            report(&[0, 0xd6, 12, 0, 1, 83]),
        ]
        .into_iter();
        assert_eq!(
            query(
                || data.next(),
                |out| {
                    assert_eq!(out[..10], [6, 7, 128, 5, 90, 3, 0, 214, 12, 0]);
                    assert!(out[10..].iter().all(|&b| b == 0));
                    Ok(())
                },
                |_| {}
            ),
            Ok(83)
        );
        let mut sent = 0;
        assert_eq!(
            query(
                || Some(stale),
                |_| {
                    sent += 1;
                    Ok(())
                },
                |_| {}
            ),
            Ok(56)
        );
        assert_eq!(sent, 2);
        let empty = report(&[]);
        assert_eq!(
            query(|| Some(empty), |_| Ok(()), |_| {}),
            Err(Error::Asleep)
        );
        let zero = report(&[5, 0x5d, 5, 0, 0xd6, 12, 0, 1, 0]);
        assert_eq!(query(|| Some(zero), |_| Ok(()), |_| {}), Ok(0));
    }
    #[test]
    fn rejects_other_commands_invalid_percentages_and_status_errors() {
        for data in [
            [0xd6, 12, 0, 1, 101],
            [0xd6, 11, 0, 1, 55],
            [0xd6, 12, 1, 1, 21],
        ] {
            let mut packet = vec![5, 0x5d, 5, 0];
            packet.extend(data);
            assert_eq!(battery_frame(&packet), None);
        }
    }
}
