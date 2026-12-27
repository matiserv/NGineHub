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
    resume: fn(),
}
static AUDIO: std::sync::OnceLock<SystemAudio> = std::sync::OnceLock::new();
pub fn register_audio(entry: &'static Integration, resume: fn()) {
    let _ = AUDIO.set(SystemAudio { entry, resume });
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

/// Urządzenie, którego korektor ma się otworzyć razem ze stroną.
struct Wanted(Option<String>);
impl gpui::Global for Wanted {}

/// Przejście ze strony urządzenia prosto do jego korektora.
pub(crate) fn open_equaliser(instance: &str, nav: &Navigation, cx: &mut App) {
    cx.set_global(Wanted(Some(instance.to_owned())));
    nav.audio();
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
    device: Option<(String, AnyView)>,
}

pub fn mount(entries: &'static [Integration], nav: Navigation, cx: &mut App) -> AnyView {
    let sources = owner(entries).into_iter().filter_map(|entry| entry.sound);
    let editors: Vec<Editor> = sources.flat_map(|sound| sound(cx)).collect();
    let wanted = cx
        .try_global::<Wanted>()
        .and_then(|wanted| wanted.0.clone());
    cx.set_global(Wanted(None));
    let device = hardware(cx)
        .into_iter()
        .find(|report| wanted.is_some() && report.device.instance == wanted);
    cx.new(|cx| {
        let mut sound = Sound {
            nav,
            tab: if editors.is_empty() || device.is_some() {
                Tab::Hardware
            } else {
                Tab::Shared(0)
            },
            editors,
            device: None,
            #[cfg(windows)]
            windows: Default::default(),
        };
        if let Some(device) = device {
            sound.open(&device, cx);
        }
        sound
    })
    .into()
}

fn key(report: &Report) -> String {
    let instance = report.device.instance.as_deref().unwrap_or_default();
    format!("{}-{instance}", report.entry.id)
}

/// Sprzęt, który może mieć własny korektor.
fn hardware(cx: &App) -> Vec<Report> {
    let Some(inventory) = cx.try_global::<Inventory>() else {
        return Vec::new();
    };
    [DeviceKind::Headset, DeviceKind::Speakers]
        .into_iter()
        .flat_map(|kind| inventory.devices(kind).cloned())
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
        }
    }

    /// Stronę urządzenia montuje jego marka, tak jak w dziale Urządzenia.
    fn open(&mut self, report: &Report, cx: &mut Context<Self>) {
        cx.set_global(Selection(report.device.instance.clone()));
        cx.set_global(Only(Some(Topic::Equaliser)));
        self.nav.start(report.entry.id);
        let kind = report.device.kind.id();
        let view = (report.entry.mount)(Some(kind), self.nav.clone(), cx);
        self.device = Some((key(report), view));
    }

    fn equalisers(&mut self, devices: &[Report], cx: &mut Context<Self>) -> gpui::Div {
        let current = self.device.as_ref().map(|(key, _)| key.clone());
        if !devices.iter().any(|report| Some(key(report)) == current) {
            self.device = None;
            if let Some(first) = devices.first() {
                self.open(first, cx);
            }
        }
        let current = self.device.as_ref().map(|(key, _)| key.clone());
        let switcher = (devices.len() > 1).then(|| {
            let buttons = devices.iter().enumerate().map(|(n, report)| {
                let id = format!("equaliser-{n}");
                let name = report.device.name.clone();
                let icon = report.device.kind.icon();
                let click = {
                    let report = report.clone();
                    move |view: &mut Self, cx: &mut Context<Self>| view.open(&report, cx)
                };
                if Some(key(report)) == current {
                    primary(id, icon, name, cx, click)
                } else {
                    button_with(id, icon, name, true, cx, click)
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
        let view = self.device.as_ref().map(|(_, view)| view.clone());
        column()
            .size_full()
            .children(switcher)
            .child(gpui::div().flex_1().min_h_0().children(view))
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
        if !devices.is_empty() {
            tabs.push((
                Tab::Hardware,
                t!("hub.sound.hardware"),
                Icon::Headphones,
                t!("hub.sound.devices"),
            ));
        } else if self.tab == Tab::Hardware && !self.editors.is_empty() {
            self.go(Tab::Shared(0), cx);
        }
        let side = sidebar(&tabs, self.tab, cx, Self::go);
        match self.tab {
            #[cfg(windows)]
            Tab::Windows => panel_layout(side, "windows-endpoints", self.endpoints(cx)),
            Tab::Shared(n) => {
                let editor = self.editors.get(n);
                let id = editor.map_or("sound", |editor| editor.id);
                let view = editor.map(|editor| editor.view.clone());
                panel_layout(side, id, panel_page().children(view))
            }
            Tab::Hardware => {
                let content = self.equalisers(&devices, cx);
                panel_frame(side, content)
            }
        }
    }
}
