//! Kategorie urządzeń to wspólny język huba i integracji.
//! Skan nie uruchamia silników, OpenRGB ani konfiguracji urządzeń.
use crate::{Integration, icons::Icon};
use ngine_core::layout::Element;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum DeviceKind {
    Keyboard,
    Mouse,
    Mousepad,
    Headset,
    Microphone,
    Motherboard,
    Gpu,
    Wheel,
    Speakers,
    Strip,
}

impl DeviceKind {
    pub const ALL: [Self; 10] = [
        Self::Keyboard,
        Self::Mouse,
        Self::Mousepad,
        Self::Headset,
        Self::Microphone,
        Self::Motherboard,
        Self::Gpu,
        Self::Wheel,
        Self::Speakers,
        Self::Strip,
    ];

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    pub fn id(self) -> &'static str {
        self.info().0
    }
    pub fn art(self) -> Element {
        self.info().1
    }
    pub fn icon(self) -> Icon {
        self.info().2
    }
    pub fn label(self) -> &'static str {
        self.art().label()
    }

    fn info(self) -> (&'static str, Element, Icon) {
        match self {
            Self::Keyboard => ("keyboard", Element::Keyboard, Icon::Keyboard),
            Self::Mouse => ("mouse", Element::Mouse, Icon::Mouse),
            Self::Mousepad => ("mousepad", Element::Mousepad, Icon::Mousepad),
            Self::Headset => ("headset", Element::Headset, Icon::Headphones),
            Self::Microphone => ("microphone", Element::Microphone, Icon::Mic),
            Self::Motherboard => ("motherboard", Element::Motherboard, Icon::Grid),
            Self::Gpu => ("gpu", Element::Gpu, Icon::Bars),
            Self::Wheel => ("wheel", Element::Wheel, Icon::Wheel),
            Self::Strip => ("strip", Element::Strip, Icon::Lamp),
            Self::Speakers => ("speakers", Element::Speakers, Icon::Dial),
        }
    }
}

#[derive(Clone)]
pub struct DetectedDevice {
    pub kind: DeviceKind,
    pub name: String,
    /// Potencjalny odbiorca efektów. Gotowość połączenia sprawdza integracja.
    pub shared_rgb: bool,
    /// Nieprzezroczysty klucz egzemplarza w obrębie integracji, nie nazwa modelu.
    pub instance: Option<String>,
}

#[derive(Clone)]
pub struct Report {
    pub entry: &'static Integration,
    pub device: DetectedDevice,
}

#[derive(Default, Clone)]
pub struct Inventory {
    pub reports: Vec<Report>,
    pub scanned: bool,
    pub scanning: bool,
    pub generation: u64,
    pub usb_rgb_board: bool,
}
impl gpui::Global for Inventory {}

pub(crate) struct Selection(pub Option<String>);
impl gpui::Global for Selection {}

/// Wybrany egzemplarz podczas montowania strony przez integrację.
pub fn selected_device(cx: &gpui::App) -> Option<&str> {
    cx.try_global::<Selection>()?.0.as_deref()
}

/// Model, który przy sterowaniu traci przyciski, świeci tylko własnym efektem.
pub(crate) fn joins_desk(instance: &str, cx: &gpui::App) -> bool {
    let Some(inventory) = cx.try_global::<Inventory>() else {
        return true;
    };
    let mut reports = inventory.reports.iter();
    let known = reports.find(|report| report.device.instance.as_deref() == Some(instance));
    known.is_none_or(|report| report.device.shared_rgb)
}

struct Monitor {
    request: async_channel::Sender<bool>,
    _subscription: Option<ngine_core::hid::Watch>,
}

impl gpui::Global for Monitor {}

impl Inventory {
    /// Jeden skan w toku. Powiadomienia z wielu interfejsów tego samego
    /// urządzenia łączymy w jedno. Brak cyklicznego odpytywania w spoczynku.
    pub(crate) fn monitor(entries: &'static [Integration], cx: &mut gpui::App) {
        use gpui::AppContext;
        let (request, inbox) = async_channel::bounded(1);
        let changes = request.clone();
        let subscription = ngine_core::hid::watch(move |_| {
            let _ = changes.try_send(true);
        });
        cx.set_global(Self::default());
        cx.set_global(Monitor {
            request,
            _subscription: subscription,
        });
        cx.spawn(async move |cx| {
            let mut generation = 0;
            while let Ok(hotplug) = inbox.recv().await {
                if hotplug {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(350))
                        .await;
                    let _ = inbox.try_recv();
                }
                cx.update(|cx| {
                    cx.global_mut::<Self>().scanning = true;
                    cx.refresh_windows();
                });
                let mut next = cx
                    .background_spawn(async move { Self::scan(entries) })
                    .await;
                generation += 1;
                next.generation = generation;
                cx.update(|cx| {
                    if let Some(services) = cx.try_global::<crate::sync::Services>() {
                        services.refresh_usb(entries, &next);
                    }
                    cx.set_global(next);
                    cx.refresh_windows();
                });
            }
        })
        .detach();
        Self::refresh(cx);
    }

    pub fn refresh(cx: &gpui::App) {
        if let Some(monitor) = cx.try_global::<Monitor>() {
            let _ = monitor.request.try_send(false);
        }
    }

    pub fn scan(entries: &'static [Integration]) -> Self {
        let hardware = ngine_core::adapters::HardwareSnapshot::default();
        let mut reports = Vec::new();
        for entry in entries {
            for device in (entry.detect)(&hardware) {
                if entry.devices.contains(&device.kind) && !device.name.trim().is_empty() {
                    reports.push(Report { entry, device });
                }
            }
        }
        Self::organize(&mut reports);
        Self {
            reports,
            scanned: true,
            scanning: false,
            generation: 0,
            usb_rgb_board: ngine_core::openrgb::has_usb_rgb_board(hardware.usb()),
        }
    }

    /// Numer ułatwia rozróżnienie kart. Polecenia identyfikujemy zawsze
    /// kluczem egzemplarza, również po odłączeniu pierwszego urządzenia.
    pub fn organize(reports: &mut Vec<Report>) {
        reports.sort_by(|a, b| {
            (a.device.kind, a.entry.id, &a.device.instance).cmp(&(
                b.device.kind,
                b.entry.id,
                &b.device.instance,
            ))
        });
        reports.dedup_by(|a, b| {
            a.entry.id == b.entry.id
                && a.device.kind == b.device.kind
                && a.device.instance.is_some()
                && a.device.instance == b.device.instance
        });
        let mut totals = std::collections::HashMap::new();
        for r in reports.iter() {
            *totals
                .entry((r.device.kind, r.device.name.clone()))
                .or_insert(0) += 1;
        }
        let mut ordinals = std::collections::HashMap::new();
        for r in reports {
            let key = (r.device.kind, r.device.name.clone());
            if totals[&key] > 1 {
                let n = ordinals.entry(key).or_insert(0);
                *n += 1;
                r.device.name.push_str(&format!(" #{n}"));
            }
        }
    }

    pub fn devices(&self, kind: DeviceKind) -> impl Iterator<Item = &Report> {
        self.reports.iter().filter(move |r| r.device.kind == kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_routes_are_unique_and_have_geometry() {
        for kind in DeviceKind::ALL {
            assert_eq!(DeviceKind::from_id(kind.id()), Some(kind));
            assert!(!kind.label().is_empty());
        }
        assert_eq!(DeviceKind::from_id("audio"), None);
    }
}
