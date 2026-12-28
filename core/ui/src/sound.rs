//! Jedna strona Audio dla wszystkich marek. Integracje dokładają zakładki,
//! a korektory zapisane w słuchawkach i głośnikach pokazuje wspólny panel.

#[cfg(windows)]
mod endpoints;

use gpui::{AnyView, App, Context, IntoElement, Render, Window, prelude::*};
use ngine_core::{device::Topic, t};

use crate::{
    DeviceKind, Integration, Inventory, Navigation, Report,
    device_panel::{Editor, Only},
    devices::Selection,
    icons::Icon,
    widgets::*,
};

pub(crate) const PAGE: &str = "audio";

struct SystemAudio {
    entry: &'static Integration,
    guard: fn(),
    resume: fn(),
}
static AUDIO: std::sync::OnceLock<SystemAudio> = std::sync::OnceLock::new();
/// `guard` pilnuje dźwięku na wypadek awarii silnika, `resume` go uruchamia.
pub fn register_audio(entry: &'static Integration, guard: fn(), resume: fn()) {
    let _ = AUDIO.set(SystemAudio {
        entry,
        guard,
        resume,
    });
}
pub(crate) fn guard() {
    if let Some(audio) = AUDIO.get() {
        (audio.guard)();
    }
}
pub(crate) fn resume() {
    if let Some(audio) = AUDIO.get() {
        (audio.resume)();
    }
}
/// The optional system mixer is independent of every hardware integration.
pub(crate) fn owner(entries: &'static [Integration]) -> Option<&'static Integration> {
    entries
        .iter()
        .find(|entry| entry.sound.is_some())
        .or_else(|| AUDIO.get().map(|a| a.entry))
}

/// Program ma stronę Audio, więc strona urządzenia nie powtarza korektora.
pub(crate) struct Present;
impl gpui::Global for Present {}

/// Numer egzemplarza ma znaczenie wyłącznie w obrębie jego integracji.
/// Różne funkcje tego samego urządzenia mogą zgłaszać osobne korektory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    provider: &'static str,
    instance: String,
    kind: DeviceKind,
}

impl Target {
    pub(crate) fn new(provider: &'static str, instance: &str, kind: DeviceKind) -> Self {
        Self {
            provider,
            instance: instance.to_owned(),
            kind,
        }
    }

    fn from_report(report: &Report) -> Option<Self> {
        let instance = report.device.instance.as_deref()?;
        (!instance.trim().is_empty())
            .then(|| Self::new(report.entry.id, instance, report.device.kind))
    }

    fn matches(&self, report: &Report) -> bool {
        !self.instance.trim().is_empty()
            && self.provider == report.entry.id
            && self.kind == report.device.kind
            && report.device.instance.as_deref() == Some(self.instance.as_str())
    }
}

/// Po odłączeniu czekamy na wybrany egzemplarz, również gdy na liście
/// pozostał tylko jeden inny model. Brak identyfikatora uniemożliwia zapis.
fn resolve<'a>(devices: &'a [Report], wanted: Option<&Target>) -> Option<&'a Report> {
    let mut matching = devices
        .iter()
        .filter(|report| wanted.is_none_or(|target| target.matches(report)));
    let first = matching.next()?;
    (matching.next().is_none()
        && first
            .device
            .instance
            .as_deref()
            .is_some_and(|id| !id.trim().is_empty()))
    .then_some(first)
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    /// Numer zakładki od integracji.
    Shared(usize),
    /// Korektory w pamięci urządzeń.
    Hardware,
    #[cfg(windows)]
    Windows,
}

struct Sound {
    nav: Navigation,
    editors: Vec<Editor>,
    tab: Tab,
    #[cfg(windows)]
    windows: endpoints::Panel,
    /// Otwarte urządzenie i jego panel.
    chosen: Option<Target>,
    device: Option<AnyView>,
}

pub fn mount(
    entries: &'static [Integration],
    nav: Navigation,
    cx: &mut App,
) -> crate::panel::PanelView {
    mount_selected(entries, nav, None, cx)
}

pub(crate) fn mount_selected(
    entries: &'static [Integration],
    nav: Navigation,
    chosen: Option<Target>,
    cx: &mut App,
) -> crate::panel::PanelView {
    let sources = owner(entries).into_iter().filter_map(|entry| entry.sound);
    let editors: Vec<Editor> = sources.flat_map(|sound| sound(cx)).collect();
    crate::panel::PanelView::new(cx.new(|_| Sound {
        nav,
        tab: if editors.is_empty() || chosen.is_some() {
            Tab::Hardware
        } else {
            Tab::Shared(0)
        },
        editors,
        chosen,
        device: None,
        #[cfg(windows)]
        windows: Default::default(),
    }))
}

/// Sprzęt, który może mieć własny korektor.
fn hardware(cx: &App) -> Vec<Report> {
    let Some(inventory) = cx.try_global::<Inventory>() else {
        return Vec::new();
    };
    let names = crate::device_items(cx);
    [DeviceKind::Headset, DeviceKind::Speakers]
        .into_iter()
        .flat_map(|kind| inventory.devices(kind).cloned())
        .map(|mut report| {
            if let Some(item) = names.iter().find(|item| {
                item.connected
                    && item.matches(
                        report.entry.id,
                        report.device.instance.as_deref(),
                        report.device.kind,
                    )
            }) {
                report.device.name.clone_from(&item.name);
            }
            report
        })
        .collect()
}

impl Sound {
    fn go(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        #[cfg(windows)]
        if tab == Tab::Windows {
            self.poll(cx);
        }
        if tab != Tab::Hardware {
            self.device = None;
            cx.set_global(Only(None));
            cx.set_global(Selection(None));
        }
    }

    /// Stronę urządzenia montuje jego marka, tak jak w dziale Urządzenia.
    fn open(&mut self, report: &Report, cx: &mut Context<Self>) {
        cx.set_global(Selection(report.device.instance.clone()));
        cx.set_global(Only(Some(Topic::Equaliser)));
        self.nav.start(report.entry.id);
        let kind = report.device.kind.id();
        let view = (report.entry.mount)(Some(kind), self.nav.clone(), cx);
        self.chosen = Target::from_report(report);
        self.device = Some(view.0);
    }

    fn equalisers(&mut self, devices: &[Report], cx: &mut Context<Self>) -> gpui::Div {
        let current = resolve(devices, self.chosen.as_ref());
        if let Some(report) = current {
            if self.device.is_none() {
                self.open(report, cx);
            }
        } else if self.device.take().is_some() {
            cx.set_global(Only(None));
            cx.set_global(Selection(None));
        }
        let switcher = (devices.len() > 1 || current.is_none()).then(|| {
            let buttons = devices.iter().enumerate().map(|(n, report)| {
                let id = format!("equaliser-{n}");
                let name = report.device.name.clone();
                let icon = report.device.kind.icon();
                let target = Target::from_report(report);
                let enabled = target
                    .as_ref()
                    .is_some_and(|key| resolve(devices, Some(key)).is_some());
                let click = move |view: &mut Self, _: &mut Context<Self>| {
                    if let Some(target) = &target {
                        view.nav
                            .equaliser(target.provider, &target.instance, target.kind);
                    }
                };
                if current.is_some()
                    && self
                        .chosen
                        .as_ref()
                        .is_some_and(|target| target.matches(report))
                {
                    primary(id, icon, name, cx, click)
                } else {
                    button_with(id, icon, name, enabled, cx, click)
                }
            });
            row()
                .flex_none()
                .flex_wrap()
                .gap_2()
                .px_6()
                .pt_4()
                .children(buttons)
        });
        let missing = if current.is_none() && self.chosen.is_some() {
            Some(t!("hub.devices.reconnect"))
        } else if devices.iter().any(|d| Target::from_report(d).is_none()) {
            Some(t!("hub.sound.unidentified"))
        } else {
            None
        };
        column()
            .size_full()
            .children(switcher)
            .children(missing.map(|msg| column().px_6().pt_4().child(banner(msg))))
            .child(gpui::div().flex_1().min_h_0().children(self.device.clone()))
    }
}

impl Render for Sound {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let devices = hardware(cx);
        let editors = self.editors.iter().enumerate();
        let mut tabs: Vec<_> = editors
            .map(|(n, editor)| {
                (
                    Tab::Shared(n),
                    editor.title,
                    editor.icon,
                    t!("hub.sound.computer"),
                )
            })
            .collect();
        #[cfg(windows)]
        tabs.push((
            Tab::Windows,
            t!("ports.audio"),
            Icon::Headphones,
            t!("hub.sound.devices"),
        ));
        if !devices.is_empty() || self.chosen.is_some() {
            tabs.push((
                Tab::Hardware,
                t!("hub.sound.hardware"),
                Icon::Headphones,
                t!("hub.sound.devices"),
            ));
        } else if self.tab == Tab::Hardware && !self.editors.is_empty() {
            self.go(Tab::Shared(0), cx);
        }
        let tools: Vec<_> = self
            .editors
            .iter()
            .enumerate()
            .filter(|(_, editor)| {
                matches!(
                    editor.group,
                    Some(
                        crate::device_panel::TaskGroup::Input
                            | crate::device_panel::TaskGroup::Gaming
                    )
                )
            })
            .map(|(i, _)| Tab::Shared(i))
            .collect();
        let side = grouped_sidebar(
            &tabs,
            &[TabGroup {
                title: t!("hub.tabs.profiles"),
                icon: Icon::Gamepad,
                tabs: &tools,
            }],
            self.tab,
            cx,
            Self::go,
        );
        match self.tab {
            #[cfg(windows)]
            Tab::Windows => panel_layout(side, "windows-endpoints", self.endpoints(cx)),
            Tab::Shared(n) => {
                let editor = self.editors.get(n);
                let id = editor.map_or("sound", |editor| editor.id);
                let view = editor.map(|editor| editor.view.0.clone());
                panel_layout(side, id, panel_page().children(view))
            }
            Tab::Hardware => {
                let content = self.equalisers(&devices, cx);
                panel_frame(side, content)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DetectedDevice, devices::tests::FIXTURE};

    const OTHER: Integration = Integration {
        id: "other",
        ..FIXTURE
    };

    fn report(entry: &'static Integration, instance: Option<&str>, kind: DeviceKind) -> Report {
        Report {
            entry,
            device: DetectedDevice {
                instance: instance.map(str::to_owned),
                kind,
                name: "Twin".into(),
                shared_rgb: false,
            },
        }
    }

    #[test]
    fn equaliser_stays_with_its_provider_instance_and_role() {
        let headset = report(&FIXTURE, Some("usb"), DeviceKind::Headset);
        let target = Target::from_report(&headset).unwrap();
        let other_provider = report(&OTHER, Some("usb"), DeviceKind::Headset);
        let twin = report(&FIXTURE, Some("usb-2"), DeviceKind::Headset);
        let other_role = report(&FIXTURE, Some("usb"), DeviceKind::Speakers);
        for other in [&other_provider, &twin, &other_role] {
            assert!(resolve(std::slice::from_ref(other), Some(&target)).is_none());
        }
        let devices = [other_provider, twin, other_role, headset];
        assert!(resolve(&devices, None).is_none());
        let chosen = resolve(&devices, Some(&target)).unwrap();
        assert_eq!(Target::from_report(chosen), Some(target));
    }

    #[test]
    fn missing_or_ambiguous_identity_cannot_open_another_equaliser() {
        for id in [None, Some(""), Some(" ")] {
            let device = report(&FIXTURE, id, DeviceKind::Speakers);
            assert!(Target::from_report(&device).is_none());
            assert!(resolve(&[device], None).is_none());
        }
        let device = report(&FIXTURE, Some("one"), DeviceKind::Speakers);
        let target = Target::from_report(&device).unwrap();
        assert!(resolve(std::slice::from_ref(&device), None).is_some());
        assert!(resolve(&[device.clone(), device], Some(&target)).is_none());
        assert!(resolve(&[], Some(&target)).is_none());
    }
}
