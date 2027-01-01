//! Keyboards with a dedicated configuration collection. Never interpret a
//! vendor-specific FF60 interface as VIA after a failed identity check.
mod atk;
pub(crate) use atk::axes::source as mad_axes;
mod f99;
mod glw;
mod hero;
mod hfd;
mod kochi;
mod m484;

use ngine_core::{
    adapters::{UsbDescription, UsbInstance},
    device::{Choice, Error, Input, Magnetic, Origin, Setting, Settings, Storage, Unit},
    hid::{self, HidDevice},
};
use std::sync::Mutex;

const BAD: Error = Error::UnexpectedReply;
type Change<'a> = Option<(&'a Settings, &'a Settings)>;

const MCHOSE: [&str; 4] = [
    "MCHOSE Ace 68 Air III",
    "MCHOSE Ace 68 Air II",
    "MCHOSE Ace 68 V2 III",
    "MCHOSE Mix 87 III",
];
const KOCHI: &str = "Kochi Hummingbird 68";
const MAD: &str = "MADLIONS MAD68 HE";
const MINI: &str = "AULA MINI60HE MAX";
const HERO: &str = "AULA HERO 68 XS";
const F99: &str = "AULA F99 Pro";

pub fn models() -> impl Iterator<Item = (u16, u16, &'static str)> {
    IDS.iter()
        .filter(|row| row.2 != "M484")
        .map(|&(vid, pid, name, _)| (vid, pid, name))
        .chain([m484::REDRAGON, m484::WRAITH].map(|name| (0x0416, 0x7372, name)))
}

pub const IDS: &[(u16, u16, &str, Option<&str>)] = &[
    (0x41e4, 0x2132, MCHOSE[0], None),
    (0x41e4, 0x2120, MCHOSE[1], None),
    (0x3837, 0x3024, MCHOSE[2], None),
    (0x3837, 0x300d, MCHOSE[3], None),
    (0x1ca2, 0x0901, KOCHI, Some("KOCHI68 Keyboard")),
    (0x373b, 0x105c, MAD, Some("MAD68")),
    (0x0416, 0x7372, "M484", None),
    (0x0c45, 0x80a1, MINI, None),
    (0x0c45, 0xfefc, MINI, None),
    (0x372e, 0x103e, HERO, None),
    (0x372e, 0x106c, HERO, None),
    (0x3554, 0xfa09, F99, None),
];

pub fn title(usb: &UsbInstance) -> Option<&'static str> {
    IDS.iter()
        .find(|row| (row.0, row.1) == (usb.vid, usb.pid))
        .map(|row| row.2)
}

pub fn matches(device: &UsbDescription) -> bool {
    IDS.iter().any(|&(vid, pid, _, name)| {
        (vid, pid) == (device.usb.vid, device.usb.pid)
            && name.is_none_or(|s| s == device.product.trim())
    })
}

trait Link {
    fn send(&mut self, data: &[u8]) -> Result<(), Error>;
    fn receive(&mut self) -> Result<Vec<u8>, Error>;

    fn exchange(&mut self, data: &[u8]) -> Result<Vec<u8>, Error> {
        self.send(data)?;
        self.receive()
    }
}

struct Bus {
    device: HidDevice,
    report: u8,
    length: usize,
}

impl Bus {
    fn open(usb: &UsbInstance) -> Result<Self, Error> {
        let (page, usage, interface, report, length) = match title(usb).ok_or(Error::OtherModel)? {
            MAD => (0xff60, 0x61, Some(1), 0, 32),
            F99 => (0xff02, 2, None, 0x13, 19),
            HERO => (
                0xff60,
                0x61,
                Some(2),
                9,
                if usb.pid == 0x106c { 19 } else { 63 },
            ),
            MINI if usb.pid == 0x80a1 => (0xff68, 0x61, None, 0, 64),
            MINI => (0xff80, 1, None, 0, 32),
            KOCHI => (0xffa0, 1, None, 0, 64),
            "M484" => (0xff1b, 0x91, Some(2), 1, 63),
            name if MCHOSE.contains(&name) => (1, 0, Some(1), 0, 64),
            _ => return Err(Error::OtherModel),
        };
        let candidates = hid::instance_collections(usb.vid, usb.pid, &usb.id)?;
        let mut paths = candidates
            .iter()
            .filter(|info| {
                info.usage_page() == page
                    && info.usage() == usage
                    && interface.is_none_or(|i| info.interface_number() == i)
            })
            .filter_map(|info| info.path().to_str().ok());
        let path = paths.next().ok_or(Error::Unavailable)?;
        if paths.any(|p| cfg!(windows) || p != path) {
            return Err(Error::Ambiguous);
        }
        #[cfg(windows)]
        if hid::output_length(path) != Some(length + 1) {
            return Err(Error::OtherModel);
        }
        let device = hid::open_instance_path(path, &usb.id).map_err(|_| Error::Unavailable)?;
        let mut buf = [0; 65];
        for _ in 0..32 {
            if device
                .read_timeout(&mut buf, 0)
                .map_err(|_| Error::Unavailable)?
                == 0
            {
                return Ok(Self {
                    device,
                    report,
                    length,
                });
            }
        }
        Err(Error::Unavailable)
    }
}

impl Link for Bus {
    fn send(&mut self, data: &[u8]) -> Result<(), Error> {
        if data.len() > self.length {
            return Err(BAD);
        }
        let mut report = vec![0; self.length + 1];
        report[0] = self.report;
        report[1..][..data.len()].copy_from_slice(data);
        hid::send(&self.device, &report, false).map_err(|_| Error::Unavailable)
    }
    fn receive(&mut self) -> Result<Vec<u8>, Error> {
        let offset = usize::from(self.report != 0);
        let mut reply = vec![0; self.length + offset];
        let count = self
            .device
            .read_timeout(&mut reply, 1000)
            .map_err(|_| Error::Unavailable)?;
        if count == 0 {
            return Err(Error::Unavailable);
        }
        if count != reply.len() || (offset != 0 && reply[0] != self.report) {
            return Err(BAD);
        }
        Ok(reply.split_off(offset))
    }
}

static BUS: Mutex<()> = Mutex::new(());

pub fn run(usb: &UsbInstance, change: Change<'_>) -> Result<Settings, Error> {
    let _turn = BUS.lock().unwrap_or_else(|e| e.into_inner());
    let mut link = Bus::open(usb)?;
    let read = |bus: &mut Bus, change: Change<'_>| match title(usb) {
        Some(KOCHI) => kochi::settings(bus, change),
        Some(MAD) => atk::settings(bus, change),
        Some(HERO) => hero::settings(bus, usb.pid == 0x106c, change),
        Some(F99) => f99::settings(bus, change),
        Some(MINI) => hfd::settings(bus, usb.pid == 0xfefc, change),
        Some("M484") => m484::settings(bus, change),
        Some(name) if MCHOSE.contains(&name) => glw::settings(bus, change),
        _ => Err(Error::OtherModel),
    };
    if let Some((before, after)) = change {
        let fresh = read(&mut link, None)?;
        if fresh.own_name != before.own_name
            || !fresh.same_profile(before)
            || !after.same_profile(before)
            || after
                .changed_from(before)
                .iter()
                .any(|key| fresh.value(*key).is_none() || fresh.value(*key) != before.value(*key))
        {
            return Err(Error::ChangedMeanwhile);
        }
        return read(&mut link, change)?.confirm(before, after);
    }
    read(&mut link, None)
}

pub fn profile(usb: &UsbInstance, number: u8) -> Result<Settings, Error> {
    if !title(usb).is_some_and(|name| MCHOSE.contains(&name)) {
        return Err(Error::Unavailable);
    }
    let _turn = BUS.lock().unwrap_or_else(|e| e.into_inner());
    let mut link = Bus::open(usb)?;
    glw::profile(&mut link, number)?;
    glw::settings(&mut link, None)
}

fn rates() -> std::sync::Arc<[Choice]> {
    Choice::list(&[
        (1000, "1000 Hz"),
        (2000, "2000 Hz"),
        (4000, "4000 Hz"),
        (8000, "8000 Hz"),
    ])
}
