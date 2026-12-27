//! Światła w pamięci roboczej. Warianty USB, mapy i formaty opisane w
//! docs/keyboard-coverage.md. CK720 i CK721 mają różne kolekcje i układy danych.
mod map;

use ngine_core::{
    adapters::HardwareSnapshot,
    config::Rgb,
    device::Error,
    hid,
    layout::Element,
    lights::{Output, Shape},
    live::Frame,
    openrgb, t,
};
use ngine_ui::{DeviceKind, DirectLights, device_panel::Device};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Model {
    Mk850,
    Sk620,
    Ck720,
    Ck721,
}

impl Model {
    fn find(pid: u16) -> Option<Self> {
        match pid {
            0x0069 => Some(Self::Mk850),
            0x0157 | 0x0159 => Some(Self::Sk620),
            0x016b => Some(Self::Ck720),
            0x016d => Some(Self::Ck721),
            _ => None,
        }
    }

    fn collection(self, pid: u16) -> hid::Collection {
        let (interface, usage) = if self == Self::Ck721 { (3, 2) } else { (1, 1) };
        hid::Collection {
            vid: 0x2516,
            pid,
            interface: Some(interface),
            usage_page: 0xff00,
            usage,
        }
    }
}

pub(super) fn native(pid: u16) -> bool {
    Model::find(pid).is_some()
}

pub(super) fn connected() -> Vec<Device> {
    HardwareSnapshot::default()
        .usb()
        .iter()
        .filter(|usb| usb.vid == 0x2516 && !usb.id.is_empty())
        .filter_map(|usb| {
            let model = Model::find(usb.pid)?;
            let name = match model {
                Model::Mk850 => "MK850",
                Model::Sk620 if usb.pid == 0x0159 => "SK620 White",
                Model::Sk620 => "SK620 Black",
                Model::Ck720 => "CK720",
                Model::Ck721 => "CK721",
            };
            let note = match model {
                Model::Mk850 => t!("coolermaster.mk850"),
                Model::Sk620 => t!("coolermaster.sk620"),
                _ => t!("coolermaster.ck"),
            };
            Some(Device {
                instance: usb.id.clone(),
                kind: DeviceKind::Keyboard,
                name: format!("Cooler Master {name}"),
                lights: Some(model.shape().into()),
                connection: None,
                note: note.into(),
            })
        })
        .collect()
}

fn busy() -> bool {
    #[cfg(windows)]
    {
        use std::{sync::Mutex, time::Instant};
        static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_none_or(|(t, _)| t.elapsed() >= Duration::from_secs(1)) {
            let running = ngine_core::process::list()
                .map(|list| {
                    list.iter().any(|(_, name)| {
                        ["MasterPlusApp.exe", "SignalRgb.exe"]
                            .iter()
                            .any(|other| name.eq_ignore_ascii_case(other))
                    })
                })
                .unwrap_or(true);
            *last = Some((Instant::now(), running));
        }
        if last.is_some_and(|(_, running)| running) {
            return true;
        }
    }
    openrgb::external_active()
}

pub(super) fn open(instance: &str) -> Option<DirectLights> {
    if instance.is_empty() || busy() {
        return None;
    }
    let scan = HardwareSnapshot::default();
    let usb = scan
        .usb()
        .iter()
        .find(|usb| usb.id == instance && usb.vid == 0x2516)?;
    let model = Model::find(usb.pid)?;
    let device = model.collection(usb.pid).open(instance).ok()?;
    Some(DirectLights {
        element: Element::Keyboard,
        shape: model.shape(),
        output: Box::new(Live {
            model,
            device,
            engaged: false,
            busy,
        }),
    })
}

trait Transport {
    fn send(&mut self, report: &[u8; 65]) -> Result<(), Error>;
}
fn matching(sent: &[u8; 65], reply: &[u8]) -> bool {
    let data = if reply.len() == 65 && reply[0] == 0 {
        &reply[1..]
    } else {
        reply
    };
    data.len() == 64
        && data.starts_with(&sent[1..3])
        && (sent[1..3] != [0x56, 0x83] || data[2] == sent[3])
}
#[test]
fn lighting_ack_must_match_block() {
    let mut sent = [0; 65];
    sent[1..4].copy_from_slice(&[0x56, 0x83, 2]);
    assert!(matching(&sent, &sent[1..]));
    let mut late = sent;
    late[3] = 1;
    assert!(!matching(&sent, &late));
    assert!(!matching(&sent, &[0; 64]));
}
impl Transport for hid::HidDevice {
    fn send(&mut self, report: &[u8; 65]) -> Result<(), Error> {
        hid::send(self, report, false).map_err(|_| Error::Unavailable)?;
        if matches!(report[1..3], [0x56, 0x83 | 0x81] | [0x41, 0x05 | 0]) {
            let mut answer = [0; 65];
            let deadline = std::time::Instant::now() + Duration::from_millis(150);
            while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
                let n = self
                    .read_timeout(&mut answer, left.as_millis().max(1) as i32)
                    .map_err(|_| Error::Unavailable)?;
                if n == 0 {
                    break;
                }
                if matching(report, &answer[..n]) {
                    return Ok(());
                }
            }
            return Err(Error::NotConfirmed);
        } else if report[1..3] == [0x51, 0x28] {
            std::thread::sleep(Duration::from_millis(3));
        }
        Ok(())
    }
}

struct Live<T: Transport> {
    model: Model,
    device: T,
    engaged: bool,
    busy: fn() -> bool,
}

impl<T: Transport> Live<T> {
    fn write(&mut self, head: &[u8], payload: &[u8]) -> Result<(), Error> {
        let mut report = [0; 65];
        let split = head.len() + 1;
        report[1..split].copy_from_slice(head);
        report[split..split + payload.len()].copy_from_slice(payload);
        self.device.send(&report)
    }

    fn start(&mut self) -> Result<(), Error> {
        self.engaged = true;
        match self.model {
            Model::Sk620 => {
                self.write(&[0x41, 5], &[])?;
                let mut direct = [0; 16];
                direct[..2].copy_from_slice(&[0x56, 0x81]);
                direct[4] = 1;
                direct[8] = 9;
                direct[12..].fill(0xbb);
                self.write(&direct, &[])
            }
            Model::Mk850 => {
                self.write(&[0x51, 0, 0, 0, 5], &[])?;
                self.write(&[0x51, 0x28, 0, 0, 0xff], &[])
            }
            _ => {
                self.write(&[0x80, 1, 1, 2, 2], &[])?;
                self.write(&[1, 0x81, 0xc8, 0, 1, 0, 0x12], &[])
            }
        }
    }

    fn paint(&mut self, colours: &[Rgb]) -> Result<(), Error> {
        let mut data = [0u8; 580];
        let stride = if self.model == Model::Ck721 { 4 } else { 3 };
        for (i, &(_, address)) in self.model.keys().iter().enumerate() {
            let Rgb(r, g, b) = colours.get(i).copied().unwrap_or_default();
            let offset = usize::from(address) * stride;
            data[offset..offset + 3].copy_from_slice(&[r, g, b]);
            if stride == 4 {
                data[offset + 3] = 0xff;
            }
        }
        match self.model {
            Model::Mk850 | Model::Sk620 => {
                // V2 SK620 has an extra header block with the first 40 RGB
                // bytes. MK850 starts directly at numbered block one.
                let blocks = if self.model == Model::Sk620 {
                    let mut first = [0; 24];
                    first[..2].copy_from_slice(&[0x56, 0x83]);
                    first[4] = 1;
                    first[8..10].copy_from_slice(&384u16.to_le_bytes());
                    first[11] = 193;
                    first[16..20].fill(255);
                    self.write(&first, &data[..40])?;
                    &data[40..]
                } else {
                    &data[..540]
                };
                for (i, chunk) in blocks.as_chunks::<60>().0.iter().enumerate() {
                    self.write(&[0x56, 0x83, i as u8 + 1, 0], chunk)?;
                }
                self.write(&[0x51, 0x28, 0, 0, 0xff], &[])
            }
            Model::Ck720 => {
                for (i, chunk) in data[..80 * 3].chunks(18 * 3).enumerate() {
                    self.write(
                        &[
                            0x56,
                            0x42,
                            0,
                            0,
                            2,
                            (chunk.len() / 3) as u8,
                            (i * 18) as u8,
                            0,
                        ],
                        chunk,
                    )?;
                }
                Ok(())
            }
            Model::Ck721 => {
                self.write(&[0x0c, 0x85, 0, 0, 0x1c, 1], &data[..58])?;
                for (i, chunk) in data[58..71 * 4].chunks(62).enumerate() {
                    self.write(&[0x0c, i as u8 + 1], chunk)?;
                }
                Ok(())
            }
        }
    }
}

impl<T: Transport> Output for Live<T> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if (self.busy)() {
            self.engaged = false;
            return Err(Error::Unavailable);
        }
        let result =
            if self.engaged { Ok(()) } else { self.start() }.and_then(|_| self.paint(&frame.zones));
        if result.is_err() {
            let _ = self.release();
        }
        result
    }

    fn release(&mut self) -> Result<(), Error> {
        if self.engaged && !(self.busy)() {
            match self.model {
                Model::Sk620 => self.write(&[0x41, 0], &[])?,
                Model::Mk850 => {
                    self.write(&[0x41, 0x80], &[])?;
                    self.write(&[0x51, 0x28, 0, 0, 1], &[])?;
                }
                // Dla CK udokumentowano tylko zakończenie statycznym kolorem.
                Model::Ck720 | Model::Ck721 => self.paint(&[])?,
            }
        }
        self.engaged = false;
        Ok(())
    }
}
impl<T: Transport> Drop for Live<T> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
mod tests;
