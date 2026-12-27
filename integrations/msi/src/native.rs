//! USB Mystic Light 761. Only explicitly sized 5 V headers. No flash,
//! firmware, fan, Super I/O or polling commands. See docs/msi-761.md.
use ngine_core::{
    adapters::HardwareSnapshot,
    config::Rgb,
    device::Error,
    hid,
    layout::Element,
    lights::{Output, Shape, Spot, argb},
    live::Frame,
    openrgb, t,
};
use ngine_ui::{DeviceKind, DirectLights, device_panel::Device};
use std::time::{Duration, Instant};

const HEADERS: [&str; 4] = ["JARGB1", "JARGB2", "JARGB3", "JAF"];
const LIMIT: usize = 240;
const GAP: Duration = Duration::from_millis(100);
const HID: hid::Collection = hid::Collection {
    vid: 0x0db0,
    pid: 0x0076,
    interface: None,
    usage_page: 0xff00,
    usage: 1,
};

pub fn ports() -> Vec<argb::Port> {
    HEADERS
        .map(|label| argb::Port::new(format!("output/{label}"), label, 0, 0, LIMIT))
        .into()
}

fn shape(counts: &[usize]) -> Shape {
    Shape::zones(counts.iter().enumerate().flat_map(|(i, &n)| {
        (0..n).map(move |j| Spot::new((j as f32 + 0.5) / n as f32, (i as f32 + 0.5) / 4.))
    }))
}

pub fn devices() -> Vec<Device> {
    let scan = HardwareSnapshot::default();
    let Some(usb) = scan
        .base_board()
        .and_then(|b| openrgb::msi_761(b, scan.usb()))
    else {
        return Vec::new();
    };
    let counts = argb::lengths(&usb.id, &ports());
    vec![Device {
        kind: DeviceKind::Motherboard,
        instance: usb.id.clone(),
        name: "MSI Mystic Light 761".into(),
        connection: None,
        lights: Some(shape(&counts).into()),
        note: t!("msi.761").into(),
    }]
}

fn busy() -> bool {
    if openrgb::external_active() {
        return true;
    }
    #[cfg(windows)]
    {
        let Ok(list) = ngine_core::process::list() else {
            return true;
        };
        list.iter().any(|(_, name)| {
            matches!(
                name.to_ascii_lowercase().as_str(),
                "ledkeeper2.exe"
                    | "ledkeeper.exe"
                    | "mystic_light_service.exe"
                    | "lightkeeperservice.exe"
                    | "signalrgb.exe"
                    | "signalrgbcore.exe"
                    | "linkmystic.exe"
            )
        })
    }
    #[cfg(not(windows))]
    false
}

pub fn open(id: &str) -> Option<DirectLights> {
    let scan = HardwareSnapshot::default();
    let usb = openrgb::msi_761(scan.base_board()?, scan.usb())?;
    if usb.id != id {
        return None;
    }
    let counts: [usize; 4] = argb::lengths(id, &ports()).try_into().ok()?;
    let shape = shape(&counts);
    let device = if counts == [0; 4] {
        None
    } else {
        if busy() {
            return None;
        }
        Some(HID.open(id).ok()?)
    };
    Some(DirectLights {
        element: Element::Motherboard,
        shape,
        output: Box::new(Board {
            counts,
            device,
            started: false,
            checked: std::cell::Cell::new(Instant::now()),
            last: None,
        }),
    })
}

fn setup(counts: &[usize; 4]) -> [u8; 290] {
    let mut report = [0; 290];
    report[0] = 0x50;
    for (i, row) in report[1..289].chunks_exact_mut(16).enumerate() {
        row[15] = 30;
        if let Some(&n) = counts.get(i).filter(|&&n| n > 0) {
            row[0] = 9;
            for k in [1, 5, 9, 10, 11, 12] {
                row[k] = 255;
            }
            row[13] = 3;
            row[14] = 0x15;
            row[15] = n as u8;
        }
    }
    report
}

fn direct(index: usize, colors: &[Rgb]) -> Result<[u8; 727], Error> {
    if index >= 4 || !(1..=LIMIT).contains(&colors.len()) {
        return Err(Error::UnexpectedReply);
    }
    let mut report = [0; 727];
    report[..2].copy_from_slice(&[0x51, 9]);
    if index < 3 {
        report[2] = 4;
        report[3] = index as u8;
    } else {
        report[2] = 8;
    }
    report[6] = colors.len() as u8;
    for (out, &Rgb(r, g, b)) in report[7..].chunks_exact_mut(3).zip(colors) {
        out.copy_from_slice(&[r, g, b]);
    }
    Ok(report)
}

struct Board {
    counts: [usize; 4],
    device: Option<hid::HidDevice>,
    started: bool,
    checked: std::cell::Cell<Instant>,
    last: Option<Instant>,
}

impl Output for Board {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if frame.zones.len() != self.counts.iter().sum::<usize>()
            || self.counts.iter().any(|&n| n > LIMIT)
        {
            return Err(Error::UnexpectedReply);
        }
        let Some(device) = &self.device else {
            return Ok(());
        };
        if self.checked.get().elapsed() >= Duration::from_secs(1) {
            if busy() {
                return Err(Error::Unavailable);
            }
            self.checked.set(Instant::now());
        }
        if !self.started {
            device
                .send_feature_report(&setup(&self.counts))
                .map_err(|_| Error::Unavailable)?;
            self.started = true;
        }
        let mut start = 0;
        for (i, &n) in self.counts.iter().enumerate().filter(|(_, n)| **n != 0) {
            let data = direct(i, &frame.zones[start..start + n])?;
            if let Some(last) = self.last {
                std::thread::sleep(GAP.saturating_sub(last.elapsed()));
            }
            device
                .send_feature_report(&data)
                .map_err(|_| Error::Unavailable)?;
            self.last = Some(Instant::now());
            start += n;
        }
        Ok(())
    }
    fn pause(&self) -> Duration {
        GAP * self.counts.iter().filter(|&&n| n != 0).count().max(1) as u32
    }
    fn refresh_at(&self) -> Option<Instant> {
        self.started
            .then(|| self.checked.get() + Duration::from_secs(2))
    }
    fn refresh(&self) -> bool {
        false
    }
    fn status(&self) -> Result<(), Error> {
        if self.started && self.checked.get().elapsed() >= Duration::from_secs(1) {
            if busy() {
                return Err(Error::Unavailable);
            }
            self.checked.set(Instant::now());
        }
        Ok(())
    }
    fn release(&mut self) -> Result<(), Error> {
        // The firmware has no documented restore command. Releasing the
        // handle preserves the last frame until reboot / a new owner.
        self.device = None;
        self.started = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_identity_and_one_controller_before_open() {
        let model = "MAG X870E TOMAHAWK WIFI (MS-7E59)";
        let usb = ngine_core::adapters::UsbInstance {
            vid: HID.vid,
            pid: HID.pid,
            id: "unit".into(),
        };
        let one = std::slice::from_ref(&usb);
        assert!(openrgb::msi_761(("MSI", model), one).is_some());
        assert!(openrgb::msi_761(("ASUS", model), one).is_none());
        assert!(openrgb::msi_761(("MSI", "OTHER (MS-7E59)"), one).is_none());
        assert!(openrgb::msi_761(("MSI", model), &[usb.clone(), usb]).is_none());
    }
    #[test]
    fn explicit_only_and_no_persistence() {
        assert_eq!(
            argb::validate(&ports(), &Default::default()).unwrap(),
            [0; 4]
        );
        let setup = setup(&[0, 240, 0, 12]);
        assert_eq!(setup[0], 0x50);
        assert_eq!(setup[1], 0);
        assert_eq!(setup[17], 9);
        assert_eq!(setup[32], 240);
        assert_eq!(setup[64], 12);
        assert_eq!(setup[289], 0);
        assert_eq!(shape(&[0, 240, 0, 12]).spots().len(), 252);
    }
    #[test]
    fn full_size_rgb_including_jaf_and_last_pixel() {
        for (i, addr) in [[4, 0], [4, 1], [4, 2], [8, 0]].into_iter().enumerate() {
            let report = direct(i, &[Rgb(1, 2, 3); 240]).unwrap();
            assert_eq!(report[..7], [0x51, 9, addr[0], addr[1], 0, 0, 240]);
            assert_eq!(report[724..], [1, 2, 3]);
        }
        assert!(direct(4, &[Rgb(0, 0, 0)]).is_err());
        assert!(direct(0, &[Rgb(0, 0, 0); 241]).is_err());
    }
}
