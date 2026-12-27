//! Modele Corsaira. Numery USB, zakresy czułości i kolejność diod potwierdzają
//! źródła protokołów. Warianty bez potwierdzonego zapisu mają tylko odczyt.
//! Źródła i ograniczenia są w docs/review-corsair.md.

use ngine_core::{device::LightZone, lights::Spot};
use ngine_ui::DeviceKind;

use crate::protocols::{
    bragi::{Canvas, lights::Leds as BragiLeds, peripheral::Limits},
    nxp::lights::{Leds as NxpLeds, Zone},
    special::Kind,
};

pub const CORSAIR: u16 = 0x1b1c;

/// Zasób podajemy, gdy klawiatura przyjmuje oba, ale świeci tylko z jednego.
pub type Bragi = (&'static BragiLeds, Option<Canvas>);

#[derive(Clone, Copy)]
pub enum Driver {
    BragiMouse(Limits, Option<Bragi>),
    BragiKeyboard(Option<Bragi>),
    BragiMousepad(Bragi),
    Headset {
        sidetone: bool,
        noise_cancelling: bool,
    },
    /// Odbiornik, za którym jest mysz Bragi.
    Slipstream,
    Katar,
    Special(Kind),
    Void {
        wireless: bool,
    },
    /// Największa czułość, o ile ją znamy.
    NxpMouse(Option<u32>, Option<&'static NxpLeds>),
    NxpKeyboard(Option<&'static NxpLeds>),
    /// Podkładka albo stojak. Mają tylko światła.
    NxpLights(DeviceKind, &'static NxpLeds),
    Node(crate::protocols::node::Model),
    Link,
    Wireless(DeviceKind),
}

pub struct Model {
    pub pid: u16,
    pub name: &'static str,
    pub driver: Driver,
}

impl Model {
    pub fn find(vid: u16, pid: u16) -> Option<&'static Self> {
        MODELS
            .iter()
            .find(|model| vid == CORSAIR && model.pid == pid)
    }

    pub fn kind(&self) -> DeviceKind {
        match self.driver {
            Driver::BragiMouse(..) | Driver::Slipstream | Driver::NxpMouse(..) => DeviceKind::Mouse,
            Driver::Special(Kind::Hs80) => DeviceKind::Headset,
            Driver::Special(Kind::Clipper) => DeviceKind::Keyboard,
            Driver::Katar | Driver::Special(_) => DeviceKind::Mouse,
            Driver::BragiKeyboard(_) | Driver::NxpKeyboard(_) => DeviceKind::Keyboard,
            Driver::BragiMousepad(_) => DeviceKind::Mousepad,
            Driver::Headset { .. } | Driver::Void { .. } => DeviceKind::Headset,
            Driver::Node(_) | Driver::Link => DeviceKind::Strip,
            Driver::NxpLights(kind, _) | Driver::Wireless(kind) => kind,
        }
    }
}

const fn named(x: f32, y: f32, zone: LightZone) -> Spot {
    Spot::new(x, y).named(zone)
}

use LightZone::{Bottom, Extra, Left, Logo, Right, Top, Wheel};

const LOGO: Spot = named(0.5, 0.8, Logo);
const WHEEL: Spot = named(0.5, 0.2, Wheel);

// Światła myszy i klawiatur Bragi: diody w kolejności urządzenia.
static HARPOON: BragiLeds = BragiLeds::Zones(&[named(0.5, 0.4, Extra(1)), LOGO]);
static SABRE: BragiLeds = BragiLeds::Zones(&[
    LOGO,
    WHEEL,
    named(0.5, 0.36, Extra(1)),
    named(0.5, 0.42, Extra(2)),
    named(0.5, 0.48, Extra(3)),
]);
static IRONCLAW: BragiLeds = BragiLeds::Zones(&[
    LOGO,
    WHEEL,
    named(0.5, 0., Top),
    named(0.1, 0.3, Extra(1)),
    named(0.1, 0.36, Extra(2)),
    named(0.1, 0.42, Extra(3)),
]);
static DARK_CORE: BragiLeds = BragiLeds::Zones(&[
    WHEEL,
    named(0., 0.45, Extra(1)),
    named(0., 0.52, Extra(2)),
    named(0., 0.59, Extra(3)),
    named(0., 0.66, Extra(4)),
    named(0., 0.73, Extra(5)),
    LOGO,
    named(1., 0.55, Right),
    named(0.1, 0.25, Extra(6)),
    named(0.1, 0.3, Extra(7)),
    named(0.1, 0.35, Extra(8)),
    named(0.1, 0.4, Extra(9)),
]);
static MM700: BragiLeds = BragiLeds::Zones(&[
    named(0., 0.5, Left),
    named(1., 0.5, Right),
    named(0.95, 0.05, Logo),
]);
/// K60 PRO nie ma diod o wyższych numerach.
static K60_PRO: BragiLeds = BragiLeds::Keys {
    count: 123,
    full: true,
};
/// K70 PRO i MAX. Przy 193 diodach K70 MAX przestaje działać do odłączenia.
static K70_PRO: BragiLeds = BragiLeds::Keys {
    count: 142,
    full: true,
};
static K70_CORE: BragiLeds = BragiLeds::Keys {
    count: 123,
    full: true,
};
/// Dłuższa klatka zawiesza K70 PRO TKL. Bez światła zostaje tylko przycisk
/// trybu gry, a jego dioda ma numer 130.
static K70_PRO_TKL: BragiLeds = BragiLeds::Keys {
    count: 125,
    full: false,
};

// Światła NXP: numery stref i miejsca.
const FRONT: Zone = (&[1], named(0.5, 0., Top));
const BACK: Zone = (&[2], LOGO);
const SCROLL: Zone = (&[4], WHEEL);
static M65_PRO: NxpLeds = NxpLeds::Mouse(&[FRONT, BACK]);
/// M65 Elite i Ironclaw.
static WHEEL_AND_LOGO: NxpLeds = NxpLeds::Mouse(&[SCROLL, BACK]);
static HARPOON_PRO: NxpLeds = NxpLeds::Mouse(&[(&[2, 3], LOGO)]);
static GLAIVE: NxpLeds = NxpLeds::Mouse(&[FRONT, BACK, (&[6], named(0., 0.5, Left))]);
static NIGHTSWORD: NxpLeds = NxpLeds::Mouse(&[FRONT, SCROLL, BACK, (&[6], named(0.5, 1., Bottom))]);
static FULL: NxpLeds = NxpLeds::Keyboard { full: true };
static SHORT: NxpLeds = NxpLeds::Keyboard { full: false };
/// Taśma biegnie od prawego górnego rogu, wzdłuż dolnej krawędzi, do lewego.
static MM800: NxpLeds = NxpLeds::Mousepad(&[
    Spot::new(1., 0.),
    Spot::new(1., 0.25),
    Spot::new(1., 0.5),
    Spot::new(1., 0.75),
    Spot::new(1., 1.),
    Spot::new(0.83, 1.),
    Spot::new(0.67, 1.),
    Spot::new(0.5, 1.),
    Spot::new(0.33, 1.),
    Spot::new(0.17, 1.),
    Spot::new(0., 1.),
    Spot::new(0., 0.75),
    Spot::new(0., 0.5),
    Spot::new(0., 0.25),
    Spot::new(0., 0.),
]);
/// Osiem diod wokół podstawy, a piąta w kolejności świeci pod logo.
static ST100: NxpLeds = NxpLeds::Stand(&[
    Spot::new(0.5, 0.),
    Spot::new(1., 0.),
    Spot::new(1., 0.5),
    Spot::new(1., 1.),
    named(0.5, 0.5, Logo),
    Spot::new(0.5, 1.),
    Spot::new(0., 1.),
    Spot::new(0., 0.5),
    Spot::new(0., 0.),
]);

const fn model(pid: u16, name: &'static str, driver: Driver) -> Model {
    Model { pid, name, driver }
}

const fn mouse(highest: u32, leds: Option<&'static BragiLeds>) -> Driver {
    let leds = match leds {
        Some(leds) => Some((leds, None)),
        None => None,
    };
    let limits = Limits {
        lowest_dpi: 100,
        highest_dpi: highest,
        highest_rate: Some(1000),
    };
    Driver::BragiMouse(limits, leds)
}

/// Mysz na kablu, której 8000 Hz podaje i źródło, i producent.
const fn fast_mouse(highest: u32, leds: Option<&'static BragiLeds>) -> Driver {
    with_rate(mouse(highest, leds), Some(8000))
}

const fn with_rate(driver: Driver, highest_rate: Option<u32>) -> Driver {
    match driver {
        Driver::BragiMouse(limits, leds) => Driver::BragiMouse(
            Limits {
                highest_rate,
                ..limits
            },
            leds,
        ),
        other => other,
    }
}

const fn mouse_from_200(highest: u32, leds: Option<&'static BragiLeds>) -> Driver {
    match mouse(highest, leds) {
        Driver::BragiMouse(limits, leds) => Driver::BragiMouse(
            Limits {
                lowest_dpi: 200,
                ..limits
            },
            leds,
        ),
        other => other,
    }
}

const BOARD: Driver = Driver::BragiKeyboard(None);
const BOARD_K60: Driver = Driver::BragiKeyboard(Some((&K60_PRO, None)));
const fn board_k70(leds: &'static BragiLeds) -> Driver {
    Driver::BragiKeyboard(Some((leds, Some(Canvas::Triplets))))
}

const BOARD_K70: Driver = board_k70(&K70_PRO);
const BOARD_K70_CORE: Driver = board_k70(&K70_CORE);
const PAD_MM700: Driver = Driver::BragiMousepad((&MM700, None));
const OLD_BOARD: Driver = Driver::NxpKeyboard(None);
const HEADSET: Driver = Driver::Headset {
    sidetone: false,
    noise_cancelling: false,
};
const VOID_V2: Driver = Driver::Headset {
    sidetone: true,
    noise_cancelling: false,
};
const VIRTUOSO_MAX: Driver = Driver::Headset {
    sidetone: true,
    noise_cancelling: true,
};
const VOID_WIRELESS: Driver = Driver::Void { wireless: true };
const VOID: Driver = Driver::Void { wireless: false };
const RECEIVER: Driver = Driver::Wireless(DeviceKind::Keyboard);
const HEADSET_PROBE: Driver = Driver::Wireless(DeviceKind::Headset);

#[rustfmt::skip]
pub static MODELS: &[Model] = &[
    // Myszy Bragi. Bez świateł zostają modele, w których tryb programu wyłącza
    // boczny panel, snajpera lub drugą parę przycisków, i te, dla których
    // źródła podają różną kolejność diod.
    model(0x1b70, "M55 RGB PRO", mouse_from_200(12_400, None)),
    model(0x2b03, "M55", mouse(16_000, None)),
    model(0x1b93, "KATAR PRO", mouse_from_200(12_400, None)),
    model(0x1bac, "KATAR PRO XT", mouse(18_000, None)),
    model(0x1b9e, "M65 RGB ULTRA", fast_mouse(26_000, None)),
    model(0x1bb5, "M65 RGB ULTRA Wireless", mouse(26_000, None)),
    model(0x1bd6, "M65 RGB ULTRA Wireless", mouse(26_000, None)),
    model(0x1bf0, "M75", fast_mouse(26_000, None)),
    model(0x1bf1, "M75 Wireless", mouse(26_000, None)),
    model(0x2b08, "M75 Wireless", mouse(26_000, None)),
    model(0x1bf2, "M75 AIR", with_rate(mouse(26_000, None), None)),
    model(0x1b79, "SABRE RGB PRO", fast_mouse(18_000, Some(&SABRE))),
    model(0x1b7a, "SABRE PRO CHAMPION SERIES", fast_mouse(18_000, None)),
    model(0x1b98, "SABRE RGB PRO Wireless", mouse(26_000, None)),
    model(0x1b5e, "HARPOON RGB Wireless", mouse_from_200(10_000, Some(&HARPOON))),
    model(0x1b4c, "IRONCLAW RGB Wireless", mouse_from_200(18_000, Some(&IRONCLAW))),
    model(0x2b32, "IRONCLAW SE Wireless", mouse(26_000, Some(&IRONCLAW))),
    // Trzy źródła zgadzają się już, że to kabel. Kolejność diod znamy tylko w SE.
    model(0x1b80, "DARK CORE RGB PRO", mouse(18_000, None)),
    model(0x1b7e, "DARK CORE RGB PRO SE", mouse(18_000, Some(&DARK_CORE))),
    model(0x1bb8, "NIGHTSABRE Wireless", mouse(26_000, None)),
    model(0x1bb2, "DARKSTAR Wireless", mouse(26_000, None)),
    model(0x1be3, "SCIMITAR ELITE RGB", mouse(18_000, None)),
    model(0x1bdb, "SCIMITAR ELITE Wireless", mouse(26_000, None)),
    model(0x2b22, "SCIMITAR ELITE Wireless SE", mouse(33_000, None)),
    model(0x1b4b, "DARK CORE RGB SE", Driver::Special(Kind::DarkCore)),
    model(0x1bba, "KATAR PRO V2 / ELITE Wireless", Driver::Katar),
    model(0x2b2e, "HARPOON V2 Wireless", mouse(26_000, Some(&HARPOON))),
    model(0x1b94, "KATAR PRO Wireless", Driver::Katar),
    model(0x2b1c, "NIGHTSWORD V2 Wireless", Driver::Special(Kind::Nightsword)),
    model(0x2b43, "SABRE V3 PRO Wireless", Driver::Special(Kind::Sabre3)),
    // Osobny protokół. Kable, a potem odbiorniki.
    model(0x2b28, "SABRE V2 PRO Wireless", Driver::Special(Kind::Sabre2)),
    model(0x2b29, "SABRE V2 PRO Wireless MG", Driver::Special(Kind::Sabre2)),
    model(0x2b25, "SABRE V2 PRO Wireless CF", Driver::Special(Kind::Sabre2)),
    model(0x2b2a, "SABRE V2 PRO Wireless Receiver", Driver::Special(Kind::Sabre2Receiver)),
    model(0x2b34, "SABRE V2 PRO Wireless MG Receiver", Driver::Special(Kind::Sabre2Receiver)),
    model(0x2b35, "SABRE V2 PRO Wireless CF Receiver", Driver::Special(Kind::Sabre2Receiver)),

    // Odbiorniki myszy.
    model(0x1bdc, "SLIPSTREAM", Driver::Slipstream),
    model(0x1ba6, "SLIPSTREAM", Driver::Slipstream),
    model(0x2b00, "SLIPSTREAM", Driver::Slipstream),
    model(0x1b65, "SLIPSTREAM", Driver::Slipstream),
    model(0x1b66, "SLIPSTREAM", Driver::Slipstream),
    model(0x1b7f, "SLIPSTREAM", Driver::Slipstream),
    model(0x1b81, "SLIPSTREAM", Driver::Slipstream),
    model(0x2b1b, "SLIPSTREAM V2", Driver::Special(Kind::Receiver)),
    model(0x2b42, "SLIPSTREAM V2 (SABRE V3 PRO)", Driver::Special(Kind::Receiver)),
    model(0x1b62, "K57 RGB Wireless", RECEIVER),
    model(0x2b07, "K65 PLUS Wireless", RECEIVER),

    model(0x1b9b, "MM700 RGB", PAD_MM700),
    model(0x1bc9, "MM700 RGB 3XL", PAD_MM700),

    // Klawiatury Bragi.
    model(0x1ba4, "K55 RGB PRO", BOARD),
    model(0x1ba1, "K55 RGB PRO XT", BOARD),
    model(0x1bfe, "K55 CORE RGB", BOARD),
    model(0x2b05, "K55 CORE RGB", BOARD),
    model(0x2b20, "K55 CORE RGB TKL", BOARD),
    model(0x1b6e, "K57 RGB Wireless", BOARD),
    model(0x1ba0, "K60 RGB PRO", BOARD_K60),
    model(0x1b8d, "K60 RGB PRO SE", BOARD_K60),
    model(0x1bad, "K60 RGB PRO Low Profile", BOARD_K60),
    model(0x1bc7, "K60 PRO TKL RGB", BOARD),
    model(0x1bed, "K60 PRO TKL RGB", BOARD),
    model(0x1baf, "K65 RGB MINI", BOARD),
    model(0x1bc3, "K65 RGB MINI", BOARD),
    model(0x1bcf, "K65 RGB MINI", BOARD),
    model(0x1bd7, "K65 PRO MINI", BOARD),
    model(0x2b10, "K65 PLUS Wireless", BOARD),
    model(0x2b11, "K65 PLUS Wireless", BOARD),
    model(0x2b23, "K65 PLUS Wireless", BOARD),
    model(0x1bfd, "K70 CORE RGB", BOARD_K70_CORE),
    model(0x1bff, "K70 CORE RGB", BOARD_K70_CORE),
    model(0x2b0a, "K70 CORE RGB", BOARD_K70_CORE),
    model(0x2b01, "K70 CORE RGB TKL", BOARD),
    model(0x2b02, "K70 CORE RGB TKL Wireless", BOARD),
    model(0x2b14, "K70 PRO TKL", board_k70(&K70_PRO_TKL)),
    model(0x1b73, "K70 RGB TKL", BOARD),
    model(0x1bb9, "K70 RGB TKL CHAMPION SERIES", BOARD),
    model(0x1bc4, "K70 RGB PRO", BOARD_K70),
    model(0x1bb3, "K70 RGB PRO", BOARD_K70),
    model(0x1bd4, "K70 RGB PRO", BOARD_K70),
    model(0x1bc0, "K70 MAX", BOARD_K70),
    model(0x1bb6, "K70 PRO MINI Wireless", BOARD),
    model(0x1bd3, "K70 PRO MINI Wireless", BOARD),
    model(0x1b89, "K95 RGB PLATINUM XT", BOARD),
    model(0x1b7c, "K100 RGB", BOARD),
    model(0x1b7d, "K100 RGB", BOARD),
    model(0x1bc5, "K100 RGB", BOARD),
    model(0x1bab, "K100 AIR Wireless", BOARD),
    model(0x2b04, "MAKR 75", BOARD),
    model(0x2b0d, "VANGUARD 96", BOARD),
    model(0x2b0e, "VANGUARD PRO 96", BOARD),
    model(0x2b0f, "VANGUARD 96 Wireless", BOARD),
    model(0x2b21, "VANGUARD 99 AIR", BOARD),
    model(0x1bc6, "K70 RGB PRO Optical", BOARD_K70),
    model(0x2b31, "CLIPPER PRO MINI 60", Driver::Special(Kind::Clipper)),

    // Słuchawki Bragi, kablem i przez odbiornik.
    model(0x0a40, "VIRTUOSO RGB Wireless", HEADSET),
    model(0x0a41, "VIRTUOSO RGB Wireless", HEADSET),
    model(0x0a42, "VIRTUOSO RGB Wireless", HEADSET),
    model(0x0a43, "VIRTUOSO RGB Wireless", HEADSET),
    model(0x0a44, "VIRTUOSO RGB Wireless", HEADSET),
    model(0x0a3d, "VIRTUOSO RGB Wireless SE", HEADSET),
    model(0x0a3e, "VIRTUOSO RGB Wireless SE", HEADSET),
    model(0x0a3f, "VIRTUOSO RGB Wireless SE", HEADSET),
    model(0x0a62, "VIRTUOSO RGB Wireless XT", HEADSET),
    model(0x0a64, "VIRTUOSO RGB Wireless XT", HEADSET),
    model(0x0a69, "HS80 RGB Wireless", HEADSET),
    model(0x0a6b, "HS80 RGB Wireless", HEADSET),
    model(0x0a71, "HS80 RGB Wireless", HEADSET),
    model(0x0a73, "HS80 RGB Wireless", HEADSET),
    model(0x0a8f, "HS55 Wireless", HEADSET),
    model(0x0a97, "HS80 MAX Wireless", VOID_V2),
    model(0x2a0c, "HS80 MAX Wireless", VOID_V2),
    model(0x2a0f, "HS80 MAX Wireless", VOID_V2),
    model(0x2a1a, "HS80 MAX Wireless", VOID_V2),
    model(0x2a05, "VOID Wireless V2", VOID_V2),
    model(0x2a08, "VOID Wireless V2", VOID_V2),
    model(0x2a12, "VOID Wireless V2", VOID_V2),
    model(0x2a02, "VIRTUOSO MAX Wireless", VIRTUOSO_MAX),
    model(0x2a03, "VIRTUOSO MAX Wireless", VIRTUOSO_MAX),

    // Void i HS70 mają wspólny, starszy protokół.
    model(0x0a14, "VOID PRO RGB Wireless", VOID_WIRELESS),
    model(0x0a1a, "VOID PRO RGB Wireless", VOID_WIRELESS),
    model(0x0a51, "VOID ELITE RGB Wireless", VOID_WIRELESS),
    model(0x0a55, "VOID ELITE RGB Wireless", VOID_WIRELESS),
    model(0x0a38, "HS70 Wireless", VOID_WIRELESS),
    model(0x0a4f, "HS70 PRO Wireless", VOID_WIRELESS),
    model(0x0a17, "VOID PRO RGB USB", VOID),
    model(0x0a1d, "VOID PRO RGB USB", VOID),
    // Źródło podaje same numery, bez nazw i bez słowa o łączności.
    model(0x0a16, "VOID", VOID),
    model(0x0a2b, "VOID", VOID),
    model(0x0a52, "VOID", VOID),
    model(0x0a56, "VOID", VOID),
    model(0x0a75, "VOID", VOID),
    model(0x1b23, "VOID", VOID),
    model(0x1b27, "VOID", VOID),
    model(0x1b29, "VOID", VOID),
    model(0x1b2a, "VOID", VOID),
    // Znamy tylko opis jego diod.
    model(0x0a88, "HS80 RGB USB", Driver::Special(Kind::Hs80)),
    // Tylko jedno źródło.
    model(0x0a45, "VIRTUOSO RGB Wireless SE", HEADSET_PROBE),
    model(0x0a6a, "HS80 RGB Wireless", HEADSET_PROBE),

    // Myszy NXP.
    model(0x1b5d, "IRONCLAW RGB", Driver::NxpMouse(Some(18_000), Some(&WHEEL_AND_LOGO))),
    model(0x1b34, "GLAIVE RGB", Driver::NxpMouse(Some(16_000), Some(&GLAIVE))),
    model(0x1b74, "GLAIVE RGB PRO", Driver::NxpMouse(Some(18_000), Some(&GLAIVE))),
    model(0x1b3c, "HARPOON RGB", Driver::NxpMouse(None, None)),
    model(0x1b75, "HARPOON RGB PRO", Driver::NxpMouse(Some(12_000), Some(&HARPOON_PRO))),
    model(0x1b12, "M65 RGB", Driver::NxpMouse(None, None)),
    model(0x1b2e, "M65 PRO RGB", Driver::NxpMouse(Some(12_000), Some(&M65_PRO))),
    model(0x1b5a, "M65 RGB ELITE", Driver::NxpMouse(Some(18_000), Some(&WHEEL_AND_LOGO))),
    model(0x1b5c, "NIGHTSWORD RGB", Driver::NxpMouse(Some(18_000), Some(&NIGHTSWORD))),
    // Światła wymagają trybu, w którym dwanaście bocznych klawiszy obsługuje
    // tylko iCUE.
    model(0x1b1e, "SCIMITAR RGB", Driver::NxpMouse(Some(12_000), None)),
    model(0x1b3e, "SCIMITAR PRO RGB", Driver::NxpMouse(Some(16_000), None)),
    model(0x1b8b, "SCIMITAR RGB ELITE", Driver::NxpMouse(Some(18_000), None)),
    model(0x1b14, "SABRE RGB", Driver::NxpMouse(None, None)),
    model(0x1b19, "SABRE RGB", Driver::NxpMouse(None, None)),
    model(0x1b2f, "SABRE RGB", Driver::NxpMouse(None, None)),
    model(0x1b32, "SABRE RGB", Driver::NxpMouse(None, None)),
    model(0x1b22, "KATAR", Driver::NxpMouse(None, None)),

    // Klawiatury NXP. Światła mają tylko te, które przyjmują kolory bez
    // przejmowania klawiszy.
    model(0x1b37, "K65 LUX RGB", Driver::NxpKeyboard(Some(&SHORT))),
    model(0x1b39, "K65 RGB RAPIDFIRE", Driver::NxpKeyboard(Some(&SHORT))),
    model(0x1b33, "K70 LUX RGB", Driver::NxpKeyboard(Some(&FULL))),
    model(0x1b20, "STRAFE RGB", Driver::NxpKeyboard(Some(&FULL))),
    model(0x1b3d, "K55 RGB", Driver::NxpLights(DeviceKind::Keyboard, &NxpLeds::K55)),
    model(0x1b40, "K63", OLD_BOARD),
    model(0x1b45, "K63 Wireless", OLD_BOARD),
    model(0x1b17, "K65 RGB", OLD_BOARD),
    model(0x1b4f, "K68 RGB", OLD_BOARD),
    model(0x1b3f, "K68", OLD_BOARD),
    model(0x1ba5, "K68", OLD_BOARD),
    model(0x1b13, "K70 RGB", OLD_BOARD),
    model(0x1b36, "K70 LUX", OLD_BOARD),
    model(0x1b38, "K70 RGB RAPIDFIRE", OLD_BOARD),
    model(0x1b3a, "K70 RAPIDFIRE", OLD_BOARD),
    model(0x1b49, "K70 RGB MK.2", OLD_BOARD),
    model(0x1b6b, "K70 RGB MK.2 SE", OLD_BOARD),
    model(0x1b55, "K70 RGB MK.2 Low Profile", OLD_BOARD),
    model(0x1b11, "K95 RGB", OLD_BOARD),
    model(0x1b2d, "K95 RGB PLATINUM", OLD_BOARD),
    model(0x1b82, "K95 RGB PLATINUM SE", OLD_BOARD),
    model(0x1b15, "STRAFE", OLD_BOARD),
    model(0x1b44, "STRAFE", OLD_BOARD),
    model(0x1b48, "STRAFE RGB MK.2", OLD_BOARD),
    // Odbiornik nie odłącza się po zmianie, a klawiatury przez niego nie widać.
    model(0x1b50, "K63 Wireless", RECEIVER),

    model(0x1b3b, "MM800 RGB POLARIS", Driver::NxpLights(DeviceKind::Mousepad, &MM800)),
    model(0x0a34, "ST100 RGB", Driver::NxpLights(DeviceKind::Strip, &ST100)),

    model(crate::protocols::link::HUB, "iCUE LINK System Hub", Driver::Link),
    model(crate::protocols::link::LCD, "iCUE LINK LCD", Driver::Link),
    model(crate::protocols::link::XD5_LCD, "iCUE LINK XD5 LCD", Driver::Link),
    // Liczby diod w wentylatorach i taśmach nie da się odczytać.
    model(0x0c1a, "Lighting Node CORE", Driver::Node(crate::protocols::node::Model::Core)),
    model(0x0c0b, "Lighting Node PRO", Driver::Node(crate::protocols::node::Model::Pro)),
    model(0x0c10, "Commander PRO", Driver::Node(crate::protocols::node::Model::Commander)),
    model(0x1d00, "Obsidian 1000D", Driver::Node(crate::protocols::node::Model::Obsidian)),
    model(0x0c1e, "LS100", Driver::Node(crate::protocols::node::Model::Ls100)),
    model(0x1d04, "SPEC OMEGA RGB", Driver::Node(crate::protocols::node::Model::Omega)),
    model(0x0c23, "LT100", Driver::Node(crate::protocols::node::Model::Lt100)),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_usb_number_means_one_model() {
        let numbers: HashSet<_> = MODELS.iter().map(|model| model.pid).collect();
        assert_eq!(numbers.len(), MODELS.len());
        // Pierwsza generacja nie rozmawia przez HID, a chłodzenia mają pompy.
        for skipped in [0x1b02, 0x1b06, 0x1b07, 0x1b08, 0x1b09, 0x0c1c, 0x0c32] {
            assert!(!numbers.contains(&skipped));
        }
    }

    /// Za długa klatka zawiesza te klawiatury do odłączenia od USB.
    #[test]
    fn keyboards_that_hang_never_get_more_leds_than_confirmed() {
        for (pid, limit) in [(0x1bc0, 142), (0x2b14, 125), (0x1bfd, 123)] {
            let model = Model::find(CORSAIR, pid).unwrap();
            let Driver::BragiKeyboard(Some((leds, canvas))) = model.driver else {
                panic!("{}", model.name);
            };
            assert!(matches!(leds, BragiLeds::Keys { count, .. } if *count == limit));
            assert_eq!(canvas, Some(Canvas::Triplets));
        }
    }

    #[test]
    fn a_mouse_with_a_side_panel_or_a_disputed_model_is_never_lit() {
        let lit = |model: &Model| {
            matches!(
                model.driver,
                Driver::BragiMouse(_, Some(_)) | Driver::NxpMouse(_, Some(_))
            )
        };
        let names = MODELS.iter().filter(|model| lit(model)).map(|m| m.name);
        assert!(names.into_iter().all(|name| {
            ["SCIMITAR", "DARKSTAR", "NIGHTSABRE", "ULTRA", "M55", "M75"]
                .iter()
                .all(|risky| !name.contains(risky))
        }));
    }
}
