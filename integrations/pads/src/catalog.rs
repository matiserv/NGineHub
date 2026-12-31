//! Kontrolery i sposób rozmowy z nimi. Nikt nie sprawdził ich jeszcze
//! z NGineHub na sprzęcie, więc wszystkie są tylko oczekiwane.

use crate::protocols::{
    nintendo::Kind as Switch, radio::Brand, sony::Kind as PlayStation, steam::Kind as Valve,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Cable,
    /// Numer należy do odbiornika. Widać go także przy wyłączonym padzie.
    Receiver,
    Bluetooth,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Sony(PlayStation),
    Nintendo(Switch),
    Steam(Valve),
    Radio(Brand),
    /// Wszystko podaje Windows. Liczba silników zależy od modelu.
    Xbox(Motors),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motors {
    None,
    Two,
    /// Także po jednym w spustach.
    Four,
}

#[derive(Debug)]
pub struct Model {
    pub vid: u16,
    pub pid: u16,
    pub name: &'static str,
    pub links: &'static [Link],
    pub protocol: Protocol,
}

const MICROSOFT: u16 = 0x045e;
const NINTENDO: u16 = 0x057e;
const SONY: u16 = 0x054c;
const VALVE: u16 = 0x28de;
const CABLE: &[Link] = &[Link::Cable];
const RECEIVER: &[Link] = &[Link::Receiver];
const BLUETOOTH: &[Link] = &[Link::Bluetooth];
/// Ten sam numer w obu połączeniach.
const BOTH: &[Link] = &[Link::Cable, Link::Bluetooth];

const fn model(
    vid: u16,
    pid: u16,
    name: &'static str,
    links: &'static [Link],
    protocol: Protocol,
) -> Model {
    Model {
        vid,
        pid,
        name,
        links,
        protocol,
    }
}

const fn sony(pid: u16, name: &'static str, links: &'static [Link], kind: PlayStation) -> Model {
    model(SONY, pid, name, links, Protocol::Sony(kind))
}

const fn switch(pid: u16, name: &'static str, links: &'static [Link], kind: Switch) -> Model {
    model(NINTENDO, pid, name, links, Protocol::Nintendo(kind))
}

const fn xbox(pid: u16, name: &'static str, links: &'static [Link], motors: Motors) -> Model {
    model(MICROSOFT, pid, name, links, Protocol::Xbox(motors))
}

const fn valve(pid: u16, name: &'static str, links: &'static [Link], kind: Valve) -> Model {
    model(VALVE, pid, name, links, Protocol::Steam(kind))
}

const fn radio(
    vid: u16,
    pid: u16,
    name: &'static str,
    links: &'static [Link],
    brand: Brand,
) -> Model {
    model(vid, pid, name, links, Protocol::Radio(brand))
}

/// Każde wydanie tego pada ma własną parę numerów i ten sam układ pamięci.
const fn g7_pro(pid: u16, name: &'static str, links: &'static [Link]) -> Model {
    radio(0x3537, pid, name, links, Brand::G7Pro8k)
}

const G7_PRO: &str = "GameSir G7 Pro 8K PC";
const G7_PRO_RECEIVER: &str = "GameSir G7 Pro 8K PC (2.4 GHz)";
const XBOX: &str = "Xbox Wireless Controller";
const ONE_S: &str = "Xbox One S Controller";
const ELITE_2: &str = "Xbox Elite Series 2";
const ADAPTIVE: &str = "Xbox Adaptive Controller";
const ULTIMATE_2: &str = "8BitDo Ultimate 2 Wireless";
/// Końcówka mówi hubowi, że kabel tego samego modelu to to samo urządzenie.
const PUCK: &str = "Steam Controller (2.4 GHz)";

pub const MODELS: &[Model] = &[
    sony(0x05c4, "Sony DualShock 4", BOTH, PlayStation::DualShock4),
    sony(
        0x09cc,
        "Sony DualShock 4 (2016)",
        BOTH,
        PlayStation::DualShock4,
    ),
    sony(
        0x0ba0,
        "Sony DualShock 4 USB Wireless Adapter",
        RECEIVER,
        PlayStation::Adapter,
    ),
    sony(0x0ce6, "Sony DualSense", BOTH, PlayStation::DualSense),
    sony(0x0df2, "Sony DualSense Edge", BOTH, PlayStation::Edge),
    xbox(0x028e, "Xbox 360 Controller", CABLE, Motors::Two),
    xbox(0x0719, "Xbox 360 Wireless Receiver", RECEIVER, Motors::Two),
    xbox(0x02d1, "Xbox One Controller", CABLE, Motors::Four),
    xbox(0x02dd, "Xbox One Controller", CABLE, Motors::Four),
    xbox(0x02e3, "Xbox Elite Controller", CABLE, Motors::Four),
    xbox(0x02ea, ONE_S, CABLE, Motors::Four),
    xbox(0x02e0, ONE_S, BLUETOOTH, Motors::Four),
    xbox(0x02fd, ONE_S, BLUETOOTH, Motors::Four),
    xbox(0x0b20, ONE_S, BLUETOOTH, Motors::Four),
    xbox(0x0b00, ELITE_2, CABLE, Motors::Four),
    xbox(0x0b05, ELITE_2, BLUETOOTH, Motors::Four),
    xbox(0x0b22, ELITE_2, BLUETOOTH, Motors::Four),
    xbox(0x0b0a, ADAPTIVE, CABLE, Motors::None),
    xbox(0x0b0c, ADAPTIVE, BLUETOOTH, Motors::None),
    xbox(0x0b21, ADAPTIVE, BLUETOOTH, Motors::None),
    xbox(0x0b12, XBOX, CABLE, Motors::Four),
    xbox(0x0b13, XBOX, BLUETOOTH, Motors::Four),
    xbox(0x02e6, "Xbox Wireless Adapter", RECEIVER, Motors::Four),
    xbox(0x02fe, "Xbox Wireless Adapter", RECEIVER, Motors::Four),
    switch(0x2006, "Nintendo Joy-Con (L)", BLUETOOTH, Switch::Left),
    switch(0x2007, "Nintendo Joy-Con (R)", BLUETOOTH, Switch::Right),
    switch(0x2009, "Nintendo Switch Pro Controller", BOTH, Switch::Pro),
    valve(0x1142, "Steam Controller (2015)", RECEIVER, Valve::First),
    valve(0x1302, "Steam Controller", CABLE, Valve::Second),
    valve(0x1304, PUCK, RECEIVER, Valve::Puck),
    valve(0x1305, PUCK, RECEIVER, Valve::Puck),
    radio(0x2dc8, 0x310b, ULTIMATE_2, RECEIVER, Brand::EightBitDo),
    radio(0x2dc8, 0x6013, ULTIMATE_2, RECEIVER, Brand::EightBitDo),
    radio(
        0x2dc8,
        0x2069,
        "8BitDo Ultimate 3C+",
        RECEIVER,
        Brand::Ultimate3,
    ),
    radio(
        0x37d7,
        0x2401,
        "Flydigi Vader 5 Pro",
        RECEIVER,
        Brand::Vader5,
    ),
    radio(0x37d7, 0x2501, "Flydigi Apex 5", RECEIVER, Brand::Apex5),
    radio(0x37d7, 0x2502, "Flydigi Apex 6", RECEIVER, Brand::Apex6),
    radio(
        0x3537,
        0x1098,
        "GameSir Nova 2, Nova 2 Lite (2.4 GHz)",
        RECEIVER,
        Brand::Nova2,
    ),
    radio(
        0x3537,
        0x100f,
        "GameSir Nova 2, Nova 2 Lite",
        CABLE,
        Brand::Nova2,
    ),
    radio(
        0x3537,
        0x10bd,
        "GameSir Nova Vision (2.4 GHz)",
        RECEIVER,
        Brand::NovaVision,
    ),
    radio(
        0x3537,
        0x1141,
        "GameSir Nova Vision",
        CABLE,
        Brand::NovaVision,
    ),
    radio(0x3537, 0x101d, "GameSir Cyclone 2", CABLE, Brand::Cyclone2),
    radio(0x3537, 0x1053, "GameSir Cyclone 2", CABLE, Brand::Cyclone2),
    radio(
        0x3537,
        0x102a,
        "GameSir Cyclone 2 (2.4 GHz)",
        RECEIVER,
        Brand::Cyclone2,
    ),
    radio(
        0x3537,
        0x100b,
        "GameSir Cyclone 2 (2.4 GHz)",
        RECEIVER,
        Brand::Cyclone2,
    ),
    g7_pro(0x10c7, G7_PRO, CABLE),
    g7_pro(0x10c5, G7_PRO, CABLE),
    g7_pro(0x1032, G7_PRO, CABLE),
    g7_pro(0x10b7, G7_PRO, CABLE),
    g7_pro(0x1034, G7_PRO, CABLE),
    g7_pro(0x0913, G7_PRO, CABLE),
    g7_pro(0x10c8, G7_PRO_RECEIVER, RECEIVER),
    g7_pro(0x10c6, G7_PRO_RECEIVER, RECEIVER),
    g7_pro(0x1033, G7_PRO_RECEIVER, RECEIVER),
    g7_pro(0x10b9, G7_PRO_RECEIVER, RECEIVER),
    g7_pro(0x1035, G7_PRO_RECEIVER, RECEIVER),
    g7_pro(0x0914, G7_PRO_RECEIVER, RECEIVER),
    radio(
        0x3537,
        0x103e,
        "GameSir Super Nova, Tarantula Pro",
        RECEIVER,
        Brand::SuperNova,
    ),
    radio(0x20bc, 0x515c, "BEITONG KP40D", RECEIVER, Brand::Beitong),
    radio(
        0x0b05,
        0x1c92,
        "ASUS ROG Raikiri II (2.4 GHz)",
        RECEIVER,
        Brand::Raikiri,
    ),
    radio(0x0b05, 0x1c91, "ASUS ROG Raikiri II", CABLE, Brand::Raikiri),
    radio(
        0x413d,
        0x2104,
        "BIGBIG WON Rainbow 2 Pro, Black Shark",
        RECEIVER,
        Brand::Rainbow,
    ),
    radio(
        0x4131,
        0x3519,
        "LeadJoy Saber Plus",
        RECEIVER,
        Brand::LeadJoy,
    ),
    radio(
        0x0955,
        0x7214,
        "NVIDIA SHIELD Controller",
        CABLE,
        Brand::Shield,
    ),
];

impl Model {
    pub fn find(vid: u16, pid: u16, is_bluetooth: bool) -> Option<&'static Self> {
        MODELS.iter().find(|model| {
            let mut links = model.links.iter();
            (model.vid, model.pid) == (vid, pid)
                && links.any(|link| (*link == Link::Bluetooth) == is_bluetooth)
        })
    }

    /// Windows daje taki pad grom jako XInput.
    pub fn uses_xinput(&self) -> bool {
        match self.protocol {
            Protocol::Xbox(_) => true,
            Protocol::Radio(brand) => brand != Brand::Shield,
            Protocol::Sony(_) | Protocol::Nintendo(_) | Protocol::Steam(_) => false,
        }
    }
}
