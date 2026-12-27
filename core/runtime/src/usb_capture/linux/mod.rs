//! Linux: usbmon, moduł zwykłego jądra. Urządzenie, jego adres i opisy podaje
//! sysfs, a zdarzenia `/dev/usbmonN`. Sterownik HID zostaje na swoim miejscu,
//! więc urządzenie i każdy program, który z nim rozmawia, działają dalej.
//!
//! NGineHub nie działa jako root. Gdy konto nie może czytać usbmon, robi to
//! mały pomocnik uruchamiany przez polkit na czas jednego nagrania. Czytanie
//! i filtr prywatności w obu przypadkach są w pakiecie `ngine-usbmon`.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use ngine_usbmon::device::{DEVICES, Device};
use ngine_usbmon::environment::{HELPER, Kernel, POLICY, Roots, Trust};
use ngine_usbmon::helper::Order;
use ngine_usbmon::{Recorder, Usbmon};

use super::{Availability, Details, Endpoint, Interface, Place, Prompt};
use crate::adapters;

mod writer;

/// Niczego nie trzeba pobierać z osobnej strony.
pub(super) const WEBSITE: Option<&str> = None;
/// Ten program rejestruje okno autoryzacji w terminalu.
const TERMINAL_AGENT: &str = "/usr/bin/pkttyagent";
/// Obok programu, w rozpakowanym archiwum.
const PARTS: &str = "usb-capture";

/// Ostatnim razem polkit nie miał gdzie zapytać o hasło. Z góry nie da się
/// tego sprawdzić.
static NO_AGENT: AtomicBool = AtomicBool::new(false);

pub(super) fn availability(bus: Option<u16>) -> Availability {
    state(&Roots::system(), bus)
}

fn state(roots: &Roots, bus: Option<u16>) -> Availability {
    if bus.is_some_and(|bus| roots.is_readable(bus)) {
        return Availability::Ready;
    }
    match roots.kernel() {
        Kernel::Closed => return Availability::Unavailable,
        Kernel::Missing => return Availability::Missing,
        Kernel::Outdated => return Availability::Inactive,
        Kernel::Loaded | Kernel::Unloaded => {}
    }
    if !roots.has_polkit() {
        return Availability::NotPermitted;
    }
    match roots.helper() {
        Trust::Good => Availability::Ready,
        Trust::Missing => Availability::HelperMissing,
        Trust::Doubtful => Availability::Untrusted,
    }
}

pub(super) fn prompt(bus: Option<u16>) -> Prompt {
    question(&Roots::system(), bus)
}

fn question(roots: &Roots, bus: Option<u16>) -> Prompt {
    if bus.is_some_and(|bus| roots.is_readable(bus)) {
        return Prompt::None;
    }
    match roots.kernel() {
        Kernel::Unloaded => Prompt::PermissionAndModule,
        _ => Prompt::Permission,
    }
}

pub(super) fn advice(place: Option<&Place>) -> Option<String> {
    let program = std::env::current_exe().ok()?;
    let parts = program.parent()?.join(PARTS);
    let terminal = Path::new(TERMINAL_AGENT).exists();
    let agent = (NO_AGENT.load(Ordering::Relaxed) && terminal).then(std::process::id);
    let bus = place.and_then(|place| place.bus);
    advise(state(&Roots::system(), bus), &parts, bus, agent)
}

/// `agent`: numer naszego procesu, gdy brakuje okna autoryzacji.
fn advise(
    state: Availability,
    parts: &Path,
    bus: Option<u16>,
    agent: Option<u32>,
) -> Option<String> {
    match state {
        // Agent pyta o hasło w tym terminalu i działa, dopóki się go nie
        // zamknie.
        Availability::Ready => agent.map(|id| format!("pkttyagent --process {id}")),
        Availability::HelperMissing | Availability::Untrusted => install(parts),
        // Bez polkit administrator może na chwilę oddać jeden plik. Prawo
        // znika razem z modułem albo po restarcie.
        Availability::NotPermitted => bus.map(|bus| {
            format!("sudo modprobe usbmon && sudo chown \"$(id -un)\" /dev/usbmon{bus}")
        }),
        _ => None,
    }
}

/// Te same polecenia opisuje `docs/linux.md`.
fn install(parts: &Path) -> Option<String> {
    let quoted = |name: &str| {
        let path = parts.join(name);
        let text = path.to_str().filter(|_| path.is_file())?;
        let plain = !text.chars().any(char::is_control);
        plain.then(|| format!("'{}'", text.replace('\'', r"'\''")))
    };
    let folder = Path::new(HELPER).parent()?.to_str()?;
    let program = quoted(Path::new(HELPER).file_name()?.to_str()?)?;
    let policy = quoted(Path::new(POLICY).file_name()?.to_str()?)?;
    let root = "sudo install -o root -g root";
    Some(format!(
        "{root} -m 0755 -d {folder} && {root} -m 0755 {program} {HELPER} \
         && {root} -m 0644 {policy} {POLICY}"
    ))
}

/// Gniazdo, np. `1-3.2`.
#[derive(Clone, Debug)]
pub(super) struct Seat(String);

pub(super) fn find(instance: &str) -> Option<Place> {
    let node = adapters::usb_node(instance)?;
    let port = node.file_name()?.to_str()?;
    let device = Device::open(node.parent()?, port).ok()?;
    Some(place(instance, device))
}

fn place(instance: &str, device: Device) -> Place {
    let mut details = Details {
        revision: Some(device.model.revision),
        topology: device.port.clone(),
        ..Details::default()
    };
    let mut interfaces = Vec::new();
    for interface in device.interfaces {
        let number = interface.number;
        interfaces.push(Interface {
            number,
            class: interface.class,
            subclass: interface.subclass,
            protocol: interface.protocol,
        });
        details
            .endpoints
            .extend(interface.endpoints.iter().map(|end| Endpoint {
                interface: number,
                address: end.address,
                transfer: end.transfer,
            }));
        if !interface.descriptor.is_empty() {
            details
                .report_descriptors
                .push((number, interface.descriptor));
        }
        details.behind.extend(interface.behind);
    }
    Place {
        instance: instance.to_owned(),
        vid: device.model.vid,
        pid: device.model.pid,
        bus: Some(device.bus),
        address: device.address.into(),
        interfaces,
        details,
        seat: Seat(device.port),
    }
}

/// Urządzenie z tego miejsca, o ile nadal jest tym samym.
fn device(devices: &Path, place: &Place) -> Option<Device> {
    let device = Device::open(devices, &place.seat.0).ok()?;
    let same = Some(device.bus) == place.bus
        && u16::from(device.address) == place.address
        && (device.model.vid, device.model.pid) == (place.vid, place.pid)
        && Some(device.model.revision) == place.details.revision;
    same.then_some(device)
}

/// Pilnuje połączenia, a nie samego adresu: trzyma otwarty katalog, który
/// znika razem z urządzeniem.
pub(super) struct Watch(Device);

impl Watch {
    pub fn new(place: &Place) -> Option<Self> {
        device(Path::new(DEVICES), place).map(Self)
    }

    pub fn is_here(&self) -> bool {
        self.0.is_here()
    }
}

pub(super) fn writer(place: &Place, bus: u16) -> io::Result<writer::Worker> {
    let device = device(Path::new(DEVICES), place).ok_or(io::ErrorKind::NotFound)?;
    let roots = Roots::system();
    if roots.is_readable(bus) {
        let source = Usbmon::open(Path::new("/dev"), Path::new("/sys/class/usbmon"), bus)?;
        return Ok(writer::Worker::direct(Recorder::new(source, device)));
    }
    // Uprawnienia mogły zniknąć, a pliki zmienić się od czasu sprawdzenia
    // w oknie.
    if !roots.has_polkit() || roots.helper() != Trust::Good {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let order = Order::new(&device, roots.kernel() == Kernel::Unloaded);
    Ok(writer::Worker::helper(&order))
}

#[cfg(test)]
mod tests;
