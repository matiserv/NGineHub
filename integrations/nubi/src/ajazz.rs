//! Stock AK820 Pro with FF13 feature commands, not the AA web firmware.
//! Identity, report sizes and physical instance are checked before the first command.
use ngine_core::{
    adapters::{HardwareSnapshot, UsbDescription, UsbInstance},
    device::{Battery, Connection, Error, Origin, Settings, Storage},
    hid::{self, lent},
    layout::Element,
    lights::{Board, Output, Shape, Spot},
    live::Frame,
    protocols::reports::{Place, Port},
    screen::{self, Slide},
};
use ngine_ui::{
    DirectLights,
    catalogue::{Qualifier, UsbModel},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock, Mutex, Weak},
    time::Duration,
};

pub const NAME: &str = "AJAZZ AK820 Pro";
const PRODUCTS: &[&str] = &[
    "AK820 Pro",
    "AK820 PRO",
    "AJAZZ AK820 Pro",
    "AJAZZ AK820 PRO",
    "AK820Pro",
    "AJAZZ AK820Pro",
    "AK820 Pro Keyboard",
    "AK820 PRO Keyboard",
];
pub fn models() -> impl Iterator<Item = UsbModel> {
    [0x8009, 0x800a, 0xfdfd].into_iter().flat_map(|pid| {
        PRODUCTS
            .iter()
            .map(move |name| UsbModel::new(0x0c45, pid).matching(Qualifier::Product(name)))
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Cable,
    Radio,
}
pub fn identify(d: &UsbDescription) -> Option<Link> {
    if d.usb.vid != 0x0c45 || d.usb.id.is_empty() || !PRODUCTS.contains(&d.product.as_str()) {
        return None;
    }
    match d.usb.pid {
        0x8009 | 0x800a => Some(Link::Cable),
        0xfdfd => Some(Link::Radio),
        _ => None,
    }
}
const CONTROL: Place = Place {
    interface: Some(3),
    usages: &[(0xff13, None)],
};
const DATA: Place = Place {
    interface: Some(2),
    usages: &[(0xff68, None)],
};
const RADIO: Place = Place {
    interface: Some(3),
    usages: &[(0xff60, None)],
};

pub(super) fn interface(
    usb: &UsbInstance,
    page: u16,
    interface: i32,
    bytes: usize,
    feature: bool,
) -> bool {
    let Ok(items) = hid::instance_collections(usb.vid, usb.pid, &usb.id) else {
        return false;
    };
    let mut matched = items
        .iter()
        .filter(|d| d.usage_page() == page && d.interface_number() == interface);
    let Some(info) = matched.next() else {
        return false;
    };
    if matched.next().is_some() {
        return false;
    }
    #[cfg(windows)]
    {
        let Ok(path) = info.path().to_str() else {
            return false;
        };
        let size = if feature {
            hid::feature_length(path)
        } else {
            hid::output_length(path)
        };
        size == Some(bytes)
    }
    #[cfg(not(windows))]
    {
        let _ = (bytes, info, feature);
        true
    }
}
pub fn matches(d: &UsbDescription) -> Option<Link> {
    let link = identify(d)?;
    let valid = match link {
        Link::Cable => interface(&d.usb, 0xff13, 3, 65, true),
        Link::Radio => interface(&d.usb, 0xff60, 3, 33, false),
    };
    valid.then_some(link)
}
pub(super) fn current(id: &str, link: Link) -> Result<UsbInstance, Error> {
    let scan = HardwareSnapshot::default();
    scan.usb_descriptions()
        .iter()
        .find(|d| d.usb.id == id && matches(d) == Some(link))
        .map(|d| d.usb.clone())
        .ok_or(Error::OtherModel)
}
pub(super) type Turn = Arc<Mutex<()>>;
pub(super) fn turn(id: &str) -> Turn {
    static BUS: LazyLock<Mutex<BTreeMap<String, Weak<Mutex<()>>>>> =
        LazyLock::new(Default::default);
    let mut bus = BUS.lock().unwrap_or_else(|e| e.into_inner());
    bus.retain(|_, g| g.strong_count() > 0);
    if let Some(lock) = bus.get(id).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(Mutex::new(()));
    bus.insert(id.into(), Arc::downgrade(&lock));
    lock
}

pub fn register(usb: &UsbInstance) {
    if interface(usb, 0xff68, 2, 4097, false) {
        screen::register_upload(
            &usb.id,
            NAME,
            screen::Display {
                width: 128,
                height: 128,
                round: false,
                mono: false,
            },
            screen::Upload {
                max_frames: 140,
                clock: Some(sync_clock),
                send: upload,
            },
        );
    }
}

// Matrix rows have an 18-slot pitch. Navigation and wide keys occupy
// separate firmware slots. Coordinates follow the physical ANSI rows.
fn matrix() -> Vec<(u8, Spot)> {
    let mut out = Vec::new();
    let mut key = |id: u8, code: u8, x: f32, y: u8| {
        let p = Spot::new(x / 16.0, f32::from(y) / 5.);
        out.push((id, if code == 0 { p } else { p.under(code) }));
    };
    key(1, 41, 0.5, 0);
    for f in 0..12 {
        key(2 + f, 58 + f, 2. + f as f32 + f32::from(f / 4) * 0.45, 0)
    }
    for (row, start, x, codes) in [
        (
            1,
            19,
            0.5,
            &[53u8, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46][..],
        ),
        (
            2,
            38,
            2.,
            &[20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48][..],
        ),
        (3, 56, 2.25, &[4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52][..]),
        (4, 74, 2.75, &[29, 27, 6, 25, 5, 17, 16, 54, 55, 56][..]),
    ] {
        for (i, &code) in codes.iter().enumerate() {
            key(start + i as u8, code, x + i as f32, row);
        }
    }
    for (id, code, x, row) in [
        (119, 76, 14.4, 0),
        (103, 42, 14., 1),
        (117, 74, 15.5, 1),
        (37, 43, 0.75, 2),
        (67, 49, 14.25, 2),
        (118, 75, 15.5, 2),
        (55, 57, 0.875, 3),
        (85, 40, 13.875, 3),
        (121, 78, 15.5, 3),
        (73, 225, 1.125, 4),
        (84, 229, 13.1, 4),
        (101, 82, 14.5, 4),
        (91, 224, 0.625, 5),
        (92, 227, 1.875, 5),
        (93, 226, 3.125, 5),
        (94, 44, 6.875, 5),
        (95, 230, 10.5, 5),
        (96, 0, 11.5, 5),
        (98, 228, 12.5, 5),
        (99, 80, 13.5, 5),
        (100, 81, 14.5, 5),
        (102, 79, 15.5, 5),
    ] {
        key(id, code, x, row)
    }
    out
}
pub fn shape() -> Shape {
    Shape::board(
        Board {
            columns: 16.,
            first_row: 0,
        },
        matrix().into_iter().map(|(_, spot)| spot),
    )
}

pub(super) fn command(
    port: &mut dyn Port,
    op: u8,
    arg: u8,
    n: u16,
    delay: u64,
) -> Result<(), Error> {
    let mut packet = [0; 65];
    packet[1..4].copy_from_slice(&[4, op, arg]);
    packet[9..11].copy_from_slice(&n.to_le_bytes());
    exchange(port, &packet, delay)
}
fn exchange(port: &mut dyn Port, packet: &[u8; 65], delay: u64) -> Result<(), Error> {
    port.pause(Duration::from_millis(delay));
    port.send_feature(packet)?;
    port.pause(Duration::from_millis(delay));
    let ack = port.feature(0, 65)?;
    if ack.len() != 65 || ack[0] != 0 {
        return Err(Error::UnexpectedReply);
    }
    Ok(())
}
pub(super) fn control(usb: &UsbInstance) -> Result<Box<dyn Port>, Error> {
    let p = CONTROL.open(usb)?;
    if p.feature_size(0) != Some(65) {
        return Err(Error::OtherModel);
    }
    Ok(Box::new(p))
}
pub fn live(id: &str) -> Option<DirectLights> {
    let bus = turn(id);
    let _locked = bus.lock().ok()?;
    let usb = current(id, Link::Cable).ok()?;
    Some(DirectLights {
        element: Element::Keyboard,
        shape: shape(),
        output: Box::new(Live {
            port: control(&usb).ok()?,
            bus: bus.clone(),
            instance: id.into(),
            slots: matrix().into_iter().map(|v| v.0).collect(),
        }),
    })
}
struct Live {
    port: Box<dyn Port>,
    bus: Turn,
    instance: String,
    slots: Vec<u8>,
}
impl Output for Live {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if self.slots.len() != frame.zones.len() {
            return Err(Error::UnexpectedReply);
        }
        // Skip a frame during a finite transfer. There is no queue to replay.
        let Ok(_lock) = self.bus.try_lock() else {
            return Ok(());
        };
        let _busy = lent::enter(&self.instance).map_err(|_| Error::Recorded)?;
        let mut pixels = [0; 512];
        for ((&slot, rgb), dst) in self
            .slots
            .iter()
            .zip(&frame.zones)
            .zip(pixels.as_chunks_mut::<4>().0)
        {
            dst.copy_from_slice(&[slot, rgb.0, rgb.1, rgb.2]);
        }
        let p = &mut *self.port;
        command(p, 0x20, 0, 8, 5)?;
        for chunk in pixels.as_chunks::<64>().0 {
            let mut data = [0; 65];
            data[1..].copy_from_slice(chunk);
            p.pause(Duration::from_millis(2));
            p.send_feature(&data)?;
        }
        command(p, 2, 0, 0, 5)
    }
    fn pause(&self) -> Duration {
        Duration::from_millis(45)
    }
    // The device resumes the stored effect on timeout. Never send SAVE.
}

fn image(slides: &[Slide]) -> Result<Vec<u8>, Error> {
    if !(1..=140).contains(&slides.len()) {
        return Err(Error::UnexpectedReply);
    }
    let mut bytes = vec![0xff; 256];
    bytes[0] = slides.len() as u8;
    for (i, slide) in slides.iter().enumerate() {
        let f = &slide.frame;
        if (f.width, f.height, f.rgb.len()) != (128, 128, 128 * 128 * 3) {
            return Err(Error::UnexpectedReply);
        }
        bytes[i + 1] = slide.millis.div_ceil(2).clamp(1, 255) as u8;
        for rgb in f.rgb.as_chunks::<3>().0 {
            let value = (u16::from(rgb[0] >> 3) << 11)
                | (u16::from(rgb[1] >> 2) << 5)
                | u16::from(rgb[2] >> 3);
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    bytes.resize(bytes.len().next_multiple_of(4096), 0xff);
    Ok(bytes)
}
fn transfer(commands: &mut dyn Port, data: &mut dyn Port, pixels: &[u8]) -> Result<(), Error> {
    command(commands, 0x18, 0, 0, 35)?;
    command(commands, 0x72, 1, (pixels.len() / 4096) as u16, 35)?;
    for block in pixels.as_chunks::<4096>().0 {
        let mut packet = [0; 4097];
        packet[1..].copy_from_slice(block);
        data.send_output(&packet)?;
        let reply = data
            .input(0, Duration::from_secs(3))?
            .ok_or(Error::NotConfirmed)?;
        if !reply.starts_with(&[1, 0x5a, 2]) {
            return Err(Error::NotConfirmed);
        }
    }
    command(commands, 2, 0, 0, 35)
}
fn upload(id: &str, slides: &[Slide]) -> Result<(), Error> {
    let pixels = image(slides)?;
    let bus = turn(id);
    let _lock = bus.lock().map_err(|_| Error::Unavailable)?;
    let usb = current(id, Link::Cable)?;
    if !interface(&usb, 0xff68, 2, 4097, false) {
        return Err(Error::OtherModel);
    }
    let mut commands = control(&usb)?;
    transfer(&mut *commands, &mut DATA.open(&usb)?, &pixels)
}

fn time_packet([year, month, day, hour, minute, second]: [u16; 6]) -> Result<[u8; 65], Error> {
    if !(2000..=2099).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return Err(Error::UnexpectedReply);
    }
    let mut packet = [0; 65];
    packet[2..10].copy_from_slice(&[
        1,
        0x5a,
        (year - 2000) as u8,
        month as u8,
        day as u8,
        hour as u8,
        minute as u8,
        second as u8,
    ]);
    packet[11] = 4;
    packet[63..].copy_from_slice(&[0xaa, 0x55]);
    Ok(packet)
}
fn sync_clock(id: &str, local: [u16; 6]) -> Result<(), Error> {
    let packet = time_packet(local)?;
    let bus = turn(id);
    let _lock = bus.lock().map_err(|_| Error::Unavailable)?;
    let usb = current(id, Link::Cable)?;
    let mut port = control(&usb)?;
    command(&mut *port, 0x18, 0, 1, 35)?;
    command(&mut *port, 0x28, 0, 1, 35)?;
    port.pause(Duration::from_millis(35));
    port.send_feature(&packet)?;
    command(&mut *port, 2, 0, 0, 35)
}

pub struct Receiver(pub String);
impl Connection for Receiver {
    fn battery(&self) -> Result<Option<Battery>, Error> {
        let bus = turn(&self.0);
        let _lock = bus.lock().map_err(|_| Error::Unavailable)?;
        let usb = current(&self.0, Link::Radio)?;
        let mut port = RADIO.open(&usb)?;
        let mut packet = [0; 33];
        packet[1..3].copy_from_slice(&[0x20, 1]);
        packet[32] = 0x21;
        port.send_output(&packet)?;
        let data = port
            .input(0, Duration::from_millis(500))?
            .ok_or(Error::Asleep)?;
        match data.as_slice() {
            [0x20, 1, 0, value @ 1..=100, ..] => Ok(Some(Battery {
                percent: *value,
                charging: None,
            })),
            [0x20, 1, 0, 0, ..] => Ok(None), // Protocol-specific unknown sentinel.
            _ => Err(Error::UnexpectedReply),
        }
    }
    fn read(&self) -> Result<Settings, Error> {
        let mut state = Settings::new(Storage::Device, Origin::Device);
        state.battery_percent = self.battery()?.map(|b| b.percent);
        Ok(state)
    }
    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_rejects_an_unrepresentable_date() {
        assert!(time_packet([1999, 1, 1, 0, 0, 0]).is_err());
        let p = time_packet([2026, 12, 27, 17, 59, 1]).unwrap();
        assert_eq!(p[4..10], [26, 12, 27, 17, 59, 1]);
        assert_eq!(p[63..], [0xaa, 0x55]);
    }
    #[derive(Default)]
    struct PortTest {
        ops: Vec<u8>,
        blocks: usize,
        bad: bool,
    }
    impl Port for PortTest {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            self.ops.push(report[2]);
            Ok(())
        }
        fn feature(&mut self, _: u8, len: usize) -> Result<Vec<u8>, Error> {
            Ok(vec![0; len])
        }
        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report.len(), 4097);
            assert_eq!(report[0], 0);
            self.blocks += 1;
            Ok(())
        }
        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(Some(vec![1, 0x5a, if self.bad { 1 } else { 2 }]))
        }
        fn pause(&mut self, _: Duration) {}
    }
    #[test]
    fn only_a_complete_transfer_commits_and_neither_saves_to_flash() {
        for bad in [true, false] {
            let mut ctl = PortTest::default();
            let mut data = PortTest {
                bad,
                ..Default::default()
            };
            assert_eq!(transfer(&mut ctl, &mut data, &[0; 8192]).is_err(), bad);
            assert_eq!(data.blocks, if bad { 1 } else { 2 });
            assert_eq!(
                ctl.ops,
                if bad {
                    vec![0x18, 0x72]
                } else {
                    vec![0x18, 0x72, 2]
                }
            );
        }
    }
    #[test]
    fn exact_product_and_cable_are_required() {
        let usb = UsbInstance {
            vid: 0xc45,
            pid: 0x800a,
            id: "a".into(),
        };
        let mut d = UsbDescription {
            usb,
            product: "NK84".into(),
            serial: String::new(),
        };
        assert!(identify(&d).is_none());
        d.product = "AK820 PRO".into();
        assert!(identify(&d) == Some(Link::Cable));
        d.usb.pid = 0xfefe;
        assert!(identify(&d).is_none());
    }
    #[test]
    fn keys_are_distinct_and_wide_keys_use_firmware_slots() {
        let keys = matrix();
        let unique = keys
            .iter()
            .map(|k| k.0)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(unique.len(), keys.len());
        assert_eq!(keys.len(), 81);
        assert!(keys.iter().any(|(i, k)| *i == 103 && k.key == Some(42)));
    }
    #[test]
    fn rgb565_picture_has_bounded_header_and_padding() {
        let mut frame = screen::Frame {
            width: 128,
            height: 128,
            rgb: vec![0; 128 * 128 * 3],
        };
        frame.rgb[..6].copy_from_slice(&[255, 0, 0, 0, 0, 255]);
        let encoded = image(&[Slide { frame, millis: 39 }]).unwrap();
        assert_eq!(encoded.len(), 9 * 4096);
        assert_eq!(encoded[..4], [1, 20, 255, 255]);
        assert_eq!(encoded[256..260], [0, 248, 31, 0]);
        assert_eq!(encoded.last(), Some(&255));
        assert!(image(&[]).is_err());
    }
}
