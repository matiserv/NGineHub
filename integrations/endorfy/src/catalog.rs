//! Znane numery USB. Źródła są w docs/review-endorfy.md.

use ngine_core::{
    device::Setting,
    protocols::compx::{self, Layout, Transport},
};
use ngine_ui::DeviceKind;

use crate::evision::{Series, lights::Leds};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Cable,
    Receiver,
}

#[derive(Clone, Copy)]
pub enum Driver {
    /// Klawiatura EVision. Światła tylko tam, gdzie ktoś sprawdził numery diod.
    Evision(Series, Option<Leds>),
    LivPlus,
    /// Mysz Compx o nieznanym układzie pamięci.
    MouseBattery(Transport),
    ViroBattery,
    RecognisedOnly(DeviceKind),
}

#[derive(Clone, Copy)]
pub struct Model {
    pub vid: u16,
    pub pid: u16,
    pub name: &'static str,
    pub link: Link,
    pub driver: Driver,
}

impl Model {
    pub fn find(vid: u16, pid: u16) -> Option<&'static Self> {
        let mut models = MODELS.iter();
        models.find(|model| (model.vid, model.pid) == (vid, pid))
    }

    pub fn kind(&self) -> DeviceKind {
        match self.driver {
            Driver::Evision(..) => DeviceKind::Keyboard,
            Driver::LivPlus | Driver::MouseBattery(_) => DeviceKind::Mouse,
            Driver::ViroBattery => DeviceKind::Headset,
            Driver::RecognisedOnly(kind) => kind,
        }
    }
}

const SPC_GEAR: u16 = 0x3299;
const ENDORFY: u16 = 0x3738;
/// Numer wytwórcy układu, którego używa wiele marek.
const SONIX: u16 = 0x0c45;

/// Mysz sprawdzona na sprzęcie przez autora poprawki do OpenMouse.
pub static LIV_PLUS: [compx::Model; 1] = [compx::Model {
    name: "Endorfy LIV Plus Wireless",
    cid: 0,
    mids: &[],
    transport: Transport::Output,
    highest_dpi: 26_000,
    dpi_stages: 6,
    highest_rate: 1000,
    main_lighting: false,
    buttons: &[],
}];

/// Autor potwierdził tylko czułość, odpytywanie, debounce i baterię.
pub static LIV_PLUS_LAYOUT: Layout = Layout {
    greeting: false,
    longest_debounce: 20,
    hides: |setting| {
        !matches!(
            setting,
            Setting::DpiStage(_) | Setting::PollingRate | Setting::Debounce
        )
    },
    ..Layout::USUAL
};

const fn spc_gear(pid: u16, name: &'static str, link: Link, driver: Driver) -> Model {
    Model {
        vid: SPC_GEAR,
        pid,
        name,
        link,
        driver,
    }
}

const fn endorfy(pid: u16, name: &'static str, link: Link, driver: Driver) -> Model {
    Model {
        vid: ENDORFY,
        ..spc_gear(pid, name, link, driver)
    }
}

const THOCK_V2: Driver = Driver::Evision(Series::ThockV2, None);
const LIX_BATTERY: Driver = Driver::MouseBattery(Transport::Feature);
const LIV_BATTERY: Driver = Driver::MouseBattery(Transport::Output);
const KEYBOARD: Driver = Driver::RecognisedOnly(DeviceKind::Keyboard);
const MOUSE: Driver = Driver::RecognisedOnly(DeviceKind::Mouse);
const HEADSET: Driver = Driver::RecognisedOnly(DeviceKind::Headset);
const MICROPHONE: Driver = Driver::RecognisedOnly(DeviceKind::Microphone);

use Driver::Evision;
use Link::{Cable, Receiver};

#[rustfmt::skip]
pub static MODELS: &[Model] = &[
    spc_gear(0x0012, "Endorfy Omnis", Cable, Evision(Series::First, Some(Leds::Full))),
    spc_gear(0x4e93, "SPC Gear GK650K", Cable, Evision(Series::First, Some(Leds::Full))),
    spc_gear(0x4e5b, "SPC Gear GK630K", Cable, Evision(Series::First, None)),
    spc_gear(0x0054, "Endorfy TKL", Cable, Evision(Series::Tkl, None)),
    endorfy(0x00ca, "Endorfy Thock V2 75%", Cable, Evision(Series::ThockV2, Some(Leds::Compact))),
    endorfy(0x00c4, "Endorfy Thock V2 75% Wireless", Cable, THOCK_V2),
    endorfy(0x00c5, "Endorfy Thock V2 75% Wireless", Receiver, THOCK_V2),
    endorfy(0x00d4, "Endorfy Thock V2 75% Wireless", Cable, THOCK_V2),
    endorfy(0x00d5, "Endorfy Thock V2 75% Wireless", Receiver, THOCK_V2),
    endorfy(0x00cc, "Endorfy Thock V2 75% Wireless", Cable, THOCK_V2),
    endorfy(0x00cd, "Endorfy Thock V2 75% Wireless", Receiver, THOCK_V2),
    endorfy(0x00c0, "Endorfy Thock V2 TKL Wireless", Cable, THOCK_V2),
    endorfy(0x00c1, "Endorfy Thock V2 TKL Wireless", Receiver, THOCK_V2),
    endorfy(0x00f4, "Endorfy Thock V2 TKL Wireless", Cable, THOCK_V2),
    endorfy(0x00f5, "Endorfy Thock V2 TKL Wireless", Receiver, THOCK_V2),
    endorfy(0x00c6, "Endorfy Thock V2 Wireless", Cable, THOCK_V2),
    endorfy(0x00c7, "Endorfy Thock V2 Wireless", Receiver, THOCK_V2),
    endorfy(0x00c2, "Endorfy Thock V2 Compact Wireless", Cable, THOCK_V2),
    endorfy(0x00c3, "Endorfy Thock V2 Compact Wireless", Receiver, THOCK_V2),
    endorfy(0x00f6, "Endorfy Thock V2 Compact Wireless", Cable, THOCK_V2),
    endorfy(0x00f7, "Endorfy Thock V2 Compact Wireless", Receiver, THOCK_V2),
    endorfy(0x00f8, "Endorfy Thock V2 Compact", Cable, THOCK_V2),
    endorfy(0x00bc, "Endorfy Celeris 1800", Cable, THOCK_V2),
    endorfy(0x00bd, "Endorfy Celeris 1800", Receiver, THOCK_V2),
    spc_gear(0x00a7, "Endorfy LIV Plus Wireless", Receiver, Driver::LivPlus),
    spc_gear(0x00a6, "Endorfy LIV Plus Wireless", Receiver, LIV_BATTERY),
    endorfy(0x00ae, "Endorfy LIV Plus Wireless", Receiver, LIV_BATTERY),
    endorfy(0x00b0, "Endorfy LIV Wireless", Receiver, LIV_BATTERY),
    endorfy(0x00b1, "Endorfy LIV Wireless", Receiver, LIV_BATTERY),
    endorfy(0x00b2, "Endorfy LIV Wireless", Receiver, LIV_BATTERY),
    spc_gear(0x006a, "Endorfy LIX Plus Wireless", Receiver, LIX_BATTERY),
    spc_gear(0x006c, "Endorfy LIX Plus Wireless", Receiver, LIX_BATTERY),
    spc_gear(0x006e, "Endorfy Wireless", Receiver, LIX_BATTERY),
    spc_gear(0x0074, "Endorfy Wireless", Receiver, LIX_BATTERY),
    spc_gear(0x5406, "SPC Gear LIX Plus Wireless", Receiver, LIX_BATTERY),
    spc_gear(0x0026, "Endorfy Omnis", Cable, KEYBOARD),
    spc_gear(0x002d, "Endorfy Omnis", Cable, KEYBOARD),
    spc_gear(0x0041, "Endorfy Thock TKL", Cable, KEYBOARD),
    spc_gear(0x0070, "Endorfy Thock TKL", Cable, KEYBOARD),
    spc_gear(0x4e9c, "SPC Gear GK650K Omnis", Cable, KEYBOARD),
    spc_gear(0x4e5a, "SPC Gear GK630K", Cable, KEYBOARD),
    Model { vid: SONIX, ..spc_gear(0x8508, "SPC Gear GK550 Omnis", Cable, KEYBOARD) },
    spc_gear(0x4e55, "SPC Gear SM950", Cable, MICROPHONE),
    endorfy(0x00cb, "Endorfy Thock V2", Cable, KEYBOARD),
    endorfy(0x00b3, "Endorfy LIV", Cable, MOUSE),
    endorfy(0x00b4, "Endorfy LIV", Cable, MOUSE),
    endorfy(0x0072, "Endorfy VIRO Wireless", Receiver, Driver::ViroBattery),
    endorfy(0x00ee, "Endorfy VIRO Wireless", Receiver, HEADSET),
    endorfy(0x00f0, "Endorfy VIRO Wireless", Receiver, HEADSET),
    endorfy(0x00a9, "Endorfy VIRO Infra", Receiver, HEADSET),
];
