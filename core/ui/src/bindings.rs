//! Edytor i cykl życia wspólnej usługi przypisań. Integracja udostępnia
//! identyfikatory USB. Ta sama usługa działa bez otwartej karty urządzenia.
mod editor;
#[cfg(windows)]
pub(crate) fn key_label(key: u16) -> String {
    editor::chord_label(ngine_core::bindings::Chord {
        key,
        ..Default::default()
    })
}
pub(crate) use editor::recorder::{register_focus, virtual_key};
pub(crate) use editor::recording;
#[cfg(windows)]
pub(crate) use editor::{action_name, direction_names};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Library {
    Once,
    Repeat,
}

pub fn macro_library(
    mode: Library,
    macros: Vec<ngine_core::bindings::Macro>,
    on_change: impl Fn(Vec<ngine_core::bindings::Macro>, &mut App) + 'static,
    cx: &mut App,
) -> AnyView {
    editor::library(mode, macros, on_change, cx)
}
pub use editor::trigger_picker;

#[cfg(windows)]
mod background;
#[cfg(windows)]
pub use background::background;
pub(crate) mod general;
mod manager;
use crate::{DeviceKind, Integration, Inventory, Report, widgets::*};
use gpui::{AnyView, App, Context, Render, Window, div, prelude::*};
use ngine_core::{
    bindings::{Deck, Device, Service, Status},
    t,
};

/// Tekst przed tłumaczeniem. Historia i skróty używają tej samej etykiety.
pub const SECTION: &str = "Profile i przyciski";

// Windows Raw Input identifies the physical USB node. A receiver slot
// (port:slot) cannot be individually addressed through that shared node.
fn physical_input(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) fn device(report: &Report) -> Option<Device> {
    let mouse = match report.device.kind {
        DeviceKind::Mouse => true,
        DeviceKind::Keyboard => false,
        _ => return None,
    };
    if !report.entry.input_profiles || (report.entry.isolated)() {
        return None;
    }
    Some(Device {
        provider: report.entry.id.into(),
        instance: report
            .device
            .instance
            .clone()
            .filter(|s| physical_input(s))?,
        mouse,
    })
}

#[derive(Default)]
struct Runtime {
    #[cfg(windows)]
    general: Option<ngine_core::bindings::general::Service>,
    service: Option<Service>,
    paused: bool,
    pending_resume: bool,
    conflicts: [bool; 2],
    // Informacja przy wyborze trybu korzysta z ostatniego skanu. Zapis
    // ponownie sprawdza bieżące pliki, bez czytania ich przy renderowaniu.
    enabled: Vec<(Device, bool)>,
}

impl Runtime {
    fn request(&mut self, resume: bool, scanning: bool) -> Option<bool> {
        self.pending_resume |= resume;
        if scanning {
            return None;
        }
        let resume = std::mem::take(&mut self.pending_resume);
        if resume {
            self.paused = false;
        }
        (!self.paused).then_some(resume)
    }
}
impl gpui::Global for Runtime {}

/// Check the current capabilities for every profile that can become active,
/// including imported profiles and automatic per-game selections.
pub(crate) fn output_error(deck: &Deck, device: &Device) -> Option<&'static str> {
    if device.mouse {
        let mut shifts = deck
            .profiles
            .iter()
            .flat_map(|p| &p.bindings)
            .filter_map(|b| {
                if let ngine_core::bindings::Action::DpiShift(dpi) = b.action {
                    Some(dpi)
                } else {
                    None
                }
            })
            .peekable();
        if shifts.peek().is_some()
            && ngine_core::dpi_shift::options(device)
                .is_none_or(|range| shifts.any(|dpi| !range.contains(&dpi)))
        {
            return Some(t!("binding_editor.dpi_missing"));
        }
    } else if deck.profiles.iter().filter_map(|p| p.axes).any(|mapping| {
        ngine_core::analog::source(device).is_none_or(|s| !mapping.supported(s.keys()))
    }) {
        return Some(t!("analog.missing"));
    }
    None
}

fn configured(cx: &App) -> Vec<(Device, Deck)> {
    cx.global::<Inventory>()
        .reports
        .iter()
        .filter(|r| crate::login::allows(r.entry.id))
        .filter_map(device)
        .filter_map(|d| d.load().ok().filter(|deck| deck.enabled).map(|p| (d, p)))
        .collect()
}

pub(crate) fn refresh(cx: &mut App, resume: bool) {
    let scanning = cx.global::<Inventory>().scanning;
    let Some(resume) = cx.global_mut::<Runtime>().request(resume, scanning) else {
        return;
    };
    #[cfg(windows)]
    if resume {
        load_general(cx);
    }
    let mut devices = configured(cx);
    cx.global_mut::<Runtime>().enabled = devices
        .iter()
        .map(|(device, deck)| (device.clone(), deck.replace))
        .collect();
    if crate::in_hub(cx) {
        let providers: Vec<_> = cx
            .global::<Inventory>()
            .reports
            .iter()
            .filter(|r| device(r).is_some())
            .map(|r| r.entry.id)
            .collect();
        devices.retain(|(device, _)| {
            providers
                .iter()
                .copied()
                .find(|id| *id == device.provider)
                .is_some_and(|id| crate::host::claim_integration(id, false, cx))
        });
    }

    // Ponowne podłączenie drugiej myszy nie może wyłączyć klawiatury.
    let conflicts = [false, true].map(|mouse| Service::conflicts(&devices, mouse));
    devices.retain(|(d, _)| !conflicts[d.mouse as usize]);
    cx.global_mut::<Runtime>().conflicts = conflicts;
    let active = &mut cx.global_mut::<Runtime>().service;
    if !resume && active.as_ref().is_some_and(|s| s.matches(&devices)) {
        return;
    }
    *active = None;
    if !devices.is_empty() {
        *active = Service::start(devices).ok();
    }
    #[cfg(windows)]
    background::hub(cx);
}

#[cfg(windows)]
pub(crate) fn has_hub_tray(cx: &App) -> bool {
    crate::in_hub(cx) && background::present(cx)
}

#[cfg(windows)]
fn start_general(cx: &mut App) {
    load_general(cx);
    background::hub(cx);
}

#[cfg(windows)]
fn load_general(cx: &mut App) {
    if !crate::in_hub(cx) {
        return;
    }
    cx.global_mut::<Runtime>().general = None;
    if let Ok(config) = ngine_core::bindings::general::General::load()
        && config.enabled
    {
        cx.global_mut::<Runtime>().general =
            ngine_core::bindings::general::Service::start(config).ok();
    }
}

pub(crate) fn monitor(cx: &mut App) {
    cx.set_global(Runtime::default());
    #[cfg(windows)]
    start_general(cx);
    cx.observe_global::<Inventory>(|cx| refresh(cx, false))
        .detach();
    cx.on_app_quit(|cx| {
        cx.global_mut::<Runtime>().service = None;
        #[cfg(windows)]
        {
            cx.global_mut::<Runtime>().general = None;
        }
        std::future::ready(())
    })
    .detach();
}

fn status(device: &Device, cx: &App) -> Option<Status> {
    let runtime = cx.try_global::<Runtime>()?;
    if runtime.paused {
        return Some(Status::Paused);
    }
    runtime.service.as_ref()?.status(device)
}

// Widok urządzenia i karta producenta edytują tę samą kopię roboczą.
// Zachowujemy ją przy nawigacji, bez automatycznego zapisu na dysk.
#[derive(Default)]
struct Drafts(std::collections::VecDeque<(Device, AnyView)>);
impl gpui::Global for Drafts {}

pub(crate) fn draft(device: &Device, cx: &mut App) -> AnyView {
    if !cx.has_global::<Drafts>() {
        cx.set_global(Drafts::default());
    }
    let drafts = &mut cx.global_mut::<Drafts>().0;
    let view = drafts
        .iter()
        .position(|(id, _)| id == device)
        .and_then(|i| drafts.remove(i))
        .map(|(_, view)| view)
        .unwrap_or_else(|| manager::mount(device.clone(), cx));
    let drafts = &mut cx.global_mut::<Drafts>().0;
    drafts.push_front((device.clone(), view.clone()));
    drafts.truncate(32);
    view
}

/// Standalone profile demos need the same scroll container that normally
/// surrounds the editor on a device page. Embedded demos already have it.
pub fn preview_page(
    entry: &'static Integration,
    kind: DeviceKind,
    cx: &mut App,
) -> crate::panel::PanelView {
    struct Page(AnyView);
    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            device_page("bindings-example", column().p_4().child(self.0.clone()))
        }
    }
    let panel = preview(entry, kind, cx);
    crate::panel::PanelView::from_view(cx.new(|_| Page(panel.0)).into())
}

/// A synthetic source for the isolated preview binary. Empty identity keeps
/// the editor offline, with no writes, input registration or background service.
pub fn preview(
    entry: &'static Integration,
    kind: DeviceKind,
    cx: &mut App,
) -> crate::panel::PanelView {
    assert!(cx.has_global::<crate::host::Preview>());
    let state = Device {
        provider: entry.id.to_owned(),
        instance: String::new(),
        mouse: kind == DeviceKind::Mouse,
    };
    crate::panel::PanelView::from_view(manager::mount(state, cx))
}

pub(crate) fn mount(
    entry: &'static Integration,
    kind: Option<DeviceKind>,
    selected: Option<String>,
    cx: &mut App,
) -> Option<AnyView> {
    if selected.as_ref().is_some_and(|id| !physical_input(id))
        || !entry.input_profiles
        || (entry.isolated)()
        || !matches!(kind, None | Some(DeviceKind::Mouse | DeviceKind::Keyboard))
    {
        return None;
    }
    Some(
        cx.new(|cx| {
            let mut group = Group {
                entry,
                kind,
                selected,
                expanded: true,
                views: Vec::new(),
                current: None,
            };
            cx.observe_global::<Inventory>(Group::update).detach();
            group.update(cx);
            group
        })
        .into(),
    )
}

struct Group {
    entry: &'static Integration,
    kind: Option<DeviceKind>,
    selected: Option<String>,
    expanded: bool,
    views: Vec<(Device, String, AnyView)>,
    current: Option<Device>,
}

// Widok wybiera egzemplarz, nigdy indeks z poprzedniego skanu.
// Odłączenie nie może otworzyć sąsiedniego urządzenia w trakcie edycji.
fn active<T>(views: &[(Device, String, T)], current: Option<&Device>) -> Option<usize> {
    match current {
        Some(wanted) => views.iter().position(|(id, _, _)| id == wanted),
        None => (!views.is_empty()).then_some(0),
    }
}

impl Group {
    fn update(&mut self, cx: &mut Context<Self>) {
        let inventory = cx.global::<Inventory>();
        if !inventory.scanned || inventory.scanning {
            return;
        }
        let directory = crate::device_items(cx);
        let mut devices: Vec<_> = inventory
            .reports
            .iter()
            .filter(|r| r.entry.id == self.entry.id && self.kind.is_none_or(|k| r.device.kind == k))
            .filter_map(|r| {
                let id = device(r)?;
                let item = directory.iter().find(|item| {
                    item.connected && item.matches(r.entry.id, Some(&id.instance), r.device.kind)
                });
                let title = match item {
                    Some(entry)
                        if entry
                            .functions
                            .iter()
                            .any(|other| other.device.kind != r.device.kind) =>
                    {
                        format!("{} · {}", entry.name, r.device.kind.label())
                    }
                    Some(entry) => entry.name.clone(),
                    None => r.device.name.clone(),
                };
                Some((id, title))
            })
            .filter(|(d, _)| self.selected.as_ref().is_none_or(|id| id == &d.instance))
            .collect();
        // Tworzenie profilu do przeniesienia na inny komputer jest możliwe
        // również przed zakupem urządzenia. Pustego ID nigdy nie zapisujemy.
        if self.selected.is_none() {
            for kind in [DeviceKind::Mouse, DeviceKind::Keyboard] {
                let mouse = kind == DeviceKind::Mouse;
                if self.entry.devices.contains(&kind)
                    && self.kind.is_none_or(|k| kind == k)
                    && !devices.iter().any(|(d, _)| d.mouse == mouse)
                {
                    devices.push((
                        Device {
                            provider: self.entry.id.into(),
                            instance: String::new(),
                            mouse,
                        },
                        kind.label().into(),
                    ));
                }
            }
        }
        let mut ids = Vec::new();
        devices.retain(|(id, _)| {
            if ids.contains(id) {
                return false;
            }
            ids.push(id.clone());
            true
        });
        self.views = devices
            .into_iter()
            .map(|(d, title)| {
                let view = draft(&d, cx);
                (d, title, view)
            })
            .collect();
        if self.current.is_none() {
            self.current = self.views.first().map(|(id, _, _)| id.clone());
        }
        cx.notify();
    }
}

impl Render for Group {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.views.is_empty() {
            return div().child(hint(t!("profiles.missing")));
        }
        let current = active(&self.views, self.current.as_ref());
        if self.selected.is_some() && self.views.len() == 1 && current == Some(0) {
            return column().min_w_0().child(self.views[0].2.clone());
        }
        let devices = row()
            .gap_2()
            .flex_wrap()
            .children(self.views.iter().enumerate().map(|(i, (id, name, _))| {
                let id = id.clone();
                let open = current == Some(i) && self.expanded;
                let label = if current == Some(i) {
                    format!("{name}  {}", if open { "▴" } else { "▾" })
                } else {
                    name.clone()
                };
                tile(
                    format!("binding-device-{i}"),
                    label,
                    open,
                    cx,
                    move |group, cx| {
                        if active(&group.views, Some(&id)).is_none() {
                            return;
                        }
                        group.expanded = !group.expanded || group.current.as_ref() != Some(&id);
                        group.current = Some(id.clone());
                        cx.notify();
                    },
                )
            }));
        column()
            .min_w_0()
            .gap_3()
            .child(
                row()
                    .gap_3()
                    .flex_wrap()
                    .child(card_title(t!("profiles.title")))
                    .child(devices),
            )
            .when(self.expanded, |v| match current {
                Some(index) => v.child(self.views[index].2.clone()),
                None => v.child(hint(t!("profiles.missing"))),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_keeps_the_physical_device_or_waits_for_its_return() {
        let target = Device {
            provider: "test".into(),
            instance: "a".into(),
            mouse: true,
        };
        let twin = Device {
            instance: "b".into(),
            ..target.clone()
        };
        let keyboard = Device {
            mouse: false,
            ..target.clone()
        };
        let mut views = vec![(twin, "Same".into(), ()), (keyboard, "Same".into(), ())];
        assert_eq!(active(&views, None), Some(0));
        assert_eq!(active(&views, Some(&target)), None);
        views.push((target.clone(), "Same".into(), ()));
        assert_eq!(active(&views, Some(&target)), Some(2));
        views.reverse();
        assert_eq!(active(&views, Some(&target)), Some(0));
    }

    #[test]
    fn input_profiles_only_use_physical_usb_nodes() {
        let port = "0123abcd0123abcd0123abcd0123abcd";
        assert!(physical_input(port));
        assert!(!physical_input(&format!("{port}:2")));
        assert!(!physical_input("virtual:keyboard"));
    }

    #[test]
    fn resume_survives_a_usb_scan_but_is_consumed_only_once() {
        let mut state = Runtime {
            paused: true,
            ..Default::default()
        };
        assert_eq!(state.request(false, false), None);
        assert_eq!(state.request(true, true), None);
        assert_eq!(state.request(false, true), None);
        assert_eq!(state.request(false, false), Some(true));
        assert_eq!(state.request(false, false), Some(false));
    }
}
