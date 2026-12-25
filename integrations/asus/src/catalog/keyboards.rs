//! Klawiatury. Opisane na stronie Gear Link podają wszystkie ustawienia,
//! a znane tylko z G-Helpera nie podają kolorów ani jasności.

use ngine_ui::DeviceKind;

use super::Model;
use crate::protocols::keyboard::{Battery, Keyboard, Keys, Lighting, Magnets, ProfileNumbers};

const GEAR_LINK: Keyboard = Keyboard {
    lighting: Lighting::Stored,
    battery: None,
    warning: false,
    polling: false,
    profiles: ProfileNumbers::AsReported,
    keys: None,
    screen: false,
    magnets: None,
};

const WIRELESS: Keyboard = Keyboard {
    battery: Some(Battery::Percent),
    warning: true,
    ..GEAR_LINK
};

/// Rodzina Azoth: 75 procent wielkości i ekran OLED.
const AZOTH_FEATURES: Keyboard = Keyboard {
    keys: Some(Keys::WithoutNumpad),
    screen: true,
    ..WIRELESS
};
static AZOTH: Keyboard = AZOTH_FEATURES;
/// Numery częstotliwości potwierdza zapis rozmowy z tym modelem.
static AZOTH_EXTREME: Keyboard = Keyboard {
    polling: true,
    ..AZOTH_FEATURES
};
static COMPACT_WIRELESS: Keyboard = Keyboard {
    keys: Some(Keys::WithoutNumpad),
    ..WIRELESS
};
static WIDE_WIRELESS: Keyboard = Keyboard {
    keys: Some(Keys::All),
    ..WIRELESS
};
static COMPACT_WIRED: Keyboard = Keyboard {
    keys: Some(Keys::WithoutNumpad),
    ..GEAR_LINK
};
static WIDE_WIRED: Keyboard = Keyboard {
    keys: Some(Keys::All),
    ..GEAR_LINK
};

/// Zakresy ze strony producenta, w setnych częściach milimetra.
const ROG_MAGNETS: Magnets = Magnets {
    highest_actuation: 350,
    highest_dead_zone: 50,
};
static FALCHION_ACE_75: Keyboard = Keyboard {
    magnets: Some(ROG_MAGNETS),
    ..GEAR_LINK
};
static FALCATA: Keyboard = Keyboard {
    magnets: Some(ROG_MAGNETS),
    ..WIRELESS
};
static TX75_ANALOG: Keyboard = Keyboard {
    magnets: Some(Magnets {
        highest_actuation: 340,
        highest_dead_zone: 100,
    }),
    ..WIRELESS
};
/// Magnetyczne przełączniki, których zakresów nie znamy.
static MAGNETIC_WIRED: Keyboard = GEAR_LINK;
static MAGNETIC_WIRELESS: Keyboard = WIRELESS;

const G_HELPER: Keyboard = Keyboard {
    lighting: Lighting::Blind {
        speeds: [255, 30, 10],
        parts: false,
    },
    profiles: ProfileNumbers::LastIsZero,
    ..GEAR_LINK
};
static OLDER: Keyboard = G_HELPER;
static OLDER_WIRELESS: Keyboard = Keyboard {
    battery: Some(Battery::Percent),
    ..G_HELPER
};
static FALCHION: Keyboard = Keyboard {
    battery: Some(Battery::FirstFalchion),
    ..G_HELPER
};
/// Fale i piasek wysyła się w kilku częściach.
const IN_PARTS: Keyboard = Keyboard {
    lighting: Lighting::Blind {
        speeds: [255, 30, 10],
        parts: true,
    },
    ..G_HELPER
};
static SCOPE_II: Keyboard = IN_PARTS;
static SCOPE_II_WIRELESS: Keyboard = IN_PARTS_WIRELESS;
static FALCHION_RX: Keyboard = IN_PARTS_WIRELESS;
const IN_PARTS_WIRELESS: Keyboard = Keyboard {
    battery: Some(Battery::Percent),
    ..IN_PARTS
};
const FASTER: Keyboard = Keyboard {
    lighting: Lighting::Blind {
        speeds: [12, 8, 4],
        parts: false,
    },
    ..G_HELPER
};
static TUF_K3: Keyboard = FASTER;
static CLAYMORE_II: Keyboard = Keyboard {
    battery: Some(Battery::Percent),
    ..FASTER
};
/// Kolory pięciu stref mają inny układ, więc zostają same profile.
static TUF_K1: Keyboard = Keyboard {
    lighting: Lighting::None,
    ..G_HELPER
};

const fn model(name: &'static str, cable: &'static [u16], radio: &'static [u16]) -> Model {
    Model::new(DeviceKind::Keyboard, name, cable, radio)
}

pub static MODELS: &[Model] = &[
    model("ROG Azoth", &[0x1a83], &[0x1a85])
        .bluetooth(&[0x1a87])
        .openrgb(&[0x1a83, 0x1a85])
        .with(&AZOTH),
    model("ROG Azoth Extreme", &[0x1b3f], &[0x1b42])
        .bluetooth(&[0x1b41])
        .with(&AZOTH_EXTREME),
    model("ROG Azoth Extreme Special Edition", &[0x1cef], &[0x1cf1]).with(&AZOTH),
    model("ROG Azoth Extreme Edition 20", &[0x1da2], &[0x1da4]).with(&AZOTH),
    model("ROG Azoth X", &[0x1c24], &[0x1c25])
        .bluetooth(&[0x1c27])
        .with(&AZOTH),
    model("ROG Azoth II", &[0x1d9e], &[0x1da0])
        .bluetooth(&[0x1da1])
        .with(&MAGNETIC_WIRELESS),
    model("ROG Azoth 96 HE", &[0x1c10], &[0x1c12]).with(&MAGNETIC_WIRELESS),
    model("ROG Falchion Ace HFX", &[0x1b7e], &[]).with(&MAGNETIC_WIRED),
    model("ROG Falchion Ace HFX ZywOo Edition", &[0x1d1d], &[]).with(&MAGNETIC_WIRED),
    model("ROG Falchion Ace 75 HE", &[0x1c7d], &[]).with(&FALCHION_ACE_75),
    model(
        "ROG Falchion Ace HE Wireless",
        &[0x1def, 0x1e3b],
        &[0x1df1, 0x1e3d],
    )
    .with(&MAGNETIC_WIRELESS),
    model(
        "ROG Falchion Ace TKL HE Wireless",
        &[0x1e03, 0x1e3f],
        &[0x1e05, 0x1e41],
    )
    .with(&MAGNETIC_WIRELESS),
    model("ROG Falcata", &[0x1c2f], &[0x1c31]).with(&FALCATA),
    model("ROG Strix Scope II 96 Wireless", &[0x1aae], &[0x1ab0])
        .openrgb(&[0x1aae])
        .with(&WIDE_WIRELESS),
    model("ROG Strix Morph 96 Wireless", &[0x1ce8], &[0x1cea]).with(&WIDE_WIRELESS),
    model("ROG Strix Morph 96 X Wireless", &[0x1e0a], &[0x1e0c]).with(&WIDE_WIRELESS),
    model("ROG Strix Morph 96 Wireless PBZ", &[0x1e5b], &[0x1e5d]).with(&WIDE_WIRELESS),
    model("ROG Strix Scope II RX", &[0x1ab5], &[])
        .openrgb(&[0x1ab5])
        .with(&WIDE_WIRED),
    model("TUF Gaming K4 Magnetic", &[0x1df5], &[]).with(&MAGNETIC_WIRED),
    model("TUF Gaming K4 Mechanical / Deluxe", &[0x1df7], &[]).with(&COMPACT_WIRED),
    model("ASUS TX75 Analog Gaming Keyboard", &[0x1d68], &[0x1d6a]).with(&TX75_ANALOG),
    model("ASUS TX75 Core Gaming Keyboard", &[0x1df3], &[]).with(&COMPACT_WIRED),
    model("ProArt Keyboard KD300", &[0x1d45], &[0x1d47]).with(&COMPACT_WIRELESS),
    model("ROG Falchion", &[0x193c], &[0x193e])
        .openrgb(&[0x193c, 0x193e])
        .with(&FALCHION),
    model("ROG Falchion Ace", &[0x1a64], &[]).with(&OLDER),
    model("ROG Falchion RX Low Profile", &[0x1b04], &[0x1b06])
        .bluetooth(&[0x1b08])
        .with(&FALCHION_RX),
    model("ROG Strix Scope II", &[0x1ab3], &[])
        .openrgb(&[0x1ab3])
        .with(&SCOPE_II),
    model("ROG Strix Scope II 96 RX Wireless", &[0x1b78], &[0x1b7a])
        .openrgb(&[0x1b78])
        .with(&SCOPE_II_WIRELESS),
    model("ROG Strix Scope RX", &[0x1951], &[])
        .openrgb(&[0x1951])
        .with(&OLDER),
    model("ROG Strix Scope RX EVA Edition", &[0x1a55], &[]).with(&OLDER),
    model("ROG Strix Scope RX EVA-02 Edition", &[0x1b12], &[])
        .openrgb(&[0x1b12])
        .with(&OLDER),
    model(
        "ROG Strix Scope RX TKL Wireless Deluxe",
        &[0x1a05],
        &[0x1a07],
    )
    .openrgb(&[0x1a05])
    .with(&OLDER_WIRELESS),
    model("ROG Strix Flare", &[0x1875], &[])
        .openrgb(&[0x1875])
        .with(&OLDER),
    model("ROG Strix Flare Call of Duty Edition", &[0x18af], &[])
        .openrgb(&[0x18af])
        .with(&OLDER),
    model("ROG Strix Flare PNK LTD", &[0x18cf], &[])
        .openrgb(&[0x18cf])
        .with(&OLDER),
    model("ROG Strix Flare II", &[0x19fe], &[])
        .openrgb(&[0x19fe])
        .with(&OLDER),
    model("ROG Strix Flare II Animate", &[0x19fc], &[])
        .openrgb(&[0x19fc])
        .with(&OLDER),
    model("ROG Claymore II", &[0x196b], &[]).with(&CLAYMORE_II),
    model("TUF Gaming K3", &[0x194b], &[])
        .openrgb(&[0x194b])
        .with(&TUF_K3),
    model("TUF Gaming K3 Gen II", &[0x1b30], &[])
        .openrgb(&[0x1b30])
        .with(&TUF_K3),
    model("TUF Gaming K3 Gen II Miku Edition", &[0x1c5e, 0x1c60], &[])
        .openrgb(&[0x1c5e])
        .with(&TUF_K3),
    model("ASUS TX98", &[0x1b3a], &[]).with(&TUF_K3),
    model("TUF Gaming K1", &[0x1945], &[])
        .interface(2)
        .openrgb(&[0x1945])
        .with(&TUF_K1),
    // Tylko rozpoznawane. OpenRGB zna ich światło, a ustawień nie opisuje nikt.
    model("ROG Strix Scope", &[0x18f8], &[]).openrgb(&[0x18f8]),
    model("ROG Strix Scope TKL", &[0x190c], &[]).openrgb(&[0x190c]),
    model("ROG Strix Scope TKL PNK LTD", &[0x1954], &[]).openrgb(&[0x1954]),
    model("ROG Strix Scope NX Wireless Deluxe", &[0x19f6], &[0x19f8]).openrgb(&[0x19f6, 0x19f8]),
    model("ROG Claymore", &[0x184d], &[]).openrgb(&[0x184d]),
    model("TUF Gaming K5", &[0x1899], &[]).openrgb(&[0x1899]),
    model("TUF Gaming K7", &[0x18aa], &[]).openrgb(&[0x18aa]),
    model("Sagaris GK1100", &[0x1835], &[]).openrgb(&[0x1835]),
];
