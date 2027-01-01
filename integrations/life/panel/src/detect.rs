//! Pasywne wykrywanie. Pytamy Windows o identyfikatory USB, a działający
//! silnik jedynie o ostatnią listę urządzeń. Bez otwierania HID. Silnik startuje
//! tylko dla własnego wyglądu urządzenia, którego bez niego nie widać.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

use lifengine_core::catalog::{Product, Protocol};
use lifengine_core::gadget::{Gadget, Kind};
use lifengine_core::{Command, Model, Update, VENDOR, ipc, lights};
use lifengine_device::centurion::{self, Headset};
use lifengine_device::report_mouse::{self, ReportMouse};
use ngine_core::adapters::{HardwareSnapshot, UsbInstance};
use ngine_core::device::Connection;
use ngine_core::lights::LooksCache;
use ngine_ui::device_panel::{Device, Lights};
use ngine_ui::{DetectedDevice, DeviceKind};

use crate::connection::EngineConnection;

pub fn connected(scan: &HardwareSnapshot) -> Vec<DetectedDevice> {
    let usb = scan.usb();
    if !usb.iter().any(|device| device.vid == VENDOR) {
        ngine_core::dpi_shift::register(crate::INTEGRATION.id, []);
        return Vec::new();
    }
    if ngine_ui::integration_active(crate::INTEGRATION.id) {
        light_receivers(usb);
    }
    for device in usb.iter().filter(|usb| usb.vid == VENDOR) {
        lifengine_device::game_panel::register_screen(device);
    }
    let gadgets = snapshot();
    register_shifts(usb, &gadgets);
    find(usb, gadgets)
        .into_iter()
        .map(|device| DetectedDevice {
            kind: device.kind,
            name: device.name,
            instance: Some(device.instance),
            shared_rgb: device.shared_rgb,
        })
        .collect()
}

fn register_shifts(usb: &[UsbInstance], gadgets: &[Gadget]) {
    use ngine_core::{device::Error, dpi_shift::Source};
    let sources = usb
        .iter()
        .filter(|device| device.vid == VENDOR)
        .filter_map(|device| {
            let instance = device.id.clone();
            if let Some(mouse) =
                lifengine_device::legacy_mouse::Mouse::new(device.pid, instance.clone())
            {
                return Some((instance, mouse.dpi_shift()?));
            }
            let mut candidates = gadgets.iter().filter(|g| g.instance == instance);
            let gadget = candidates.next()?;
            if candidates.next().is_some() || !gadget.dpi_shift || gadget.connection == 0 {
                return None;
            }
            let values = &gadget.dpi.as_ref()?.options;
            let range = *values.iter().min()?..=*values.iter().max()?;
            let connection = gadget.connection;
            let source = Source::new(range, move |dpi, held| {
                let (mut tx, _rx) = ipc::connect().map_err(|_| Error::Unavailable)?;
                if held.down() {
                    tx.send(&Command::DpiShift(instance.clone(), connection, dpi))
                        .map_err(|_| Error::Unavailable)?;
                    held.wait();
                }
                tx.finish().map_err(|_| Error::Unavailable)
            })
            .session(connection);
            Some((device.id.clone(), source))
        });
    ngine_core::dpi_shift::register(crate::INTEGRATION.id, sources);
}

/// Hub włącza światła wykrytym urządzeniom, a tych za odbiornikiem nie wykryje,
/// dopóki nie działa silnik. Raz, żeby nie wskrzeszać go po zamknięciu.
fn light_receivers(usb: &[UsbInstance]) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if ipc::is_apart()
        || STARTED.load(Ordering::Acquire)
        || lights::behind_receivers(LooksCache::default().current(), usb).is_empty()
        || STARTED.swap(true, Ordering::AcqRel)
    {
        return;
    }
    // Start trwa do kilku sekund, a na ten skan czeka lista urządzeń.
    let starter = std::thread::Builder::new()
        .name("LogiNGine lights".into())
        .spawn(|| {
            // Następny skan spróbuje jeszcze raz.
            if !crate::link::ensure_lights() {
                STARTED.store(false, Ordering::Release);
            }
        });
    if starter.is_err() {
        STARTED.store(false, Ordering::Release);
    }
}

fn snapshot() -> Vec<Gadget> {
    // Nawet zawieszony silnik może zatrzymać najwyżej jeden odczyt.
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return Vec::new();
    }
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::Builder::new()
        .name("LogiNGine inventory".into())
        .spawn(move || {
            let _ = tx.send(read_state().unwrap_or_default());
            BUSY.store(false, Ordering::Release);
        });
    if reader.is_err() {
        BUSY.store(false, Ordering::Release);
        return Vec::new();
    }
    rx.recv_timeout(Duration::from_millis(180))
        .unwrap_or_default()
}

fn read_state() -> std::io::Result<Vec<Gadget>> {
    let (mut tx, mut rx) = ipc::connect()?;
    tx.send(&Command::Probe)?;
    // Pełna sesja wysyła najpierw konfigurację. Tryb RGB zwraca sam stan.
    for _ in 0..2 {
        if let Some(Update::State(state)) = rx.recv()? {
            let _ = tx.finish();
            remember(&state.gadgets);
            return Ok(state.gadgets);
        }
    }
    Ok(Vec::new())
}

pub(crate) fn device_kind(kind: Kind) -> Option<DeviceKind> {
    Some(match kind {
        Kind::Mouse => DeviceKind::Mouse,
        Kind::Keyboard => DeviceKind::Keyboard,
        Kind::Headset => DeviceKind::Headset,
        Kind::Wheel => DeviceKind::Wheel,
        Kind::Speaker => DeviceKind::Speakers,
        Kind::Other => return None,
    })
}

/// Urządzenie znalezione przez silnik albo rozpoznane po numerze USB.
struct Found {
    kind: DeviceKind,
    pid: u16,
    name: String,
    instance: String,
    protocol: Protocol,
    shared_rgb: bool,
    lights: Option<Lights>,
    note: String,
}

impl Found {
    /// Opis dla wspólnego panelu. Kierownica ma własną stronę.
    fn into_shared(self) -> Option<Device> {
        if self.kind == DeviceKind::Wheel {
            return None;
        }
        Some(Device {
            lights: self.lights,
            note: self.note,
            kind: self.kind,
            connection: connection(self.protocol, self.pid, &self.instance),
            name: self.name,
            instance: self.instance,
        })
    }
}

fn connection(protocol: Protocol, pid: u16, instance: &str) -> Option<Arc<dyn Connection>> {
    let instance = instance.to_owned();
    Some(match protocol {
        Protocol::HidPlusPlus => Arc::new(EngineConnection::new(instance)),
        Protocol::GamePanel if pid == 0xc22b => return None,
        Protocol::GamePanel => Arc::new(lifengine_device::game_panel::Board::new(pid, instance)?),
        Protocol::LegacyMouse => {
            Arc::new(lifengine_device::legacy_mouse::Mouse::new(pid, instance)?)
        }
        Protocol::G300 => Arc::new(ReportMouse::new(report_mouse::Model::G300, instance)),
        Protocol::G600 => Arc::new(ReportMouse::new(report_mouse::Model::G600, instance)),
        Protocol::Centurion => Arc::new(Headset::new(centurion::Model::find(pid)?, instance)),
        Protocol::AstroA50 | Protocol::G930 => {
            Arc::new(lifengine_device::audio::Headset::new(pid, instance)?)
        }
        Protocol::Unknown => return None,
    })
}

/// Sprzęt dla wspólnego panelu. Działa w wątku okna, więc zamiast pytać
/// silnik, bierze jego ostatnią odpowiedź.
pub fn shared_devices() -> Vec<Device> {
    let scan = HardwareSnapshot::default();
    find(scan.usb(), known_gadgets())
        .into_iter()
        .filter_map(Found::into_shared)
        .collect()
}

/// Czy jest podłączona kierownica z własną stroną.
pub fn has_wheel() -> bool {
    let scan = HardwareSnapshot::default();
    let mut usb = scan.usb().iter();
    usb.any(|device| device.vid == VENDOR && Model::of(device.pid).is_some())
}

pub fn known_gadgets() -> Vec<Gadget> {
    last_gadgets().clone()
}

/// Ostatnia lista silnika. Tylko z niej znamy urządzenia za odbiornikiem.
pub(crate) fn last_gadgets() -> MutexGuard<'static, Vec<Gadget>> {
    static LAST: Mutex<Vec<Gadget>> = Mutex::new(Vec::new());
    LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn remember(gadgets: &[Gadget]) {
    *last_gadgets() = gadgets.to_vec();
}

fn find(usb: &[UsbInstance], gadgets: Vec<Gadget>) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    let mut reported = Vec::new();
    // Match cable and radio only after confirming the current USB parent and
    // removing repeated HID reports. Unit numbers are not globally unique.
    let mut units = std::collections::HashMap::<_, Vec<_>>::new();
    for gadget in gadgets {
        let port = usb
            .iter()
            .find(|device| device.vid == VENDOR && device.id == gadget.usb_id());
        let (Some(port), Some(kind)) = (port, device_kind(gadget.kind)) else {
            continue;
        };
        // Ta sama nazwa, zanim silnik wystartuje i po jego starcie.
        let name = match Product::find(port.pid) {
            Some(known) => known.name,
            None if gadget.kind == Kind::Mouse && gadget.instance.contains(':') => {
                lifengine_core::catalog::paired_mouse(&gadget.model).unwrap_or(gadget.name.trim())
            }
            None => gadget.name.trim(),
        };
        if reported_pid(&gadget) != Some(port.pid)
            || name.is_empty()
            || name.chars().any(char::is_control)
        {
            continue;
        }
        if Product::find(port.pid).is_some_and(|p| p.protocol == Protocol::GamePanel) {
            // Silnik publikuje przyciski. Raporty świateł i LCD czyta panel.
            continue;
        }
        reported.push(port.id.clone());
        let same = |other: &Found| other.kind == kind && other.instance == gadget.instance;
        if found.iter().any(same) {
            continue;
        }
        if let Some(number) = unit(&gadget) {
            let model = ngine_core::layout::split_link(gadget.name.trim()).0;
            units.entry((kind, number)).or_default().push((
                gadget.instance.contains(':'),
                gadget.instance.clone(),
                model.to_owned(),
            ));
        }
        found.push(Found {
            lights: lights::shape(&gadget).map(|(_, shape)| shape.into()),
            note: match gadget.game_mode {
                Some(active) => [
                    gadget.firmware.as_str(),
                    if active {
                        ngine_core::t!("device.game_on")
                    } else {
                        ngine_core::t!("device.game_off")
                    },
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
                None => gadget.firmware.clone(),
            },
            kind,
            pid: port.pid,
            name: name.into(),
            protocol: Protocol::HidPlusPlus,
            shared_rgb: gadget.software_rgb(),
            instance: gadget.instance,
        });
    }
    for candidates in units.values() {
        let [(a_radio, a_id, a_name), (b_radio, b_id, b_name)] = candidates.as_slice() else {
            continue;
        };
        if a_radio != b_radio && !a_name.is_empty() && a_name.eq_ignore_ascii_case(b_name) {
            let radio = if *a_radio { a_id } else { b_id };
            found.retain(|entry| &entry.instance != radio);
        }
    }
    let silent = usb
        .iter()
        .filter(|device| device.vid == VENDOR && !reported.contains(&device.id));
    for device in silent.filter_map(known) {
        // Lista Windows może powtórzyć to samo urządzenie.
        if !found.iter().any(|other| other.instance == device.instance) {
            found.push(device);
        }
    }
    found
}

fn unit(gadget: &Gadget) -> Option<u32> {
    let (_, unit) = gadget.legacy_id()?.split_once('-')?;
    u32::from_str_radix(unit, 16).ok()
}

/// Silnik zaczyna identyfikator urządzenia od numeru produktu USB.
fn reported_pid(gadget: &Gadget) -> Option<u16> {
    let hex = gadget.id.split(['-', '~']).next()?;
    u16::from_str_radix(hex, 16).ok()
}

fn known(device: &UsbInstance) -> Option<Found> {
    let (kind, name, protocol) = if let Some((model, _)) = Model::of(device.pid) {
        (DeviceKind::Wheel, model.name, Protocol::HidPlusPlus)
    } else if device.pid == 0xc531 {
        // Only a receiver until the pairing register identifies the mouse.
        // An actual HID++ 2.0 gadget reported by the engine takes precedence.
        (DeviceKind::Mouse, "Logitech C531", Protocol::LegacyMouse)
    } else {
        let product = Product::find(device.pid)?;
        (device_kind(product.kind)?, product.name, product.protocol)
    };
    let panel = lifengine_device::game_panel::Board::new(device.pid, device.id.clone());
    let lights = panel
        .as_ref()
        .and_then(|b| lights::shape(&b.gadget()))
        .map(|(_, shape)| shape.into());
    Some(Found {
        kind,
        pid: device.pid,
        name: name.into(),
        instance: device.id.clone(),
        protocol,
        // Światłami do wspólnych efektów steruje tylko silnik.
        shared_rgb: lights.is_some()
            || protocol == Protocol::HidPlusPlus && kind != DeviceKind::Wheel,
        lights,
        note: if device.pid == 0xc24c {
            ngine_core::t!("life.g400s").into()
        } else if device.pid == 0xc229 {
            format!(
                "{} {}",
                ngine_core::t!("life.gkeys"),
                ngine_core::t!("life.g19")
            )
        } else if panel.as_ref().is_some_and(|p| p.screen()) {
            format!(
                "{} {}",
                ngine_core::t!("life.gkeys"),
                ngine_core::t!("life.screen_priority")
            )
        } else if panel.is_some() {
            ngine_core::t!("life.gkeys").into()
        } else {
            String::new()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(pid: u16, id: &str) -> UsbInstance {
        UsbInstance {
            vid: VENDOR,
            pid,
            id: id.into(),
        }
    }

    #[test]
    fn usb_detection_excludes_unrelated_vendors_and_empty_receivers() {
        let usb = [
            usb(0xc260, "wheel"),
            usb(0xc543, "receiver"),
            UsbInstance {
                vid: 0x1234,
                ..usb(0xc08b, "other")
            },
            usb(0x0a78, "speakers"),
        ];
        let found = find(&usb, Vec::new());
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].kind, DeviceKind::Wheel);
        assert_eq!(found[1].kind, DeviceKind::Speakers);
    }

    #[test]
    fn active_session_names_override_usb_without_losing_wireless_devices() {
        let gadget = |id: &str, instance: &str, kind, name: &str| Gadget {
            id: id.into(),
            instance: instance.into(),
            name: name.into(),
            kind,
            ..Default::default()
        };
        let usb = [usb(0xc08b, "a"), usb(0xc543, "b")];
        let found = find(
            &usb,
            vec![
                gadget("C08B-00000123", "a", Kind::Mouse, "G502"),
                gadget("C543-00000124", "b:1", Kind::Keyboard, "G915"),
                gadget("C543-00000125", "b:2", Kind::Headset, "G733"),
                gadget("0A78", "c", Kind::Speaker, "Stale"),
            ],
        );
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].name, "Logitech G502 HERO");
        assert_eq!(found[1].name, "G915");
        assert_eq!(found[1].kind, DeviceKind::Keyboard);
        assert_eq!(found[2].kind, DeviceKind::Headset);
        assert_eq!(found[2].instance, "b:2");
    }

    #[test]
    fn identical_mice_survive_mixed_discovery_and_stale_reports_are_ignored() {
        let usb = [usb(0xc08b, "a"), usb(0xc08b, "b")];
        let mouse = |instance: &str| Gadget {
            id: "C08B~serialless".into(),
            instance: instance.into(),
            kind: Kind::Mouse,
            name: "G502".into(),
            ..Default::default()
        };
        let found = find(&usb, vec![mouse("a"), mouse("removed")]);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].instance, "a");
        assert_eq!(found[1].instance, "b");
        assert!(found[1].shared_rgb);
    }

    /// Mysz kolegi: raz z listy USB, raz z silnika, i zawsze jedna.
    #[test]
    fn one_mouse_is_one_entry_with_one_name_whatever_the_engine_says() {
        let mouse = |id: &str, instance: &str| Gadget {
            id: id.into(),
            instance: instance.into(),
            kind: Kind::Mouse,
            name: "G502 HERO Gaming Mouse".into(),
            ..Default::default()
        };
        let one = [usb(0xc08b, "a")];
        let known = mouse("C08B-01020304~a-ff", "a");
        for gadgets in [
            vec![],
            vec![known.clone()],
            // Silnik podał ją dwa razy.
            vec![known.clone(), known.clone()],
            // Starszy silnik nie znał jej numeru USB i wymyślał własny.
            vec![mouse("C08B-01020304", "hid0123456789abcdef")],
            // Wirtualna mysz z G HUB.
            vec![known.clone(), mouse("C231", "hidfedcba9876543210")],
        ] {
            let found = find(&one, gadgets);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].name, "Logitech G502 HERO");
            assert_eq!(found[0].instance, "a");
        }
        assert_eq!(find(&[usb(0xc08b, "a"), usb(0xc08b, "a")], vec![]).len(), 1);
        // Dwie prawdziwe myszy to dalej dwie pozycje.
        let two = [usb(0xc08b, "a"), usb(0xc08b, "b")];
        let found = find(&two, vec![known, mouse("C08B-01020304~b-ff", "b")]);
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn radio_mouse_uses_the_cable_model_for_art_only() {
        let mut mouse = Gadget {
            id: "C539-01020304".into(),
            name: "G703 LIGHTSPEED Wireless Gaming Mouse w/ HERO".into(),
            kind: Kind::Mouse,
            model: "4086C0900000".into(),
            ..Default::default()
        };
        mouse.bind("receiver", 1, 1);
        let mut other = mouse.clone();
        other.bind("receiver", 2, 1);
        other.model.clear();
        let devices = find(&[usb(0xc539, "receiver")], vec![mouse, other.clone()]);
        assert_eq!(devices[0].name, "Logitech G703 HERO");
        assert_eq!(devices[0].pid, 0xc539);
        assert_eq!(devices[0].instance, "receiver:1");
        assert_eq!(devices[1].name, other.name);
        assert_eq!(devices[1].instance, "receiver:2");
    }

    #[test]
    fn a_charging_mouse_is_not_listed_again_behind_its_receiver() {
        let mouse = |id: &str, instance: &str| Gadget {
            id: id.into(),
            instance: instance.into(),
            kind: Kind::Mouse,
            name: "G502 LIGHTSPEED".into(),
            ..Default::default()
        };
        let usb = [usb(0xc08d, "cable"), usb(0xc539, "receiver")];
        let wired = mouse("C08D-01020304~cable-ff", "cable");
        let same = mouse("C539-01020304~receiver-01", "receiver:1");
        let other = mouse("C539-01020305~receiver-02", "receiver:2");
        let found = find(&usb, vec![same.clone(), wired, other]);
        let instances: Vec<_> = found.iter().map(|found| &*found.instance).collect();
        assert_eq!(instances, ["cable", "receiver:2"]);
        assert_eq!(find(&usb[1..], vec![same]).len(), 1);
    }

    #[test]
    fn receiver_slots_survive_repeated_units_and_stale_cable_reports() {
        for receiver in [0xc539, 0xc52b] {
            let bus = [usb(receiver, "rx"), usb(0xc08d, "wire")];
            let mouse = |pid: u16, port: &str, slot: u8| {
                let mut dev = Gadget {
                    id: format!("{pid:04X}-01020304"),
                    name: "G502 LIGHTSPEED".into(),
                    kind: Kind::Mouse,
                    ..Default::default()
                };
                dev.bind(port, slot, 1);
                dev
            };
            let first = mouse(receiver, "rx", 1);
            let second = mouse(receiver, "rx", 2);
            let wired = mouse(0xc08d, "wire", lifengine_core::hidpp::WIRED);
            let reports = vec![first.clone(), second.clone(), first.clone(), wired.clone()];
            // Two different slots with the same unit number make a match ambiguous.
            let devices = find(&bus, reports);
            let ids: Vec<_> = devices.iter().map(|d| d.instance.as_str()).collect();
            assert_eq!(ids, ["rx:1", "rx:2", "wire"]);
            let devices = find(&bus[..1], vec![first.clone(), wired.clone()]);
            assert_eq!(devices.len(), 1);
            assert_eq!(devices[0].instance, "rx:1");
            // Duplicate reports do not count as another real slot.
            let devices = find(&bus, vec![first.clone(), first, wired]);
            assert_eq!(devices.len(), 1);
            assert_eq!(devices[0].instance, "wire");
        }
    }

    #[test]
    fn the_shared_panel_learns_where_the_lights_are() {
        let mouse = Gadget {
            id: "C08B".into(),
            instance: "a".into(),
            kind: Kind::Mouse,
            name: "G502".into(),
            effects: vec![lifengine_core::gadget::Effect::Solid],
            zones: vec![1, 2],
            volatile_rgb: true,
            ..Default::default()
        };
        let mut found = find(&[usb(0xc08b, "a")], vec![mouse]);
        let device = found.remove(0).into_shared().unwrap();
        assert!(device.lights.is_some());
        assert!(known(&usb(0xc08b, "a")).unwrap().lights.is_none());
    }

    #[test]
    fn a_model_without_a_known_protocol_is_only_named() {
        let usb = [
            usb(0xc24e, "g500s"),
            usb(0xc042, "g3"),
            usb(0xc24a, "g600"),
            usb(0xc260, "wheel"),
        ];
        let shared: Vec<_> = find(&usb, Vec::new())
            .into_iter()
            .inspect(|device| assert!(!device.shared_rgb))
            .filter_map(Found::into_shared)
            .collect();
        assert_eq!(shared.len(), 3);
        assert_eq!(shared[0].name, "Logitech G500s");
        assert!(shared[0].connection.is_some());
        assert!(shared[1].connection.is_none());
        assert!(shared[2].connection.is_some());
    }

    #[test]
    fn published_products_have_a_connection_or_a_game_panel_route() {
        let entries = crate::catalogue();
        for model in lifengine_core::catalog::PRODUCTS {
            let Some(kind) = device_kind(model.kind) else {
                continue;
            };
            let route = connection(model.protocol, model.pid, "simulation").is_some()
                || lifengine_device::game_panel::Board::new(model.pid, "simulation".into())
                    .is_some_and(|board| board.gadget().volatile_rgb);
            let item = entries
                .iter()
                .find(|e| {
                    e.name == model.name && e.kind == kind && e.usb == Some((VENDOR, model.pid))
                })
                .unwrap();
            assert_eq!(
                route,
                item.support != ngine_ui::catalogue::Support::Recognised,
                "{:04x} {}",
                model.pid,
                model.name
            );
        }
    }

    #[test]
    fn every_centurion_headset_has_a_described_model() {
        for pid in 0..=u16::MAX {
            let product = Product::find(pid);
            if product.is_some_and(|product| product.protocol == Protocol::Centurion) {
                assert!(centurion::Model::find(pid).is_some(), "{pid:04x}");
            }
        }
    }
}
