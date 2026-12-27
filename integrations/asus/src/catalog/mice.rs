//! Myszy. Ustawienia modelu to różnice względem jednej z trzech generacji.

use ngine_ui::DeviceKind;

use super::Model;
use crate::protocols::mouse::{
    Battery, Buttons, Debounce, Dpi, LiftOff, Light, Mouse, ZoneReading,
    light_effects::{
        ALL_AND_OFF, ALL_IN_LEVELS, ALL_IN_PERCENT, GLADIUS_WIRELESS, OLDER_AND_OFF, SIMPLE,
        SINGLE_DIODE, WIRED, WITHOUT_RAINBOW,
    },
};

const LOGO: &[u8] = &[0];
const WHEEL: &[u8] = &[1];
const LOGO_AND_WHEEL: &[u8] = &[0, 1];
const WHOLE: &[u8] = &[0, 1, 2];

const fn dpi(unit: u32, highest: u32) -> Dpi {
    Dpi {
        unit,
        step: if unit < 50 { 50 } else { unit },
        highest,
        split: false,
        colours: false,
    }
}

/// Osobna oś pionowa i kolory poziomów.
const fn full_dpi(unit: u32, highest: u32) -> Dpi {
    Dpi {
        split: true,
        colours: true,
        ..dpi(unit, highest)
    }
}

const fn coloured_dpi(unit: u32, highest: u32) -> Dpi {
    Dpi {
        colours: true,
        ..dpi(unit, highest)
    }
}

const fn each(
    zones: &'static [u8],
    effects: &'static ngine_core::protocols::effects::Effects,
) -> Light {
    Light {
        zones,
        effects,
        reading: ZoneReading::OneByOne,
    }
}

const fn together(
    zones: &'static [u8],
    effects: &'static ngine_core::protocols::effects::Effects,
) -> Light {
    Light {
        reading: ZoneReading::Together,
        ..each(zones, effects)
    }
}

const USUAL_RATES: Option<(u32, u32)> = Some((125, 1000));
/// Przy 8000 Hz trzeba wyłączyć Motion Sync, którego panel nie pokazuje.
const FAST_RATES: Option<(u32, u32)> = Some((125, 4000));

/// Myszy, które ASUS obsługuje na stronie Gear Link.
const CURRENT: Mouse = Mouse {
    stages: 4,
    four_slots: false,
    dpi: Some(full_dpi(50, 42_000)),
    active_stage_from: Some(1),
    adjustable_count: true,
    rates: USUAL_RATES,
    debounce: None,
    angle_snapping: true,
    lift_off: Some(LiftOff::WithSurface),
    light: Some(each(WHEEL, &SINGLE_DIODE)),
    battery: Some(Battery::Percent),
    buttons: Buttons::Standard,
    profiles: 5,
    early_profile: false,
};

/// Czułość do 65 000 DPI. Wysokość podniesienia ustawia w nich polecenie,
/// które w innych myszach zaczyna kalibrację, więc jej nie pokazujemy.
const NEWEST: Mouse = Mouse {
    dpi: Some(full_dpi(1, 65_000)),
    rates: FAST_RATES,
    debounce: Some(Debounce::Milliseconds),
    lift_off: None,
    ..CURRENT
};

/// Poprzednia generacja z sensorem AimPoint i jasnością w procentach.
const PREVIOUS: Mouse = Mouse {
    dpi: Some(full_dpi(50, 36_000)),
    adjustable_count: false,
    debounce: Some(Debounce::Codes),
    light: Some(each(WHOLE, &ALL_IN_PERCENT)),
    ..CURRENT
};

/// Starsze myszy z pięcioma poziomami jasności.
const OLDER: Mouse = Mouse {
    dpi: Some(dpi(100, 16_000)),
    lift_off: None,
    light: None,
    battery: None,
    profiles: 3,
    ..PREVIOUS
};

/// Najstarsze z dwoma poziomami DPI. Pola stoją w innych miejscach.
const TWO_STAGES: Mouse = Mouse {
    stages: 2,
    dpi: Some(dpi(100, 12_000)),
    debounce: Some(Debounce::CodesFromTwo),
    lift_off: Some(LiftOff::WithSurface),
    light: Some(together(WHOLE, &WITHOUT_RAINBOW)),
    buttons: Buttons::Unknown,
    profiles: 1,
    ..OLDER
};

// Wired GX860 uses the early two-slot packet. The encoder counts
// 50 DPI per unit, but this sensor accepts steps of 100 DPI.
static GX860: Mouse = Mouse {
    profiles: 3,
    dpi: Some(Dpi {
        step: 100,
        ..dpi(50, 8200)
    }),
    active_stage_from: None,
    debounce: None,
    lift_off: None,
    light: None,
    ..TWO_STAGES
};

static MD200: Mouse = Mouse {
    stages: 2,
    four_slots: true,
    dpi: Some(dpi(50, 4200)),
    rates: Some((125, 250)),
    profiles: 4,
    battery: Some(Battery::Level),
    angle_snapping: false,
    buttons: Buttons::Unknown,
    ..OLDER
};

static HARPE_ACE: Mouse = Mouse {
    dpi: Some(full_dpi(50, 36_000)),
    adjustable_count: false,
    ..CURRENT
};
static HARPE_ACE_EXTREME: Mouse = Mouse {
    adjustable_count: false,
    ..CURRENT
};
static HARPE_ACE_MINI: Mouse = CURRENT;
static HARPE_MINI_CORE: Mouse = Mouse {
    dpi: Some(coloured_dpi(50, 12_000)),
    battery: None,
    ..CURRENT
};
static HARPE_II_ACE: Mouse = Mouse {
    rates: FAST_RATES,
    light: Some(each(LOGO, &SINGLE_DIODE)),
    ..CURRENT
};
static HARPE_II_ACE_MINI: Mouse = NEWEST;
static HARPE_II_EXTREME: Mouse = Mouse {
    light: Some(each(LOGO, &SINGLE_DIODE)),
    ..NEWEST
};
static KERIS_II_ACE: Mouse = Mouse {
    adjustable_count: false,
    light: Some(each(LOGO, &SINGLE_DIODE)),
    ..CURRENT
};
static KERIS_II_ORIGIN: Mouse = Mouse {
    light: Some(each(WHOLE, &SINGLE_DIODE)),
    ..CURRENT
};
static GLADIUS_IV: Mouse = Mouse {
    light: None,
    ..NEWEST
};
static CHAKRAM_II: Mouse = Mouse {
    dpi: Some(full_dpi(1, 60_000)),
    light: Some(each(WHOLE, &ALL_AND_OFF)),
    ..NEWEST
};
static SPATHA_X_65K: Mouse = Mouse {
    rates: USUAL_RATES,
    light: Some(each(WHOLE, &ALL_AND_OFF)),
    ..NEWEST
};
/// Stref światła Gladius III Core nie podaje żadne źródło.
static GLADIUS_III_CORE: Mouse = Mouse {
    dpi: Some(coloured_dpi(50, 12_000)),
    lift_off: None,
    light: None,
    battery: None,
    profiles: 1,
    ..CURRENT
};
static MD301: Mouse = Mouse {
    stages: 3,
    dpi: Some(dpi(50, 8_000)),
    adjustable_count: false,
    debounce: Some(Debounce::ProArt),
    angle_snapping: false,
    lift_off: None,
    light: None,
    profiles: 3,
    ..CURRENT
};
static IMPACT_III_WIRELESS: Mouse = Mouse {
    dpi: Some(full_dpi(50, 36_000)),
    adjustable_count: false,
    ..CURRENT
};

static GLADIUS_III_AIMPOINT: Mouse = PREVIOUS;
static AIMPOINT_WITH_LOGO: Mouse = Mouse {
    light: Some(each(LOGO, &ALL_IN_PERCENT)),
    ..PREVIOUS
};
static GLADIUS_III_WIRELESS: Mouse = Mouse {
    dpi: Some(dpi(50, 26_000)),
    ..PREVIOUS
};
static GLADIUS_III: Mouse = Mouse {
    dpi: Some(dpi(50, 26_000)),
    light: Some(each(WHOLE, &WIRED)),
    battery: None,
    ..PREVIOUS
};
/// G-Helper i libratbag przeliczają DPI tej myszy różnie.
static CHAKRAM_X: Mouse = Mouse {
    dpi: None,
    rates: Some((250, 1000)),
    buttons: Buttons::ChakramX,
    ..PREVIOUS
};
static SPATHA_X: Mouse = Mouse {
    dpi: Some(coloured_dpi(50, 19_000)),
    rates: Some((250, 1000)),
    debounce: None,
    ..PREVIOUS
};
static IMPACT_III: Mouse = Mouse {
    dpi: Some(dpi(50, 12_000)),
    debounce: None,
    lift_off: None,
    light: Some(each(LOGO_AND_WHEEL, &ALL_AND_OFF)),
    battery: None,
    profiles: 3,
    ..PREVIOUS
};

static CHAKRAM: Mouse = Mouse {
    active_stage_from: None,
    lift_off: Some(LiftOff::WithSurface),
    light: Some(together(WHOLE, &ALL_IN_LEVELS)),
    battery: Some(Battery::Quarters),
    early_profile: true,
    ..OLDER
};
static CHAKRAM_CORE: Mouse = Mouse {
    active_stage_from: None,
    debounce: None,
    lift_off: Some(LiftOff::Simple),
    light: Some(together(LOGO_AND_WHEEL, &SIMPLE)),
    early_profile: true,
    ..OLDER
};
static PUGIO_II: Mouse = Mouse {
    active_stage_from: None,
    lift_off: Some(LiftOff::WithSurface),
    light: Some(together(WHOLE, &ALL_IN_LEVELS)),
    battery: Some(Battery::Quarters),
    ..OLDER
};
static KERIS_WIRELESS: Mouse = Mouse {
    active_stage_from: None,
    lift_off: Some(LiftOff::Simple),
    light: Some(each(LOGO_AND_WHEEL, &OLDER_AND_OFF)),
    battery: Some(Battery::Quarters),
    ..OLDER
};
static KERIS: Mouse = Mouse {
    active_stage_from: None,
    lift_off: Some(LiftOff::Simple),
    light: Some(each(LOGO_AND_WHEEL, &OLDER_AND_OFF)),
    ..OLDER
};
static GLADIUS_II_CORE: Mouse = Mouse {
    dpi: Some(dpi(100, 6_200)),
    light: Some(together(LOGO_AND_WHEEL, &SIMPLE)),
    ..OLDER
};
/// Źródła różnią się przelicznikiem DPI.
static IMPACT_II: Mouse = Mouse {
    dpi: None,
    light: Some(together(WHOLE, &SIMPLE)),
    ..OLDER
};
static IMPACT_II_WIRELESS: Mouse = Mouse {
    dpi: None,
    active_stage_from: None,
    lift_off: Some(LiftOff::Simple),
    light: Some(together(LOGO_AND_WHEEL, &OLDER_AND_OFF)),
    battery: Some(Battery::Quarters),
    ..OLDER
};
static TUF_M3: Mouse = Mouse {
    dpi: Some(dpi(100, 7_000)),
    light: Some(each(LOGO, &SIMPLE)),
    profiles: 1,
    ..OLDER
};
static TUF_M3_GEN_II: Mouse = Mouse {
    dpi: Some(coloured_dpi(50, 8_000)),
    active_stage_from: Some(0),
    light: Some(each(LOGO, &WIRED)),
    profiles: 1,
    ..OLDER
};
static TUF_M4_AIR: Mouse = Mouse {
    dpi: None,
    debounce: None,
    lift_off: Some(LiftOff::WithSurface),
    ..OLDER
};
static TUF_M4_WIRELESS: Mouse = Mouse {
    dpi: Some(dpi(100, 12_000)),
    battery: Some(Battery::Percent),
    ..OLDER
};
const TX_MINI_FEATURES: Mouse = Mouse {
    dpi: Some(Dpi {
        split: true,
        ..dpi(50, 12_000)
    }),
    battery: Some(Battery::Percent),
    ..OLDER
};
static TX_MINI: Mouse = TX_MINI_FEATURES;
static MIKU: Mouse = Mouse {
    light: Some(each(LOGO, &ALL_IN_PERCENT)),
    ..TX_MINI_FEATURES
};

static GLADIUS_II_ORIGIN: Mouse = TWO_STAGES;
static GLADIUS_II: Mouse = Mouse {
    dpi: None,
    profiles: 3,
    ..TWO_STAGES
};
/// Światło ma dwa kolory naraz, a układ odczytu zna jedno źródło.
static GLADIUS_II_PINK: Mouse = Mouse {
    light: None,
    profiles: 3,
    ..TWO_STAGES
};
static GLADIUS_II_WIRELESS: Mouse = Mouse {
    dpi: Some(dpi(100, 16_000)),
    debounce: Some(Debounce::Codes),
    lift_off: None,
    light: Some(together(LOGO_AND_WHEEL, &GLADIUS_WIRELESS)),
    battery: Some(Battery::OnlyQuarters { at: 4 }),
    ..TWO_STAGES
};
/// O numerze pola odpytywania źródła mówią różnie, a w pomyłce zmieniłoby
/// prostowanie linii.
static PUGIO: Mouse = Mouse {
    dpi: Some(dpi(50, 7_200)),
    rates: None,
    debounce: None,
    profiles: 3,
    ..TWO_STAGES
};
static IMPACT: Mouse = Mouse {
    dpi: Some(dpi(50, 5_000)),
    debounce: Some(Debounce::Codes),
    angle_snapping: false,
    lift_off: None,
    light: None,
    ..TWO_STAGES
};
static CARRY: Mouse = Mouse {
    dpi: Some(dpi(50, 7_200)),
    active_stage_from: None,
    debounce: Some(Debounce::Codes),
    lift_off: None,
    light: None,
    battery: Some(Battery::OnlyQuarters { at: 6 }),
    profiles: 3,
    early_profile: true,
    ..TWO_STAGES
};
static TUF_M5: Mouse = Mouse {
    dpi: Some(dpi(100, 6_200)),
    debounce: Some(Debounce::Codes),
    lift_off: None,
    light: Some(each(LOGO, &SIMPLE)),
    profiles: 3,
    ..TWO_STAGES
};

const fn model(name: &'static str, cable: &'static [u16], radio: &'static [u16]) -> Model {
    Model::new(DeviceKind::Mouse, name, cable, radio)
}

pub static MODELS: &[Model] = &[
    model("ROG Harpe Ace Aim Lab Edition", &[0x1a92], &[0x1a94])
        .bluetooth(&[0x1a96])
        .with(&HARPE_ACE),
    model("ROG Harpe Ace Mini", &[0x1b63], &[0x1b65]).with(&HARPE_ACE_MINI),
    model("ROG Harpe Ace Extreme", &[0x1b67], &[0x1b69]).with(&HARPE_ACE_EXTREME),
    model("ROG Harpe Mini Core", &[0x1c8f], &[]).with(&HARPE_MINI_CORE),
    model("ROG Harpe II Ace", &[0x1c69], &[0x1c6b])
        .bluetooth(&[0x1c6c])
        .with(&HARPE_II_ACE),
    model("ROG Harpe II Ace PBZ", &[0x1e4a], &[0x1e4b]).with(&HARPE_II_ACE),
    model(
        "ROG Harpe II Ace Mini",
        &[0x1e2f, 0x1d7e],
        &[0x1e32, 0x1d80],
    )
    .with(&HARPE_II_ACE_MINI),
    model("ROG Harpe II Ace Mini Demon1 Edition", &[0x1e51], &[0x1e52]).with(&HARPE_II_ACE_MINI),
    model("ROG Harpe II Extreme Edition 20", &[0x1d7a], &[0x1d7c]).with(&HARPE_II_EXTREME),
    model("ROG Keris II Ace", &[0x1b16], &[0x1b18, 0x1b1a])
        .bluetooth(&[0x1b19])
        .with(&KERIS_II_ACE),
    model("ROG Keris II Origin", &[0x1c0c], &[0x1c0e])
        .bluetooth(&[0x1c0f])
        .with(&KERIS_II_ORIGIN),
    model("ROG Keris II Origin KJP", &[0x1d4c], &[0x1d4e]).with(&KERIS_II_ORIGIN),
    model("ROG Gladius IV Ace", &[0x1db0], &[0x1dbf]).with(&GLADIUS_IV),
    model("ROG Gladius IV Ace Max", &[0x1e4e], &[0x1e4f]).with(&GLADIUS_IV),
    model("ROG Chakram II", &[0x1dc0], &[0x1dc2]).with(&CHAKRAM_II),
    model("ROG Spatha X 65K", &[0x1dde], &[0x1de0]).with(&SPATHA_X_65K),
    model("ROG Gladius III Core", &[0x1c8d], &[])
        .openrgb(&[0x1c8d])
        .with(&GLADIUS_III_CORE),
    model("ProArt Mouse MD301", &[0x1cd5], &[0x1cd3])
        .interface(3)
        .with(&MD301),
    model("ROG Strix Impact III Wireless", &[], &[0x1ad7]).with(&IMPACT_III_WIRELESS),
    model("ROG Gladius III Wireless AimPoint", &[0x1a70], &[0x1a72])
        .bluetooth(&[0x1a74])
        .openrgb(&[0x1a70, 0x1a72])
        .with(&GLADIUS_III_AIMPOINT),
    model(
        "ROG Gladius III Wireless AimPoint EVA-02 Edition",
        &[0x1b0a],
        &[0x1b0c],
    )
    .with(&AIMPOINT_WITH_LOGO),
    // Numer 1A6A jedno źródło ma za Bluetooth, a drugie za odbiornik.
    model("ROG Keris Wireless AimPoint", &[0x1a66], &[0x1a68])
        .bluetooth(&[0x1a6a])
        .openrgb(&[0x1a66, 0x1a68])
        .with(&AIMPOINT_WITH_LOGO),
    model("ROG Gladius III Wireless", &[0x197d], &[0x197f])
        .bluetooth(&[0x1981])
        .openrgb(&[0x197d, 0x197f, 0x1981])
        .with(&GLADIUS_III_WIRELESS),
    model("ROG Gladius III", &[0x197b], &[])
        .openrgb(&[0x197b])
        .with(&GLADIUS_III),
    model("ROG Chakram X", &[0x1a18], &[0x1a1a])
        .openrgb(&[0x1a18, 0x1a1a])
        .with(&CHAKRAM_X),
    model("ROG Spatha X", &[0x1977], &[0x1979])
        .openrgb(&[0x1977, 0x1979])
        .with(&SPATHA_X),
    model("ROG Strix Impact III", &[0x1a88], &[])
        .openrgb(&[0x1a88])
        .with(&IMPACT_III),
    model("ROG Chakram", &[0x18e3], &[0x18e5])
        .openrgb(&[0x18e3, 0x18e5])
        .with(&CHAKRAM),
    model("ROG Chakram Core", &[0x1958], &[])
        .openrgb(&[0x1958])
        .with(&CHAKRAM_CORE),
    model("ROG Pugio II", &[0x1906], &[0x1908])
        .openrgb(&[0x1906, 0x1908])
        .with(&PUGIO_II),
    model("ROG Keris Wireless", &[0x195e], &[0x1960])
        .bluetooth(&[0x1962])
        .openrgb(&[0x195e, 0x1960, 0x1962])
        .with(&KERIS_WIRELESS),
    model("ROG Keris Wireless EVA Edition", &[0x1a57], &[0x1a59]).with(&KERIS_WIRELESS),
    model("ROG Keris", &[0x195c], &[])
        .openrgb(&[0x195c])
        .with(&KERIS),
    model("ROG Gladius II Core", &[0x18dd], &[])
        .openrgb(&[0x18dd])
        .with(&GLADIUS_II_CORE),
    model("ROG Strix Impact II", &[0x18e1], &[])
        .openrgb(&[0x18e1])
        .with(&IMPACT_II),
    model("ROG Strix Impact II Electro Punk", &[0x1956], &[])
        .openrgb(&[0x1956])
        .with(&IMPACT_II),
    model("ROG Strix Impact II Moonlight White", &[0x19d2], &[])
        .openrgb(&[0x19d2])
        .with(&IMPACT_II),
    model("ROG Strix Impact II Wireless", &[0x1947], &[0x1949])
        .openrgb(&[0x1947, 0x1949])
        .with(&IMPACT_II_WIRELESS),
    model("TUF Gaming M3", &[0x1910], &[])
        .interface(1)
        .openrgb(&[0x1910])
        .with(&TUF_M3),
    model("TUF Gaming M3 Gen II", &[0x1a9b], &[])
        .interface(2)
        .openrgb(&[0x1a9b])
        .with(&TUF_M3_GEN_II),
    model("TUF Gaming M4 Air", &[0x1a03], &[]).with(&TUF_M4_AIR),
    model("TUF Gaming M4 Wireless", &[], &[0x19f4]).with(&TUF_M4_WIRELESS),
    model("TX Gaming Mouse", &[], &[0x1a8d]).with(&TUF_M4_WIRELESS),
    model("TX Gaming Mouse Mini", &[0x1af3], &[0x1af5]).with(&TX_MINI),
    model("TUF Gaming Mini Miku Edition", &[0x1c56], &[0x1c57]).with(&MIKU),
    model("ROG Gladius II", &[0x1845], &[])
        .interface(2)
        .openrgb(&[0x1845])
        .with(&GLADIUS_II),
    model("ROG Gladius II Origin", &[0x1877], &[])
        .interface(2)
        .openrgb(&[0x1877])
        .with(&GLADIUS_II_ORIGIN),
    model("ROG Gladius II Origin COD", &[0x18b1], &[])
        .interface(2)
        .openrgb(&[0x18b1])
        .with(&GLADIUS_II_ORIGIN),
    model("ROG Gladius II Origin PNK LTD", &[0x18cd], &[])
        .interface(2)
        .openrgb(&[0x18cd])
        .with(&GLADIUS_II_PINK),
    model("ROG Gladius II Wireless", &[], &[0x18a0])
        .interface(2)
        .openrgb(&[0x18a0])
        .with(&GLADIUS_II_WIRELESS),
    model("ROG Pugio", &[0x1846], &[])
        .interface(2)
        .openrgb(&[0x1846])
        .with(&PUGIO),
    model("ROG Strix Impact", &[0x1847], &[])
        .interface(2)
        .openrgb(&[0x1847])
        .with(&IMPACT),
    model("ROG Strix Carry", &[], &[0x18b4])
        .interface(1)
        .with(&CARRY),
    model("TUF Gaming M5", &[0x1898], &[])
        .interface(2)
        .openrgb(&[0x1898])
        .with(&TUF_M5),
    model("ASUS Mouse MD200", &[], &[0x1a24])
        .interface(2)
        .with(&MD200),
    // Tylko rozpoznawane. Powody opisuje docs/review-asus.md.
    model(
        "ROG Gladius II Wireless / Strix Impact II GUNDAM",
        &[0x189e],
        &[],
    )
    .openrgb(&[0x189e]),
    model("ROG Spatha", &[0x181c], &[0x1824]).openrgb(&[0x181c, 0x1824]),
    model("ROG Strix Evolve", &[0x185b], &[]).openrgb(&[0x185b]),
    model("ROG GX860 Buzzard", &[0x1816], &[]).with(&GX860),
];
