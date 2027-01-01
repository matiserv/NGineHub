//! DarkNGine: klawiatury i myszy Dark Project. Ustawienia trafiają do pamięci
//! urządzenia. Numerów USB słuchawek producent nie publikuje.

mod art;
mod catalog;
mod diagnostics;
mod mice;
mod protocols;

use std::sync::Arc;

use catalog::{Kind, Older};
use mice::{Link, Mouse};
use ngine_core::{
    adapters::{HardwareSnapshot, UsbDescription, UsbInstance},
    badge::Badge,
    device::{Connection, Error},
    hid::Collection,
    layout::Element,
    lights::{Output, Shape},
    protocols::{
        compx::CompxMouse,
        qmk::{self, Firmware, QmkKeyboard},
        sonix::{Model, SonixKeyboard},
    },
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, DirectLights, Integration, RgbSupport,
    catalogue::Listed,
    device_panel::{self, Device, Lights},
    icons::Icon,
};
use protocols::{
    HidPort,
    bfg::Bfg,
    dp_one::DpOne,
    gamma::{self, Gamma},
    gsky::Gsky,
    kd3b::Kd3b,
    kd98::{self, Kd98},
    me4::Me4,
    retention::{self, Stage, Summary},
    terra::Terra,
    terra_vial::TerraVial,
    witmod::{self, Witmod},
};

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "dark",
    name: "DarkNGine",
    vendor: "Dark Project",
    icon: Icon::Keyboard,
    accent: Badge::Dark.accent(),
    description: || t!("dark.summary"),
    devices: &[DeviceKind::Keyboard, DeviceKind::Mouse],
    detect: |scan| {
        protocols::disconnected(scan.usb_descriptions());
        let devices = recognise(scan.usb_descriptions());
        for device in &devices {
            if let Found::Keyboard(Keyboard::Older(model), desc) = device
                && model.kind == Kind::Gamma
            {
                retention::look::<gamma::live::Board>(gamma_place(&desc.usb), &desc.usb.id);
            }
        }
        ngine_core::analog::register(
            INTEGRATION.id,
            devices.iter().filter_map(|device| {
                let Found::Keyboard(Keyboard::Older(model), desc) = device else {
                    return None;
                };
                (model.kind == Kind::Gamma).then(|| {
                    let usb = &desc.usb;
                    (
                        usb.id.clone(),
                        gamma::axes::source(gamma_place(usb), usb.id.clone()),
                    )
                })
            }),
        );
        devices
            .iter()
            .map(|found| DetectedDevice {
                kind: found.kind(),
                name: found.name(),
                instance: Some(found.instance()),
                shared_rgb: found.lights().is_some(),
            })
            .collect()
    },
    controls: Some(|_| connected()),
    mount: |tab, _, cx| {
        let editor = ngine_ui::extras::rgb_check(diagnostics::CHECK, cx);
        device_panel::mount_with(&INTEGRATION, connected, tab, vec![editor], cx)
    },
    startup: None,
    rgb: Some(RgbSupport::Direct(open_lights)),
    input_profiles: cfg!(windows),
    game_events: false,
    sound: None,
    settings: None,
    batteries: Some(|_| Box::new(|| ngine_ui::ask_batteries(devices(true)))),
    artwork: art::ALL,
    background: None,
    isolated: || false,
};

pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    use ngine_ui::catalogue::{Qualifier, UsbModel};

    let keyboards = catalog::SONIX.iter().flat_map(UsbModel::sonix);
    let older = catalog::OLDER.iter().map(|m| {
        let usb = UsbModel::new(m.vid, m.pid);
        match m.usb_name {
            Some(name) => usb.matching(Qualifier::Product(name)),
            None => usb,
        }
    });
    let mice = mice::MICE.iter().flat_map(|m| {
        let usb = UsbModel::new(m.vid, m.pid);
        if matches!((m.vid, m.pid), (0x25a7, 0xfa7b | 0xfa7c)) {
            vec![
                usb.matching(Qualifier::ProductContains("dark project")),
                usb.matching(Qualifier::ProductContains("ME4")),
            ]
        } else {
            vec![usb]
        }
    });
    let vial = UsbModel::new(TERRA_WITH_VIAL.0, TERRA_WITH_VIAL.1)
        .matching(Qualifier::SerialContains(qmk::SERIAL_MARK));
    keyboards.chain(older).chain(mice).chain([vial])
}

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    let keyboards = (catalog::SONIX.iter().map(Keyboard::Sonix))
        .chain(catalog::OLDER.iter().map(Keyboard::Older))
        .chain([Keyboard::Vial])
        .map(|keyboard| {
            let (vid, pid) = match &keyboard {
                Keyboard::Older(m) => (m.vid, m.pid),
                Keyboard::Sonix(m) => (m.vid, m.pid),
                Keyboard::Vial => TERRA_WITH_VIAL,
            };
            Listed::unchecked(DeviceKind::Keyboard, keyboard.name(), true).usb(vid, pid)
        });
    // Odbiornik może należeć do kilku modeli, a kabel tylko do jednego.
    let cables = mice::MICE.iter().filter(|mouse| mouse.link == Link::Cable);
    let mice = cables.map(|mouse| {
        let name = format!("Dark Project {}", mouse.name);
        Listed::unchecked(DeviceKind::Mouse, name, true).usb(mouse.vid, mouse.pid)
    });
    keyboards.chain(mice).collect()
}

const TERRA_WITH_VIAL: (u16, u16) = (0x342d, 0xe40b);

enum Keyboard {
    Sonix(&'static Model),
    Older(&'static Older),
    /// Terra Nova i Terra Nostra po zmianie oprogramowania na Vial.
    Vial,
}

impl Keyboard {
    fn recognise(device: &UsbDescription) -> Option<Self> {
        let usb = &device.usb;
        if let Some(model) = Model::find(catalog::SONIX, usb.vid, usb.pid, &device.product) {
            return Some(Self::Sonix(model));
        }
        if let Some(model) = Older::find(usb.vid, usb.pid, &device.product) {
            return Some(Self::Older(model));
        }
        let has_vial = device.serial.contains(qmk::SERIAL_MARK);
        (has_vial && (usb.vid, usb.pid) == TERRA_WITH_VIAL).then_some(Self::Vial)
    }

    fn name(&self) -> String {
        let model = match self {
            Self::Sonix(model) => model.name,
            Self::Older(model) => model.name,
            Self::Vial => "Terra Nova / Nostra",
        };
        format!("Dark Project {model}")
    }

    fn connect(&self, device: &UsbDescription) -> Option<Arc<dyn Connection>> {
        let UsbInstance { vid, pid, id } = device.usb.clone();
        Some(match self {
            Self::Sonix(model) => Arc::new(SonixKeyboard::new(model, id)),
            Self::Vial => Arc::new(TerraVial::new(vid, pid, id)),
            Self::Older(model) => return connect_older(model.kind, device),
        })
    }
}

impl Keyboard {
    /// Diody, którym program wysyła kolory. Pozostałe modele zapisują każdy
    /// kolor w pamięci albo nikt nie sprawdził, czy tego nie robią.
    fn lights(&self) -> Option<Shape> {
        let kind = match self {
            Self::Sonix(model) => {
                return model.takes_live_colours().then(|| model.layout.shape());
            }
            Self::Vial => return Some(Shape::Keys { full: false }),
            Self::Older(model) => model.kind,
        };
        match kind {
            Kind::Kd98 { live: true } => Some(Shape::Keys { full: true }),
            Kind::Kd3b => Some(Shape::Keys { full: false }),
            Kind::Bfg(_) => Some(Shape::line(Element::Keyboard, 1)),
            _ => None,
        }
    }

    fn is_witmod(&self) -> bool {
        matches!(self, Self::Older(model) if model.kind == Kind::Witmod)
    }

    /// Kolory na żywo dopiero po próbie, czy klawiatura ich nie zapamiętuje.
    fn needs_check(&self) -> bool {
        matches!(self, Self::Older(model) if matches!(model.kind, Kind::Witmod | Kind::Gamma))
    }

    /// Stan tej próby. Przed pierwszą rozmową z klawiaturą go nie ma.
    fn check(&self, id: &str) -> Option<Summary> {
        match self {
            Self::Older(model) if model.kind == Kind::Witmod => {
                retention::summary::<witmod::Board>(id)
            }
            Self::Older(model) if model.kind == Kind::Gamma => {
                retention::summary::<gamma::live::Board>(id)
            }
            _ => None,
        }
    }

    fn has_battery(&self) -> bool {
        match self {
            Self::Sonix(model) => model.link == ngine_core::protocols::sonix::Link::Receiver,
            Self::Older(model) => {
                matches!(model.kind, Kind::Gsky { wireless: true } | Kind::Receiver)
            }
            Self::Vial => false,
        }
    }

    fn note(&self) -> &'static str {
        match self {
            Self::Sonix(model) if model.link == ngine_core::protocols::sonix::Link::Receiver => {
                t!("dark.note.sonix_receiver")
            }
            Self::Sonix(model) if model.takes_live_colours() => t!("dark.note.sonix_live"),
            Self::Sonix(_) => t!("dark.note.sonix"),
            Self::Vial => t!("dark.note.vial"),
            Self::Older(model) => match model.kind {
                Kind::Kd98 { live: true } => t!("dark.note.kd98"),
                Kind::Kd3b => t!("dark.note.kd3b"),
                Kind::Bfg(_) => t!("dark.note.via"),
                Kind::Witmod => t!("dark.note.witmod"),
                Kind::Gamma => t!("dark.note.gamma"),
                Kind::Receiver => {
                    t!("dark.note.receiver")
                }
                Kind::Kd98 { live: false }
                | Kind::Gsky { .. }
                | Kind::DpOne { .. }
                | Kind::Terra => t!("dark.note.onboard"),
            },
        }
    }

    fn output(&self, device: &UsbDescription) -> Result<Box<dyn Output>, Error> {
        let usb = &device.usb;
        let qmk = |firmware| QmkKeyboard::new(firmware, usb.vid, usb.pid, usb.id.clone()).live();
        let kind = match self {
            Self::Sonix(model) => return SonixKeyboard::new(model, usb.id.clone()).live(),
            Self::Vial => return qmk(Firmware::Vial),
            Self::Older(model) => model.kind,
        };
        Ok(match kind {
            Kind::Kd98 { live: true } => {
                Box::new(kd98::live::Live(HidPort(kd98_place(usb).open(&usb.id)?)))
            }
            Kind::Kd3b => {
                let place = collection(usb, 2, 0xffc2, 0x04);
                Box::new(Kd3b(HidPort(place.open(&usb.id)?)))
            }
            Kind::Bfg(_) => return qmk(Firmware::Via),
            _ => return Err(Error::Unavailable),
        })
    }
}

fn collection(usb: &UsbInstance, interface: i32, usage_page: u16, usage: u16) -> Collection {
    Collection {
        vid: usb.vid,
        pid: usb.pid,
        interface: Some(interface),
        usage_page,
        usage,
    }
}

fn kd98_place(usb: &UsbInstance) -> Collection {
    collection(usb, 2, 0xff13, 0x01)
}

fn witmod_place(usb: &UsbInstance) -> Collection {
    collection(usb, 2, 0xff1b, 0x91)
}

fn gamma_place(usb: &UsbInstance) -> Collection {
    collection(usb, 2, 0xffa0, 0x01)
}

fn open_lights(instance: &str) -> Option<DirectLights> {
    let scan = HardwareSnapshot::default();
    let mut devices = scan.usb_descriptions().iter();
    let device = devices.find(|device| device.usb.id == instance)?;
    let keyboard = Keyboard::recognise(device)?;
    if keyboard.needs_check() {
        let (shape, output) = if keyboard.is_witmod() {
            retention::open::<witmod::Board>(witmod_place(&device.usb), instance)?
        } else {
            retention::open::<gamma::live::Board>(gamma_place(&device.usb), instance)?
        };
        return Some(DirectLights {
            element: Element::Keyboard,
            shape,
            output,
        });
    }
    Some(DirectLights {
        element: Element::Keyboard,
        shape: keyboard.lights()?,
        output: keyboard.output(device).ok()?,
    })
}

fn connect_older(kind: Kind, device: &UsbDescription) -> Option<Arc<dyn Connection>> {
    let usb = &device.usb;
    let UsbInstance { vid, pid, id } = usb.clone();
    Some(match kind {
        Kind::Receiver => Arc::new(protocols::gsky::receiver::Receiver(id)),
        Kind::Gsky { wireless } => Arc::new(protocols::Keyboard {
            family: Gsky {
                iso: device.product.contains("ISO"),
                wireless,
            },
            collection: collection(usb, 2, 0xff01, 0x01),
            instance: id,
        }),
        Kind::DpOne { iso } => Arc::new(protocols::Keyboard {
            family: DpOne { iso },
            collection: collection(usb, 3, 0xff00, 0x02),
            instance: id,
        }),
        Kind::Kd98 { live } => Arc::new(protocols::Keyboard {
            family: if live { Kd98::by_led() } else { Kd98::SUNSET },
            collection: kd98_place(usb),
            instance: id,
        }),
        Kind::Witmod => Arc::new(protocols::Keyboard {
            family: Witmod(id.clone()),
            collection: witmod_place(usb),
            instance: id,
        }),
        Kind::Gamma => Arc::new(protocols::Keyboard {
            family: Gamma(id.clone()),
            collection: gamma_place(usb),
            instance: id,
        }),
        Kind::Bfg(board) => Arc::new(Bfg::new(board, vid, pid, id)),
        Kind::Terra => Arc::new(protocols::Keyboard {
            family: Terra,
            collection: Collection {
                interface: None,
                ..collection(usb, 0, 0xff68, 0x61)
            },
            instance: id,
        }),
        Kind::Kd3b => return None,
    })
}

/// Jedno urządzenie z listy USB, zanim ktokolwiek z nim porozmawia.
enum Found<'a> {
    Keyboard(Keyboard, &'a UsbDescription),
    Mouse(&'static Mouse, &'a UsbDescription),
}

impl<'a> Found<'a> {
    fn new(device: &'a UsbDescription) -> Option<Self> {
        if let Some(mouse) = Mouse::find(device.usb.vid, device.usb.pid) {
            return Some(Self::Mouse(mouse, device));
        }
        Some(Self::Keyboard(Keyboard::recognise(device)?, device))
    }

    fn kind(&self) -> DeviceKind {
        match self {
            Self::Keyboard(..) => DeviceKind::Keyboard,
            Self::Mouse(..) => DeviceKind::Mouse,
        }
    }

    fn name(&self) -> String {
        match self {
            Self::Keyboard(keyboard, device) if keyboard.is_witmod() => keyboard
                .check(&device.usb.id)
                .map_or_else(|| device.possibly(&keyboard.name()), |check| check.details),
            Self::Keyboard(keyboard, _) => keyboard.name(),
            Self::Mouse(mouse, usb) => usb.possibly(&format!("Dark Project {}", mouse.name)),
        }
    }

    fn instance(&self) -> String {
        let (Self::Keyboard(_, device) | Self::Mouse(_, device)) = self;
        device.usb.id.clone()
    }

    fn lights(&self) -> Option<Shape> {
        match self {
            Self::Keyboard(keyboard, device) if keyboard.needs_check() => keyboard
                .check(&device.usb.id)
                .filter(|check| check.live)
                .map(|check| check.shape),
            Self::Keyboard(keyboard, _) => keyboard.lights(),
            Self::Mouse(..) => None,
        }
    }

    fn note(&self) -> &'static str {
        match self {
            Self::Keyboard(keyboard, device)
                if keyboard
                    .check(&device.usb.id)
                    .is_some_and(|check| check.live && check.stage != Stage::Known) =>
            {
                t!("dark.note.live")
            }
            Self::Keyboard(keyboard, _) => keyboard.note(),
            Self::Mouse(..) => "",
        }
    }

    fn editor(&self) -> Option<Lights> {
        if let Self::Keyboard(keyboard, device) = self
            && keyboard.is_witmod()
        {
            let check = keyboard.check(&device.usb.id)?;
            return Some(Lights {
                still: !check.live,
                ..check.shape.into()
            });
        }
        self.lights().map(Into::into)
    }

    fn connect(&self) -> Option<Arc<dyn Connection>> {
        match self {
            Self::Keyboard(keyboard, device) => keyboard.connect(device),
            Self::Mouse(mouse, device) if mouse.is_me4_wired() => {
                Some(Arc::new(protocols::Keyboard {
                    family: Me4,
                    collection: Collection {
                        interface: None,
                        ..collection(&device.usb, 0, 0xff00, 0)
                    },
                    instance: device.usb.id.clone(),
                }))
            }
            Self::Mouse(mouse, device) => {
                let UsbInstance { vid, pid, id } = device.usb.clone();
                Some(Arc::new(CompxMouse::new(mouse.models, vid, pid, id)))
            }
        }
    }
}

/// Mysz podłączona kablem i jej odbiornik to jedno urządzenie. Zostaje kabel.
fn recognise(devices: &[UsbDescription]) -> Vec<Found<'_>> {
    let mut found: Vec<_> = devices.iter().filter_map(Found::new).collect();
    let cables: Vec<_> = found.iter().filter_map(mouse_on(Link::Cable)).collect();
    for cable in cables {
        let receiver = found.iter().position(|device| {
            mouse_on(Link::Receiver)(device).is_some_and(|other| shares_a_model(cable, other))
        });
        if let Some(index) = receiver {
            found.remove(index);
        }
    }
    found
}

fn mouse_on(link: Link) -> impl Fn(&Found) -> Option<&'static Mouse> {
    move |device| match device {
        Found::Mouse(mouse, _) if mouse.link == link => Some(*mouse),
        _ => None,
    }
}

fn shares_a_model(one: &Mouse, other: &Mouse) -> bool {
    let has = |name| other.models.iter().any(|model| model.name == name);
    one.models.iter().any(|model| has(model.name))
}

fn connected() -> Vec<Device> {
    devices(false)
}

fn devices(batteries: bool) -> Vec<Device> {
    let scan = HardwareSnapshot::default();
    if !batteries {
        diagnostics::remember(scan.usb_descriptions());
    }
    recognise(scan.usb_descriptions())
        .iter()
        .filter(|device| {
            !batteries
                || match device {
                    Found::Keyboard(keyboard, _) => keyboard.has_battery(),
                    Found::Mouse(mouse, _) => !mouse.is_me4_wired(),
                }
        })
        .map(|found| Device {
            lights: found.editor(),
            note: found.note().into(),
            kind: found.kind(),
            name: found.name(),
            instance: found.instance(),
            connection: found.connect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(vid: u16, pid: u16, product: &str, serial: &str) -> UsbDescription {
        UsbDescription {
            usb: UsbInstance {
                vid,
                pid,
                id: "one".into(),
            },
            product: product.into(),
            serial: serial.into(),
        }
    }

    fn name(device: &UsbDescription) -> Option<String> {
        Found::new(device).map(|found| found.name())
    }

    #[test]
    fn the_same_usb_name_can_mean_two_different_boards() {
        const NAME: &str = "DPKB_ONIONITE_87_ANSI_BL_WL";
        let gsky = usb(0x342d, 0xe410, NAME, "");
        let sonix = usb(0x0c45, 0x810a, NAME, "");
        assert!(matches!(
            Keyboard::recognise(&gsky),
            Some(Keyboard::Older(_))
        ));
        assert!(matches!(
            Keyboard::recognise(&sonix),
            Some(Keyboard::Sonix(_))
        ));
    }

    #[test]
    fn only_the_board_without_readable_settings_is_never_connected() {
        let dongle = usb(0x342d, 0xe411, "ONIONITE87_2.4G", "");
        assert!(name(&dongle).is_some());
        let keyboard = Keyboard::recognise(&dongle).unwrap();
        assert!(keyboard.connect(&dongle).is_some());
        assert!(keyboard.has_battery());
        for (vid, pid, product) in [
            (0x0c45, 0x8006, "Terra Nova"),
            (0xfefe, 0x003d, ""),
            (0x342d, 0xe392, ""),
            (0x05ac, 0x0250, "SUNS_ANSI_EN"),
        ] {
            let device = usb(vid, pid, product, "");
            let keyboard = Keyboard::recognise(&device).unwrap();
            assert!(keyboard.connect(&device).is_some(), "{product}");
        }
        let live_only = usb(0x195d, 0x2061, "Turing Gaming Keyboard", "");
        let keyboard = Keyboard::recognise(&live_only).unwrap();
        assert!(keyboard.connect(&live_only).is_none());
        // Panel numeryczny innej klawiatury ma ten sam numer USB.
        assert_eq!(name(&usb(0x0c45, 0x8007, "NumPad", "")), None);
        assert_eq!(name(&usb(0x342d, 0xe40b, "Terra", "")), None);
    }

    #[test]
    fn only_boards_with_a_volatile_mode_take_live_colours() {
        let lights = |vid, pid, name: &str| {
            let device = usb(vid, pid, name, qmk::SERIAL_MARK);
            Keyboard::recognise(&device).unwrap().lights()
        };
        let full = Some(Shape::Keys { full: true });
        let short = Some(Shape::Keys { full: false });
        assert_eq!(lights(0x05ac, 0x024f, "KD98"), full);
        // Ta sama elektronika, ale inna, niesprawdzona numeracja diod.
        assert_eq!(lights(0x05ac, 0x024f, "SUNS_ANSI_EN"), None);
        assert_eq!(lights(0x195d, 0x2061, "Turing Gaming Keyboard"), short);
        assert_eq!(lights(0x342d, 0xe40b, "Terra"), short);
        let whole_board = lights(0x342d, 0xe392, "").unwrap();
        assert!(matches!(whole_board, Shape::Zones(spots) if spots.len() == 1));
        // Te zapisują kolory w pamięci albo nie wiemy, czy tego nie robią.
        assert_eq!(lights(0x342d, 0xe40f, "DPKB_FUJI_87_ANSI"), None);
        assert_eq!(lights(0x1a2c, 0x1514, "USB Keyboard"), None);
        assert_eq!(lights(0x0416, 0xc345, ""), None);
        assert_eq!(lights(0x1ca4, 0x0101, ""), None);
    }

    #[test]
    fn sonix_boards_take_live_colours_over_the_cable_and_the_receiver() {
        let keyboard = |vid, pid, name: &str| {
            let device = usb(vid, pid, name, "");
            Keyboard::recognise(&device).unwrap()
        };
        let cable = keyboard(0x05ac, 0x024f, "ALU104 Onionite V2 Black");
        let Some(Shape::Board { size, spots }) = cable.lights() else {
            panic!("brak diod")
        };
        assert_eq!(size, ngine_core::lights::Board::FULL);
        // 103 klawisze z kodem, Fn i cztery multimedialne.
        assert_eq!(spots.len(), 108);
        assert_eq!(cable.note(), t!("dark.note.sonix_live"));
        let receiver = keyboard(0x0c45, 0xfefe, "ALU104 Onionite WL 2.4G");
        assert_eq!(receiver.lights(), cable.lights());
        assert_eq!(receiver.note(), t!("dark.note.sonix_receiver"));
        assert!(receiver.has_battery());
    }

    #[test]
    fn every_known_layout_is_drawn_even_without_control_of_the_leds() {
        use ngine_core::keys::KEYS;
        let shape = |vid, pid, name: &str| {
            let device = usb(vid, pid, name, "");
            let keyboard = Keyboard::recognise(&device).unwrap();
            keyboard.connect(&device).unwrap().keyboard_shape()
        };
        for (vid, pid, name, count) in [
            (0x05ac, 0x024f, "ALU104 Onionite V2 Black", 104),
            (0x0c45, 0xfefe, "ALU104 Onionite WL 2.4G", 104),
            (0x1ca4, 0x0101, "", 87),
            (0x342d, 0xe40f, "DPKB_FUJI_87_ANSI", 87),
            (0x1a2c, 0x1514, "USB Keyboard", 87),
            (0x0c45, 0x8006, "Terra Nova", 81),
        ] {
            let shape = shape(vid, pid, name).expect(name);
            let keys: Vec<_> = shape.spots().iter().filter_map(|spot| spot.key).collect();
            assert_eq!(keys.len(), count, "{vid:04x}:{pid:04x}");
            assert!(KEYS.iter().any(|key| keys.contains(&key.hid)));
        }
        // Rozkładu Sunset nikt nie potwierdził, więc zostaje lista.
        assert_eq!(shape(0x05ac, 0x024f, "SUNS_ANSI_EN"), None);
    }

    #[test]
    fn boards_that_keep_the_last_colours_say_so() {
        let note = |vid, pid, name: &str| {
            let device = usb(vid, pid, name, qmk::SERIAL_MARK);
            Keyboard::recognise(&device).unwrap().note()
        };
        assert_eq!(note(0x05ac, 0x024f, "KD98"), t!("dark.note.kd98"));
        let kd3b = note(0x195d, 0x2061, "Turing Gaming Keyboard");
        assert_eq!(kd3b, t!("dark.note.kd3b"));
        assert_eq!(
            note(0x05ac, 0x024f, "SUNS_ANSI_EN"),
            t!("dark.note.onboard")
        );
        assert_eq!(note(0x342d, 0xe40b, "Terra"), t!("dark.note.vial"));
        assert_eq!(note(0x342d, 0xe392, ""), t!("dark.note.via"));
        assert_eq!(note(0x342d, 0xe411, ""), t!("dark.note.receiver"));
        assert_eq!(note(0x342d, 0xe410, ""), t!("dark.note.onboard"));
        assert_eq!(
            note(0x0c45, 0xfefa, "ONIONITE87_BL_2.4G"),
            t!("dark.note.sonix_receiver")
        );
        assert_eq!(
            note(0x0c45, 0x810a, "DPKB_ONIONITE_87_ANSI_BL_WL"),
            t!("dark.note.sonix_live")
        );
        assert_eq!(note(0x1ca4, 0x0101, ""), t!("dark.note.gamma"));
    }

    #[test]
    fn a_shared_usb_number_never_promises_a_model() {
        let named = usb(0x3554, 0xf53d, "Gaming Mouse", "");
        assert_eq!(name(&named).unwrap(), "Gaming Mouse (Dark Project Nexus?)");
        let wired = usb(0x2ea8, 0x2203, "", "");
        assert_eq!(name(&wired).unwrap(), "Dark Project ME4 One Wired?");
        assert!(Found::new(&wired).unwrap().connect().is_some());
        assert!(Found::new(&named).unwrap().connect().is_some());
    }

    #[test]
    fn a_charging_mouse_hides_only_its_own_receiver() {
        let count = |numbers: &[(u16, u16)]| {
            let devices: Vec<_> = numbers
                .iter()
                .map(|(vid, pid)| usb(*vid, *pid, "Mouse", ""))
                .collect();
            recognise(&devices).len()
        };
        assert_eq!(count(&[(0x3554, 0xfb05), (0x3554, 0xfb07)]), 1);
        assert_eq!(count(&[(0x25a7, 0xfa7c), (0x25a7, 0xfa7b)]), 1);
        // Nexus nie używa odbiornika Novusa, a dwa odbiorniki to dwie myszy.
        assert_eq!(count(&[(0x3554, 0xf53d), (0x3554, 0xfb08)]), 2);
        assert_eq!(count(&[(0x3554, 0xfb08), (0x3554, 0xfb08)]), 2);
    }
}
