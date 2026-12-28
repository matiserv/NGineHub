//! Urządzenia rozpoznawane po samym numerze USB. Odbiorników tu nie ma, bo nie
//! wiadomo, co za nimi stoi. Kierownice opisuje `WHEELS`. Źródła numerów są
//! w URZADZENIA.md.

use crate::gadget::Kind;

/// Kto i w jakim języku rozmawia z urządzeniem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// Obsługuje je silnik.
    HidPlusPlus,
    G300,
    G600,
    Centurion,
    AstroA50,
    G930,
    LegacyMouse,
    GamePanel,
    /// Znamy tylko nazwę, więc niczego nie wysyłamy.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Product {
    pub pid: u16,
    pub kind: Kind,
    pub name: &'static str,
    pub protocol: Protocol,
}

const fn product(pid: u16, kind: Kind, name: &'static str, protocol: Protocol) -> Product {
    Product {
        pid,
        kind,
        name,
        protocol,
    }
}

const fn legacy_mouse(pid: u16, name: &'static str) -> Product {
    product(pid, Kind::Mouse, name, Protocol::LegacyMouse)
}

const fn mouse(pid: u16, name: &'static str) -> Product {
    product(pid, Kind::Mouse, name, Protocol::HidPlusPlus)
}

const fn game_panel(pid: u16, name: &'static str) -> Product {
    product(pid, Kind::Keyboard, name, Protocol::GamePanel)
}

const fn keyboard(pid: u16, name: &'static str) -> Product {
    product(pid, Kind::Keyboard, name, Protocol::HidPlusPlus)
}

const fn headset(pid: u16, name: &'static str) -> Product {
    product(pid, Kind::Headset, name, Protocol::HidPlusPlus)
}

/// Słuchawki, z którymi rozmawiamy przez protokół Centurion.
const fn centurion(pid: u16, name: &'static str) -> Product {
    product(pid, Kind::Headset, name, Protocol::Centurion)
}

const fn named(pid: u16, kind: Kind, name: &'static str) -> Product {
    product(pid, kind, name, Protocol::Unknown)
}

pub static PRODUCTS: &[Product] = &[
    // Myszy z HID++ 2.0
    mouse(0xc07d, "Logitech G502"),
    mouse(0xc07e, "Logitech G402"),
    mouse(0xc07f, "Logitech G302"),
    mouse(0xc080, "Logitech G303"),
    mouse(0xc081, "Logitech G900"),
    mouse(0xc082, "Logitech G403 Wireless"),
    mouse(0xc083, "Logitech G403 Prodigy"),
    mouse(0xc084, "Logitech G203"),
    mouse(0xc085, "Logitech G PRO"),
    mouse(0xc086, "Logitech G903"),
    mouse(0xc087, "Logitech G703"),
    mouse(0xc088, "Logitech G Pro Wireless"),
    mouse(0xc08b, "Logitech G502 HERO"),
    mouse(0xc08c, "Logitech G PRO HERO"),
    mouse(0xc08d, "Logitech G502 LIGHTSPEED"),
    mouse(0xc08e, "Logitech MX518"),
    mouse(0xc08f, "Logitech G403 HERO"),
    mouse(0xc090, "Logitech G703 HERO"),
    mouse(0xc091, "Logitech G903 HERO"),
    mouse(0xc092, "Logitech G102/G203 LIGHTSYNC"),
    mouse(0xc093, "Logitech M500s"),
    mouse(0xc094, "Logitech PRO X SUPERLIGHT"),
    mouse(0xc095, "Logitech G502 X PLUS"),
    mouse(0xc096, "Logitech G705"),
    mouse(0xc097, "Logitech G303 Shroud Edition"),
    mouse(0xc098, "Logitech G502 X LIGHTSPEED"),
    mouse(0xc099, "Logitech G502 X"),
    mouse(0xc09a, "Logitech PRO 2 LIGHTSPEED"),
    mouse(0xc09b, "Logitech PRO X SUPERLIGHT 2"),
    mouse(0xc09d, "Logitech G102/G203 LIGHTSYNC"),
    mouse(0xc09f, "Logitech PRO X SUPERLIGHT 2c"),
    mouse(0xc0a0, "Logitech PRO X 2 DEX"),
    mouse(0xc0a4, "Logitech G305 X SUPERLIGHT"),
    mouse(0xc0a7, "Logitech G304 X LIGHTSPEED"),
    mouse(0xc0a8, "Logitech PRO X 2 SUPERSTRIKE"),
    mouse(0xc332, "Logitech G502 Proteus Spectrum"),
    // Myszy z własnymi raportami
    product(0xc246, Kind::Mouse, "Logitech G300", Protocol::G300),
    product(0xc24a, Kind::Mouse, "Logitech G600", Protocol::G600),
    // Myszy ze starszym HID++ 1.0 albo bez ustawień
    legacy_mouse(0xc041, "Logitech G5"),
    named(0xc042, Kind::Mouse, "Logitech G3"),
    legacy_mouse(0xc048, "Logitech G9"),
    named(0xc049, Kind::Mouse, "Logitech G5"),
    named(0xc051, Kind::Mouse, "Logitech G3"),
    legacy_mouse(0xc066, "Logitech G9x"),
    legacy_mouse(0xc249, "Logitech G9x MW3 Edition"),
    legacy_mouse(0xc068, "Logitech G500"),
    legacy_mouse(0xc06b, "Logitech G700"),
    legacy_mouse(0xc07c, "Logitech G700s"),
    legacy_mouse(0xc245, "Logitech G400"),
    named(0xc247, Kind::Mouse, "Logitech G100s"),
    legacy_mouse(0xc24c, "Logitech G400s"),
    legacy_mouse(0xc24e, "Logitech G500s"),
    // Klawiatury z HID++ 2.0
    keyboard(0xc32b, "Logitech G910 Orion Spark"),
    keyboard(0xc330, "Logitech G410"),
    keyboard(0xc331, "Logitech G810"),
    keyboard(0xc333, "Logitech G610"),
    keyboard(0xc335, "Logitech G910 Orion Spectrum"),
    keyboard(0xc336, "Logitech G213 Prodigy"),
    keyboard(0xc337, "Logitech G810"),
    keyboard(0xc338, "Logitech G610"),
    keyboard(0xc339, "Logitech G PRO"),
    keyboard(0xc33a, "Logitech G413"),
    keyboard(0xc33c, "Logitech G512/G513"),
    keyboard(0xc33e, "Logitech G915"),
    keyboard(0xc33f, "Logitech G815"),
    keyboard(0xc342, "Logitech G512 SE"),
    keyboard(0xc343, "Logitech G915 TKL"),
    keyboard(0xc347, "Logitech G715"),
    keyboard(0xc348, "Logitech G713"),
    keyboard(0xc351, "Logitech PRO X 60"),
    keyboard(0xc352, "Logitech PRO X TKL"),
    keyboard(0xc355, "Logitech G515 LIGHTSPEED TKL"),
    keyboard(0xc356, "Logitech G915 X LIGHTSPEED"),
    keyboard(0xc357, "Logitech G915 X LIGHTSPEED TKL"),
    keyboard(0xc358, "Logitech G515 TKL"),
    keyboard(0xc359, "Logitech G915 X"),
    keyboard(0xc35a, "Logitech G517 LIGHTSPEED TKL"),
    keyboard(0xc35b, "Logitech PRO X TKL Rapid"),
    keyboard(0xc361, "Logitech G316 X"),
    keyboard(0xc366, "Logitech G316"),
    keyboard(0xc363, "Logitech G515 Rapid TKL"),
    // Klawiatury z innymi protokołami. Gdy model zgłasza kilka urządzeń USB,
    // na liście jest jedno z nich.
    game_panel(0xc21c, "Logitech G13"),
    game_panel(0xc222, "Logitech G15"),
    game_panel(0xc225, "Logitech G11"),
    game_panel(0xc227, "Logitech G15 v2"),
    game_panel(0xc229, "Logitech G19"),
    game_panel(0xc22b, "Logitech G110"),
    game_panel(0xc22d, "Logitech G510"),
    game_panel(0xc22e, "Logitech G510"),
    game_panel(0xc248, "Logitech G105"),
    game_panel(0xc24d, "Logitech G710+"),
    // Słuchawki z HID++ 2.0
    headset(0x0a5b, "Logitech G933"),
    headset(0x0a5c, "Logitech G633"),
    headset(0x0a66, "Logitech G533"),
    headset(0x0a6d, "Logitech G433"),
    headset(0x0a87, "Logitech G935"),
    headset(0x0a89, "Logitech G635"),
    headset(0x0a9b, "Logitech G431"),
    headset(0x0a9c, "Logitech G432"),
    headset(0x0aa7, "Logitech G PRO"),
    headset(0x0aaa, "Logitech G PRO X"),
    headset(0x0ab5, "Logitech G733"),
    headset(0x0aba, "Logitech G PRO X Wireless"),
    headset(0x0ac4, "Logitech G535"),
    headset(0x0afb, "Logitech G PRO X 2"),
    headset(0x0afc, "Logitech G PRO X 2"),
    headset(0x0afe, "Logitech G733"),
    headset(0x0b1f, "Logitech G733"),
    // Słuchawki z protokołem Centurion
    centurion(0x0af7, "Logitech G PRO X 2 LIGHTSPEED"),
    centurion(0x0b18, "Logitech G522 LIGHTSPEED"),
    centurion(0x0b21, "Logitech G325 LIGHTSPEED"),
    centurion(0x0b45, "Logitech G PRO X 3 LIGHTSPEED"),
    // Słuchawki rozpoznawane tylko z nazwy
    named(0x0a15, Kind::Headset, "Logitech G35"),
    named(0x0a17, Kind::Headset, "Logitech G330"),
    product(0x0a1f, Kind::Headset, "Logitech G930", Protocol::G930),
    named(0x0a4d, Kind::Headset, "Logitech G430"),
    named(0x0b19, Kind::Headset, "Logitech G522 LIGHTSPEED"),
    product(
        0x0b1c,
        Kind::Headset,
        "Logitech ASTRO A50 Gen 5",
        Protocol::AstroA50,
    ),
    centurion(0x0b2e, "Logitech ASTRO A20 X USB"),
    centurion(0x0b35, "Logitech ASTRO A20 X LIGHTSPEED"),
    // Głośniki
    product(
        0x0a78,
        Kind::Speaker,
        "Logitech G560",
        Protocol::HidPlusPlus,
    ),
];

// WPIDs identify paired keyboards. Never grant a USB transport based on them.
pub const PAIRED_KEYBOARDS: &[(u16, &str)] = &[
    (0x400e, "Logitech K400"),
    (0x4024, "Logitech K400"),
    (0x404d, "Logitech K400 Plus"),
    (0x408a, "Logitech MX Keys"),
];

pub fn paired_keyboard(model: &str) -> Option<&'static str> {
    paired_name(model, Kind::Keyboard)
}

/// Display only. The receiver and slot still determine the USB connection.
pub fn paired_mouse(model: &str) -> Option<&'static str> {
    paired_name(model, Kind::Mouse)
}

fn paired_name(model: &str, kind: Kind) -> Option<&'static str> {
    if model.len() != 12 || !model.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut names = (0..12).step_by(4).filter_map(|start| {
        let id = u16::from_str_radix(&model[start..start + 4], 16).ok()?;
        PAIRED_KEYBOARDS
            .iter()
            .find(|(wpid, _)| *wpid == id)
            .map(|p| (Kind::Keyboard, p.1))
            .or_else(|| {
                Product::find(id)
                    .filter(|p| p.protocol == Protocol::HidPlusPlus)
                    .map(|p| (p.kind, p.name))
            })
    });
    let (found, name) = names.next()?;
    (found == kind && names.all(|n| n == (kind, name))).then_some(name)
}

#[test]
fn transport_tuple_does_not_promote_a_shared_receiver() {
    assert_eq!(paired_keyboard("B38240B0C352"), Some("Logitech PRO X TKL"));
    assert_eq!(paired_keyboard("404D00000000"), Some("Logitech K400 Plus"));
    assert_eq!(paired_keyboard("408A0000400E"), None);
    assert_eq!(paired_keyboard("0000C5470000"), None);
    assert_eq!(paired_mouse("4086C0900000"), Some("Logitech G703 HERO"));
    assert_eq!(paired_mouse("4099c0950000"), Some("Logitech G502 X PLUS"));
    for model in [
        "C090",
        "4086C09000xx",
        "C090C0950000",
        "408AC0900000",
        "0000C5470000",
        "0000C2490000",
    ] {
        assert_eq!(paired_mouse(model), None, "{model}");
    }
    for &(id, _) in PAIRED_KEYBOARDS {
        assert!(Product::find(id).is_none());
    }
}

impl Product {
    pub fn find(pid: u16) -> Option<&'static Self> {
        PRODUCTS.iter().find(|product| product.pid == pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Model;

    #[test]
    fn every_product_has_one_name_and_is_not_a_wheel() {
        for (n, product) in PRODUCTS.iter().enumerate() {
            let twin = |other: &Product| other.pid == product.pid;
            assert!(!PRODUCTS[..n].iter().any(twin), "{:04x}", product.pid);
            assert!(Model::of(product.pid).is_none());
            assert!(product.name.starts_with("Logitech "));
        }
    }
}
