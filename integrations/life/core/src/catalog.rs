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

const fn mouse(pid: u16, name: &'static str) -> Product {
    product(pid, Kind::Mouse, name, Protocol::HidPlusPlus)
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
    named(0xc041, Kind::Mouse, "Logitech G5"),
    named(0xc042, Kind::Mouse, "Logitech G3"),
    named(0xc048, Kind::Mouse, "Logitech G9"),
    named(0xc049, Kind::Mouse, "Logitech G5"),
    named(0xc051, Kind::Mouse, "Logitech G3"),
    named(0xc066, Kind::Mouse, "Logitech G9x"),
    named(0xc068, Kind::Mouse, "Logitech G500"),
    named(0xc06b, Kind::Mouse, "Logitech G700"),
    named(0xc07c, Kind::Mouse, "Logitech G700s"),
    named(0xc245, Kind::Mouse, "Logitech G400"),
    named(0xc247, Kind::Mouse, "Logitech G100s"),
    named(0xc24c, Kind::Mouse, "Logitech G400s"),
    named(0xc24e, Kind::Mouse, "Logitech G500s"),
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
    keyboard(0xc355, "Logitech G515 LIGHTSPEED TKL"),
    keyboard(0xc356, "Logitech G915 X LIGHTSPEED"),
    keyboard(0xc358, "Logitech G515 TKL"),
    keyboard(0xc359, "Logitech G915 X"),
    keyboard(0xc363, "Logitech G515 Rapid TKL"),
    // Klawiatury z innymi protokołami. Gdy model zgłasza kilka urządzeń USB,
    // na liście jest jedno z nich.
    named(0xc21c, Kind::Keyboard, "Logitech G13"),
    named(0xc225, Kind::Keyboard, "Logitech G11/G15"),
    named(0xc227, Kind::Keyboard, "Logitech G15"),
    named(0xc229, Kind::Keyboard, "Logitech G19"),
    named(0xc22b, Kind::Keyboard, "Logitech G110"),
    named(0xc22d, Kind::Keyboard, "Logitech G510"),
    named(0xc22e, Kind::Keyboard, "Logitech G510"),
    named(0xc248, Kind::Keyboard, "Logitech G105"),
    named(0xc24d, Kind::Keyboard, "Logitech G710+"),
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
    named(0x0a1f, Kind::Headset, "Logitech G930"),
    named(0x0a4d, Kind::Headset, "Logitech G430"),
    named(0x0b19, Kind::Headset, "Logitech G522 LIGHTSPEED"),
    named(0x0b1c, Kind::Headset, "Logitech ASTRO A50"),
    named(0x0b2e, Kind::Headset, "Logitech ASTRO A20 X"),
    named(0x0b35, Kind::Headset, "Logitech ASTRO A20 X"),
    // Głośniki
    product(
        0x0a78,
        Kind::Speaker,
        "Logitech G560",
        Protocol::HidPlusPlus,
    ),
];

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
