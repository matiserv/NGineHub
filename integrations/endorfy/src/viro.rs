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

fn query(
    mut receive: impl FnMut() -> Option<Report>,
    send: impl FnOnce(Report) -> Result<(), Error>,
    delay: impl Fn(Duration),
) -> Result<u8, Error> {
    // Odrzucamy zaległe i powtarzane dane wejściowe przed nową prośbą.
    let mut previous = None;
    for _ in 0..32 {
        let next = receive();
        let drained = next == previous || next.is_none_or(|r| r[1] == 0);
        previous = next;
        if drained {
            break;
        }
    }
    let mut out = [0; 62];
    out[..10].copy_from_slice(&[6, 7, 0x80, 5, 0x5a, 3, 0, 0xd6, 0x0c, 0]);
    send(out)?;

    let mut frame = Vec::new();
    for _ in 0..12 {
        delay(Duration::from_millis(60));
        let Some(report) = receive() else { continue };
        if previous.replace(report) == Some(report) || report[0] != 7 {
            continue;
        }
        let Some(chunk) = report.get(3..3 + usize::from(report[1])) else {
            return Err(Error::UnexpectedReply);
        };
        frame.extend_from_slice(chunk);
        if let Some(percent) = battery_frame(&mut frame) {
            return Ok(percent);
        }
    }
    Err(Error::Asleep)
}

// Jedna odpowiedź może trafić w kilku raportach. Liczymy tylko bajty bieżącego
// fragmentu. Po nim odbiornik często pozostawia dane poprzedniej odpowiedzi.
fn battery_frame(stream: &mut Vec<u8>) -> Option<u8> {
    while stream.len() >= 4 {
        let size = usize::from(u16::from_le_bytes([stream[2], stream[3]]));
        if stream[0] != 5 || size > 256 {
            stream.remove(0);
            continue;
        }
        let message = stream.get(4..4 + size)?;
        if let (0x5d, &[0xd6, 0x0c, 0, _, percent @ 0..=100, ..]) = (stream[1], message) {
            return Some(percent);
        }
        stream.drain(..4 + size);
    }
    None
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
        assert_eq!(
            query(|| Some(stale), |_| Ok(()), |_| {}),
            Err(Error::Asleep)
        );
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
            assert_eq!(battery_frame(&mut packet), None);
        }
    }
}
