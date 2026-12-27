//! Słuchawki i soundbar. O protokole decyduje dokładny numer USB, bo te same
//! polecenia znaczą w każdej generacji co innego.

use ngine_ui::DeviceKind;

use super::Model;
use crate::protocols::headset::{
    Battery, First, Newer, NewerLight,
    effects::{FOUR, WITH_RAINBOW},
    legacy::Legacy,
};

static DELTA_II: First = First {
    effects: &WITH_RAINBOW,
    first_band: 2,
    highest_gain: 100,
};
static PELTA: First = First {
    effects: &FOUR,
    first_band: 0,
    highest_gain: 24,
};

static DELTA_II_X: Newer = Newer {
    connection: true,
    battery: Some(Battery::One),
    sleep: Some(&[2, 3, 5, 10, 15, 0]),
    noise_reduction: true,
    highest_sidetone: Some(20),
    light: Some(NewerLight {
        effects: &WITH_RAINBOW,
        active_at: 11,
    }),
    game_chat: true,
};
const CETRA_II_FEATURES: Newer = Newer {
    connection: true,
    battery: Some(Battery::Pair),
    sleep: Some(&[2, 3, 5, 10, 15, 0]),
    noise_reduction: false,
    highest_sidetone: Some(20),
    light: Some(NewerLight {
        effects: &FOUR,
        active_at: 14,
    }),
    game_chat: false,
};
static CETRA_II: Newer = CETRA_II_FEATURES;
static CETRA_OPEN: Newer = Newer {
    highest_sidetone: None,
    ..CETRA_II_FEATURES
};
static PELTA_CORE: Newer = Newer {
    connection: false,
    battery: None,
    sleep: None,
    noise_reduction: false,
    highest_sidetone: Some(13),
    light: Some(NewerLight {
        effects: &FOUR,
        active_at: 8,
    }),
    game_chat: false,
};
static GJALLAR: Newer = Newer {
    connection: false,
    battery: None,
    sleep: Some(&[15, 30, 90, 0]),
    noise_reduction: true,
    highest_sidetone: None,
    light: None,
    game_chat: false,
};

const fn model(name: &'static str, cable: &'static [u16], radio: &'static [u16]) -> Model {
    Model::new(DeviceKind::Headset, name, cable, radio)
}

pub static MODELS: &[Model] = &[
    model("ROG Delta II", &[], &[0x1afa]).with(&DELTA_II),
    model("ROG Delta II KJP", &[], &[0x1d41]).with(&DELTA_II),
    model("ROG Delta II PBZ", &[], &[0x1e6b]).with(&DELTA_II),
    model("ROG Pelta", &[], &[0x1b82, 0x1b84, 0x1e1b, 0x1e1d]).with(&PELTA),
    model("ROG Delta II X", &[], &[0x1de5]).with(&DELTA_II_X),
    model("ROG Pelta Core", &[0x1d62], &[]).with(&PELTA_CORE),
    model("ROG Cetra True Wireless II OLED", &[], &[0x1d18]).with(&CETRA_II),
    model("ROG Cetra Open Wireless", &[], &[0x1cac]).with(&CETRA_OPEN),
    Model::new(DeviceKind::Speakers, "ROG Gjallar", &[0x1cb0], &[]).with(&GJALLAR),
    model("ROG Cetra True Wireless SpeedNova", &[], &[0x1ad3]).with(&Legacy::SpeedNova),
    model("ROG Clavis", &[0x195b], &[]).with(&Legacy::Clavis),
    model("ROG Cetra RGB", &[0x1965], &[]).with(&Legacy::Cetra),
    model("ROG Strix Go 2.4", &[], &[0x18d6])
        .interface(3)
        .with(&Legacy::Strix),
    model("ROG Strix Go 2.4 Electro Punk", &[], &[0x194f])
        .interface(3)
        .with(&Legacy::StrixReadOnly),
    // Delta S ma wyłącznie sterowanie na żywo.
    model("ROG Delta S", &[0x1943], &[]),
    // Tylko rozpoznawane. Powody opisuje docs/review-asus.md.
    model("ROG Cetra True Wireless II OLED Case", &[0x1d17], &[]),
    model("ROG Kithara", &[0x1d6e], &[]),
];
