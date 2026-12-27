//! Znane numery USB i sposób rozmowy z każdą myszą. Źródła są w
//! docs/review-aim.md.

use ngine_core::{
    device::{MouseButton, Setting},
    protocols::compx::{self, DpiCode, Layout, SENSOR_TOGGLES, Transport, address},
};

use crate::protocols::{
    endgame::Sensor,
    sonix::{self, Body, LiftOff},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Cable,
    Receiver,
}

#[derive(Clone, Copy)]
pub enum Protocol {
    /// Pamięć Compx. Model podaje sama mysz.
    Compx(&'static [compx::Model], &'static Layout),
    /// Lamzu od 2024 roku: najniższe i najwyższe odpytywanie oraz DPI.
    Lamzu(u32, u32, u32),
    Endgame(Sensor),
    /// Połączenie z myszą Pulsar Sonix i jej najwyższe odpytywanie.
    Sonix(sonix::Link, u32),
    /// Zapis ustawień opisuje jedno źródło albo nikt go nie sprawdził.
    ProBattery,
    Wireless4k,
    /// Przewodowa mysz Glorious i wersja oprogramowania z opisu.
    Glorious(&'static [u8; 4]),
    GloriousBattery,
    RecognisedOnly,
}

#[derive(Clone, Copy)]
pub struct Model {
    pub vid: u16,
    pub pid: u16,
    pub name: &'static str,
    pub link: Link,
    pub protocol: Protocol,
    /// Numeru używają też inne marki, więc rozstrzyga nazwa produktu USB,
    /// a w niej podane słowo zapisane małymi literami.
    pub only_if_named: Option<&'static str>,
}

impl Model {
    pub fn find(vid: u16, pid: u16, product: &str) -> Option<&'static Self> {
        let product = product.to_lowercase();
        MODELS.iter().find(|model| {
            let named = model
                .only_if_named
                .is_none_or(|word| product.contains(word));
            (model.vid, model.pid) == (vid, pid) && named
        })
    }

    /// Za takim odbiornikiem może w każdej chwili stanąć inny model. Nazwa
    /// w katalogu wylicza je po przecinku.
    pub fn is_shared_receiver(&self) -> bool {
        self.link == Link::Receiver && self.name.contains(", ")
    }
}

const LAMZU: u16 = 0x37b0;
/// Ten numer producenta mają też myszy innych marek, dlatego katalog
/// wymienia tylko modele Lamzu.
const LAMZU_SHARED: u16 = 0x373e;
const PULSAR: u16 = 0x3710;
const ENDGAME: u16 = 0x3367;
const COMPX: u16 = 0x3554;
const SINOWEALTH: u16 = 0x258a;
const ARESON: u16 = 0x25a7;

/// Kolejność przycisków potwierdził odczyt fabrycznej pamięci.
const BUTTONS: [(MouseButton, u8); 6] = [
    (MouseButton::Left, 0),
    (MouseButton::Right, 1),
    (MouseButton::Middle, 2),
    (MouseButton::Back, 3),
    (MouseButton::Forward, 4),
    (MouseButton::Dpi, 5),
];

/// Pierwszy Atlantis z czujnikiem 3395.
static LAMZU_FIRST: [compx::Model; 1] = [compx::Model {
    name: "Lamzu Atlantis",
    cid: 0x27,
    mids: &[0x01],
    transport: Transport::Feature,
    highest_dpi: 26_000,
    dpi_stages: 5,
    highest_rate: 1000,
    main_lighting: false,
    buttons: &BUTTONS,
}];

/// Mysz zasypia zawsze po tym samym czasie, choć pamięć przyjmuje inny.
static LAMZU_FIRST_LAYOUT: Layout = Layout {
    longest_debounce: 15,
    hides: |setting| setting == Setting::SleepTime,
    ..Layout::USUAL
};

const fn lamzu_4k(name: &'static str, mids: &'static [u8], highest_rate: u32) -> compx::Model {
    compx::Model {
        name,
        cid: 0x0b,
        mids,
        transport: Transport::Output,
        highest_dpi: 26_000,
        dpi_stages: 8,
        highest_rate,
        main_lighting: false,
        buttons: &BUTTONS,
    }
}

const fn lamzu_family(highest_rate: u32) -> [compx::Model; 6] {
    [
        lamzu_4k("Lamzu Atlantis OG V2", &[1], highest_rate),
        lamzu_4k("Lamzu Atlantis Mini", &[2], highest_rate),
        lamzu_4k("Lamzu Thorn", &[3], highest_rate),
        lamzu_4k("Lamzu Maya", &[4], highest_rate),
        lamzu_4k("Lamzu Paro", &[5], highest_rate),
        lamzu_4k("Lamzu Atlantis Nordic", &[9], highest_rate),
    ]
}

static LAMZU_1K: [compx::Model; 6] = lamzu_family(1000);
static LAMZU_4K: [compx::Model; 6] = lamzu_family(4000);

static LAMZU_LAYOUT: Layout = Layout {
    names_model: true,
    longest_debounce: 15,
    toggles: SENSOR_TOGGLES,
    ..Layout::USUAL
};

const fn pulsar(
    name: &'static str,
    mids: &'static [u8],
    buttons: &'static [(MouseButton, u8)],
) -> compx::Model {
    compx::Model {
        name,
        cid: 0x06,
        mids,
        transport: Transport::Output,
        highest_dpi: 26_000,
        dpi_stages: 4,
        highest_rate: 4000,
        main_lighting: false,
        buttons,
    }
}

/// X2A ma jeszcze parę przycisków po prawej stronie.
const FOUR_SIDE_BUTTONS: [(MouseButton, u8); 8] = [
    (MouseButton::Left, 0),
    (MouseButton::Right, 1),
    (MouseButton::Middle, 2),
    (MouseButton::Back, 3),
    (MouseButton::Forward, 4),
    (MouseButton::Dpi, 5),
    (MouseButton::Extra(7), 6),
    (MouseButton::Extra(8), 7),
];

static PULSAR_NORDIC: [compx::Model; 11] = [
    pulsar("Pulsar Xlite Wireless", &[0x01], &BUTTONS),
    pulsar("Pulsar Xlite Mini Wireless", &[0x02], &BUTTONS),
    pulsar("Pulsar X2 Mini Wireless", &[0x03, 0x05], &BUTTONS),
    pulsar("Pulsar X2 Wireless", &[0x04, 0x06], &BUTTONS),
    pulsar("Pulsar Xlite V3", &[0x07, 0x0e, 0x0f, 0x10, 0x11], &BUTTONS),
    pulsar("Pulsar X2A", &[0x08, 0x09], &FOUR_SIDE_BUTTONS),
    pulsar("Pulsar X2V2", &[0x0a], &BUTTONS),
    pulsar("Pulsar X2V2 Mini", &[0x0b], &BUTTONS),
    pulsar("Pulsar X2H", &[0x0c, 0x0d], &BUTTONS),
    pulsar("Pulsar X2 Custom", &[0x12, 0x13], &FOUR_SIDE_BUTTONS),
    pulsar("Pulsar X2 Custom", &[0x14, 0x15], &BUTTONS),
];

/// Liczbę poziomów i aktywny poziom ta mysz zapamiętuje, ale ich nie stosuje.
fn ignored_by_pulsar(setting: Setting) -> bool {
    matches!(setting, Setting::DpiStageCount | Setting::ActiveDpiStage)
}

static PULSAR_NORDIC_LAYOUT: Layout = Layout {
    names_model: true,
    rate_from_link: true,
    sleep: &[address::OTHER_SLEEP],
    longest_sleep: 180,
    longest_debounce: 15,
    toggles: SENSOR_TOGGLES,
    hides: ignored_by_pulsar,
    ..Layout::USUAL
};

const fn crazylight(name: &'static str, mids: &'static [u8]) -> compx::Model {
    compx::Model {
        name,
        cid: 0x57,
        mids,
        transport: Transport::Output,
        // Wyżej mysz liczy co 100 DPI, a suwak ma jeden krok.
        highest_dpi: 30_000,
        dpi_stages: 4,
        highest_rate: 8000,
        main_lighting: false,
        // Kolejności przycisków w tej serii nikt nie potwierdził.
        buttons: &[],
    }
}

/// Numery z listy nazw programu producenta. Wydania specjalne mają nazwę serii.
#[rustfmt::skip]
static PULSAR_CRAZYLIGHT: [compx::Model; 15] = [
    crazylight("Pulsar X2 CrazyLight Mini", &[
        0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x09, 0x0a, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x2b, 0x2c,
        0x52, 0x55, 0x56, 0x5f, 0x60, 0x82, 0x83, 0x84, 0x92,
    ]),
    crazylight("Pulsar X2 CrazyLight", &[
        0x1b, 0x29, 0x2a, 0x46, 0x4f, 0x50, 0x51, 0x53, 0x54, 0x57, 0x58, 0x59, 0x5a, 0x6d, 0x93,
    ]),
    crazylight("Pulsar TenZ", &[0x07, 0x08, 0x25, 0x28, 0x6b, 0x6e, 0x7a, 0x7b]),
    crazylight("Pulsar Xlite CrazyLight", &[0x11, 0x12, 0x22, 0x47, 0x74, 0x76]),
    crazylight("Pulsar X3 CrazyLight", &[
        0x13, 0x14, 0x15, 0x16, 0x48, 0x49, 0x4a, 0x4b, 0x66, 0x67, 0x68,
    ]),
    crazylight("Pulsar X2H CrazyLight", &[0x17, 0x18, 0x1d, 0x4c, 0x61, 0x62, 0x75, 0x77]),
    crazylight("Pulsar X2N CrazyLight", &[0x19, 0x1a, 0x4d, 0x4e, 0x69, 0x6a]),
    crazylight("Pulsar By You XS-1", &[0x1c, 0x1e, 0x1f, 0x20, 0x21, 0x23]),
    crazylight("Pulsar X2F", &[0x24, 0x43, 0x7e]),
    crazylight("Pulsar Susanto-X", &[0x27, 0x70, 0x78, 0x7c, 0x7d]),
    crazylight("Pulsar ZywOo The Chosen", &[0x44, 0x45, 0x64, 0x85, 0x86, 0x87, 0x88]),
    compx::Model {
        highest_dpi: 42_000,
        dpi_stages: 6,
        ..crazylight("Pulsar Feinmann F01 Noctua", &[NOCTUA])
    },
    crazylight("Pulsar Pro Series", &[0x26, 0x5c, 0x5d, 0x5e, 0x63]),
    crazylight("Pulsar X VSPO!", &[
        0x0b, 0x2d, 0x2e, 0x2f, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a,
        0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42,
    ]),
    crazylight("Pulsar eS FS-1", &[0x5b, 0x7f, 0x80, 0x81]),
];

const NOCTUA: u8 = 0x65;

/// Wysokości co 0,1 mm, od numeru 1.
const FINE_LIFT_OFFS: &[(u32, &str)] = &[
    (1, "0.7 mm"),
    (2, "0.8 mm"),
    (3, "0.9 mm"),
    (4, "1 mm"),
    (5, "1.1 mm"),
    (6, "1.2 mm"),
    (7, "1.3 mm"),
    (8, "1.4 mm"),
    (9, "1.5 mm"),
    (10, "1.6 mm"),
    (11, "1.7 mm"),
];

/// Noctua nie ma diod, choć pamięć przyjmuje ich kolory.
static NOCTUA_LAYOUT: Layout = Layout {
    dpi: DpiCode::One,
    lift_offs: FINE_LIFT_OFFS,
    hides: |setting| ignored_by_pulsar(setting) || matches!(setting, Setting::DpiStageColour(_)),
    other: |_| None,
    ..CRAZYLIGHT_LAYOUT
};

static PULSAR_CRAZYLIGHT_LAYOUT: Layout = Layout {
    other: |model| model.mids.contains(&NOCTUA).then_some(&NOCTUA_LAYOUT),
    ..CRAZYLIGHT_LAYOUT
};

const CRAZYLIGHT_LAYOUT: Layout = Layout {
    names_model: true,
    rate_from_link: true,
    dpi: DpiCode::Ten,
    lift_offs: &[(3, "0.7 mm"), (1, "1 mm"), (2, "2 mm")],
    sleep: &[address::SLEEP, address::OTHER_SLEEP],
    longest_sleep: 180,
    longest_debounce: 15,
    toggles: SENSOR_TOGGLES,
    hides: ignored_by_pulsar,
    ..Layout::USUAL
};

const fn vxe(name: &'static str, mids: &'static [u8]) -> compx::Model {
    compx::Model {
        name,
        cid: 0x02,
        mids,
        transport: Transport::Output,
        highest_dpi: 26_000,
        dpi_stages: 6,
        highest_rate: 1000,
        main_lighting: false,
        buttons: &BUTTONS,
    }
}

/// R1 Pro z nowszym czujnikiem.
const VXE_3950: u8 = 125;

/// Tylko modele, które ktoś sprawdził na prawdziwej myszy.
static VXE: [compx::Model; 4] = [
    vxe("VXE R1 Pro", &[7, 8]),
    vxe("VXE R1", &[11, 12]),
    vxe("VXE R1 Pro Max", &[27, 28, 34]),
    compx::Model {
        highest_dpi: 30_000,
        ..vxe("VXE R1 Pro", &[VXE_3950])
    },
];

const VXE_BASE: Layout = Layout {
    names_model: true,
    rate_from_link: true,
    sleep: &[address::SLEEP, address::OTHER_SLEEP],
    longest_sleep: 180,
    longest_debounce: 20,
    toggles: SENSOR_TOGGLES,
    ..Layout::USUAL
};

static VXE_LAYOUT: Layout = Layout {
    other: |model| model.mids.contains(&VXE_3950).then_some(&VXE_3950_LAYOUT),
    ..VXE_BASE
};

static VXE_3950_LAYOUT: Layout = Layout {
    dpi: DpiCode::Ten,
    lift_offs: FINE_LIFT_OFFS,
    ..VXE_BASE
};

const fn zaopin(name: &'static str, mids: &'static [u8], highest_dpi: u32) -> compx::Model {
    compx::Model {
        name,
        cid: 0x07,
        mids,
        transport: Transport::Output,
        highest_dpi,
        dpi_stages: 8,
        highest_rate: 1000,
        main_lighting: false,
        buttons: &BUTTONS,
    }
}

const Z1_PRO_MAX: u8 = 4;

static ZAOPIN: [compx::Model; 2] = [
    zaopin("Zaopin Z1 Pro Max", &[Z1_PRO_MAX], 30_000),
    zaopin("Zaopin Z2", &[2, 11], 26_000),
];

/// Czas uśpienia leży tu pod innym adresem i w innej jednostce, a pod
/// zwykłym adresem jest wygaszanie diod.
const ZAOPIN_BASE: Layout = Layout {
    names_model: true,
    rate_from_link: true,
    longest_debounce: 20,
    toggles: SENSOR_TOGGLES,
    hides: |setting| setting == Setting::SleepTime,
    ..Layout::USUAL
};

static ZAOPIN_LAYOUT: Layout = Layout {
    other: |model| {
        model
            .mids
            .contains(&Z1_PRO_MAX)
            .then_some(&Z1_PRO_MAX_LAYOUT)
    },
    ..ZAOPIN_BASE
};

static Z1_PRO_MAX_LAYOUT: Layout = Layout {
    lift_offs: &[(3, "0.7 mm"), (1, "1 mm"), (2, "2 mm")],
    ..ZAOPIN_BASE
};

const fn sonix_wired(
    pid: u16,
    name: &'static str,
    dpi_step: u32,
    buttons: &'static [(MouseButton, u8)],
) -> Body {
    Body {
        pid,
        name,
        dpi: (100, 26_000),
        dpi_step,
        longest_debounce: 20,
        lift_off: LiftOff::Index,
        buttons,
        wireless: false,
    }
}

const fn sonix_v3(
    pid: u16,
    name: &'static str,
    lift_off: LiftOff,
    buttons: &'static [(MouseButton, u8)],
) -> Body {
    Body {
        pid,
        name,
        dpi: (100, 32_000),
        dpi_step: 10,
        longest_debounce: 20,
        lift_off,
        buttons,
        wireless: true,
    }
}

/// Numery przycisków odczytane z prawdziwego X2A.
const X2A_BUTTONS: [(MouseButton, u8); 8] = [
    (MouseButton::Left, 0x01),
    (MouseButton::Right, 0x02),
    (MouseButton::Middle, 0x03),
    (MouseButton::Back, 0x04),
    (MouseButton::Forward, 0x05),
    (MouseButton::Extra(6), 0x06),
    (MouseButton::Extra(7), 0x07),
    (MouseButton::Dpi, 0x0b),
];

const X3_BUTTONS: [(MouseButton, u8); 6] = [
    (MouseButton::Left, 0x01),
    (MouseButton::Right, 0x02),
    (MouseButton::Middle, 0x03),
    (MouseButton::Back, 0x04),
    (MouseButton::Forward, 0x05),
    (MouseButton::Dpi, 0x0b),
];

const V3_LIFT_OFF: LiftOff = LiftOff::Tenths(&[(7, "0.7 mm"), (10, "1 mm"), (20, "2 mm")]);

static SONIX_WIRED: [Body; 4] = [
    sonix_wired(0x1401, "Pulsar Xlite Wired", 50, &[]),
    sonix_wired(0x1402, "Pulsar X2 Wired", 100, &[]),
    sonix_wired(0x1403, "Pulsar X2H Wired", 100, &[]),
    sonix_wired(0x1404, "Pulsar X2A Wired", 100, &X2A_BUTTONS),
];

static SONIX_V3: [Body; 6] = [
    sonix_v3(0x3401, "Pulsar Xlite V4", V3_LIFT_OFF, &[]),
    sonix_v3(0x3402, "Pulsar X2 V3", LiftOff::Unknown, &[]),
    sonix_v3(0x3404, "Pulsar X2A V3", LiftOff::Unknown, &[]),
    sonix_v3(0x3406, "Pulsar X2 V3 eS", LiftOff::Unknown, &[]),
    sonix_v3(0x3409, "Pulsar X3", V3_LIFT_OFF, &X3_BUTTONS),
    sonix_v3(0x3410, "Pulsar X3 LHD", V3_LIFT_OFF, &X3_BUTTONS),
];

static FEINMANN: Body = Body {
    pid: 0x5404,
    name: "Pulsar Feinmann F01",
    dpi: (50, 32_000),
    dpi_step: 10,
    longest_debounce: 15,
    lift_off: LiftOff::Tenths(&[
        (7, "0.7 mm"),
        (8, "0.8 mm"),
        (9, "0.9 mm"),
        (10, "1 mm"),
        (11, "1.1 mm"),
        (12, "1.2 mm"),
        (13, "1.3 mm"),
        (14, "1.4 mm"),
        (15, "1.5 mm"),
        (16, "1.6 mm"),
        (17, "1.7 mm"),
        (18, "1.8 mm"),
        (19, "1.9 mm"),
        (20, "2 mm"),
    ]),
    buttons: &[],
    wireless: true,
};

/// OP1we i XM2we mają własne numery USB, a CID i MID nikt nie opisał.
static ENDGAME_WE: [compx::Model; 1] = [compx::Model {
    name: "Endgame Gear WE",
    cid: 0,
    mids: &[],
    transport: Transport::Feature,
    highest_dpi: 12_800,
    dpi_stages: 8,
    highest_rate: 1000,
    main_lighting: false,
    buttons: &[],
}];

static ENDGAME_WE_LAYOUT: Layout = Layout {
    greeting: false,
    chunk: 8,
    // Źródło opisuje te pola, ale samo ich nie zapisuje.
    hides: |setting| {
        matches!(
            setting,
            Setting::Debounce
                | Setting::SleepTime
                | Setting::AngleSnapping
                | Setting::DpiStageColour(_)
        )
    },
    ..Layout::USUAL
};

const fn mouse(
    (vid, pid): (u16, u16),
    name: &'static str,
    link: Link,
    protocol: Protocol,
) -> Model {
    Model {
        vid,
        pid,
        name,
        link,
        protocol,
        only_if_named: None,
    }
}

const fn lamzu(pid: u16, name: &'static str, link: Link, protocol: Protocol) -> Model {
    mouse((LAMZU, pid), name, link, protocol)
}

const fn pulsar_usb(pid: u16, name: &'static str, link: Link, protocol: Protocol) -> Model {
    mouse((PULSAR, pid), name, link, protocol)
}

const fn sonix(body: &'static Body) -> Model {
    let protocol = Protocol::Sonix(sonix::Link::Cable(body), 1000);
    pulsar_usb(body.pid, body.name, Link::Cable, protocol)
}

const fn sonix_receiver(pid: u16, name: &'static str, highest_rate: u32) -> Model {
    let link = sonix::Link::SharedReceiver(&SONIX_V3);
    pulsar_usb(
        pid,
        name,
        Link::Receiver,
        Protocol::Sonix(link, highest_rate),
    )
}

const fn vxe_usb(pid: u16, link: Link) -> Model {
    let protocol = Protocol::Compx(&VXE, &VXE_LAYOUT);
    mouse((COMPX, pid), "VXE R1, R1 Pro, R1 Pro Max", link, protocol)
}

const fn zaopin_usb(pid: u16, link: Link) -> Model {
    let protocol = Protocol::Compx(&ZAOPIN, &ZAOPIN_LAYOUT);
    mouse((COMPX, pid), "Zaopin Z1 Pro Max, Z2", link, protocol)
}

const fn glorious(pid: u16, name: &'static str, link: Link, protocol: Protocol) -> Model {
    mouse((SINOWEALTH, pid), name, link, protocol)
}

const fn endgame(pid: u16, name: &'static str, link: Link, protocol: Protocol) -> Model {
    mouse((ENDGAME, pid), name, link, protocol)
}

const fn lamzu_atlantis(pid: u16, link: Link) -> Model {
    Model {
        only_if_named: Some("lamzu"),
        ..mouse(
            (ARESON, pid),
            "Lamzu Atlantis",
            link,
            Protocol::Compx(&LAMZU_FIRST, &LAMZU_FIRST_LAYOUT),
        )
    }
}

// Areson X2. Tylko przyciski potwierdzone w obu trybach. Ten wariant
// nie raportuje czasu uśpienia. Wspólne VID:PID wymaga też nazwy i CID:MID.
static X2_ARESON: &[compx::Model] = &[compx::Model {
    transport: Transport::Areson,
    highest_rate: 1000,
    ..pulsar(
        "Pulsar X2 Wireless",
        &[0x04],
        &[
            (MouseButton::Left, 0),
            (MouseButton::Right, 1),
            (MouseButton::Middle, 2),
            (MouseButton::Back, 3),
            (MouseButton::Forward, 4),
        ],
    )
}];

static X2_ARESON_LAYOUT: Layout = Layout {
    toggles: SENSOR_TOGGLES,
    longest_debounce: 15,
    hides: |s| ignored_by_pulsar(s) || s == Setting::SleepTime,
    ..Layout::USUAL
};

const fn first_pulsar_x2(pid: u16, link: Link) -> Model {
    Model {
        only_if_named: Some("pulsar"),
        ..mouse(
            (ARESON, pid),
            "Pulsar X2 Wireless",
            link,
            Protocol::Compx(X2_ARESON, &X2_ARESON_LAYOUT),
        )
    }
}

/// Kabel i odbiornik 1K, a potem dwa rodzaje odbiornika 8K i modele, które
/// 8000 Hz mają też na kablu.
const SLOW: Protocol = Protocol::Lamzu(125, 1000, 30_000);
const FAST: Protocol = Protocol::Lamzu(500, 8000, 30_000);
const FAST_50K: Protocol = Protocol::Lamzu(500, 8000, 50_000);

const NORDIC: Protocol = Protocol::Compx(&PULSAR_NORDIC, &PULSAR_NORDIC_LAYOUT);
const CRAZYLIGHT: Protocol = Protocol::Compx(&PULSAR_CRAZYLIGHT, &PULSAR_CRAZYLIGHT_LAYOUT);
const WE: Protocol = Protocol::Compx(&ENDGAME_WE, &ENDGAME_WE_LAYOUT);

use Link::{Cable, Receiver};
use Protocol::{Endgame, Glorious, GloriousBattery, ProBattery, RecognisedOnly, Wireless4k};

#[rustfmt::skip]
pub static MODELS: &[Model] = &[
    lamzu_atlantis(0xfa7b, Cable),
    lamzu_atlantis(0xfa7c, Receiver),
    mouse((COMPX, 0xf50f), "Lamzu Atlantis, Maya, Thorn, Paro", Cable, Protocol::Compx(&LAMZU_1K, &LAMZU_LAYOUT)),
    mouse((COMPX, 0xf50d), "Lamzu Atlantis, Maya, Thorn, Paro", Receiver, Protocol::Compx(&LAMZU_1K, &LAMZU_LAYOUT)),
    mouse((COMPX, 0xf510), "Lamzu Atlantis, Maya, Thorn, Paro", Receiver, Protocol::Compx(&LAMZU_4K, &LAMZU_LAYOUT)),
    mouse((LAMZU_SHARED, 0x001c), "Lamzu Maya X", Cable, SLOW),
    mouse((LAMZU_SHARED, 0x001d), "Lamzu Maya X", Receiver, SLOW),
    mouse((LAMZU_SHARED, 0x001e), "Lamzu Maya X", Receiver, FAST),
    mouse((LAMZU_SHARED, 0x0016), "Lamzu Maya X V2", Receiver, FAST),
    lamzu(0x0001, "Lamzu Aurora 8K", Receiver, FAST),
    lamzu(0x0003, "Lamzu Aurora 1K", Receiver, SLOW),
    lamzu(0x0005, "Lamzu Tachi", Cable, SLOW),
    lamzu(0x000b, "Lamzu Tachi", Receiver, SLOW),
    lamzu(0x000c, "Lamzu Tachi", Receiver, FAST),
    lamzu(0x0007, "Lamzu Paro Aurora", Cable, SLOW),
    lamzu(0x000d, "Lamzu Paro Aurora", Receiver, SLOW),
    lamzu(0x000e, "Lamzu Paro Aurora", Receiver, FAST),
    lamzu(0x0009, "Lamzu Inca 8K", Cable, SLOW),
    lamzu(0x000f, "Lamzu Inca 8K", Receiver, SLOW),
    lamzu(0x0010, "Lamzu Inca 8K", Receiver, FAST),
    lamzu(0x0011, "Lamzu Maya", Cable, SLOW),
    lamzu(0x0013, "Lamzu Maya", Receiver, SLOW),
    lamzu(0x0015, "Lamzu Maya", Receiver, FAST),
    lamzu(0x0017, "Lamzu Thorn", Cable, SLOW),
    lamzu(0x0019, "Lamzu Thorn", Receiver, SLOW),
    lamzu(0x001b, "Lamzu Thorn", Receiver, FAST),
    lamzu(0x001c, "Lamzu Tachi Lite", Cable, SLOW),
    lamzu(0x001e, "Lamzu Tachi Lite", Receiver, FAST),
    lamzu(0x001f, "Lamzu Maya X V2", Cable, SLOW),
    lamzu(0x0021, "Lamzu Thorn V2", Cable, SLOW),
    lamzu(0x0023, "Lamzu Thorn V2", Receiver, FAST),
    lamzu(0x0025, "Lamzu Atlantis OG Champion", Cable, SLOW),
    lamzu(0x0027, "Lamzu Atlantis OG Champion", Receiver, FAST),
    lamzu(0x0028, "Lamzu Atlantis Mini", Cable, SLOW),
    lamzu(0x002a, "Lamzu Atlantis Mini", Receiver, FAST),
    lamzu(0x002b, "Lamzu Atlantis Mini", Receiver, SLOW),
    lamzu(0x002c, "Lamzu Maya M", Cable, FAST),
    lamzu(0x002e, "Lamzu Maya M, Thorn V2", Receiver, FAST_50K),
    lamzu(0x0030, "Lamzu Thorn V2", Cable, FAST_50K),
    lamzu(0x0032, "Lamzu Thorn V2", Receiver, FAST_50K),
    lamzu(0x0036, "Lamzu Aurora 8K", Receiver, FAST_50K),
    lamzu(0x003a, "Lamzu Maya X", Cable, FAST),
    lamzu(0x003b, "Lamzu Maya X", Receiver, FAST),
    lamzu(0x003c, "Lamzu Maya", Cable, FAST),
    lamzu(0x003e, "Lamzu Atlantis Mini", Cable, FAST),
    lamzu(0x003f, "Lamzu Atlantis Mini", Receiver, FAST),
    lamzu(0x0040, "Lamzu Thorn V2", Cable, FAST_50K),
    lamzu(0x0042, "Lamzu Orcus", Cable, FAST_50K),
    lamzu(0x0044, "Lamzu Maya X", Cable, FAST_50K),
    lamzu(0x0046, "Lamzu Mini", Cable, FAST_50K),
    lamzu(0x0048, "Lamzu Aurora 8K", Receiver, FAST_50K),
    lamzu(0x0050, "Lamzu Maya", Cable, FAST_50K),
    lamzu(0x0052, "Lamzu Maya M", Cable, FAST_50K),
    lamzu(0x0054, "Lamzu Mini", Receiver, FAST_50K),
    lamzu(0x0056, "Lamzu Orcus V2", Cable, FAST_50K),
    lamzu(0x0058, "Lamzu LX11", Cable, FAST_50K),
    lamzu(0x005a, "Lamzu Inca V2", Cable, FAST_50K),
    first_pulsar_x2(0xfa7b, Cable),
    first_pulsar_x2(0xfa7c, Receiver),
    mouse((COMPX, 0xf507), "Pulsar X2, X2V2, X2H, X2A, Xlite", Cable, NORDIC),
    mouse((COMPX, 0xf508), "Pulsar X2, X2V2, X2H, X2A, Xlite", Receiver, NORDIC),
    mouse((COMPX, 0xf509), "Pulsar X2, X2V2, X2H, X2A, Xlite", Receiver, NORDIC),
    pulsar_usb(0x3414, "Pulsar X2 CrazyLight Mini", Cable, CRAZYLIGHT),
    pulsar_usb(0x3415, "Pulsar TenZ", Cable, CRAZYLIGHT),
    pulsar_usb(0x3510, "Pulsar X2N CrazyLight", Cable, CRAZYLIGHT),
    pulsar_usb(0x3524, "Pulsar X2 CrazyLight", Cable, CRAZYLIGHT),
    pulsar_usb(0x3527, "Pulsar X3 LHD CrazyLight", Cable, CRAZYLIGHT),
    pulsar_usb(0x7507, "Pulsar Feinmann F01 Noctua", Cable, CRAZYLIGHT),
    pulsar_usb(0x5406, "Pulsar 8K", Receiver, CRAZYLIGHT),
    pulsar_usb(0x5501, "Pulsar Link 8K", Receiver, CRAZYLIGHT),
    pulsar_usb(0x5502, "Pulsar LED 8K", Receiver, CRAZYLIGHT),
    pulsar_usb(0x5504, "Pulsar Link 2", Receiver, CRAZYLIGHT),
    sonix(&SONIX_WIRED[0]),
    sonix(&SONIX_WIRED[1]),
    sonix(&SONIX_WIRED[2]),
    sonix(&SONIX_WIRED[3]),
    sonix(&SONIX_V3[0]),
    sonix(&SONIX_V3[1]),
    sonix(&SONIX_V3[2]),
    sonix(&SONIX_V3[3]),
    sonix(&SONIX_V3[4]),
    sonix(&SONIX_V3[5]),
    sonix_receiver(0x5402, "Pulsar V3 1K", 1000),
    sonix_receiver(0x5403, "Pulsar V3 8K", 8000),
    pulsar_usb(0x5404, "Pulsar Feinmann F01", Receiver, Protocol::Sonix(sonix::Link::Receiver(&FEINMANN), 8000)),
    pulsar_usb(0x5405, "Pulsar Pro", Receiver, ProBattery),
    pulsar_usb(0x7401, "Pulsar ZywOo The Chosen X", Cable, ProBattery),
    endgame(0x1964, "Endgame Gear OP1 8K", Cable, Endgame(Sensor::First)),
    endgame(0x1966, "Endgame Gear XM2 8K", Cable, Endgame(Sensor::First)),
    endgame(0x1976, "Endgame Gear OP1 8K Purple Frost", Cable, Endgame(Sensor::PurpleFrost)),
    endgame(0x1978, "Endgame Gear OP1 8K v2", Cable, Endgame(Sensor::Second)),
    endgame(0x1980, "Endgame Gear XM2 8K v2", Cable, Endgame(Sensor::Second)),
    endgame(0x1961, "Endgame Gear OP1we", Receiver, WE),
    endgame(0x1962, "Endgame Gear OP1we", Cable, WE),
    endgame(0x1960, "Endgame Gear XM2we", Receiver, WE),
    endgame(0x1970, "Endgame Gear OP1w 4K, XM2w 4K", Receiver, Wireless4k),
    endgame(0x1968, "Endgame Gear XM2w 4K", Cable, Wireless4k),
    endgame(0x1972, "Endgame Gear OP1w 4K", Cable, Wireless4k),
    endgame(0x1982, "Endgame Gear XM2w 4K v2", Cable, Wireless4k),
    endgame(0x1984, "Endgame Gear OP1w 4K v2", Cable, Wireless4k),
    endgame(0x1988, "Endgame Gear EL1", Cable, RecognisedOnly),
    endgame(0x1903, "Endgame Gear XM1r", Cable, RecognisedOnly),
    endgame(0x1905, "Endgame Gear OP1 RGB", Cable, RecognisedOnly),
    endgame(0x1906, "Endgame Gear OP1", Cable, RecognisedOnly),
    vxe_usb(0xf502, Cable),
    vxe_usb(0xf506, Cable),
    vxe_usb(0xf50a, Cable),
    vxe_usb(0xf58c, Cable),
    vxe_usb(0xf58f, Cable),
    vxe_usb(0xf503, Receiver),
    vxe_usb(0xf505, Receiver),
    vxe_usb(0xf50b, Receiver),
    vxe_usb(0xf58a, Receiver),
    vxe_usb(0xf58d, Receiver),
    vxe_usb(0xf58e, Receiver),
    vxe_usb(0xfb12, Receiver),
    zaopin_usb(0xf526, Cable),
    zaopin_usb(0xf524, Receiver),
    zaopin_usb(0xf527, Receiver),
    glorious(0x0036, "Glorious Model O, O-", Cable, Glorious(b"V103")),
    glorious(0x0033, "Glorious Model D", Cable, Glorious(b"V102")),
    mouse((0x3794, 0xa000), "Glorious Model O Eternal", Cable, Glorious(b"1009")),
    glorious(0x2011, "Glorious Model O Wireless", Cable, GloriousBattery),
    glorious(0x2022, "Glorious Model O Wireless", Receiver, GloriousBattery),
    glorious(0x2013, "Glorious Model O- Wireless", Cable, GloriousBattery),
    glorious(0x2024, "Glorious Model O- Wireless", Receiver, GloriousBattery),
    glorious(0x2012, "Glorious Model D Wireless", Cable, GloriousBattery),
    glorious(0x2023, "Glorious Model D Wireless", Receiver, GloriousBattery),
    glorious(0x2014, "Glorious Model D- Wireless", Cable, GloriousBattery),
    glorious(0x2025, "Glorious Model D- Wireless", Receiver, GloriousBattery),
    glorious(0x2015, "Glorious Model O Pro", Cable, GloriousBattery),
    glorious(0x2027, "Glorious Model O Pro", Receiver, GloriousBattery),
    glorious(0x2018, "Glorious Series One Pro", Cable, GloriousBattery),
    glorious(0x2031, "Glorious Series One Pro", Receiver, GloriousBattery),
    glorious(0x2019, "Glorious Model O 2 Pro", Cable, GloriousBattery),
    glorious(0x2033, "Glorious Model O 2 Pro", Receiver, GloriousBattery),
    glorious(0x201a, "Glorious Model D 2 Pro", Cable, GloriousBattery),
    glorious(0x2034, "Glorious Model D 2 Pro", Receiver, GloriousBattery),
    glorious(0x201d, "Glorious Series 2 Pro", Cable, GloriousBattery),
    glorious(0x2039, "Glorious Series 2 Pro", Receiver, GloriousBattery),
    glorious(0x201b, "Glorious Model O 2 Pro 4K/8K", Cable, GloriousBattery),
    glorious(0x2035, "Glorious Model O 2 Pro 4K/8K", Receiver, GloriousBattery),
    glorious(0x201c, "Glorious Model D 2 Pro 4K/8K", Cable, GloriousBattery),
    glorious(0x2036, "Glorious Model D 2 Pro 4K/8K", Receiver, GloriousBattery),
];
