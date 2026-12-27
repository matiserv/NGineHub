//! MSI w OpenRGB 1.1. Sterownik Mystic Light potrafił kiedyś trwale uszkodzić
//! kontroler płyty, więc dopuszczamy tylko detektory, które OpenRGB ma włączone,
//! i tylko na płycie, której dotyczą. Powody: docs/review-msi.md
use crate::adapters::UsbInstance;

const VID: u16 = 0x1462;
const PREFIX: &str = "msi mystic light ";

/// Jeden numer USB wielu nowych płyt. Zanim OpenRGB sprawdzi nazwę płyty,
/// wysyła jej pusty raport, więc nieznanej nie wolno mu nawet pokazać.
const SHARED: (u16, u16) = (0x0db0, 0x0076);
const SHARED_DETECTORS: [&str; 2] = ["common", "x870"];

/// W OpenRGB za przełącznikiem ENABLE_UNTESTED_MYSTIC_LIGHT, domyślnie
/// wyłączonym z powodu ryzyka uszkodzenia.
const UNTESTED: [&str; 13] = [
    "ms_3ea4", "ms_4459", "ms_7b10", "ms_7b94", "ms_7b96", "ms_7c42", "ms_7c70", "ms_7c85",
    "ms_7c88", "ms_7c89", "ms_7c96", "ms_7c99", "ms_905d",
];

/// Wbudowane klawiatury laptopów mimo nazwy podobnej do płyt głównych.
const LAPTOPS: [&str; 3] = ["ms_1562", "ms_1563", "ms_1564"];

/// Poza płytami i kartami. Monitor ma w OpenRGB dwa detektory tego samego
/// urządzenia, więc wybieramy ten, który pyta o jego układ diod.
const PERIPHERALS: [&str; 2] = [
    "msi monitor (gaming controller)",
    "msi vigor gk30 controller",
];

/// Płyty ze wspólnym numerem USB opisane w sterowniku 761-bajtowym.
const SHARED_BOARDS: [&str; 35] = [
    "MAG X870 TOMAHAWK WIFI (MS-7E51)",
    "MAG B850M MORTAR WIFI (MS-7E61)",
    "MPG B850I EDGE TI WIFI (MS-7E79)",
    "X870 GAMING PLUS WIFI (MS-7E47)",
    "B850 GAMING PLUS WIFI6E (MS-7E80)",
    "B850M GAMING PLUS WIFI6E (MS-7E81)",
    "MPG X870E CARBON WIFI (MS-7E49)",
    "Z890 GAMING PLUS WIFI (MS-7E34)",
    "X870E GAMING PLUS WIFI (MS-7E70)",
    "MAG X870E TOMAHAWK WIFI (MS-7E59)",
    "PRO B850-P WIFI (MS-7E56)",
    "B850M GAMING PLUS WIFI (MS-7E66)",
    "PRO X870E-P WIFI (MS-7E70)",
    "MPG X870I EDGE TI EVO WIFI (MS-7E50)",
    "B850 GAMING PLUS WIFI (MS-7E56)",
    "PRO X870-P WIFI (MS-7E47)",
    "MPG X870E EDGE TI WIFI (MS-7E59)",
    "MAG B850 TOMAHAWK MAX WIFI (MS-7E62)",
    "PRO B850M-P WIFI (MS-7E71)",
    "MAG Z890 TOMAHAWK WIFI (MS-7E32)",
    "MPG B850 EDGE TI WIFI (MS-7E62)",
    "PRO B850M-VC WIFI6E (MS-7E71)",
    "MAG B850 TOMAHAWK WIFI (MS-7E53)",
    "MEG Z890 UNIFY-X (MS-7E20)",
    "PRO X870E-S EVO WIFI (MS-7E86)",
    "MAG X870E GAMING MAX WIFI (MS-7E86)",
    "PRO Z890-P WIFI (MS-7E34)",
    "B850 GAMING PLUS WIFI PZ (MS-7E75)",
    "MAG X870E TOMAHAWK MAX WIFI PZ (MS-7E84)",
    "PRO B850M-A WIFI PZ (MS-7E78)",
    "B850MPOWER (MS-7E83)",
    "B840M GAMING WIFI6E (MS-7E76)",
    "PRO B850M-A WIFI (MS-7E66)",
    "PRO B850-S WIFI6E (MS-7E80)",
    "B850M GAMING WIFI (MS-7E82)",
];

/// Płyty ze wspólnym numerem USB opisane w sterowniku 185-bajtowym, który
/// rozpoznaje je po numerze modelu.
const SHARED_NUMBERS: [&str; 7] = [
    "(MS-7E12)",
    "(MS-7E16)",
    "(MS-7E24)",
    "(MS-7E26)",
    "(MS-7E27)",
    "(MS-7E28)",
    "(MS-7E30)",
];

/// Detektory, które w ogóle wolno włączyć. „MSI-RGB” pisze do układu SuperIO
/// na każdej płycie MSI, a ten sam układ steruje wentylatorami.
/// `name` jest zapisane małymi literami.
pub(super) fn enabled(name: &str) -> bool {
    if let Some(board) = name.strip_prefix(PREFIX) {
        return !UNTESTED.contains(&board) && !LAPTOPS.contains(&board);
    }
    name.starts_with("msi geforce ")
        || name.starts_with("msi radeon ")
        || PERIPHERALS.contains(&name)
}

/// Dane do katalogu pochodzą z tych samych list co rozpoznawanie.
pub fn msi_graphics_cards() -> impl Iterator<Item = &'static str> {
    include_str!("detectors.txt").lines().filter(|name| {
        (name.starts_with("MSI GeForce ") || name.starts_with("MSI Radeon "))
            && enabled(&name.to_ascii_lowercase())
    })
}

pub fn msi_motherboards() -> impl Iterator<Item = &'static str> {
    SHARED_BOARDS.into_iter()
}

/// Numer kontrolera może występować w kilku modelach. Trzymamy go poza
/// liczbą nazw handlowych, zachowując obie metody identyfikacji płyt.
pub fn msi_board_ids() -> impl Iterator<Item = String> {
    let dedicated = include_str!("detectors.txt").lines().filter_map(|name| {
        let code = name.strip_prefix("MSI Mystic Light MS_")?;
        enabled(&name.to_ascii_lowercase()).then(|| format!("MS-{code} ({VID:04X}:{code})"))
    });
    let (vid, pid) = SHARED;
    dedicated.chain(SHARED_NUMBERS.into_iter().map(move |number| {
        let code = number.trim_matches(['(', ')']);
        format!("{code} ({vid:04X}:{pid:04X})")
    }))
}

/// Płyta z tego komputera, o ile zrobiło ją MSI.
#[derive(Clone, Copy, Default)]
pub(super) struct Board {
    msi: bool,
    /// Wspólny numer USB należy na niej do znanego układu.
    shared: bool,
    native: bool,
}

impl Board {
    pub fn new((vendor, model): (&str, &str)) -> Self {
        let vendor = vendor.trim().to_ascii_lowercase();
        let model = model.trim();
        let msi = vendor == "msi" || vendor.starts_with("micro-star");
        Self {
            msi,
            native: msi && SHARED_BOARDS.contains(&model),
            shared: msi
                && (SHARED_BOARDS.contains(&model)
                    || SHARED_NUMBERS.iter().any(|number| model.ends_with(number))),
        }
    }

    /// Pozostałych detektorów ten warunek nie dotyczy.
    pub fn allows(self, detector: &str) -> bool {
        match detector.to_ascii_lowercase().strip_prefix(PREFIX) {
            Some(board) if SHARED_DETECTORS.contains(&board) => self.shared && !self.native,
            Some(_) => self.msi,
            None => true,
        }
    }
}

/// Shared 0076 alone also matches the older 185-byte controller.
pub fn msi_761<'a>(board: (&str, &str), usb: &'a [UsbInstance]) -> Option<&'a UsbInstance> {
    if !Board::new(board).native {
        return None;
    }
    let mut matched = usb.iter().filter(|u| (u.vid, u.pid) == SHARED);
    let device = matched.next()?;
    (matched.next().is_none() && !device.id.is_empty()).then_some(device)
}

/// Czy płyta ma kontroler, który włączony detektor obsłuży. Bez otwierania
/// urządzeń.
pub fn has_msi_rgb_board(board: (&str, &str), usb: &[UsbInstance]) -> bool {
    if Board::new(board).native {
        return msi_761(board, usb).is_some();
    }
    let board = Board::new(board);
    usb.iter().any(|usb| {
        if (usb.vid, usb.pid) == SHARED {
            return board.shared;
        }
        let name = format!("MSI Mystic Light MS_{:04X}", usb.pid);
        board.msi
            && usb.vid == VID
            && enabled(&name.to_ascii_lowercase())
            && include_str!("detectors.txt")
                .lines()
                .any(|line| line == name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAKER: &str = "Micro-Star International Co., Ltd.";

    fn detectors() -> impl Iterator<Item = &'static str> {
        include_str!("detectors.txt").lines()
    }

    fn on(name: &str) -> bool {
        enabled(&name.to_ascii_lowercase())
    }

    #[test]
    fn detectors_that_can_damage_a_board_stay_off() {
        let blocked: Vec<_> = detectors()
            .filter(|name| name.starts_with("MSI") && !on(name))
            .collect();
        let other = [
            "MSI 3-Zone Laptop",
            "MSI GE68HX Keyboard",
            "MSI GE68HX Lightbar",
            "MSI Keyboard MS_1565",
            "MSI Laptop Keyboard",
            "MSI Laptop Lightbar",
            "MSI Optix controller",
            "MSI-RGB",
        ];
        for name in other {
            assert!(blocked.contains(&name), "{name}");
        }
        for board in UNTESTED.iter().chain(&LAPTOPS) {
            let name = format!("{PREFIX}{board}");
            assert!(
                blocked.iter().any(|b| b.eq_ignore_ascii_case(&name)),
                "{name}"
            );
        }
        assert_eq!(blocked.len(), other.len() + UNTESTED.len() + LAPTOPS.len());
    }

    #[test]
    fn published_msi_ids_match_enabled_boards() {
        let ids: Vec<_> = msi_board_ids().collect();
        assert_eq!(ids.len(), 109 + SHARED_NUMBERS.len());
        for entry in ids {
            let (code, usb) = entry.split_once(' ').unwrap();
            let (vid, pid) = usb.trim_matches(['(', ')']).split_once(':').unwrap();
            let device = UsbInstance {
                vid: u16::from_str_radix(vid, 16).unwrap(),
                pid: u16::from_str_radix(pid, 16).unwrap(),
                id: "catalogue".into(),
            };
            assert!(
                has_msi_rgb_board((MAKER, &format!("({code})")), &[device]),
                "{entry}"
            );
        }
        assert!(msi_motherboards().all(|model| Board::new((MAKER, model)).shared));
        assert_eq!(msi_graphics_cards().count(), 123);
    }

    #[test]
    fn supported_detectors_are_on() {
        for name in [
            "MSI Mystic Light MS_7C02",
            "MSI Mystic Light MS_1720",
            "MSI Mystic Light Common",
            "MSI Vigor GK30 controller",
            "MSI Monitor (Gaming Controller)",
        ] {
            assert!(on(name) && detectors().any(|d| d == name), "{name}");
        }
        let cards = detectors().filter(|d| on(d) && d.contains("GeForce"));
        assert!(cards.count() > 50);
        assert!(!on("Gigabyte RGB Fusion 2 USB"));
    }

    #[test]
    fn board_detectors_need_a_matching_msi_board() {
        let old = Board::new((MAKER, "B450 TOMAHAWK MAX (MS-7C02)"));
        assert!(old.allows("MSI Mystic Light MS_7C02"));
        assert!(!old.allows("MSI Mystic Light Common"));
        let other = Board::new(("ASUSTeK COMPUTER INC.", "PRIME (MS-7E12)"));
        assert!(!other.allows("MSI Mystic Light MS_7C02"));
        assert!(!other.allows("MSI Mystic Light X870"));
        assert!(other.allows("MSI GeForce RTX 3080 12GB Gaming Z Trio LHR"));
        let native = Board::new((MAKER, "B850MPOWER (MS-7E83)"));
        assert!(!native.allows("MSI Mystic Light Common"));
        assert!(!native.allows("MSI Mystic Light X870"));
        {
            let known = "MAG X670E TOMAHAWK WIFI (MS-7E12)";
            let board = Board::new((MAKER, known));
            assert!(board.allows("MSI Mystic Light Common"), "{known}");
            assert!(board.allows("MSI Mystic Light X870"), "{known}");
        }
        // Ten sam numer modelu, ale wariant, którego OpenRGB nie opisuje.
        let variant = Board::new((MAKER, "PRO X870E-X WIFI (MS-7E70)"));
        assert!(!variant.allows("MSI Mystic Light Common"));
        assert!(!Board::default().allows("MSI Mystic Light MS_7C02"));
    }

    #[test]
    fn lights_are_promised_only_for_a_controller_openrgb_will_open() {
        let usb = |vid, pid| {
            [UsbInstance {
                vid,
                pid,
                id: "board".into(),
            }]
        };
        let old = (MAKER, "B450 TOMAHAWK MAX (MS-7C02)");
        assert!(has_msi_rgb_board(old, &usb(VID, 0x7c02)));
        assert!(!has_msi_rgb_board(old, &[]));
        // Niesprawdzona płyta, klawiatura laptopa i numer spoza listy.
        for pid in [0x7c42, 0x1562, 0x7fff] {
            assert!(!has_msi_rgb_board(old, &usb(VID, pid)), "{pid:04x}");
        }
        assert!(!has_msi_rgb_board(old, &usb(SHARED.0, SHARED.1)));
        let new = (MAKER, "MAG X870 TOMAHAWK WIFI (MS-7E51)");
        assert!(has_msi_rgb_board(new, &usb(SHARED.0, SHARED.1)));
        assert!(!has_msi_rgb_board(("Other", old.1), &usb(VID, 0x7c02)));
    }
}
