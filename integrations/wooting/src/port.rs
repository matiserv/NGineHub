//! Kolekcja HID, przez którą klawiatura przyjmuje polecenia i kolory.

use std::{thread::sleep, time::Duration};

use ngine_core::{
    adapters::UsbInstance,
    device::Error,
    hid::{self, HidDevice},
};
use windows::{
    Win32::{
        Devices::HumanInterfaceDevice::{
            HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetPreparsedData,
            HidP_GetCaps, PHIDP_PREPARSED_DATA,
        },
        Foundation::HANDLE,
        Storage::FileSystem::{
            CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
            OPEN_EXISTING,
        },
    },
    core::HSTRING,
};

use crate::protocol::{Port, Wire};

pub struct HidPort {
    device: HidDevice,
    wire: Wire,
    input: usize,
    output: usize,
}

impl HidPort {
    /// Strona HID mówi o protokole pewniej niż model, bo zmienia go aktualizacja
    /// klawiatury.
    pub fn open(usb: &UsbInstance) -> Result<Self, Error> {
        let mut found = hid::instance_collections(usb.vid, usb.pid, &usb.id)?
            .into_iter()
            .filter_map(|info| {
                let is_numbered = match info.usage_page() {
                    0x1337 => false,
                    0xff55 => true,
                    _ => return None,
                };
                let path = info.path().to_str().ok()?;
                let caps = capabilities(path)?;
                Some(Self {
                    wire: protocol(usb, is_numbered, &caps)?,
                    input: usize::from(caps.InputReportByteLength).max(1),
                    output: usize::from(caps.OutputReportByteLength),
                    device: hid::open_instance_path(path, &usb.id).ok()?,
                })
            });
        let first = found.next().ok_or(Error::Unavailable)?;
        match found.next() {
            Some(_) => Err(Error::Ambiguous),
            None => Ok(first),
        }
    }
}

fn protocol(usb: &UsbInstance, numbered: bool, caps: &HIDP_CAPS) -> Option<Wire> {
    if usb.vid == 0x03eb {
        return (matches!(usb.pid, 0xff01 | 0xff02)
            && !numbered
            && caps.FeatureReportByteLength >= 8
            && caps.InputReportByteLength == 129
            && caps.OutputReportByteLength == 129)
            .then_some(Wire::Legacy {
                full: usb.pid == 0xff02,
            });
    }
    wire(numbered, caps)
}

/// `None`, gdy długości raportów nie pasują do żadnej znanej klawiatury.
/// Windows wlicza w nie bajt numeru.
fn wire(is_numbered: bool, caps: &HIDP_CAPS) -> Option<Wire> {
    const COMMAND: u16 = 8;
    if caps.FeatureReportByteLength < COMMAND || caps.InputReportByteLength < COMMAND {
        return None;
    }
    match (is_numbered, caps.OutputReportByteLength) {
        (false, 65) => Some(Wire::Plain { small: true }),
        (false, 257) => Some(Wire::Plain { small: false }),
        (true, 257..) => Some(Wire::Numbered),
        _ => None,
    }
}

/// Uchwyt bez praw dostępu wystarcza, więc nie przeszkadza innym programom.
fn capabilities(path: &str) -> Option<HIDP_CAPS> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    let mut caps = HIDP_CAPS::default();
    // SAFETY: uchwyt zamyka OwnedHandle, opis zwalniamy raz, a struktura żyje
    // do końca wywołania.
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let plain = FILE_FLAGS_AND_ATTRIBUTES(0);
        let path = HSTRING::from(path);
        let file = CreateFileW(&path, 0, share, None, OPEN_EXISTING, plain, None).ok()?;
        let file = OwnedHandle::from_raw_handle(file.0);
        let mut description = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(HANDLE(file.as_raw_handle()), &mut description) {
            return None;
        }
        let status = HidP_GetCaps(description, &mut caps);
        HidD_FreePreparsedData(description);
        (status == HIDP_STATUS_SUCCESS).then_some(caps)
    }
}

impl Port for HidPort {
    fn wire(&self) -> Wire {
        self.wire
    }

    fn max_output(&self) -> usize {
        self.output
    }

    fn command(&mut self, report: &[u8; 8]) -> Result<(), Error> {
        hid::send(&self.device, report, true).map_err(|_| Error::Unavailable)
    }

    /// Krótszy raport hidapi dopełnia zerami do długości z opisu.
    fn colours(&mut self, report: &[u8]) -> Result<(), Error> {
        hid::send(&self.device, report, false).map_err(|_| Error::Unavailable)
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        let mut report = vec![0; self.input];
        let received = self
            .device
            .read_timeout(&mut report, wait.as_millis() as i32)
            .map_err(|_| Error::Unavailable)?;
        report.truncate(received);
        Ok((received > 0).then_some(report))
    }

    fn pause(&mut self, time: Duration) {
        sleep(time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_variants_reach_a_working_profile_query_without_hardware() {
        use ngine_ui::catalogue::Support;
        for row in crate::catalogue() {
            let (vid, pid) = row.usb.expect("missing Wooting USB variant");
            let usb = UsbInstance {
                vid,
                pid,
                id: "simulation".into(),
            };
            let devices = [usb];
            let (model, usb) = crate::present(&devices).next().expect("unrecognised model");
            assert_eq!(model.title(), row.name);
            let numbered = vid == 0x31e3;
            let length = if numbered { 257 } else { 129 };
            let caps = HIDP_CAPS {
                InputReportByteLength: length,
                OutputReportByteLength: length,
                FeatureReportByteLength: 8,
                ..Default::default()
            };
            let routed = protocol(usb, numbered, &caps).is_some_and(|wire| {
                let mut bus = crate::protocol::tests::fake(wire);
                crate::protocol::profiles(&mut bus) == Ok(Some((1, 4))) && !bus.sent().is_empty()
            });
            assert_eq!(row.support != Support::Recognised, routed, "{}", row.name);
        }
    }

    #[test]
    fn only_known_report_lengths_are_used() {
        let caps = |input, output, feature| HIDP_CAPS {
            InputReportByteLength: input,
            OutputReportByteLength: output,
            FeatureReportByteLength: feature,
            ..Default::default()
        };
        let small = wire(false, &caps(65, 65, 8));
        assert_eq!(small, Some(Wire::Plain { small: true }));
        let large = wire(false, &caps(257, 257, 8));
        assert_eq!(large, Some(Wire::Plain { small: false }));
        assert_eq!(wire(true, &caps(2047, 2047, 8)), Some(Wire::Numbered));
        for (is_numbered, output) in [(false, 129), (false, 0), (true, 65)] {
            assert_eq!(wire(is_numbered, &caps(257, output, 8)), None);
        }
        assert_eq!(wire(false, &caps(257, 257, 0)), None);
        let old = UsbInstance {
            vid: 0x03eb,
            pid: 0xff02,
            id: "Two".into(),
        };
        assert_eq!(
            protocol(&old, false, &caps(129, 129, 8)),
            Some(Wire::Legacy { full: true })
        );
        assert_eq!(protocol(&old, true, &caps(129, 129, 8)), None);
        assert_eq!(protocol(&old, false, &caps(257, 257, 8)), None);
    }
}
