//! Sprzęt Genesis i sposób jego rozpoznawania.
//! Źródła i ograniczenia są w docs/review-genesis.md.

use ngine_core::{
    device::MouseButton,
    protocols::compx::{self, Transport},
};
use ngine_ui::DeviceKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    ZirconXiii,
    Zircon500,
    Xenon770,
    Xenon200,
    Thor300,
    Thor303,
    Thor404,
    BatteryVoltage,
    BatteryPercent,
    /// Znamy model, ale nie sprawdzony sposób zmiany jego ustawień.
    RecognisedOnly,
}

/// Do kogo należy numer USB. Od tego zależy, co wolno napisać w panelu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Genesis,
    /// Numer mają też inne marki. Model potwierdza dopiero protokół.
    Shared,
    /// Numer mają też inne marki, a rozróżnia je tylko nazwa produktu USB.
    /// Bez tego tekstu w nazwie nie łączymy się z urządzeniem.
    SharedByName(&'static str),
}

/// Mysz podłączona kablem do ładowania ma w systemie także odbiornik.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Cable,
    Receiver,
}

pub struct Model {
    pub vid: u16,
    pub pid: u16,
    pub kind: DeviceKind,
    /// `None`, gdy znamy tylko numer. Panel pokazuje wtedy nazwę z USB.
    pub name: Option<&'static str>,
    pub owner: Owner,
    pub link: Link,
    pub protocol: Protocol,
}

impl Model {
    pub fn find(vid: u16, pid: u16) -> Option<&'static Self> {
        MODELS
            .iter()
            .find(|model| (model.vid, model.pid) == (vid, pid))
    }

    const fn owned_by(self, owner: Owner) -> Self {
        Self { owner, ..self }
    }

    const fn receiver(self) -> Self {
        Self {
            link: Link::Receiver,
            ..self
        }
    }

    const fn using(self, protocol: Protocol) -> Self {
        Self { protocol, ..self }
    }
}

const fn model((vid, pid): (u16, u16), kind: DeviceKind, name: Option<&'static str>) -> Model {
    Model {
        vid,
        pid,
        kind,
        name,
        owner: Owner::Genesis,
        link: Link::Cable,
        protocol: Protocol::RecognisedOnly,
    }
}

const fn keyboard(usb: (u16, u16), name: &'static str) -> Model {
    model(usb, DeviceKind::Keyboard, Some(name))
}

const fn mouse(usb: (u16, u16), name: &'static str) -> Model {
    model(usb, DeviceKind::Mouse, Some(name))
}

const fn unnamed_mouse(pid: u16) -> Model {
    model((0x331a, pid), DeviceKind::Mouse, None)
}

const fn headset(usb: (u16, u16), name: &'static str) -> Model {
    model(usb, DeviceKind::Headset, Some(name))
}

const fn microphone(usb: (u16, u16), name: &'static str) -> Model {
    model(usb, DeviceKind::Microphone, Some(name))
}

const ZIRCON_XIII_NAME: &str = "Zircon XIII";
const ZIRCON_500: &str = "Zircon 500";
const ZIRCON_660_PRO: &str = "Zircon 660 Pro";
const ZIRCON_880_PRO: &str = "Zircon 880 Pro 8K";

pub static MODELS: &[Model] = &[
    keyboard((0x331a, 0x500e), "Thor 303 TKL").using(Protocol::Thor303),
    keyboard((0x331a, 0x501c), "Thor 404 TKL").using(Protocol::Thor404),
    keyboard((0x331a, 0x501b), "Thor 404 TKL").using(Protocol::Thor404),
    keyboard((0x258a, 0x0090), "Thor 300 RGB")
        .owned_by(Owner::SharedByName("thor 300"))
        .using(Protocol::Thor300),
    keyboard((0x258a, 0x001f), "Thor 300").owned_by(Owner::Shared),
    keyboard((0x30fa, 0x2350), "Thor 210 RGB").owned_by(Owner::Shared),
    // Bez kolorów z programu. Widać je tylko w trybie statycznym, a jego
    // włączenie bezpowrotnie zastępuje efekt zapisany w klawiaturze.
    keyboard((0x331a, 0x5020), "Thor 230"),
    keyboard((0x331a, 0x501f), "Thor 230 Lite"),
    keyboard((0x331a, 0x500d), "Thor 303"),
    keyboard((0x331a, 0x5019), "Thor 303"),
    keyboard((0x331a, 0x5018), "Thor 303 TKL"),
    keyboard((0x331a, 0x5035), "Thor 404"),
    keyboard((0x331a, 0x5006), "Thor 660"),
    mouse((0x25a7, 0xfa7b), ZIRCON_XIII_NAME)
        .owned_by(Owner::Shared)
        .using(Protocol::ZirconXiii),
    mouse((0x25a7, 0xfa7c), ZIRCON_XIII_NAME)
        .owned_by(Owner::Shared)
        .receiver()
        .using(Protocol::ZirconXiii),
    mouse((0x248a, 0x5b2e), ZIRCON_500)
        .owned_by(Owner::Shared)
        .using(Protocol::Zircon500),
    mouse((0x248a, 0x5b2f), ZIRCON_500)
        .owned_by(Owner::Shared)
        .receiver()
        .using(Protocol::Zircon500),
    mouse((0x331a, 0x5024), ZIRCON_500).using(Protocol::Zircon500),
    mouse((0x258a, 0x0027), "Xenon 770")
        .owned_by(Owner::Shared)
        .using(Protocol::Xenon770),
    mouse((0x258a, 0x1007), "Xenon 200")
        .owned_by(Owner::Shared)
        .using(Protocol::Xenon200),
    mouse((0x331a, 0x503c), "Zircon 500 G2")
        .receiver()
        .using(Protocol::BatteryVoltage),
    mouse((0x331a, 0x502d), "Zircon 660")
        .receiver()
        .using(Protocol::BatteryVoltage),
    mouse((0x331a, 0x5031), ZIRCON_660_PRO),
    mouse((0x331a, 0x502e), ZIRCON_660_PRO)
        .receiver()
        .using(Protocol::BatteryVoltage),
    mouse((0x331a, 0x5032), ZIRCON_880_PRO).using(Protocol::BatteryPercent),
    mouse((0x331a, 0x503f), ZIRCON_880_PRO)
        .receiver()
        .using(Protocol::BatteryPercent),
    mouse((0x331a, 0x5009), "Krypton 510"),
    mouse((0x331a, 0x501a), "Xenon 220 G2"),
    unnamed_mouse(0x5001),
    unnamed_mouse(0x5002),
    unnamed_mouse(0x5008),
    unnamed_mouse(0x550b),
    unnamed_mouse(0x5519),
    headset((0x331a, 0x5025), "Neon 764 Black"),
    headset((0x331a, 0x5026), "Neon 764 White"),
    headset((0x331a, 0x5048), "Neon XV"),
    headset((0x0bda, 0x87c7), "Toron 706").owned_by(Owner::Shared),
    headset((0x28f8, 0x0001), "HX88").owned_by(Owner::SharedByName("hx88")),
    microphone((0x331a, 0x503a), "Radium 250"),
    microphone((0x331a, 0x5027), "Radium 350D"),
    microphone((0x35de, 0x000c), "Radium 600 G2").owned_by(Owner::Shared),
];

/// Pod tymi samymi numerami USB są też myszy Pulsar, Lamzu, Redragon i AJAZZ.
/// Każda podaje inną parę `cid` i `mids`.
pub static ZIRCON_XIII: &[compx::Model] = &[compx::Model {
    name: ZIRCON_XIII_NAME,
    cid: 0x0e,
    mids: &[0x02],
    transport: Transport::Feature,
    highest_dpi: 26_000,
    dpi_stages: 8,
    highest_rate: 1000,
    main_lighting: true,
    // Miejsca czwartego i piątego przycisku są zamienione, a szóste jest puste.
    buttons: &[
        (MouseButton::Left, 0),
        (MouseButton::Right, 1),
        (MouseButton::Middle, 2),
        (MouseButton::Extra(4), 4),
        (MouseButton::Extra(5), 3),
        (MouseButton::Extra(6), 5),
        (MouseButton::Extra(7), 7),
    ],
}];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_usb_number_leads_to_exactly_one_model() {
        let mut seen = HashSet::new();
        for model in MODELS {
            assert!(seen.insert((model.vid, model.pid)), "{:?}", model.name);
        }
    }

    #[test]
    fn only_the_vendor_of_genesis_is_trusted_without_a_check() {
        for model in MODELS {
            let own = model.vid == 0x331a;
            assert_eq!(own, model.owner == Owner::Genesis, "{:?}", model.name);
        }
        // Pożyczony numer Apple i nieznany odbiornik Compx.
        assert!(Model::find(0x05ac, 0x024f).is_none());
        assert!(Model::find(0x331a, 0x1007).is_none());
    }
}
