//! Kategorie urządzeń to wspólny język huba i integracji.
//! Skan nie uruchamia silników, OpenRGB ani konfiguracji urządzeń.
use crate::{Integration, icons::Icon};
use ngine_core::{layout::Element, trace};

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
    Ram,
    Fan,
    Case,
    Monitor,
    Gamepad,
}

impl DeviceKind {
    pub const ALL: [Self; 15] = [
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
        Self::Ram,
        Self::Fan,
        Self::Case,
        Self::Monitor,
        Self::Gamepad,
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
            Self::Ram => ("ram", Element::Ram, Icon::Bars),
            Self::Fan => ("fan", Element::Fan, Icon::Gear),
            Self::Case => ("case", Element::Case, Icon::Grid),
            Self::Monitor => ("monitor", Element::Monitor, Icon::Screen),
            Self::Speakers => ("speakers", Element::Speakers, Icon::Dial),
            Self::Gamepad => ("gamepad", Element::Gamepad, Icon::Gamepad),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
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
    /// USB snapshot for background readers from this same inventory generation.
    pub usb: std::sync::Arc<[ngine_core::adapters::UsbInstance]>,
    pub reports: Vec<Report>,
    /// Additional light routes are not independent hardware or SDK devices.
    pub rgb_outputs: Vec<Report>,
    pub scanned: bool,
    pub scanning: bool,
    pub generation: u64,
    pub usb_rgb_board: bool,
    /// Urządzenia, którym użytkownik pozwolił zapisywać kolory w pamięci.
    pub(crate) grants: crate::wear::Grants,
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
    pub(crate) fn lighting(&self) -> impl Iterator<Item = &Report> {
        // Karta marki z dołączonym RGB ma jedną trasę wykonawczą. Pozostałe
        // wyjścia (np. LampArray) zachowują własne, niezależne adresy.
        self.reports
            .iter()
            .filter(|r| self.companion(&r.device).is_none())
            .chain(&self.rgb_outputs)
    }

    pub(crate) fn companion(&self, device: &DetectedDevice) -> Option<&Report> {
        self.rgb_outputs.iter().find(|r| {
            crate::hardware::is_rgbngine(r.entry)
                && device.kind == r.device.kind
                && device.instance.is_some()
                && device.instance == r.device.instance
        })
    }

    pub(crate) fn has_brand(&self, id: &str) -> bool {
        self.reports
            .iter()
            .chain(&self.rgb_outputs)
            .any(|r| r.entry.id == id)
    }
    /// Jeden skan w toku. Powiadomienia z wielu interfejsów tego samego
    /// urządzenia łączymy w jedno. Brak cyklicznego odpytywania w spoczynku.
    pub(crate) fn monitor(entries: &'static [Integration], isolated: bool, cx: &mut gpui::App) {
        use gpui::AppContext;
        let (request, inbox) = async_channel::bounded(1);
        let changes = request.clone();
        let preview = isolated && crate::in_hub(cx);
        #[cfg(windows)]
        if !isolated
            && entries
                .iter()
                .any(|entry| entry.id == crate::windows_devices::ID)
        {
            crate::windows_devices::monitor(request.downgrade());
        }
        let subscription = if preview {
            None
        } else {
            ngine_core::hid::watch(move |_| {
                let _ = changes.try_send(true);
            })
        };
        if subscription.is_none() && !isolated {
            // Gdy system nie przyjął subskrypcji, okno nadal wykrywa
            // podłączenia. Z działającym nasłuchem nie uruchamiamy zegara.
            let fallback = request.downgrade();
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(5))
                        .await;
                    let Some(request) = fallback.upgrade() else {
                        break;
                    };
                    let _ = request.try_send(false);
                }
            })
            .detach();
        }
        cx.set_global(Self::default());
        let mut directory = crate::directory::Directory::default();
        cx.set_global(directory.clone());
        let again = request.downgrade();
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
                let discovered = cx.update(|cx| {
                    cx.try_global::<crate::sync::Services>()
                        .map(|services| services.sessions.generic_devices())
                        .unwrap_or_default()
                });
                let (mut next, updated) = cx
                    .background_spawn(async move {
                        let next = Self::scan_inventory(entries, preview, &discovered);
                        let updated = directory.refresh(&next);
                        if isolated {
                            return (next, updated);
                        }
                        if let Err(error) = follow_in_layout(&next)
                            && error.kind() != std::io::ErrorKind::NotFound
                        {
                            trace::error("layout", format_args!("devices not matched: {error}"));
                        }
                        (next, updated)
                    })
                    .await;
                directory = updated;
                generation += 1;
                next.generation = generation;
                cx.update(|cx| {
                    crate::wear::collect(&next, cx);
                    if let Some(services) = cx.try_global::<crate::sync::Services>() {
                        services.refresh_usb(entries, &next);
                    }
                    cx.set_global(directory.clone());
                    cx.set_global(next);
                    cx.refresh_windows();
                });
                if ngine_core::hid::is_survey_postponed() {
                    // Podczas nagrywania nie pytamy urządzeń, więc lista mogła
                    // się zmienić bez nas.
                    while ngine_core::hid::lent::is_any() {
                        let pause = std::time::Duration::from_secs(1);
                        cx.background_executor().timer(pause).await;
                    }
                    if let Some(request) = again.upgrade() {
                        let _ = request.try_send(false);
                    }
                }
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
        Self::scan_inventory(entries, false, &[])
    }

    fn scan_inventory(
        entries: &'static [Integration],
        preview: bool,
        discovered: &[crate::hardware::Identified],
    ) -> Self {
        let hardware = ngine_core::adapters::HardwareSnapshot::default();
        let mut reports = Self::with_sdk(entries, &hardware, Some(discovered));
        let rgb_outputs = Self::organize_lighting(&mut reports);
        let grants = match preview {
            true => Default::default(),
            false => crate::wear::sign(&mut reports),
        };
        #[cfg(windows)]
        let mut rgb_outputs = rgb_outputs;
        #[cfg(windows)]
        rgb_outputs.extend(
            entries
                .iter()
                .find(|e| {
                    e.id == crate::windows_devices::ID
                        && crate::login::allows(e.id)
                        && !(e.isolated)()
                })
                .into_iter()
                .flat_map(|entry| {
                    crate::windows_devices::outputs()
                        .into_iter()
                        .map(move |device| Report { entry, device })
                }),
        );
        Self {
            usb: if preview {
                Default::default()
            } else {
                hardware.usb().into()
            },
            reports,
            rgb_outputs,
            scanned: true,
            scanning: false,
            generation: 0,
            usb_rgb_board: !preview && ngine_core::openrgb::has_usb_rgb_board(hardware.usb()),
            grants,
        }
    }

    /// Wszystkie rozpoznania, także te, które `organize` potem odrzuci.
    pub(crate) fn detect(
        entries: &'static [Integration],
        hardware: &ngine_core::adapters::HardwareSnapshot,
    ) -> Vec<Report> {
        Self::with_sdk(entries, hardware, None)
    }

    fn with_sdk(
        entries: &'static [Integration],
        hardware: &ngine_core::adapters::HardwareSnapshot,
        discovered: Option<&[crate::hardware::Identified]>,
    ) -> Vec<Report> {
        let reports = ngine_core::screen::discover(|| {
            crate::hardware::scan_routes(entries, hardware, discovered)
        });
        #[cfg(windows)]
        let mut reports = reports;
        #[cfg(windows)]
        if let Some(entry) = entries.iter().find(|e| {
            e.id == crate::windows_devices::ID && crate::login::allows(e.id) && !(e.isolated)()
        }) {
            crate::windows_devices::discover(&mut reports, entry, hardware);
        }
        reports
    }

    /// Numer ułatwia rozróżnienie kart. Polecenia identyfikujemy zawsze
    /// kluczem egzemplarza, również po odłączeniu pierwszego urządzenia.
    pub fn organize(reports: &mut Vec<Report>) {
        Self::organize_lighting(reports);
    }

    pub(crate) fn organize_lighting(reports: &mut Vec<Report>) -> Vec<Report> {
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
        // Nazwa nadana przez OpenRGB nie rozstrzyga, która marka obsługuje
        // pozostałe funkcje. Najpierw wybieramy jej zwykłą kartę.
        let generic: Vec<_> = reports
            .extract_if(.., |r| crate::hardware::is_rgbngine(r.entry))
            .collect();
        keep_surest_owner(reports);
        let mut outputs = Vec::new();
        for output in generic {
            let device = &output.device;
            if device
                .instance
                .as_deref()
                .is_none_or(|id| id.trim().is_empty())
            {
                continue;
            }
            let mut matching = reports
                .iter_mut()
                .filter(|r| r.device.kind == device.kind && r.device.instance == device.instance);
            let Some(card) = matching.next() else {
                reports.push(output);
                continue;
            };
            if matching.next().is_none() && !card.device.shared_rgb && device.shared_rgb {
                card.device.shared_rgb = true;
                outputs.push(output);
            }
        }
        hide_idle_receivers(reports);
        let mut totals = std::collections::HashMap::new();
        for r in reports.iter() {
            *totals
                .entry((r.device.kind, r.device.name.clone()))
                .or_insert(0) += 1;
        }
        let mut ordinals = std::collections::HashMap::new();
        for r in reports.iter_mut() {
            let key = (r.device.kind, r.device.name.clone());
            if totals[&key] > 1 {
                let n = ordinals.entry(key).or_insert(0);
                *n += 1;
                r.device.name.push_str(&format!(" #{n}"));
            }
        }
        outputs.retain_mut(|output| {
            let Some(card) = reports.iter().find(|r| {
                r.device.kind == output.device.kind && r.device.instance == output.device.instance
            }) else {
                return false;
            };
            output.device.name.clone_from(&card.device.name);
            true
        });
        outputs
    }

    pub fn devices(&self, kind: DeviceKind) -> impl Iterator<Item = &Report> {
        self.reports.iter().filter(move |r| r.device.kind == kind)
    }

    pub(crate) fn only_device(&self, kind: DeviceKind) -> Option<&Report> {
        if !self.scanned || self.scanning {
            return None;
        }
        let mut devices = self.devices(kind);
        let first = devices.next()?;
        devices.next().is_none().then_some(first)
    }
}

/// Jeden numer USB miewa kilka marek, a czyjaś paczka może opisywać sprzęt,
/// który już znamy. Zostaje ten, kto jest pewny modelu. Gdy nikt nie jest,
/// zostają wszyscy, bo wybrać może tylko użytkownik.
fn keep_surest_owner(reports: &mut Vec<Report>) {
    let doubt = |report: &Report| match report.entry.id {
        crate::extensions::ID => 2,
        // Tak marki oznaczają wspólny numer: „2.4G Receiver (Genesis Zircon XIII?)”.
        _ => u8::from(report.device.name.contains('?')),
    };
    let mut least = std::collections::HashMap::new();
    for report in reports.iter() {
        if let Some(instance) = &report.device.instance {
            let known = least.entry(instance.clone()).or_insert(u8::MAX);
            *known = doubt(report).min(*known);
        }
    }
    reports.retain(|report| {
        let instance = report.device.instance.as_ref();
        instance.is_none_or(|instance| doubt(report) == least[instance])
    });
}

/// Mysz ładowana kablem i jej odbiornik to jedno urządzenie. Zostaje kabel, bo
/// odbiornik świeci w Windows także wtedy, gdy nic się przez niego nie łączy.
/// Przy kilku takich samych sztukach nie zgadujemy, co jest czym.
fn hide_idle_receivers(reports: &mut Vec<Report>) {
    use ngine_core::layout::{Link, split_link};
    let known: Vec<_> = reports
        .iter()
        .map(|report| {
            let (model, link) = split_link(&report.device.name);
            let radio = link == Some(Link::Radio);
            (report.entry.id, report.device.kind, model.to_owned(), radio)
        })
        .collect();
    let mut at = 0;
    reports.retain(|_| {
        let (entry, kind, model, radio) = &known[at];
        at += 1;
        // LogiNGine already resolves cable/receiver pairs by HID++ identity.
        // A model suffix alone cannot identify a paired device or its slot.
        if *entry == "lifengine" {
            return true;
        }
        let same = |wanted: bool| {
            let twins = known.iter().filter(|other| {
                other.0 == *entry && other.1 == *kind && other.2 == *model && other.3 == wanted
            });
            twins.count()
        };
        !(*radio && same(true) == 1 && same(false) == 1)
    });
}

/// Urządzenie w innym porcie albo po odłączeniu kabla ma nowy klucz USB.
/// Zapisany układ dostaje go od razu, inaczej wspólne RGB pomijałoby je do
/// następnego otwarcia układu.
fn follow_in_layout(inventory: &Inventory) -> std::io::Result<()> {
    ngine_core::desk::studio::Library::follow_devices(|layout| {
        crate::studio::assign_instances(layout, inventory)
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_completed_scan_can_resolve_a_unique_device_but_never_guess_between_twins() {
        let mut inventory = Inventory::default();
        let mouse = DeviceKind::Mouse;
        let report = |key: &str| Report {
            entry: &FIXTURE,
            device: DetectedDevice {
                kind: mouse,
                name: "Rival 5".into(),
                shared_rgb: true,
                instance: Some(key.to_owned()),
            },
        };
        inventory.reports.push(report("left"));
        assert!(inventory.only_device(mouse).is_none());
        inventory.scanned = true;
        assert_eq!(
            inventory
                .only_device(mouse)
                .unwrap()
                .device
                .instance
                .as_deref(),
            Some("left")
        );
        inventory.scanning = true;
        assert!(inventory.only_device(mouse).is_none());
        inventory.scanning = false;
        inventory.reports.push(report("right"));
        assert!(inventory.only_device(mouse).is_none());
    }

    pub(crate) const FIXTURE: Integration = Integration {
        id: crate::extensions::ID,
        name: "Test",
        vendor: "Test",
        description: || "",
        icon: crate::icons::Icon::Grid,
        accent: 0,
        controls: None,
        mount: |_, _, _| unreachable!(),
        detect: |_| Vec::new(),
        catalogue: Vec::new,
        devices: &DeviceKind::ALL,
        isolated: || true,
        background: None,
        startup: None,
        rgb: None,
        game_events: false,
        input_profiles: false,
        sound: None,
        settings: None,
        batteries: None,
        artwork: &[],
    };

    pub(crate) const USB_RGB: Integration = Integration {
        id: "rgbngine",
        name: "rgbNgine",
        rgb: Some(crate::RgbSupport::Controller(crate::hardware::Hardware {
            family: ngine_core::openrgb::Family::RgbNgine,
            read: || Ok(Vec::new()),
            matches: |_| true,
            position: |_| Element::Mouse,
            instance: |device| Some(device.location.clone()),
        })),
        ..FIXTURE
    };

    pub(crate) const DPI: Integration = Integration {
        id: "controls",
        ..FIXTURE
    };

    pub(crate) fn mouse(entry: &'static Integration, instance: &str) -> Report {
        Report {
            entry,
            device: DetectedDevice {
                kind: DeviceKind::Mouse,
                name: if entry.id == DPI.id {
                    "Twin"
                } else {
                    "USB mouse"
                }
                .into(),
                shared_rgb: entry.rgb.is_some(),
                instance: Some(instance.into()),
            },
        }
    }

    pub(crate) fn organize(mut reports: Vec<Report>) -> Inventory {
        let rgb_outputs = Inventory::organize_lighting(&mut reports);
        Inventory {
            reports,
            rgb_outputs,
            scanned: true,
            ..Default::default()
        }
    }

    #[test]
    fn settings_and_sdk_lighting_have_one_card_and_one_light_route() {
        let settings = mouse(&DPI, "usb-a");
        let lighting = mouse(&USB_RGB, "usb-a");
        for reports in [
            vec![settings.clone(), lighting.clone()],
            vec![lighting, settings],
        ] {
            let scan = organize(reports);
            let card = scan.only_device(DeviceKind::Mouse).unwrap();
            assert_eq!(card.entry.id, DPI.id);
            assert!(card.device.shared_rgb);
            let output = scan.companion(&card.device).unwrap();
            assert_eq!(output.entry.id, USB_RGB.id);
            assert_eq!(output.device.name, "Twin");
            assert_eq!(scan.lighting().count(), 1);
            assert_eq!(scan.lighting().next().unwrap().entry.id, USB_RGB.id);
        }
    }

    #[test]
    fn lighting_follows_only_the_confirmed_twin_and_role() {
        let mut other_role = mouse(&DPI, "usb-a");
        other_role.device.kind = DeviceKind::Keyboard;
        let mut unknown = mouse(&USB_RGB, "usb-a");
        unknown.device.instance = None;
        let scan = organize(vec![
            mouse(&DPI, "usb-a"),
            mouse(&DPI, "usb-b"),
            mouse(&USB_RGB, "usb-b"),
            mouse(&USB_RGB, "usb-c"),
            mouse(&USB_RGB, "  "),
            unknown,
            other_role,
        ]);
        assert_eq!(scan.reports.len(), 4);
        assert_eq!(scan.rgb_outputs.len(), 1);
        assert_eq!(scan.rgb_outputs[0].device.name, "Twin #2");
        let mut lit = scan
            .lighting()
            .filter(|r| r.device.shared_rgb)
            .map(|r| r.device.instance.as_deref().unwrap())
            .collect::<Vec<_>>();
        lit.sort_unstable();
        assert_eq!(lit, ["usb-b", "usb-c"]);
        assert!(
            scan.devices(DeviceKind::Keyboard)
                .all(|r| !r.device.shared_rgb)
        );
        let ambiguous = organize(vec![
            mouse(&DPI, "usb-b"),
            mouse(&USB_RGB, "usb-b"),
            mouse(&Integration { id: "other", ..DPI }, "usb-b"),
        ]);
        assert!(ambiguous.rgb_outputs.is_empty());
        assert!(ambiguous.lighting().all(|r| !r.device.shared_rgb));
    }

    #[test]
    fn a_shared_usb_number_belongs_to_the_brand_that_is_sure() {
        const SURE: Integration = Integration {
            id: "sure",
            ..FIXTURE
        };
        const GUESS: Integration = Integration {
            id: "guess",
            ..FIXTURE
        };
        let ids = |reports: &[(&'static Integration, &str)]| {
            let report = |(entry, name): &(&'static Integration, &str)| Report {
                entry,
                device: DetectedDevice {
                    kind: DeviceKind::Mouse,
                    name: (*name).into(),
                    instance: Some("usb".into()),
                    shared_rgb: false,
                },
            };
            let mut reports: Vec<_> = reports.iter().map(report).collect();
            Inventory::organize(&mut reports);
            let ids = reports.into_iter().map(|report| report.entry.id);
            ids.collect::<Vec<_>>()
        };
        let sure = (&SURE, "Lamzu Atlantis");
        let guess = (&GUESS, "Lamzu Atlantis (Genesis Zircon XIII?)");
        let package = (&FIXTURE, "Moja mysz");
        assert_eq!(ids(&[guess, sure, package]), ["sure"]);
        assert_eq!(ids(&[guess, package]), ["guess"]);
        assert_eq!(ids(&[package]), [crate::extensions::ID]);
        assert_eq!(ids(&[guess, (&SURE, "Receiver (ME4?)")]).len(), 2);
    }

    #[test]
    fn logitech_instances_are_not_merged_by_model_or_receiver() {
        const LOGI: Integration = Integration {
            id: "lifengine",
            ..FIXTURE
        };
        let report = |id: &str, name: &str| Report {
            entry: &LOGI,
            device: DetectedDevice {
                kind: DeviceKind::Mouse,
                name: name.into(),
                instance: Some(id.into()),
                shared_rgb: false,
            },
        };
        let mut list = vec![
            report("wire", "G502 (Wired)"),
            report("rx:1", "G502 (Wireless)"),
            report("rx:1", "G502 (Wireless)"),
            report("rx:2", "Other mouse"),
        ];
        Inventory::organize(&mut list);
        let instances: Vec<_> = list
            .iter()
            .filter_map(|r| r.device.instance.as_deref())
            .collect();
        assert_eq!(instances, ["rx:1", "rx:2", "wire"]);
    }

    #[test]
    fn a_charging_mouse_and_its_receiver_are_shown_once() {
        let names = |devices: &[(&str, &str)]| {
            let mut reports: Vec<_> = devices
                .iter()
                .map(|(id, name)| Report {
                    entry: &FIXTURE,
                    device: DetectedDevice {
                        kind: DeviceKind::Mouse,
                        name: (*name).into(),
                        instance: Some((*id).into()),
                        shared_rgb: true,
                    },
                })
                .collect();
            Inventory::organize(&mut reports);
            let names = reports.into_iter().map(|report| report.device.name);
            names.collect::<Vec<_>>()
        };
        let cable = ("a", "Viper Ultimate (Wired)");
        let radio = ("b", "Viper Ultimate (Wireless)");
        assert_eq!(names(&[cable, radio]), ["Viper Ultimate (Wired)"]);
        assert_eq!(names(&[radio]), ["Viper Ultimate (Wireless)"]);
        assert_eq!(names(&[("a", "NK68"), ("b", "NK68 (2.4 GHz)")]), ["NK68"]);
        // Dwie takie same myszy: nie wiadomo, do której należy odbiornik.
        assert_eq!(names(&[cable, ("c", cable.1), radio]).len(), 3);
        assert_eq!(names(&[cable, ("b", "Cobra Pro (Wireless)")]).len(), 2);
    }
    #[test]
    fn device_routes_are_unique_and_have_geometry() {
        for kind in DeviceKind::ALL {
            assert_eq!(DeviceKind::from_id(kind.id()), Some(kind));
            assert!(!kind.label().is_empty());
        }
        assert_eq!(DeviceKind::from_id("audio"), None);
    }
}
