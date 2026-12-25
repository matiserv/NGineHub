//! Wspólny panel integracji udostępniających telemetrię i kontrolery RGB.
//! Odczyt i zapis są oddzielne. Żadna operacja sprzętowa nie blokuje GPUI.
mod driver;
mod effects;
use crate::{
    DeviceKind, Integration, OpenRgbPackage, field::FieldEditor, sync::is_built_in, widgets::*,
};
use gpui::{AnyView, App, Context, IntoElement, Render, Window, div, prelude::*, rgb};
use ngine_core::{
    config::Rgb,
    layout::Element,
    openrgb::{Controller, Family, Found, LedZone, Session, StartError},
    t,
};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

pub struct Reading {
    pub kind: DeviceKind,
    pub shared_rgb: bool,
    pub instance: Option<String>,
    pub name: String,
    pub detail: String,
    /// Edytowalna etykieta nie ma wpływu na wybór kontrolera.
    pub alias: Option<Alias>,
}

pub struct Alias {
    pub original_name: String,
    pub id: String,
    pub name: &'static str,
    pub label: &'static str,
    pub explanation: &'static str,
}

#[derive(Clone, Copy)]
pub struct Hardware {
    pub family: Family,
    pub read: fn() -> Result<Vec<Reading>, &'static str>,
    pub matches: fn(&Controller) -> bool,
    pub position: fn(&Controller) -> Element,
    /// Odczyt klucza z drzewa USB może blokować. Wywoływać poza GPUI.
    pub instance: fn(&Controller) -> Option<String>,
}

/// Indeks kontrolera może się zmienić podczas odświeżania. Zachowujemy
/// identyfikator egzemplarza razem z opisem z tego samego skanu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Identified {
    pub device: Controller,
    pub zones: Vec<LedZone>,
    pub instance: Option<String>,
    /// Przyjmuje kolory diod. Część kontrolerów ma tylko własne efekty.
    pub paintable: bool,
    pub has_effects: bool,
}

impl Hardware {
    /// Odrzuć niejednoznaczne urządzenia USB również przy otwieraniu
    /// całej integracji, gdy użytkownik nie wybrał konkretnego egzemplarza.
    pub(crate) fn target(self, device: Controller) -> Option<Identified> {
        if device.leds == 0 || !(self.matches)(&device) {
            return None;
        }
        let instance = (self.instance)(&device).filter(|id| !id.trim().is_empty());
        let part = (self.position)(&device);
        if instance.is_none() && self.family.has_usb() && !is_built_in(part) {
            return None;
        }
        Some(Identified {
            device,
            instance,
            zones: Vec::new(),
            paintable: true,
            has_effects: false,
        })
    }

    fn found(self, found: Found) -> Option<Identified> {
        let target = self.target(found.device)?;
        let built_in = !self.has_own_settings((self.position)(&target.device));
        Some(Identified {
            zones: found.zones,
            paintable: found.paintable || !built_in,
            has_effects: found.has_effects && built_in,
            ..target
        })
    }

    /// Wbudowane efekty tych urządzeń ustawia panel samej integracji.
    fn has_own_settings(self, part: Element) -> bool {
        match self.family {
            Family::Razer => true,
            Family::Asus => matches!(part, Element::Mouse | Element::Keyboard | Element::Headset),
            Family::Gigabyte | Family::Gainward => false,
        }
    }
}

#[derive(Clone, Default)]
struct Selection {
    kind: Option<DeviceKind>,
    instance: Option<String>,
}

impl Selection {
    fn includes(&self, part: Element, instance: Option<&str>) -> bool {
        self.kind.is_none_or(|kind| kind.art() == part)
            && self
                .instance
                .as_deref()
                .is_none_or(|id| Some(id) == instance)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Colors {
    test: Rgb,
    #[serde(default = "secondary_color")]
    secondary: Rgb,
    background: Rgb,
}

fn secondary_color() -> Rgb {
    Rgb(60, 135, 255)
}

#[derive(Clone, Copy, PartialEq)]
enum Swatch {
    Primary,
    Secondary,
    Background,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            test: Rgb(255, 108, 48),
            secondary: secondary_color(),
            background: Rgb::default(),
        }
    }
}

/// Indeks w OpenRGB może się zmienić po F5. Rozmiar strefy ARGB
/// również nie identyfikuje kontrolera.
#[derive(Serialize, Deserialize)]
struct Saved {
    vendor: String,
    name: String,
    location: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instance: Option<String>,
    kind: u32,
    colors: Colors,
}

impl Saved {
    fn matches(&self, target: &Identified) -> bool {
        let device = &target.device;
        self.kind == device.kind
            && self.vendor == device.vendor
            && self.name == device.name
            && self.instance == target.instance
            && (self.instance.is_some() || self.location == device.location)
    }
}

#[derive(Default)]
struct Palette {
    saved: Vec<Saved>,
    dirty: bool,
    error: bool,
}

impl Palette {
    const LIMIT: u64 = 256 * 1024;

    fn path(family: Family) -> io::Result<PathBuf> {
        let local = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|root| root.is_absolute())
            .ok_or(io::ErrorKind::NotFound)?;
        let file = match family {
            Family::Gigabyte => "gigabyte-rgb.json",
            Family::Gainward => "gainward-rgb.json",
            Family::Razer => "razer-rgb.json",
            Family::Asus => "asus-rgb.json",
        };
        Ok(local.join("NGineHub").join(file))
    }

    fn read(path: &Path) -> io::Result<Self> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.take(Self::LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > Self::LIMIT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self {
            saved: serde_json::from_slice(&bytes)?,
            ..Self::default()
        })
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(folder)?;
        let mut temp = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer_pretty(temp.as_file_mut(), &self.saved)?;
        if temp.as_file().metadata()?.len() > Self::LIMIT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        temp.persist(path).map_err(|why| why.error)?;
        Ok(())
    }

    fn flush(&mut self, family: Family) {
        if std::mem::take(&mut self.dirty) {
            self.error = Self::path(family)
                .and_then(|path| self.write(&path))
                .is_err();
        }
    }

    fn get(&self, target: &Identified) -> Colors {
        self.saved
            .iter()
            .find(|saved| saved.matches(target))
            .map(|saved| saved.colors)
            .unwrap_or_default()
    }

    fn set(&mut self, target: &Identified, colors: Colors) {
        if let Some(saved) = self.saved.iter_mut().find(|saved| saved.matches(target)) {
            saved.colors = colors;
        } else {
            let device = &target.device;
            self.saved.push(Saved {
                kind: device.kind,
                vendor: device.vendor.clone(),
                name: device.name.clone(),
                // Dla peryferiów wystarcza skrót USB, bez pełnej ścieżki HID.
                location: if target.instance.is_some() {
                    String::new()
                } else {
                    device.location.clone()
                },
                instance: target.instance.clone(),
                colors,
            });
        }
        self.dirty = true;
    }
}

/// Widok kategorii i widok całej integracji współdzielą ostatnie zmiany
/// nawet wtedy, gdy przełączenie nastąpiło w trakcie przeciągania próbnika.
#[derive(Default)]
struct Palettes([Option<Rc<RefCell<Palette>>>; Family::COUNT]);
impl gpui::Global for Palettes {}

fn palette(family: Family, cx: &mut App) -> Rc<RefCell<Palette>> {
    cx.default_global::<Palettes>().0[family as usize]
        .get_or_insert_with(|| {
            let colors = Palette::path(family)
                .and_then(|path| Palette::read(&path))
                .unwrap_or_else(|_| Palette {
                    error: true,
                    ..Palette::default()
                });
            Rc::new(RefCell::new(colors))
        })
        .clone()
}

#[derive(Default)]
struct Snapshot {
    readings: Vec<Reading>,
    error: Option<&'static str>,
    devices: Vec<Identified>,
    /// Panele efektów w kolejności `devices`.
    effects: Vec<Option<AnyView>>,
    selected_zones: std::collections::BTreeMap<usize, LedZone>,
    session: Option<Arc<Session>>,
    failure: Option<StartError>,
}

impl Snapshot {
    // Brak telemetrii nie wyklucza kontrolera, np. karty bez odczytu NVIDIA.
    fn supports_lighting(&self) -> bool {
        self.readings.is_empty() || self.readings.iter().any(|r| r.shared_rgb)
    }

    fn refresh(&mut self, readings: Result<Vec<Reading>, &'static str>, selection: &Selection) {
        self.error = readings.as_ref().err().copied();
        self.readings = readings
            .unwrap_or_default()
            .into_iter()
            .filter(|r| selection.includes(r.kind.art(), r.instance.as_deref()))
            .collect();
        self.failure = None;
        self.devices.clear();
        self.effects.clear();
        self.selected_zones.clear();
        if !self.supports_lighting() {
            self.session = None;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Hardware,
    Lighting,
}

impl Page {
    fn should_connect(self, active: bool, package: OpenRgbPackage, failed: bool) -> bool {
        active || (self == Self::Lighting && package == OpenRgbPackage::Ready && !failed)
    }
}

enum State {
    Reading,
    Connecting,
    Ready,
    Applying(usize),
    Sent(usize),
    Error(usize),
}

struct Rescan(Family);
impl gpui::Global for Rescan {}

/// Ponownie odczytaj geometrię stref po zmianie liczby LED w integracji.
pub fn rescan(family: Family, cx: &mut App) {
    cx.set_global(Rescan(family));
}

struct Panel {
    integration: &'static Integration,
    hardware: Hardware,
    controls: Controls<Self>,
    page: Page,
    selection: Selection,
    usb_board: bool,
    snapshot: Snapshot,
    settings: Option<AnyView>,
    state: State,
    rescan_pending: bool,
    driver: driver::Driver,
    palette: Rc<RefCell<Palette>>,
    labels: std::collections::BTreeSet<String>,
    save_failed: bool,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.palette.borrow_mut().flush(self.hardware.family);
    }
}

impl std::ops::Deref for Panel {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}

impl std::ops::DerefMut for Panel {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

fn labels_path() -> std::io::Result<std::path::PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("device-labels.txt"))
}

pub fn mount(
    integration: &'static Integration,
    hardware: Hardware,
    category: Option<&str>,
    cx: &mut App,
) -> AnyView {
    mount_with_settings(integration, hardware, category, None, cx)
}

/// Integracja udostępnia własne ustawienia pomiędzy odczytem stanu i RGB.
pub fn mount_with_settings(
    integration: &'static Integration,
    hardware: Hardware,
    category: Option<&str>,
    settings: Option<AnyView>,
    cx: &mut App,
) -> AnyView {
    cx.new(|cx| {
        let labels = labels_path()
            .and_then(std::fs::read_to_string)
            .unwrap_or_default();
        let mut panel = Panel {
            integration,
            hardware,
            controls: Controls::new(cx),
            page: Page::Hardware,
            selection: Selection {
                kind: category.and_then(DeviceKind::from_id),
                instance: crate::selected_device(cx).map(str::to_owned),
            },
            usb_board: false,
            snapshot: Snapshot::default(),
            settings,
            state: State::Ready,
            rescan_pending: false,
            driver: driver::Driver::new(),
            palette: palette(hardware.family, cx),
            labels: labels.lines().map(String::from).collect(),
            save_failed: false,
        };
        cx.observe_global::<Rescan>(|panel, cx| {
            if cx.global::<Rescan>().0 != panel.hardware.family {
                return;
            }
            if cx
                .global::<crate::sync::Services>()
                .stop(panel.integration.id)
            {
                cx.global::<crate::Navigation>().apply_rgb();
            }
            panel.rescan_pending = true;
            panel.finish_rescan(cx);
        })
        .detach();
        cx.observe_global::<crate::host::Refresh>(Panel::refresh)
            .detach();
        cx.observe_global::<crate::sync::Services>(|panel, cx| {
            panel.update_effects(cx);
            cx.notify();
        })
        .detach();
        cx.observe_global::<OpenRgbPackage>(|panel, cx| {
            panel.resume_lighting(cx);
            cx.notify();
        })
        .detach();
        panel.refresh(cx);
        panel
    })
    .into()
}

impl Panel {
    fn busy(&self) -> bool {
        self.driver.busy()
            || matches!(
                self.state,
                State::Reading | State::Connecting | State::Applying(_)
            )
    }

    fn finish_rescan(&mut self, cx: &mut Context<Self>) {
        if self.rescan_pending && !self.busy() {
            self.rescan_pending = false;
            self.refresh(cx);
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.close_picker();
        self.state = State::Reading;
        cx.notify();
        let read = self.hardware.read;
        let check_usb = self.hardware.family == Family::Gigabyte;
        cx.spawn(async move |panel, cx| {
            let (readings, usb) = cx
                .background_spawn(async move {
                    (
                        read(),
                        check_usb && ngine_core::openrgb::usb_rgb_board_present(),
                    )
                })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                panel.usb_board = usb;
                panel.snapshot.refresh(readings, &panel.selection);
                panel.state = State::Ready;
                // Odczyt stref rozpocznie się po odczycie telemetrii.
                panel.rescan_pending = false;
                if !panel.snapshot.supports_lighting() {
                    panel.page = Page::Hardware;
                } else if panel.snapshot.session.is_some() {
                    panel.connect(cx);
                } else {
                    panel.resume_lighting(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Odczyt stref z działającej sesji nie uruchamia ponownie detektorów.
    /// Nowy skan może zresetować światła, więc wymaga wejścia w podświetlenie.
    fn resume_lighting(&mut self, cx: &mut Context<Self>) {
        if self.busy() || self.snapshot.session.is_some() || !self.snapshot.supports_lighting() {
            return;
        }
        let sessions = &cx.global::<crate::sync::Services>().sessions;
        self.snapshot.session = sessions.active(self.hardware.family);
        let ready = OpenRgbPackage::current(cx) == OpenRgbPackage::Ready;
        if ready && matches!(self.snapshot.failure, Some(StartError::Package)) {
            self.snapshot.failure = None;
        }
        if self.page.should_connect(
            self.snapshot.session.is_some(),
            OpenRgbPackage::current(cx),
            self.snapshot.failure.is_some(),
        ) {
            self.connect(cx);
        }
    }

    fn open_lighting(&mut self, cx: &mut Context<Self>) {
        if !self.snapshot.supports_lighting() {
            return;
        }
        self.page = Page::Lighting;
        if self.snapshot.session.is_none() {
            self.connect(cx);
        }
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if self.busy() || !self.snapshot.supports_lighting() {
            return;
        }
        self.state = State::Connecting;
        let hardware = self.hardware;
        let sessions = cx.global::<crate::sync::Services>().sessions.clone();
        let existing = self.snapshot.session.take();
        let selected = self.selection.clone();
        cx.spawn(async move |panel, cx| {
            let result = cx
                .background_spawn(async move {
                    let session = match existing {
                        Some(session) => session,
                        None => sessions.acquire(hardware.family, || true)?,
                    };
                    let devices: Vec<_> = session
                        .survey()
                        .map_err(|_| StartError::Server)?
                        .into_iter()
                        .filter_map(|found| hardware.found(found))
                        .filter(|target| {
                            selected.includes(
                                (hardware.position)(&target.device),
                                target.instance.as_deref(),
                            )
                        })
                        .collect();
                    Ok((session, devices))
                })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                panel.snapshot.selected_zones.clear();
                panel.snapshot.effects.clear();
                match result {
                    Ok((session, devices)) => {
                        panel.snapshot.session = Some(session);
                        panel.snapshot.devices = devices;
                        panel.snapshot.failure = None;
                    }
                    Err(error) => {
                        panel.snapshot.failure = Some(error);
                        panel.snapshot.devices.clear();
                    }
                }
                panel.state = State::Ready;
                panel.update_effects(cx);
                panel.finish_rescan(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn close_picker(&mut self) {
        self.menu = None;
        self.field = None;
        self.dragging = None;
    }

    fn pick(&mut self, target: &Identified, color: Rgb, swatch: Swatch, cx: &mut Context<Self>) {
        if !self.snapshot.devices.contains(target) {
            return;
        }
        let mut palette = self.palette.borrow_mut();
        let mut colors = palette.get(target);
        match swatch {
            Swatch::Primary => colors.test = color,
            Swatch::Secondary => colors.secondary = color,
            Swatch::Background => colors.background = color,
        }
        let pending = palette.dirty;
        palette.set(target, colors);
        if !self.busy() {
            self.state = State::Ready;
        }
        if pending {
            return;
        }
        // Przeciąganie próbnika zmienia podgląd od razu. Na dysk trafia
        // ostatnia wartość z krótkiej serii zmian i zawsze ta z zamknięcia.
        cx.spawn(async move |panel, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = panel.update(cx, |panel, cx| {
                panel.palette.borrow_mut().flush(panel.hardware.family);
                cx.notify();
            });
        })
        .detach();
    }

    fn send(
        &mut self,
        index: usize,
        target: &Identified,
        from: Rgb,
        to: Rgb,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        let hardware = self.hardware;
        let part = (hardware.position)(&target.device);
        if self.snapshot.devices.get(index) != Some(target) {
            return;
        }
        let Some(manual) = cx.global::<crate::sync::Services>().manual(
            self.integration.id,
            hardware.family,
            part,
            target.instance.as_deref(),
        ) else {
            return;
        };
        let target = target.clone();
        let Some(session) = self.snapshot.session.clone() else {
            return;
        };
        self.close_picker();
        let zone = self.snapshot.selected_zones.get(&index).cloned();
        self.state = State::Applying(index);
        cx.spawn(async move |panel, cx| {
            let sent = cx
                .background_spawn(async move {
                    // Po odłączeniu nie wolno podmienić urządzenia na inną
                    // sztukę tego samego modelu, nawet pod tą samą nazwą SDK.
                    (hardware.instance)(&target.device) == target.instance
                        && manual.send(&session, &target.device, zone.as_ref(), from, to)
                })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                panel.state = if sent {
                    State::Sent(index)
                } else {
                    State::Error(index)
                };
                // Kolor wyłączył wbudowany efekt, więc jego panel czyta stan od nowa.
                if let Some(effects) = panel.snapshot.effects.get_mut(index) {
                    *effects = None;
                }
                panel.update_effects(cx);
                panel.finish_rescan(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_label(&mut self, id: &str) {
        let mut labels = self.labels.clone();
        if !labels.remove(id) {
            labels.insert(id.to_owned());
        }
        let text = labels.iter().cloned().collect::<Vec<_>>().join("\n");
        self.save_failed = labels_path()
            .and_then(|path| std::fs::write(path, text))
            .is_err();
        if !self.save_failed {
            self.labels = labels;
        }
    }

    /// Nazwa z numerem identycznej sztuki jest taka sama jak w menu huba.
    fn display_name(&self, instance: Option<&str>, fallback: &str, cx: &App) -> String {
        instance
            .and_then(|id| {
                cx.try_global::<crate::Inventory>()?
                    .reports
                    .iter()
                    .find(|r| {
                        r.entry.id == self.integration.id
                            && r.device.instance.as_deref() == Some(id)
                    })
            })
            .map_or_else(|| fallback.to_owned(), |r| r.device.name.clone())
    }

    fn hardware(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut rows = card(t!("hub.hardware.title"));
        if let Some(error) = self.snapshot.error {
            return rows.child(warning(error));
        }
        if self.snapshot.readings.is_empty() {
            return rows.child(hint(t!("hub.hardware.none")));
        }
        for item in &self.snapshot.readings {
            let alias = item.alias.as_ref();
            let selected = alias.filter(|label| self.labels.contains(&label.id));
            let name = selected.map_or_else(
                || self.display_name(item.instance.as_deref(), &item.name, cx),
                |label| format!("{} · {}", label.name, label.original_name),
            );
            rows = rows.child(
                column()
                    .gap_1()
                    .child(card_title(name))
                    .child(hint(item.detail.clone())),
            );
            if let Some(label) = alias {
                let id = label.id.clone();
                rows = rows.child(switch(
                    id.clone(),
                    label.label,
                    label.explanation,
                    selected.is_some(),
                    cx,
                    move |panel, _| panel.toggle_label(&id),
                ));
            }
        }
        rows.when(self.save_failed, |v| v.child(warning(t!("hub.save_error"))))
    }

    fn shared(&self, target: &Identified, cx: &App) -> bool {
        cx.global::<crate::sync::Services>().controls(
            self.integration.id,
            (self.hardware.position)(&target.device),
            target.instance.as_deref(),
        )
    }

    fn color_controls(
        &self,
        index: usize,
        target: &Identified,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let services = cx.global::<crate::sync::Services>();
        let part = (self.hardware.position)(&target.device);
        let instance = target.instance.as_deref();
        let shared = self.shared(target, cx);
        let mut controls = column().gap_2();
        if shared {
            controls = controls.child(hint(t!("hub.sync.override")));
        } else if services.excluded(part, instance) {
            controls = controls.child(hint(t!("hub.sync.excluded")));
        }
        if !target.paintable {
            return controls.child(hint(t!("hub.rgb.effects_only")));
        }
        let colors = self.palette.borrow().get(target);
        let device = Rc::new(target.clone());
        let enabled = !self.busy() && !shared;
        let zone = self.snapshot.selected_zones.get(&index);
        if target.zones.len() > 1 {
            let mut options = vec![gpui::SharedString::from(t!("hub.rgb.every_zone"))];
            options.extend(
                target.zones.iter().enumerate().map(|(i, zone)| {
                    format!("{}. {} · {} LED", i + 1, zone.name, zone.count).into()
                }),
            );
            let which = target
                .zones
                .iter()
                .position(|z| Some(z) == zone)
                .map_or(0, |i| i + 1);
            let current = device.clone();
            controls = controls.child(select(
                format!("led-zone-{index}"),
                t!("hub.rgb.zone"),
                options[which].clone(),
                options,
                self,
                cx,
                move |panel, n, _| {
                    if panel.busy() || panel.snapshot.devices.get(index) != Some(current.as_ref()) {
                        return;
                    }
                    if let Some(zone) = n.checked_sub(1).and_then(|i| current.zones.get(i)) {
                        panel.snapshot.selected_zones.insert(index, zone.clone());
                    } else {
                        panel.snapshot.selected_zones.remove(&index);
                    }
                    panel.state = State::Ready;
                },
            ));
        }
        let mut group = row().gap_4().flex_wrap().items_end();
        let gradient = zone.map_or(target.device.leds, |z| z.count) > 1;
        for swatch in [Swatch::Primary, Swatch::Secondary, Swatch::Background] {
            let (id, name, current, action) = match swatch {
                Swatch::Primary => (
                    "test",
                    t!("hub.tint.primary"),
                    colors.test,
                    t!("hub.rgb.apply"),
                ),
                Swatch::Secondary if !gradient => continue,
                Swatch::Secondary => (
                    "secondary",
                    t!("hub.tint.secondary"),
                    colors.secondary,
                    t!("hub.tint.gradient"),
                ),
                Swatch::Background => (
                    "base",
                    t!("hub.rgb.background"),
                    colors.background,
                    t!("hub.rgb.base"),
                ),
            };
            let target = device.clone();
            let pick = move |panel: &mut Self, color, cx: &mut Context<Self>| {
                panel.pick(&target, color, swatch, cx);
            };
            let field_id = format!("color-{id}-{index}");
            let field = labeled(name, color_field(field_id, current, self, cx, pick));
            let target = device.clone();
            let from = if swatch == Swatch::Secondary {
                colors.test
            } else {
                current
            };
            let send = button(
                format!("apply-{id}-{index}"),
                action,
                enabled,
                cx,
                move |panel, cx| panel.send(index, &target, from, current, cx),
            );
            group = group.child(row().gap_2().items_end().child(field).child(send));
        }
        if gradient {
            group = group.child(button(
                format!("apply-gradient-{index}"),
                t!("hub.rgb.blend"),
                enabled,
                cx,
                move |panel, cx| panel.send(index, &device, colors.test, colors.background, cx),
            ));
        }
        controls.child(group)
    }

    fn lighting(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut rows = card(t!("hub.rgb.title"));
        let package = OpenRgbPackage::current(cx);
        if matches!(self.state, State::Connecting) {
            return rows.child(hint(if package == OpenRgbPackage::Preparing {
                t!("hub.devices.preparing")
            } else {
                t!("hub.rgb.connecting")
            }));
        }
        if self.snapshot.session.is_none() {
            match package {
                OpenRgbPackage::Checking => return rows.child(hint(t!("hub.rgb.checking"))),
                OpenRgbPackage::Preparing => return rows.child(hint(t!("hub.devices.preparing"))),
                OpenRgbPackage::Ready if self.snapshot.failure.is_none() => {
                    return row()
                        .gap_3()
                        .flex_wrap()
                        .child(primary(
                            "open-lighting",
                            Icon::Lamp,
                            t!("hub.rgb.title"),
                            cx,
                            Self::open_lighting,
                        ))
                        .child(hint(t!("hub.rgb.scan")));
                }
                _ => {}
            }
            if let Some(error) = &self.snapshot.failure {
                let message = match error {
                    StartError::Package => t!("hub.rgb.package"),
                    StartError::Server => t!("hub.rgb.offline"),
                };
                rows = rows.child(warning(message));
            } else if package == OpenRgbPackage::Failed {
                rows = rows.child(warning(t!("hub.rgb.package")));
            } else {
                rows = rows.child(hint(t!("hub.rgb.download")));
            }
            return rows
                .child(hint(t!("hub.rgb.scan")))
                .child(row().child(button_with(
                    "connect",
                    Icon::Lamp,
                    t!("hub.rgb.connect"),
                    !self.busy(),
                    cx,
                    Self::open_lighting,
                )));
        }
        if self.snapshot.devices.is_empty() {
            let message = if self.snapshot.readings.is_empty() {
                t!("hub.rgb.none")
            } else {
                t!("hub.rgb.no_controller")
            };
            return rows.child(warning(message));
        }
        rows = rows.child(hint(t!("hub.rgb.base_hint")));
        if self.palette.borrow().error {
            rows = rows.child(warning(t!("hub.save_error")));
        }
        for (i, target) in self.snapshot.devices.iter().enumerate() {
            let device = &target.device;
            let location = if target.instance.is_some() {
                (self.hardware.position)(device).label()
            } else {
                &device.location
            };
            let text = format!("{} · {} LED", location, device.leds);
            let name = if self.snapshot.readings.len() == 1
                && let Some(alias) = &self.snapshot.readings[0].alias
                && self.labels.contains(&alias.id)
            {
                format!("{} · {}", alias.name, device.name)
            } else {
                self.display_name(target.instance.as_deref(), &device.name, cx)
            };
            rows = rows
                .child(divider())
                .child(column().min_w_0().child(name).child(hint(text)))
                .child(self.color_controls(i, target, cx));
            rows = match self.state {
                State::Sent(n) if n == i => {
                    rows.child(hint(t!("hub.rgb.sent")).text_color(rgb(GOOD)))
                }
                State::Error(n) if n == i => rows.child(warning(t!("hub.rgb.error"))),
                State::Applying(n) if n == i => rows.child(hint("…")),
                _ => rows,
            };
        }
        rows
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let head = heading(
            self.selection
                .kind
                .map_or(self.integration.name, |kind| kind.label()),
            (self.integration.description)(),
        )
        .child(button_with(
            "refresh",
            Icon::Undo,
            t!("hub.rgb.refresh"),
            !self.busy(),
            cx,
            |panel, cx| {
                if panel.snapshot.supports_lighting() {
                    OpenRgbPackage::check(cx);
                }
                panel.refresh(cx);
            },
        ));
        let lighting = self.snapshot.supports_lighting();
        let mut content = panel_page().child(head);
        if matches!(self.state, State::Reading) {
            content = content.child(hint(t!("hub.rgb.read")));
        } else {
            let overview = self.page == Page::Hardware && self.selection.kind.is_none();
            if overview || self.selection.kind.is_some() || !lighting {
                content = content
                    .child(self.hardware(cx))
                    .children(self.settings.clone());
            }
            if lighting && overview && self.snapshot.session.is_some() {
                content = content.child(row().child(primary(
                    "open-lighting",
                    Icon::Lamp,
                    t!("hub.rgb.title"),
                    cx,
                    Self::open_lighting,
                )));
            } else if lighting {
                content = content.child(self.lighting(cx));
                if !matches!(self.state, State::Connecting) {
                    content = content.children(self.snapshot.effects.iter().flatten().cloned());
                }
                if self.hardware.family == Family::Gigabyte
                    && !self.usb_board
                    && self.snapshot.session.is_some()
                    && self.snapshot.devices.is_empty()
                {
                    content = content.child(self.driver_options(cx));
                }
            }
        }
        let scroll = if let Some(kind) = self.selection.kind {
            device_page(kind.id(), content)
        } else if !lighting {
            device_page("hardware", content)
        } else {
            let side = sidebar(
                &[
                    (
                        Page::Hardware,
                        t!("hub.hardware.title"),
                        self.integration.icon,
                        self.integration.vendor,
                    ),
                    (
                        Page::Lighting,
                        t!("hub.rgb.title"),
                        Icon::Lamp,
                        self.integration.vendor,
                    ),
                ],
                self.page,
                cx,
                |panel, page, cx| {
                    panel.close_picker();
                    panel.page = page;
                    if page == Page::Lighting {
                        panel.resume_lighting(cx);
                    }
                },
            );
            panel_layout(side, format!("{:?}", self.page), content)
        }
        .track_focus(&self.focus)
        .on_key_down(cx.listener(|panel, event: &gpui::KeyDownEvent, _, cx| {
            if panel.driver.confirming() {
                if event.keystroke.key == "escape" {
                    panel.driver.cancel();
                    cx.notify();
                }
                cx.stop_propagation();
            } else if panel.field_key(event, cx) {
                cx.stop_propagation();
            }
        }));
        div()
            .relative()
            .size_full()
            .child(scroll)
            .when(self.driver.confirming(), |root| {
                root.child(self.driver_dialog(cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mouse(id: &str, shared_rgb: bool) -> Reading {
        Reading {
            kind: DeviceKind::Mouse,
            instance: Some(id.into()),
            shared_rgb,
            name: id.into(),
            detail: String::new(),
            alias: None,
        }
    }

    #[test]
    fn usb_only_selection_hides_lighting_even_with_another_rgb_mouse() {
        let readings = || Ok(vec![mouse("usb", false), mouse("rgb", true)]);
        let mut snapshot = Snapshot::default();
        snapshot.refresh(readings(), &Selection::default());
        assert!(snapshot.supports_lighting());
        let selected = Selection {
            kind: Some(DeviceKind::Mouse),
            instance: Some("usb".into()),
        };
        snapshot.refresh(readings(), &selected);
        assert_eq!(snapshot.readings.len(), 1);
        assert!(!snapshot.supports_lighting());
        snapshot.refresh(readings(), &selected);
        assert!(!snapshot.supports_lighting());
    }

    #[test]
    fn usb_only_refresh_clears_stale_controls_and_missing_telemetry_allows_rgb() {
        let mut snapshot = Snapshot {
            failure: Some(StartError::Server),
            ..Snapshot::default()
        };
        snapshot.devices.push(Identified {
            device: Controller::default(),
            zones: Vec::new(),
            instance: Some("old".into()),
            paintable: true,
            has_effects: false,
        });
        snapshot.selected_zones.insert(
            0,
            LedZone {
                name: "Logo".into(),
                start: 0,
                count: 1,
            },
        );
        let all = Selection::default();
        snapshot.refresh(Ok(vec![mouse("a", false), mouse("b", false)]), &all);
        assert!(!snapshot.supports_lighting());
        assert!(snapshot.failure.is_none());
        assert!(snapshot.devices.is_empty());
        assert!(snapshot.selected_zones.is_empty());
        snapshot.refresh(Ok(Vec::new()), &all);
        assert!(snapshot.supports_lighting());
        snapshot.refresh(Err("telemetry"), &all);
        assert!(snapshot.supports_lighting());
        assert_eq!(snapshot.error, Some("telemetry"));
    }

    #[test]
    fn lighting_reuses_the_session_without_starting_detection_on_a_passive_page() {
        use OpenRgbPackage::*;
        assert!(Page::Hardware.should_connect(true, Ready, false));
        assert!(Page::Hardware.should_connect(true, Checking, false));
        assert!(!Page::Hardware.should_connect(false, Ready, false));
        assert!(Page::Lighting.should_connect(false, Ready, false));
        assert!(!Page::Lighting.should_connect(false, Ready, true));
        for state in [Missing, Failed, Preparing, Checking] {
            assert!(!Page::Lighting.should_connect(false, state, false));
        }
    }

    #[test]
    fn selection_applies_to_both_telemetry_and_controller_targets() {
        let selected = Selection {
            kind: Some(DeviceKind::Mouse),
            instance: Some("two".into()),
        };
        assert!(selected.includes(Element::Mouse, Some("two")));
        assert!(!selected.includes(Element::Keyboard, Some("two")));
        assert!(!selected.includes(Element::Mouse, Some("one")));
        assert!(!selected.includes(Element::Mouse, None));
        assert!(Selection::default().includes(Element::Keyboard, Some("one")));
        assert!(Selection::default().includes(Element::Gpu, None));
    }

    #[test]
    fn usb_controller_needs_an_unambiguous_instance_even_on_the_vendor_page() {
        let hardware = Hardware {
            family: Family::Razer,
            read: || Ok(Vec::new()),
            matches: |device| device.kind == 6,
            position: |_| Element::Mouse,
            instance: |_| None,
        };
        let device = Controller {
            kind: 6,
            leds: 8,
            name: "Razer".into(),
            ..Default::default()
        };
        assert!(hardware.target(device.clone()).is_none());
        let mut known = Hardware {
            instance: |_| Some("one".into()),
            ..hardware
        };
        assert!(
            known
                .target(Controller {
                    leds: 0,
                    ..device.clone()
                })
                .is_none()
        );
        assert!(
            known
                .target(Controller {
                    kind: 5,
                    ..device.clone()
                })
                .is_none()
        );
        let first = known.target(device.clone()).unwrap();
        known.instance = |_| Some("two".into());
        let second = known.target(device).unwrap();
        let mut palette = Palette::default();
        let colors = Colors {
            background: Rgb(7, 9, 51),
            ..Default::default()
        };
        palette.set(&first, colors);
        assert_eq!(palette.get(&first), colors);
        assert_eq!(palette.get(&second), Colors::default());
        assert_ne!(first, second);
    }

    #[test]
    fn built_in_effects_are_offered_only_for_pc_brands() {
        let hardware = |family| Hardware {
            family,
            read: || Ok(Vec::new()),
            matches: |_| true,
            position: |_| Element::Case,
            instance: |_| Some("one".into()),
        };
        let found = || Found {
            device: Controller {
                name: "C300 GLASS".into(),
                leds: 1,
                ..Controller::default()
            },
            zones: Vec::new(),
            paintable: false,
            has_effects: true,
        };
        let case = hardware(Family::Gigabyte).found(found()).unwrap();
        assert!(case.has_effects && !case.paintable);
        let razer = hardware(Family::Razer).found(found()).unwrap();
        assert!(razer.paintable && !razer.has_effects);
    }

    #[test]
    fn upgrading_to_three_colors_preserves_the_local_background() {
        let saved: Colors =
            serde_json::from_str(r#"{"test":[1,2,3],"background":[4,5,6]}"#).unwrap();
        assert_eq!(saved.secondary, secondary_color());
        assert_eq!(saved.test, Rgb(1, 2, 3));
        assert_eq!(saved.background, Rgb(4, 5, 6));
    }

    #[test]
    fn three_colors_survive_refresh_and_identical_controllers_do_not_share_them() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("colors.json");
        let board = |location: &str| Identified {
            zones: Vec::new(),
            instance: None,
            paintable: true,
            has_effects: true,
            device: Controller {
                vendor: "Gigabyte".into(),
                name: "RGB Fusion".into(),
                location: location.into(),
                kind: 0,
                leds: 8,
            },
        };
        let mut a = board("USB A");
        let b = board("USB B");
        let mut palette = Palette::read(&path).unwrap();
        let mut colors = Colors {
            test: Rgb(7, 8, 9),
            secondary: Rgb(1, 21, 33),
            background: Rgb(18, 30, 50),
        };
        palette.set(&a, colors);
        palette.write(&path).unwrap();
        let mut changed = Palette::read(&path).unwrap();
        assert_eq!(changed.get(&a), colors);
        assert_eq!(changed.get(&b), Colors::default());
        let other = Colors {
            test: Rgb(5, 6, 7),
            secondary: Rgb(2, 22, 34),
            background: Rgb(12, 13, 14),
        };
        changed.set(&b, other);
        colors.test = Rgb(255, 0, 0);
        changed.set(&a, colors);
        changed.write(&path).unwrap();
        let restored = Palette::read(&path).unwrap();
        a.device.leds = 14;
        assert_eq!(restored.get(&b), other);
        assert_eq!(restored.get(&a), colors);
        assert_eq!(restored.saved.len(), 2);
    }

    #[test]
    fn corrupt_palette_is_reported_instead_of_applying_wrong_colors() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("colors.json");
        fs::write(&path, "[{").unwrap();
        assert!(Palette::read(&path).is_err());
        fs::write(&path, vec![b' '; Palette::LIMIT as usize + 1]).unwrap();
        assert!(Palette::read(&path).is_err());
    }
}
