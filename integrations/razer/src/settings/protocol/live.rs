//! Chroma 2.5. Sterowanie na żywo używa wyłącznie selektora 0. Zapis
//! długości 0F2C jest osobną operacją przed pierwszą klatką.
use super::{Fault, Session, Transport, matrix::Layout};
use crate::{
    detect,
    settings::connection::{Link, bus, endpoint},
};
use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance},
    config::Rgb,
    device::Error,
    hid::{self, HidDevice},
    lights::{
        Output, Shape,
        argb::{self, Port},
    },
    live::Frame,
};
use ngine_ui::{DirectLights, hardware};
use std::time::{Duration, Instant};
const WIRELESS: u16 = 0x0f2c;
const BUDGET: usize = 240;
const PER_PORT: usize = 120;
#[cfg(test)]
mod tests;

pub(crate) fn matrix(pid: u16) -> Option<Layout> {
    matches!(pid, 0x02b0 | 0x02b9 | 0x02ba | 0x02cf | 0x02ea)
        .then(|| Layout::for_pid(pid))
        .flatten()
}

fn route(pid: u16) -> Option<(i32, u8)> {
    Some(match pid {
        0x02b0 | 0x02b9 | 0x02cf | 0x02ea => (3, 31),
        0x02ba => (3, 159),
        0x0063 | 0x0074 | 0x0075 | 0x0a22 | 0x0f27 | WIRELESS | 0x0f43 | 0x0f59 | 0x0f5c => (0, 31),
        0x023e | 0x0a23 | 0x02b1 | 0x0f6a => (2, 31),
        0x02c2 | 0x02c9 | 0x02da => (2, 0x9f),
        0x00e2 | 0x00e3 | 0x02c4 | 0x02d0 | 0x02cc | 0x02cd => (3, 31),
        0x024b | 0x026e | 0x028b | 0x029e..=0x02a0 | 0x02b6..=0x02b8 | 0x02c5..=0x02c7 => {
            (if cfg!(windows) { 2 } else { 1 }, 31)
        }
        _ => return None,
    })
}

pub(crate) fn supports(pid: u16) -> bool {
    matches!(pid, 0x0574 | 0x0548 | 0x056f | 0x058e | 0x05a6 | 0x05a3) || route(pid).is_some()
}
pub(crate) fn register(usb: &UsbInstance) {
    if supports(usb.pid) {
        hardware::register_direct(&usb.id, open);
    }
}
/// Odczyt w tle udostępnia panel portów również przed pierwszą klatką.
pub(crate) fn probe(usb: &UsbInstance) -> Option<[usize; 3]> {
    if usb.pid != WIRELESS {
        return None;
    }
    let _turn = bus(&usb.id).ok()?;
    let handle = endpoint(WIRELESS, &usb.id, |i| i.interface_number() == 0).ok()?;
    let mut device = Link {
        handle,
        wait: Duration::from_millis(5),
    };
    let ports = Ports::read(&mut Session {
        device: &mut device,
    })
    .ok()?;
    let descriptors = ports.descriptors(&usb.id);
    let lengths = argb::lengths(&usb.id, &descriptors);
    argb::register(&usb.id, descriptors);
    lengths.try_into().ok()
}
pub(crate) fn shape(usb: &UsbInstance) -> Option<Shape> {
    let model = detect::model(usb)?;
    if model.pid == 0x0574 {
        return Some(Shape::line(model.kind.art(), 6));
    }
    if let Some(layout) = matrix(usb.pid) {
        let w = usize::from(layout.width);
        let h = usize::from(layout.height);
        return Some(Shape::zones((0..w * h).map(|i| {
            ngine_core::lights::Spot::new(
                ((i % w) as f32 + 0.5) / w as f32,
                ((i / w) as f32 + 0.5) / h as f32,
            )
        })));
    }
    if !supports(usb.pid) {
        return None;
    }
    let count = if usb.pid == WIRELESS {
        let ports = argb::ports(&usb.id)?;
        argb::lengths(&usb.id, &ports).into_iter().sum::<usize>()
    } else {
        1
    };
    (count > 0).then(|| Shape::line(model.kind.art(), count))
}
fn open(instance: &str) -> Option<DirectLights> {
    let hardware = HardwareSnapshot::default();
    let usb = hardware.usb().iter().find(|usb| usb.id == instance)?;
    let model = detect::model(usb)?;
    if model.pid == 0x0574 {
        return Some(DirectLights {
            element: model.kind.art(),
            shape: shape(usb)?,
            output: crate::settings::audio::modern::mabel(instance)?,
        });
    }
    let _turn = bus(instance).ok()?;
    let (mut link, tx): (Box<dyn Transport>, u8) = if let Some((interface, tx)) = route(usb.pid) {
        (
            Box::new(Link {
                handle: endpoint(usb.pid, instance, |info| {
                    if matrix(usb.pid).is_some() {
                        return super::Model::from_pid(usb.pid).is_some_and(|model| {
                            model.accepts(info.interface_number(), info.usage_page(), info.usage())
                        });
                    }
                    info.interface_number() == interface
                })
                .ok()?,
                wait: Duration::from_millis(5),
            }),
            tx,
        )
    } else {
        (
            Box::new(
                super::numbered::Route::for_pid(usb.pid)?
                    .open(instance)
                    .ok()?,
            ),
            31,
        )
    };
    // Release failures survive reopening the handle. Only restore after the
    // device still reports the exact last command sent to each region.
    retry_release(instance, tx, link.as_mut()).ok()?;
    let output = match Device::prepare(usb, link.as_mut(), tx) {
        Ok(d) => d,
        Err(e) => {
            ngine_core::trace::note("razer", format_args!("Chroma {:04X} {e:?}", usb.pid));
            return None;
        }
    };
    Some(DirectLights {
        element: model.kind.art(),
        shape: shape(usb)?,
        output: Box::new(Live {
            link,
            output,
            id: instance.to_owned(),
        }),
    })
}

fn error(e: Fault) -> Error {
    match e {
        Fault::Refused => Error::LightingUnavailable,
        Fault::Broken(e) => e,
    }
}
/// W zapytaniu 0F/80 i 0F/81 bufor ma 80 bajtów, odpowiedź jest zwykle krótsza.
fn list(s: &mut Session, tx: u8, op: u8, id: u8) -> Result<Vec<u8>, Error> {
    let mut args = [0; 80];
    args[0] = id;
    let (n, d) = s
        .get_fitting(tx, (15, op), &args, |n, _| (1..=80).contains(&n))
        .map_err(error)?;
    Ok(d[..n].to_vec())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Region {
    saved: Vec<u8>,
    last: Option<Vec<u8>>,
}
impl Region {
    fn read(s: &mut Session, tx: u8, id: u8) -> Result<Vec<u8>, Error> {
        let mut query = [0; 80];
        query[1] = id;
        let (n, d) = s
            .get_fitting(tx, (15, 0x82), &query, |n, _| (6..=80).contains(&n))
            .map_err(error)?;
        let len = 6 + 3 * usize::from(d[5]);
        if d[..2] != [0, id] || d[5] > 2 || len > n || !matches!(d[2], 0..=9 | 12) {
            return Err(Error::UnexpectedReply);
        }
        Ok(d[..len].to_vec())
    }
    fn restore(&mut self, s: &mut Session, tx: u8) -> Result<(), Error> {
        let Some(last) = &self.last else {
            return Ok(());
        };
        let now = Self::read(s, tx, self.saved[1])?;
        if now == *last {
            s.set(tx, (15, 2), &self.saved).map_err(error)?;
            if Self::read(s, tx, self.saved[1])? != self.saved {
                return Err(Error::NotConfirmed);
            }
        } else if now != self.saved {
            self.last = None;
            return Err(Error::ChangedMeanwhile);
        }
        self.last = None;
        Ok(())
    }
}

struct Device {
    tx: u8,
    matrix: Option<Layout>,
    regions: Vec<Region>,
    strip: Option<(HidDevice, [usize; 3])>,
    checked: Option<Instant>,
}
impl Device {
    fn prepare(usb: &UsbInstance, link: &mut dyn Transport, tx: u8) -> Result<Self, Error> {
        let s = &mut Session { device: link };
        let wireless = usb.pid == WIRELESS;
        let matrix = matrix(usb.pid);
        let mut regions = Vec::new();
        let data = list(s, tx, 0x80, 0)?;
        if !data.len().is_multiple_of(5) {
            return Err(Error::UnexpectedReply);
        }
        for record in data.as_chunks::<5>().0 {
            let id = record[0];
            if *record == [0; 5] {
                continue;
            }
            let allowed = if wireless {
                matches!(id, 26..=28)
            } else {
                matches!(id, 1 | 4 | 5 | 10 | 11 | 16..=18 | 22 | 23)
            };
            if !allowed || record[2] != 3 || regions.iter().any(|r: &Region| r.saved[1] == id) {
                return Err(Error::UnexpectedReply);
            }
            let effects = list(s, tx, 0x81, id)?;
            if effects[0] != id
                || !effects[1..].contains(&if wireless || matrix.is_some() { 8 } else { 1 })
            {
                return Err(Error::LightingUnavailable);
            }
            let saved = Region::read(s, tx, id)?;
            // Direct mode can outlive its process. The ownership gate checks
            // for a competing program. Subsequent changes still abort sends.
            if !effects[1..].contains(&saved[2]) {
                return Err(Error::ChangedMeanwhile);
            }
            regions.push(Region { saved, last: None });
        }
        if regions.is_empty() {
            return Err(Error::LightingUnavailable);
        }
        let strip = if wireless {
            let handle = endpoint(WIRELESS, &usb.id, |i| i.interface_number() == 1)?;
            let ports = Ports::read(s)?;
            let descriptors = ports.descriptors(&usb.id);
            argb::register(&usb.id, descriptors.clone());
            let lengths: [usize; 3] =
                argb::validate(&descriptors, &argb::current(&usb.id.to_lowercase()))
                    .ok_or(Error::ChangedMeanwhile)?
                    .try_into()
                    .unwrap();
            if lengths == [0; 3]
                || lengths
                    .iter()
                    .enumerate()
                    .any(|(i, n)| *n > 0 && !regions.iter().any(|r| r.saved[1] == 26 + i as u8))
            {
                return Err(Error::LightingUnavailable);
            }
            ports.resize(s, lengths)?;
            Some((handle, lengths))
        } else {
            None
        };
        Ok(Self {
            tx,
            matrix,
            regions,
            strip,
            checked: None,
        })
    }
    fn apply(&mut self, link: &mut dyn Transport, frame: &Frame) -> Result<(), Error> {
        let s = &mut Session { device: link };
        let tx = self.tx;
        // Pomiędzy wykryciem a pierwszą klatką może wystartować inny sterownik.
        // Co sekundę sprawdzamy także klientów spoza Synapse i OpenRGB.
        if self
            .checked
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(1))
        {
            for region in &self.regions {
                let expected = region.last.as_ref().unwrap_or(&region.saved);
                if Region::read(s, tx, region.saved[1])? != *expected {
                    return Err(Error::ChangedMeanwhile);
                }
            }
            self.checked = Some(Instant::now());
        }
        if let Some(matrix) = self.matrix {
            let first = self.regions[0].last.is_none();
            if first {
                for r in &mut self.regions {
                    r.last = Some(vec![0, r.saved[1], 8, 0, 0, 0]);
                }
            }
            matrix.send(s, &frame.zones).map_err(error)?;
            if first {
                for r in &mut self.regions {
                    let active = Region::read(s, tx, r.saved[1])?;
                    if active[2] != 8 {
                        return Err(Error::NotConfirmed);
                    }
                    r.last = Some(active);
                }
            }
        } else if let Some((handle, lengths)) = &self.strip {
            let rows = rows(*lengths, &frame.zones)?;
            if self.regions[0].last.is_none() {
                for r in &mut self.regions {
                    r.last = Some(vec![0, r.saved[1], 8, 0, 0, 0]);
                }
                s.set(tx, (15, 2), &[0, 0, 8, 0, 0, 0]).map_err(error)?;
                for r in &mut self.regions {
                    let active = Region::read(s, tx, r.saved[1])?;
                    if active.get(2) != Some(&8) {
                        return Err(Error::NotConfirmed);
                    }
                    r.last = Some(active);
                }
            }
            for row in rows {
                hid::send(handle, &row, true).map_err(|_| Error::Unavailable)?;
            }
        } else {
            let [Rgb(r, g, b)] = frame.zones.as_slice() else {
                return Err(Error::UnexpectedReply);
            };
            for reg in &mut self.regions {
                let cmd = vec![0, reg.saved[1], 1, 0, 0, 1, *r, *g, *b];
                if reg.last.as_ref() != Some(&cmd) {
                    let first = reg.last.is_none();
                    reg.last = Some(cmd.clone());
                    s.set(tx, (15, 2), &cmd).map_err(error)?;
                    if first && Region::read(s, tx, reg.saved[1])? != cmd {
                        return Err(Error::NotConfirmed);
                    }
                }
            }
        }
        Ok(())
    }
}
struct Live {
    id: String,
    link: Box<dyn Transport>,
    output: Device,
}
static OWED: std::sync::Mutex<std::collections::BTreeMap<String, Vec<Region>>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

fn restore_regions(
    instance: &str,
    tx: u8,
    link: &mut dyn Transport,
    regions: &mut [Region],
) -> Result<(), Error> {
    let mut result = Ok(());
    let session = &mut Session { device: link };
    for r in regions.iter_mut() {
        if let Err(e) = r.restore(session, tx) {
            result = Err(e);
        }
    }
    let mut owed = OWED.lock().unwrap();
    if regions.iter().any(|r| r.last.is_some()) {
        owed.insert(instance.to_owned(), regions.to_vec());
    } else {
        owed.remove(instance);
    }
    result
}
fn retry_release(instance: &str, tx: u8, link: &mut dyn Transport) -> Result<(), Error> {
    let pending = OWED.lock().unwrap().remove(instance);
    if let Some(mut pending) = pending {
        restore_regions(instance, tx, link, &mut pending)?;
    }
    Ok(())
}
impl Drop for Live {
    fn drop(&mut self) {
        if self.output.regions.iter().any(|r| r.last.is_some()) {
            let _ = self.release();
        }
    }
}
impl Output for Live {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let _turn = bus(&self.id)?;
        self.output.apply(self.link.as_mut(), frame)
    }
    fn release(&mut self) -> Result<(), Error> {
        if self.output.regions.iter().any(|r| r.last.is_some()) {
            OWED.lock()
                .unwrap()
                .insert(self.id.clone(), self.output.regions.clone());
        }
        let _turn = bus(&self.id)?;
        self.output.checked = None;
        restore_regions(
            &self.id,
            self.output.tx,
            self.link.as_mut(),
            &mut self.output.regions,
        )
    }
    fn pause(&self) -> Duration {
        Duration::from_millis(60)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Ports {
    physical: [usize; 3],
    configured: [u8; 3],
}
impl Ports {
    fn read(s: &mut Session) -> Result<Self, Error> {
        let d = s
            .get(31, (0, 0xb5), &[3, 3, 0, 0, 0, 0, 0, 0], 8)
            .map_err(error)?;
        let c = s
            .get(31, (15, 0x88), &[3, 0, 0, 0, 0, 0, 0], 7)
            .map_err(error)?;
        Self::decode(&d[..8], &c[..7])
    }
    fn decode(d: &[u8], c: &[u8]) -> Result<Self, Error> {
        if d.len() != 8 || d[..2] != [3, 3] || c.len() != 7 || c[0] != 3 {
            return Err(Error::UnexpectedReply);
        }
        let physical =
            std::array::from_fn(|i| usize::from(u16::from_be_bytes([d[2 + i * 2], d[3 + i * 2]])));
        let mut configured = [255; 3];
        for pair in c[1..].as_chunks::<2>().0 {
            let slot = pair[0].wrapping_sub(26) as usize;
            if slot >= 3 || configured[slot] != 255 || usize::from(pair[1]) > PER_PORT {
                return Err(Error::UnexpectedReply);
            }
            configured[slot] = pair[1];
        }
        if physical.iter().sum::<usize>() > BUDGET
            || physical.iter().any(|n| *n > PER_PORT)
            || configured.iter().copied().map(usize::from).sum::<usize>() > BUDGET
        {
            return Err(Error::UnexpectedReply);
        }
        Ok(Self {
            physical,
            configured,
        })
    }
    fn descriptors(&self, instance: &str) -> Vec<Port> {
        let key = instance.to_lowercase();
        let current = argb::current(&key);
        let previous = argb::ports(instance);
        let revised = argb::revision(&key) != 0;
        self.physical
            .iter()
            .enumerate()
            .map(|(i, &n)| {
                let id = format!("argb/{}", i + 1);
                // Zachowaj zastaną konfigurację innych portów. Po edycji
                // długości Auto na tym porcie wraca do detekcji sprzętowej.
                let edited = current.get(&id).is_some_and(|s| s.length.is_some())
                    || (revised
                        && previous
                            .as_ref()
                            .and_then(|p| p.get(i))
                            .is_some_and(|p| p.default_leds == n));
                let count = if !edited && n > 0 && self.configured[i] > 0 {
                    usize::from(self.configured[i])
                } else {
                    n
                };
                Port::new(
                    id,
                    format!("ARGB {}", i + 1),
                    count,
                    usize::from(n != 0),
                    if n == 0 { 0 } else { PER_PORT },
                )
                .limits(64, BUDGET)
            })
            .collect()
    }
    fn resize(&self, s: &mut Session, lengths: [usize; 3]) -> Result<(), Error> {
        if lengths.iter().sum::<usize>() > BUDGET
            || lengths
                .iter()
                .enumerate()
                .any(|(i, n)| *n > PER_PORT || (*n == 0) != (self.physical[i] == 0))
        {
            return Err(Error::UnexpectedReply);
        }
        let mut table = [3, 26, 0, 27, 0, 28, 0];
        let mut next = self.configured;
        for i in 0..3 {
            if self.physical[i] > 0 && !(next[i] == 0 && lengths[i] == self.physical[i]) {
                next[i] = lengths[i] as u8;
            }
            table[2 + 2 * i] = next[i];
        }
        if next.iter().copied().map(usize::from).sum::<usize>() > BUDGET {
            return Err(Error::UnexpectedReply);
        }
        if next == self.configured {
            return Ok(());
        }
        if *self != Self::read(s)? {
            return Err(Error::ChangedMeanwhile);
        }
        s.set(31, (15, 8), &table).map_err(error)?;
        let actual = Self::read(s)?;
        if actual.physical != self.physical || actual.configured != next {
            return Err(Error::NotConfirmed);
        }
        Ok(())
    }
}

fn rows(lengths: [usize; 3], colors: &[Rgb]) -> Result<[[u8; 381]; 3], Error> {
    if lengths.iter().any(|n| *n > PER_PORT)
        || colors.len() > BUDGET
        || colors.is_empty()
        || lengths.iter().sum::<usize>() != colors.len()
    {
        return Err(Error::UnexpectedReply);
    }
    let mut result = [[0; 381]; 3];
    let mut stream = colors.iter();
    for (i, (row, len)) in result.iter_mut().zip(lengths).enumerate() {
        row[1..6].copy_from_slice(&[if i == 2 { 0x84 } else { 4 }, i as u8, i as u8, 0, 119]);
        for (led, Rgb(r, g, b)) in row[6..]
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(stream.by_ref().take(len))
        {
            led.copy_from_slice(&[*r, *g, *b]);
        }
    }
    Ok(result)
}
