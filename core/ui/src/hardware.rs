//! Strona integracji, których światłami steruje OpenRGB. Wygląd, efekty i zapis
//! należą do wspólnego panelu. Tu powstaje tylko lista urządzeń: ze skanu
//! systemu, z telemetrii i z listy kontrolerów.
#[cfg(windows)]
mod driver;
mod effects;
mod joined;
pub(crate) mod migration;
mod notice;
mod ownership;
#[cfg(windows)]
pub(crate) use ownership::claimed;
pub use ownership::register_direct;
pub(crate) use ownership::{direct_allowed, native, open_native, scan_routes, sdk_allowed};

use crate::{
    DetectedDevice, DeviceKind, Integration, Inventory,
    device_panel::{self, Device, Editor, Lights},
    openrgb::{Link, Roster},
    sync::{Services, is_built_in},
};
use gpui::{App, AppContext};
use ngine_core::{
    device::Connection,
    layout::Element,
    lights::{self, Board, Shape, Spot},
    openrgb::{Controller, Family, Found, LedZone, Positions},
    t,
};
use std::sync::Arc;

/// Opis części, którego nie ma w skanie systemu, np. temperatura karty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub kind: DeviceKind,
    pub instance: Option<String>,
    pub name: String,
    pub detail: String,
}

#[derive(Clone, Copy)]
pub struct Hardware {
    pub family: Family,
    /// Może uruchamiać programy pomocnicze. Wywoływane w tle.
    pub read: fn() -> Result<Vec<Reading>, &'static str>,
    pub matches: fn(&Controller) -> bool,
    pub position: fn(&Controller) -> Element,
    /// Odczyt klucza z drzewa USB może blokować. Wywoływać poza GPUI.
    pub instance: fn(&Controller) -> Option<String>,
}

pub(crate) fn is_rgbngine(entry: &Integration) -> bool {
    matches!(entry.rgb, Some(crate::RgbSupport::Controller(h)) if h.family == Family::RgbNgine)
}

/// Indeks kontrolera może się zmienić podczas odświeżania. Zachowujemy
/// identyfikator egzemplarza razem z opisem z tego samego skanu.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Identified {
    pub device: Controller,
    pub outputs: crate::rgb_outputs::Map,
    /// Nazwy fizycznych wyjść i zakresy z tego samego skanu co kształt.
    pub zones: Arc<[LedZone]>,
    pub digital: Option<ngine_core::openrgb::digital::Digital>,
    pub instance: Option<String>,
    pub part: Element,
    pub shape: Shape,
    /// Przyjmuje kolory diod. Część kontrolerów ma tylko własne efekty.
    pub paintable: bool,
    pub has_effects: bool,
    family: Family,
}

impl Hardware {
    /// Odrzuca też niejednoznaczne urządzenia USB, bo kolory mogłyby trafić do
    /// innej sztuki tego samego modelu.
    pub(crate) fn identify(self, found: Found) -> Option<Identified> {
        // The SDK scan precedes route assignment. A controller becomes
        // writable only after the complete OS + SDK inventory elects it.
        self.identify_with(found, |id, family| {
            if family == Family::RgbNgine {
                ngine_core::openrgb::usb::enabled()
            } else {
                sdk_allowed(id, family)
            }
        })
    }

    #[cfg(test)]
    pub(crate) fn identify_for_test(self, found: Found) -> Option<Identified> {
        self.identify_with(found, |_, _| true)
    }

    fn identify_with(self, found: Found, allowed: fn(&str, Family) -> bool) -> Option<Identified> {
        let Found {
            device,
            digital,
            zones,
            positions,
            paintable,
            has_effects,
        } = found;
        if (device.leds == 0 && digital.is_none() && self.family != Family::RgbNgine)
            || (self.family == Family::RgbNgine && digital.is_some())
            || !(self.matches)(&device)
        {
            return None;
        }
        let instance = (self.instance)(&device).filter(|id| !id.trim().is_empty());
        if instance
            .as_deref()
            .is_some_and(|id| !allowed(id, self.family))
        {
            return None;
        }
        let part = (self.position)(&device);
        if instance.is_none()
            && (self.family == Family::RgbNgine || self.family.has_usb() && !is_built_in(part))
        {
            return None;
        }
        let shape = shape(part, device.leds, &zones, &positions);
        let zones = zone_list(zones, digital.as_ref());
        Some(Identified {
            outputs: crate::rgb_outputs::Map::controller(self.family, part, &shape, &zones),
            shape,
            zones,
            digital,
            paintable: paintable && device.leds > 0,
            has_effects: has_effects && !self.has_own_settings(part),
            device,
            instance,
            part,
            family: self.family,
        })
    }

    /// Wbudowane efekty tych urządzeń ustawia sterownik samej integracji.
    fn has_own_settings(self, part: Element) -> bool {
        match self.family {
            Family::Razer => true,
            Family::RgbNgine => false,
            Family::Asus => matches!(part, Element::Mouse | Element::Keyboard | Element::Headset),
            Family::Gigabyte | Family::Gainward | Family::Msi | Family::CoolerMaster => false,
        }
    }
}

fn zone_list(
    mut zones: Vec<LedZone>,
    digital: Option<&ngine_core::openrgb::digital::Digital>,
) -> Arc<[LedZone]> {
    if let Some(digital) = digital {
        zones = digital
            .zones()
            .map(|(name, start, count)| LedZone {
                name: name.to_owned(),
                start,
                count,
            })
            .collect();
    }
    // Niektóre kontrolery nadają kilku wyjściom tę samą lub pustą nazwę.
    // Numerujemy wyłącznie powtórzenia, nigdy diody przed danym wyjściem.
    let mut used = std::collections::BTreeSet::new();
    for (i, zone) in zones.iter_mut().enumerate() {
        let name = zone.name.trim();
        let base = if name.is_empty() {
            format!("LED {}", i + 1)
        } else {
            name.to_owned()
        };
        zone.name = base.clone();
        let mut number = 1;
        while !used.insert(zone.name.clone()) {
            number += 1;
            zone.name = format!("{base} #{number}");
        }
    }
    zones.into()
}

pub(crate) fn zones(entry: &Integration, device: &Device, cx: &App) -> Arc<[LedZone]> {
    if let Some(ports) = lights::argb::ports(&device.instance) {
        let lengths = lights::argb::lengths(&device.instance, &ports);
        let count = device
            .lights
            .as_ref()
            .map(|lights| lights.shape.spots().len());
        if count == Some(lengths.iter().sum()) {
            return physical_zones(&ports, &lengths);
        }
    }
    target(entry, device, cx)
        .map(|t| t.zones)
        .unwrap_or_default()
}

fn physical_zones(ports: &[lights::argb::Port], lengths: &[usize]) -> Arc<[LedZone]> {
    let mut start = 0;
    let zones = ports
        .iter()
        .zip(lengths)
        .map(|(port, &count)| {
            let zone = LedZone {
                name: port.label.clone(),
                start,
                count,
            };
            start += count;
            zone
        })
        .collect();
    zone_list(zones, None)
}

pub(crate) fn companion<'a>(
    entry: &Integration,
    device: &Device,
    cx: &'a App,
) -> Option<&'a crate::Report> {
    let scan = cx.try_global::<Inventory>()?;
    if scan.rgb_outputs.is_empty() || device.instance.trim().is_empty() {
        return None;
    }
    let card = scan.devices(device.kind).find(|card| {
        card.entry.id == entry.id
            && card.device.instance.as_deref() == Some(device.instance.as_str())
    })?;
    scan.companion(&card.device)
}

pub(crate) fn target(entry: &Integration, device: &Device, cx: &App) -> Option<Identified> {
    let provider = companion(entry, device, cx).map_or(entry, |r| r.entry);
    let crate::RgbSupport::Controller(hardware) = provider.rgb? else {
        return None;
    };
    if !sdk_allowed(&device.instance, hardware.family) {
        return None;
    }
    let roster = cx
        .try_global::<Services>()?
        .sessions
        .roster(hardware.family)?;
    let mut matched = roster
        .devices
        .iter()
        .filter(|target| target.kind() == device.kind && target.id() == device.instance);
    let target = matched.next()?;
    matched.next().is_none().then(|| target.clone())
}

/// Panel zachowuje połączenie, ustawienia i grafikę marki. Od dodatkowego
/// kontrolera przyjmuje tylko światła rozpoznanej sztuki.
pub(crate) fn attach_rgb(entry: &Integration, device: &mut Device, cx: &App) -> Option<String> {
    let report = companion(entry, device, cx)?;
    let controller = target(entry, device, cx);
    Some(attach_controller(
        device,
        report.entry.name,
        controller,
        link(Family::RgbNgine, cx),
    ))
}

fn attach_controller(
    device: &mut Device,
    provider: &str,
    controller: Option<Identified>,
    state: Link,
) -> String {
    let status = match controller.as_ref() {
        Some(target) if target.paintable => "",
        Some(_) => t!("lights.onboard_only"),
        None => match state {
            Link::Ready | Link::NoMatch => t!("hub.rgb.no_controller"),
            Link::Access => t!("rgbngine.access"),
            Link::Connecting | Link::Retrying => t!("hub.rgb.connecting"),
            Link::Unreachable => t!("hub.rgb.own_silent"),
            Link::Failed => t!("hub.rgb.offline"),
            Link::Package | Link::Idle => "",
        },
    };
    device.lights = controller
        .filter(|target| target.paintable)
        .map(|target| target.shape.into());
    joined(format!("RGB · {provider}"), status)
}

impl Identified {
    pub(crate) fn variable_zones(&self) -> bool {
        self.digital.is_some()
            || (self.family == Family::Razer
                && self.part == Element::Strip
                && self
                    .device
                    .name
                    .strip_prefix("Razer ")
                    .unwrap_or(&self.device.name)
                    == ngine_core::openrgb::razer_strip::NAME)
    }
    /// Ten sam identyfikator dostaje strona urządzenia, zapis wyglądu i klatki
    /// na żywo. Części komputera nie mają numeru USB, więc wskazuje je nazwa
    /// i miejsce na magistrali.
    pub fn id(&self) -> String {
        self.instance
            .clone()
            .unwrap_or_else(|| built_in_id(self.family, &self.device))
    }

    fn kind(&self) -> DeviceKind {
        if self.family == Family::RgbNgine {
            return DeviceKind::ALL
                .into_iter()
                .find(|k| k.art() == self.part)
                .unwrap_or(DeviceKind::Strip);
        }
        kind(self.part)
    }

    pub fn key(&self) -> String {
        lights::key(self.kind().art(), &self.id())
    }
}

fn built_in_id(family: Family, device: &Controller) -> String {
    format!("{}:{}@{}", brand(family), device.name, device.location).to_lowercase()
}

fn brand(family: Family) -> &'static str {
    match family {
        Family::Gigabyte => "gigabyte",
        Family::Gainward => "gainward",
        Family::Razer => "razer",
        Family::Asus => "asus",
        Family::Msi => "msi",
        Family::CoolerMaster => "coolermaster",
        Family::RgbNgine => ngine_core::openrgb::usb::ID,
    }
}

/// Preserve the existing category, page and saved look key for controllers
/// from dedicated drivers (including RAM on the motherboard page).
fn kind(part: Element) -> DeviceKind {
    if matches!(
        part,
        Element::Ram | Element::Case | Element::Fan | Element::Monitor
    ) {
        return DeviceKind::Motherboard;
    }
    DeviceKind::ALL
        .into_iter()
        .find(|kind| kind.art() == part)
        .unwrap_or(DeviceKind::Motherboard)
}

/// Rozmiar klawiatury z liczby rzędów i diod. Układ bez rzędu F ma pięć rzędów.
fn board(positions: &Positions) -> Board {
    let mut rows: Vec<_> = positions.iter().flatten().map(|(_, y)| *y).collect();
    rows.sort_by(f32::total_cmp);
    rows.dedup();
    let keys = positions.iter().flatten().count();
    match (rows.len(), keys) {
        (..=5, ..80) => Board {
            columns: 15.,
            first_row: 1,
        },
        (_, ..98) => Board::TENKEYLESS,
        _ => Board::FULL,
    }
}

/// Miejsca diod z mapy klawiatury albo ze stref. Każda strefa to osobny rząd,
/// więc efekt przebiega przez wszystkie złącza płyty jednocześnie.
fn shape(part: Element, leds: usize, zones: &[LedZone], positions: &Positions) -> Shape {
    if !positions.is_empty() {
        let place = |place: &Option<(f32, f32)>| place.unwrap_or((0.5, 0.5));
        let spots = positions.iter().map(place).map(|(x, y)| Spot::new(x, y));
        return if part == Element::Keyboard {
            Shape::board(board(positions), spots)
        } else {
            Shape::zones(spots)
        };
    }
    if zones.len() < 2 || zones.iter().all(|zone| zone.count == 1) {
        return Shape::line(part, leds);
    }
    let rows = zones.len() as f32;
    let spots = zones.iter().enumerate().flat_map(|(row, zone)| {
        let across = (row as f32 + 0.5) / rows;
        (0..zone.count).map(move |led| Spot::new((led as f32 + 0.5) / zone.count as f32, across))
    });
    Shape::zones(spots)
}

/// Ostatnie odczyty wszystkich marek. Strona otwiera się od razu z tym, co już
/// wiadomo, a nowy odczyt zmienia ją dopiero wtedy, gdy coś się różni.
#[derive(Default)]
struct Readings([Option<Result<Vec<Reading>, &'static str>>; Family::COUNT]);
impl gpui::Global for Readings {}

/// Odczytaj telemetrię w tle, np. po skanie albo po zmianie etykiety karty.
pub fn refresh(hardware: Hardware, cx: &mut App) {
    cx.default_global::<Readings>();
    cx.spawn(async move |cx| {
        let next = cx.background_spawn(async move { (hardware.read)() }).await;
        cx.update(|cx| {
            let slot = &mut cx.global_mut::<Readings>().0[hardware.family as usize];
            let changed = slot.as_ref() != Some(&next);
            *slot = Some(next);
            if changed {
                device_panel::refresh_family(hardware.family, false, cx);
            }
        });
    })
    .detach();
}

/// Ostatni odczyt tej marki, bez czekania na nowy.
pub fn readings(family: Family, cx: &App) -> &[Reading] {
    let all = cx.try_global::<Readings>();
    match all.and_then(|all| all.0[family as usize].as_ref()) {
        Some(Ok(readings)) => readings,
        _ => &[],
    }
}

/// Ponownie odczytaj strefy po zmianie liczby LED w integracji.
pub fn rescan(family: Family, cx: &App) {
    if let Some(services) = cx.try_global::<Services>() {
        services.sessions.survey(family);
    }
}

/// Geometria i sesja są pobierane z tego samego skanu. Kontroler z zerową
/// liczbą diod również można skonfigurować przed pierwszą klatką.
pub(crate) fn digital(
    family: Family,
    device: &Device,
    cx: &App,
) -> Option<(
    Arc<ngine_core::openrgb::Session>,
    ngine_core::openrgb::digital::Digital,
)> {
    if !matches!(device.kind, DeviceKind::Motherboard | DeviceKind::Strip) {
        return None;
    }
    let roster = cx.try_global::<Services>()?.sessions.roster(family)?;
    let mut matching = roster
        .devices
        .iter()
        .filter(|target| target.kind() == device.kind && target.id() == device.instance);
    let target = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    Some((roster.session, target.digital.clone()?))
}

fn link(family: Family, cx: &App) -> Link {
    cx.try_global::<Services>()
        .map_or(Link::Idle, |services| services.sessions.link(family))
}

/// `own` wylicza urządzenia, które integracja ustawia własnym protokołem.
/// Światła z OpenRGB trafiają do tych samych kart.
pub fn mount(
    integration: &'static Integration,
    hardware: Hardware,
    own: fn() -> Vec<Device>,
    category: Option<&str>,
    editors: Vec<Editor>,
    cx: &mut App,
) -> crate::panel::PanelView {
    #[cfg(windows)]
    let mut editors = editors;
    #[cfg(windows)]
    if driver::needed(integration, hardware, category, cx) {
        editors.push(driver::editor(cx));
    }
    refresh(hardware, cx);
    let devices = move |cx: &App| controls(integration, hardware, own, cx);
    let page = device_panel::mount_from(integration, devices, category, editors, cx);
    let kind = category.and_then(DeviceKind::from_id);
    let instance = crate::selected_device(cx).map(str::to_owned);
    crate::panel::PanelView::new(
        cx.new(|cx| notice::Page::new(integration, hardware.family, kind, instance, page.0, cx)),
    )
}

pub fn controls(
    integration: &'static Integration,
    hardware: Hardware,
    own: fn() -> Vec<Device>,
    cx: &App,
) -> Vec<Device> {
    let roster = cx
        .try_global::<Services>()
        .and_then(|services| services.sessions.roster(hardware.family));
    let error = cx.try_global::<Readings>().and_then(|all| {
        let last = all.0[hardware.family as usize].as_ref()?;
        last.as_ref().err().copied()
    });
    let reports: Vec<_> = cx
        .try_global::<Inventory>()
        .into_iter()
        .flat_map(|inventory| &inventory.reports)
        .filter(|report| report.entry.id == integration.id)
        .map(|report| &report.device)
        .collect();
    assemble(
        Sources {
            family: hardware.family,
            own: own(),
            reports: &reports,
            readings: readings(hardware.family, cx),
            error,
            link: link(hardware.family, cx),
            devices: roster.as_ref().map_or(&[], |roster| &roster.devices[..]),
        },
        |target| {
            effects::connection(
                hardware,
                &cx.try_global::<Services>()?.sessions,
                roster.as_ref()?,
                target,
            )
        },
    )
}

struct Sources<'a> {
    family: Family,
    own: Vec<Device>,
    reports: &'a [&'a DetectedDevice],
    readings: &'a [Reading],
    error: Option<&'static str>,
    link: Link,
    devices: &'a [Identified],
}

impl Sources<'_> {
    fn reading(&self, kind: DeviceKind, instance: Option<&str>, name: &str) -> Option<&Reading> {
        let mut same = self
            .readings
            .iter()
            .filter(|r| r.kind == kind && r.instance.as_deref() == instance);
        // Dwie karty tej samej marki rozróżnia dopiero nazwa.
        let named = same.clone().find(|r| r.name == name);
        named.or_else(|| same.next().filter(|_| same.next().is_none()))
    }

    fn note(&self, report: &DetectedDevice) -> String {
        match self.reading(report.kind, report.instance.as_deref(), &report.name) {
            Some(reading) => reading.detail.clone(),
            None => self.error.unwrap_or_default().to_owned(),
        }
    }

    /// Dlaczego urządzenie nie ma jeszcze świateł do ustawienia.
    fn missing_lights(&self, report: &DetectedDevice) -> &'static str {
        match self.link {
            _ if !report.shared_rgb => "",
            Link::Ready => t!("hub.rgb.no_controller"),
            Link::Connecting | Link::Retrying => t!("hub.rgb.connecting"),
            _ => "",
        }
    }
}

fn joined(first: String, second: &str) -> String {
    match (first.is_empty(), second.is_empty()) {
        (true, _) => second.to_owned(),
        (_, true) => first,
        _ => format!("{first}   ·   {second}"),
    }
}

/// Każde urządzenie raz, niezależnie od tego, ile źródeł je zgłasza.
fn assemble(
    mut sources: Sources,
    connect: impl Fn(&Identified) -> Option<Arc<dyn Connection>>,
) -> Vec<Device> {
    let mut own = std::mem::take(&mut sources.own);
    let mut left: Vec<_> = sources
        .devices
        .iter()
        .filter(|target| {
            target
                .instance
                .as_deref()
                .is_none_or(|id| sdk_allowed(id, target.family))
        })
        .collect();
    let mut list = Vec::new();
    let lit = |device: &mut Device, target: &Identified| {
        device.lights = target.paintable.then(|| target.shape.clone().into());
        let own = device.connection.as_ref();
        if target.has_effects && own.is_none_or(|own| own.lacks_lighting()) {
            device.connection = match (device.connection.take(), connect(target)) {
                (Some(own), Some(effects)) => Some(joined::connection(own, effects)),
                (own, effects) => own.or(effects),
            };
        }
    };
    for report in sources.reports {
        let note = sources.note(report);
        let part = report.kind.art();
        let index = left.iter().position(|target| {
            target.part == part && target.instance.as_deref() == report.instance.as_deref()
        });
        let target = index.map(|index| left.remove(index));
        let same = |device: &Device| {
            device.kind == report.kind && Some(&device.instance) == report.instance.as_ref()
        };
        let index = own.iter().position(same);
        let mut device = index.map(|index| own.remove(index)).unwrap_or(Device {
            kind: report.kind,
            name: String::new(),
            instance: String::new(),
            connection: None,
            lights: None,
            note: String::new(),
        });
        // Odczyt zna etykietę użytkownika, a skan numery jednakowych sztuk.
        let reading = sources.reading(report.kind, None, &report.name);
        device.name = match (&report.instance, reading) {
            (None, Some(reading)) => reading.name.clone(),
            _ => report.name.clone(),
        };
        device.instance = match (&report.instance, target) {
            (Some(id), _) => id.clone(),
            (None, Some(target)) => target.id(),
            (None, None) => format!("{}:{}", report.kind.id(), report.name),
        };
        if let Some(target) = target {
            lit(&mut device, target);
            device.note =
                if target.family == Family::RgbNgine && !target.paintable && !target.has_effects {
                    joined(note, t!("lights.onboard_only"))
                } else {
                    note
                };
        } else {
            // Znany egzemplarz USB można ustawić, zanim OpenRGB poda diody.
            // Program zastosuje wygląd zaraz po połączeniu.
            let waiting = report.instance.is_some() && !sources.link.connected();
            if sources.family != Family::RgbNgine
                && report.shared_rgb
                && waiting
                && device.lights.is_none()
                && sdk_allowed(&device.instance, sources.family)
            {
                device.lights = Some(Lights::from(Shape::line(part, 8)));
            }
            let reason = if device.lights.is_some()
                || sources.family != Family::RgbNgine
                    && !sdk_allowed(&device.instance, sources.family)
            {
                ""
            } else {
                sources.missing_lights(report)
            };
            if !native(&device.instance) {
                device.note = joined(note, reason);
            }
        }
        list.push(device);
    }
    // Pamięć, wentylatory i obudowy, których skan systemu nie zna.
    // Każdy kontroler rgbNgine ma już raport. Pozostałe wyjścia zostały
    // dołączone do kart marek lub utraciły przypisanie podczas skanu.
    for target in left.into_iter().filter(|t| t.family != Family::RgbNgine) {
        let twins = sources.devices.iter();
        let twins = twins.filter(|other| other.device.name == target.device.name);
        let name = if twins.count() > 1 {
            format!("{} · {}", target.device.name, target.device.location)
        } else {
            target.device.name.clone()
        };
        let mut device = Device {
            kind: target.kind(),
            name,
            instance: target.id(),
            connection: None,
            lights: None,
            note: target.part.label().to_owned(),
        };
        lit(&mut device, target);
        list.push(device);
    }
    list.extend(own);
    list
}

#[cfg(test)]
mod tests;
