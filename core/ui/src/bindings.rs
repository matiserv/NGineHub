//! Edytor i cykl życia wspólnej usługi przypisań. Integracja udostępnia
//! identyfikatory USB. Ta sama usługa działa bez otwartej karty urządzenia.
mod editor;
pub(crate) use editor::recording;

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

fn configured(cx: &App) -> Vec<(Device, Deck)> {
    cx.global::<Inventory>()
        .reports
        .iter()
        .filter_map(device)
        .filter_map(|d| d.load().ok().filter(|deck| deck.enabled).map(|p| (d, p)))
        .collect()
}

fn refresh(cx: &mut App, resume: bool) {
    let scanning = cx.global::<Inventory>().scanning;
    let Some(resume) = cx.global_mut::<Runtime>().request(resume, scanning) else {
        return;
    };
    #[cfg(windows)]
    if resume {
        load_general(cx);
    }
    let mut devices = configured(cx);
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

pub fn mount(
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
                current: 0,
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
    current: usize,
}

impl Group {
    fn update(&mut self, cx: &mut Context<Self>) {
        let inventory = cx.global::<Inventory>();
        if !inventory.scanned || inventory.scanning {
            return;
        }
        let mut devices: Vec<_> = inventory
            .reports
            .iter()
            .filter(|r| r.entry.id == self.entry.id && self.kind.is_none_or(|k| r.device.kind == k))
            .filter_map(|r| Some((device(r)?, r.device.name.clone())))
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
        let selected = self.views.get(self.current).map(|(d, _, _)| d.clone());
        self.views = devices
            .into_iter()
            .map(|(d, title)| {
                let view = draft(&d, cx);
                (d, title, view)
            })
            .collect();
        self.current = self
            .views
            .iter()
            .position(|(d, _, _)| Some(d) == selected.as_ref())
            .unwrap_or(0);
        cx.notify();
    }
}

impl Render for Group {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((_, _, view)) = self.views.get(self.current) else {
            return div().child(hint(t!("profiles.missing")));
        };
        let devices = row()
            .gap_2()
            .flex_wrap()
            .children(self.views.iter().enumerate().map(|(i, (_, name, _))| {
                let open = self.current == i && self.expanded;
                let label = if self.current == i {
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
                        group.expanded = !group.expanded || group.current != i;
                        group.current = i;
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
            .when(self.expanded, |v| v.child(view.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
