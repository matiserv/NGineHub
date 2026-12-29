//! Tabela protokołów: po czym je poznać, co znaczą polecenia i gdzie leżą dane
//! prywatne. Same dane, żadnych wyjątków w kodzie.
//!
//! Pozycje liczymy tak jak w `hidapi` i w raporcie: zero to numer raportu, a gdy
//! raport go nie ma, stoi tam zero. Opis polecenia jest po angielsku, bo czyta
//! go osoba poprawiająca program.
//!
//! Zasady dopisywania:
//!
//! - Pokazywać wolno tylko bajty, które zna kod w repozytorium: `Keep` podaje,
//!   ile ich jest od początku, a `Only`, gdzie leżą. Reszta znika, chyba że to
//!   same zera.
//! - Ukrywać wolno na podstawie słabszych poszlak niż pokazywać. Dlatego rodzaj,
//!   numer, długość i `marks` ograniczają tylko pokazywanie: polecenie, które się
//!   w nich nie zgadza, nadal ukrywa to, co ukrywa jego reguła.
//! - Czego nie ma w tabeli, to decyzja użytkownika albo, gdy nie da się wykluczyć
//!   klawiszy, zakaz.
//! - Wyjątek dla marki opisuje konkretny mechanizm, nie sam numer producenta.

use super::Reason::{self, Buttons, Lights, Macro, Memory, Name, Picture, Serial, Unknown};
use crate::trace::Kind::{self, GetFeature, Read, SetFeature, Write};

pub(super) struct Protocol {
    pub name: &'static str,
    /// Plik, z którego pochodzi opis. Test sprawdza, że istnieje.
    #[cfg_attr(not(test), expect(dead_code))]
    pub source: &'static str,
    pub models: Models,
    /// Strona HID i funkcja kolekcji. Puste, gdy wystarcza sam kształt raportu.
    pub usages: &'static [(u16, Option<u16>)],
    /// Bez tego to na pewno inny protokół, więc nie ma podstaw nawet do
    /// ukrywania. Zwykle puste, a każdy wyjątek ma powód w teście.
    pub proof: &'static [Test],
    /// Którędy idą polecenia.
    pub asks: &'static [Kind],
    /// Numery raportów z poleceniami. Puste oznacza dowolny.
    pub ids: &'static [u8],
    /// Długość polecenia razem z numerem raportu.
    pub length: Option<usize>,
    /// Suma kontrolna: od, do (koniec nie należy). Znika razem z każdym innym
    /// bajtem, bo zdradza, jaki był.
    pub sum: Option<(usize, usize)>,
    /// Co jeszcze musi się zgadzać, żeby polecenie wolno było pokazać.
    pub marks: &'static [Test],
    /// Pytanie, którego nie da się odróżnić od zdarzenia, nie ma odpowiedzi.
    pub answerable: &'static [Test],
    pub answers: &'static [Answer],
    /// GET_REPORT, w którym sam numer raportu mówi, o co chodzi.
    pub is_direct: bool,
    pub index: Option<&'static Index>,
    pub rules: &'static [Rule],
    /// Polecenia, których nie ma na liście.
    pub otherwise: Treat,
}

pub(super) enum Models {
    /// Ten sam układ ma wiele marek, więc decyduje kształt raportu.
    Any,
    Vendors(&'static [u16]),
    Of(u16, &'static [u16]),
    List(&'static [(u16, u16)]),
}

impl Models {
    pub fn has(&self, (vid, pid): (u16, u16)) -> bool {
        match self {
            Self::Any => true,
            Self::Vendors(all) => all.contains(&vid),
            Self::Of(vendor, all) => *vendor == vid && all.contains(&pid),
            Self::List(all) => all.contains(&(vid, pid)),
        }
    }
}

/// Odpowiedź, która dowodzi związku z pytaniem.
pub(super) struct Answer {
    pub by: Kind,
    pub marks: &'static [Test],
    pub echo: &'static [Echo],
    /// Zastępuje to, co o odpowiedzi mówi reguła polecenia.
    pub treat: Option<Treat>,
}

/// Bajt pytania, który wraca w odpowiedzi.
pub(super) struct Echo {
    pub ask: usize,
    pub reply: usize,
    pub mask: u8,
    /// HyperX odpowiada numerem o jeden większym.
    pub plus: u8,
}

/// Urządzenie ma własną tabelę funkcji. Miejsce w niej poznajemy z odpowiedzi
/// na pytanie o stały numer funkcji.
pub(super) struct Index {
    pub when: &'static [Test],
    /// Które urządzenie za odbiornikiem.
    pub unit: usize,
    pub slot: usize,
    /// Numer funkcji w pytaniu, starszy bajt pierwszy.
    pub asked: usize,
    pub answered: usize,
}

pub(super) struct Rule {
    pub what: &'static str,
    pub when: &'static [Test],
    pub ask: Treat,
    pub reply: Treat,
    /// Znane polecenie świateł bez numeru klawisza. Efekt reagujący na klawisze
    /// wysyła je po naciśnięciu, więc wtedy znika, a jego chwila jest
    /// zaokrąglona.
    pub is_light: bool,
}

/// Bajtu, którego nie ma, nie spełnia żaden warunek.
pub(super) enum Test {
    By(Kind),
    Is(usize, u8),
    Any(usize, &'static [u8]),
    /// Od, do, włącznie.
    Range(usize, u8, u8),
    /// Bajt po nałożeniu maski.
    Bits(usize, u8, u8),
    /// Choć jeden z tych bitów jest zapalony.
    Lit(usize, u8),
    /// Suma wszystkich bajtów.
    Sum(u8),
    /// Długość razem z numerem raportu.
    Long(usize),
    /// Stały numer funkcji, na którą wskazuje miejsce z `Index`.
    Feature(u16),
    /// Nie wiadomo, jaka to funkcja, bo nie widzieliśmy pytania o nią.
    Unmapped,
    /// Cały odczyt mieści się w tym zakresie pamięci. Koniec nie należy.
    Inside(&'static Span, u16, u16),
    /// Choć jeden bajt odczytu leży w tym zakresie.
    Touches(&'static Span, u16, u16),
}

/// Gdzie w poleceniu stoi adres i długość.
#[derive(PartialEq, Eq)]
pub(super) struct Span {
    pub address: usize,
    pub is_big: bool,
    pub size: usize,
}

/// Pamięć urządzenia, w której znamy tylko niektóre adresy.
#[derive(PartialEq, Eq)]
pub(super) struct Map {
    pub span: &'static Span,
    /// Gdzie w poleceniu zaczynają się dane.
    pub data: usize,
    /// Od, do. Koniec nie należy.
    pub known: &'static [(usize, usize)],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Treat {
    /// Znamy tyle bajtów od początku, razem z numerem raportu.
    Keep(usize),
    /// Znamy tylko te miejsca: od, do (koniec nie należy). Powód dotyczy tego, co
    /// stoi za ostatnim. `Unknown` znika tylko wtedy, gdy nie jest zerem.
    Only(&'static [(usize, usize)], Reason),
    /// Blok pamięci. Zostają bajty spod znanych adresów.
    Known(&'static Map),
    /// Niczego nie wiemy, więc decyduje użytkownik.
    Offer,
    /// Zasłania te pola: od, do (koniec nie należy).
    Mask(&'static [(usize, usize)], Reason),
    /// Zostaje tyle bajtów od początku.
    Cut(usize, Reason),
    Drop(Reason),
}

use Test::*;
use Treat::*;

/// Tyle bajtów polecenia i odpowiedzi zna nasz kod.
const fn keep(what: &'static str, when: &'static [Test], known: usize) -> Rule {
    both(what, when, Keep(known))
}

const fn only(
    what: &'static str,
    when: &'static [Test],
    places: &'static [(usize, usize)],
) -> Rule {
    both(what, when, Only(places, Unknown))
}

/// Polecenie, którego potwierdzenie nic nie wnosi albo nie powtarza dość, żeby
/// odróżnić je od klawisza.
const fn tell(what: &'static str, when: &'static [Test], known: usize) -> Rule {
    hide(what, when, Keep(known), Drop(Reason::NoRequest))
}

const fn light(what: &'static str, when: &'static [Test], treat: Treat) -> Rule {
    Rule {
        is_light: true,
        ..both(what, when, treat)
    }
}

const fn offer(what: &'static str, when: &'static [Test]) -> Rule {
    both(what, when, Offer)
}

/// To samo w obie strony: urządzenie często odsyła zapisane dane.
const fn both(what: &'static str, when: &'static [Test], treat: Treat) -> Rule {
    hide(what, when, treat, treat)
}

const fn hide(what: &'static str, when: &'static [Test], ask: Treat, reply: Treat) -> Rule {
    Rule {
        what,
        when,
        ask,
        reply,
        is_light: false,
    }
}

const fn same(at: usize) -> Echo {
    Echo {
        ask: at,
        reply: at,
        mask: 0xff,
        plus: 0,
    }
}

const fn moved(ask: usize, reply: usize) -> Echo {
    Echo {
        ask,
        reply,
        mask: 0xff,
        plus: 0,
    }
}

const fn answer(by: Kind, echo: &'static [Echo]) -> Answer {
    Answer {
        by,
        marks: &[],
        echo,
        treat: None,
    }
}

/// Wspólna część większości wpisów.
const PLAIN: Protocol = Protocol {
    name: "",
    source: "",
    models: Models::List(&[]),
    usages: &[],
    proof: &[],
    asks: &[Write],
    ids: &[0],
    length: None,
    sum: None,
    marks: &[],
    answerable: &[],
    answers: &[],
    is_direct: false,
    index: None,
    rules: &[],
    otherwise: Offer,
};

// These devices multiplex settings, serials, frame buffers or profile data
// on a vendor collection. No payload is public unless a more precise rule
// documents its complete meaning. Report number and byte count remain useful.
const fn private_reports(name: &'static str, source: &'static str, models: Models) -> Protocol {
    Protocol {
        name,
        source,
        models,
        asks: &[SetFeature, Write],
        ids: &[],
        is_direct: true,
        otherwise: Drop(Memory),
        ..PLAIN
    }
}

static MSI_761: Protocol = private_reports(
    "MSI Mystic Light 761",
    "integrations/msi/src/native.rs",
    Models::Of(0x0db0, &[0x0076]),
);
static CM_NATIVE: Protocol = private_reports(
    "Cooler Master keyboard",
    "integrations/coolermaster/src/keyboard.rs",
    Models::Of(0x2516, &[0x0069, 0x0157, 0x0159, 0x016b, 0x016d]),
);
static ROCCAT_AIR: Protocol = private_reports(
    "Roccat XP Air",
    "integrations/roccat/src/protocols/xp_air.rs",
    Models::Of(0x1e7d, &[0x2cb2, 0x2cb6]),
);
static ROCCAT_AUDIO: Protocol = private_reports(
    "Roccat wireless and audio",
    "integrations/roccat/src/protocols/extra.rs",
    Models::Of(
        0x1e7d,
        &[
            0x3a34, 0x3a37, 0x3a3b, 0x3a56, 0x3a3f, 0x2cb8, 0x2cab, 0x2ca6,
        ],
    ),
);
static RAZER_AUDIO: Protocol = private_reports(
    "Razer audio bridge",
    "integrations/razer/src/settings/audio.rs",
    Models::Of(
        0x1532,
        &[
            0x0550, 0x0552, 0x054e, 0x052c, 0x0542, 0x0543, 0x051a, 0x051c, 0x051e, 0x0528, 0x0520,
            0x053b, 0x053c, 0x0584, 0x0533, 0x0536, 0x0539, 0x053a, 0x0555, 0x0583, 0x0592, 0x0593,
            0x0a61, 0x0a64, 0x0a68, 0x0a6c, 0x0a81, 0x05b9, 0x05ab, 0x05ad, 0x059f, 0x0574, 0x0a02,
        ],
    ),
);
static LOGITECH_AUDIO: Protocol = private_reports(
    "Logitech headset",
    "integrations/life/device/src/audio.rs",
    Models::Of(0x046d, &[0x0a1f, 0x0b1c]),
);
static CENTURION: Protocol = private_reports(
    "Logitech Centurion",
    "integrations/life/device/src/centurion.rs",
    Models::Of(0x046d, &[0x0b2e, 0x0b35, 0x0af7, 0x0b18, 0x0b21, 0x0b45]),
);
static PULSAR_PRO: Protocol = private_reports(
    "Pulsar Pro profiles",
    "integrations/aim/src/protocols/pro.rs",
    Models::Of(0x3710, &[0x5405, 0x7401]),
);
static AULA_RADIO: Protocol = private_reports(
    "AULA F99 receiver",
    "integrations/via/src/native.rs",
    Models::Of(0x3554, &[0xfa09]),
);
static SHARK_KEYBOARD: Protocol = private_reports(
    "Attack Shark keyboard",
    "integrations/via/src/feature/shark.rs",
    Models::Of(0x3151, &[0x502d, 0x4015]),
);
static GLORIOUS_BOARD: Protocol = Protocol {
    usages: &[(0xffff, Some(2)), (0xff01, Some(1))],
    ..private_reports(
        "Glorious keyboard profiles",
        "integrations/via/src/feature.rs",
        Models::Vendors(&[0x320f, 0x342d, 0x3794]),
    )
};
static GEARHUB: Protocol = private_reports(
    "GearHub profiles",
    "integrations/aim/src/protocols/gearhub.rs",
    Models::Of(
        0x3151,
        &[0x4026, 0x402d, 0x5007, 0x402c, 0x5043, 0x5045, 0x503c],
    ),
);
static GLORIOUS_I: Protocol = private_reports(
    "Glorious Model I",
    "integrations/aim/src/protocols/model_i.rs",
    Models::Of(0x22d4, &[0x1503]),
);
static GLORIOUS_RADIO: Protocol = private_reports(
    "Glorious radio",
    "integrations/aim/src/protocols/radio.rs",
    Models::Of(
        0x258a,
        &[
            0x2011, 0x2022, 0x2013, 0x2024, 0x2012, 0x2023, 0x2014, 0x2025, 0x2015, 0x2027, 0x2018,
            0x2031, 0x2019, 0x2033, 0x201a, 0x2034, 0x201d, 0x2039, 0x201b, 0x2035, 0x201c, 0x2036,
        ],
    ),
);
static RETRO: Protocol = private_reports(
    "8BitDo Retro",
    "integrations/aim/src/protocols/retro.rs",
    Models::Of(0x2dc8, &[0x5206]),
);
static BLOODY: Protocol = private_reports(
    "A4Tech Bloody",
    "integrations/aim/src/protocols/bloody.rs",
    Models::Of(0x09da, &[0xfa38]),
);
static HECATE: Protocol = private_reports(
    "HECATE profile",
    "integrations/aim/src/protocols/hecate.rs",
    Models::Of(0x320f, &[0x706b, 0x706e]),
);
static HOLTEK: Protocol = private_reports(
    "Holtek mouse profiles",
    "integrations/aim/src/protocols/holtek.rs",
    Models::Of(0x04d9, &[0xfc7a, 0xfc61, 0xfc4d, 0xfc5e, 0xfc5f]),
);
static ENDGAME_OT: Protocol = private_reports(
    "Endgame OT",
    "integrations/aim/src/protocols/ot.rs",
    Models::Of(0x3367, &[0x1903, 0x1905, 0x1906]),
);

// Unknown Endgame revisions can still carry assignments on A0/A1. The
// OP1we and XM2we CompX protocol uses report 08 and remains independent.
static ENDGAME_OTHER: Protocol = Protocol {
    name: "Endgame profile fallback",
    source: "integrations/aim/src/protocols/endgame.rs",
    models: Models::Vendors(&[0x3367]),
    asks: &[SetFeature, Write],
    ids: &[0xa0, 0xa1],
    is_direct: true,
    otherwise: Drop(Buttons),
    ..PLAIN
};

/// Kolejność ma znaczenie tylko wtedy, gdy dwa wpisy przyjmują ten sam raport.
pub(super) static TABLE: &[&Protocol] = &[
    &MSI_761,
    &CM_NATIVE,
    &ROCCAT_AIR,
    &ROCCAT_AUDIO,
    &RAZER_AUDIO,
    &LOGITECH_AUDIO,
    &CENTURION,
    &PULSAR_PRO,
    &AULA_RADIO,
    &SHARK_KEYBOARD,
    &GEARHUB,
    &GLORIOUS_I,
    &GLORIOUS_RADIO,
    &RETRO,
    &BLOODY,
    &HECATE,
    &HOLTEK,
    &ENDGAME_OT,
    &HIDPP,
    &G300,
    &G600,
    &GAMEPANEL,
    &RAZER,
    &LINK_HUB,
    &LINK_LCD,
    &CORSAIR_MODERN,
    &BRAGI,
    &NXP,
    &COMPX,
    &AK820_TFT,
    &AK820_CONTROL,
    &AK820_EVISION,
    &SONIX,
    &VIA,
    &WOOTING,
    &DELTA_S,
    &STRIX_GO,
    &THOR_230,
    &VIRO,
    &ASUS,
    &STEEL_CABLE,
    &STEEL_RADIO,
    &STEEL_OLDER,
    &STEEL_RIVAL_3,
    &STEEL_PRIME,
    &STEEL_650,
    &STEEL_HEADSETS,
    &APEX_PRO_SETTINGS,
    &STEEL_KEYBOARDS,
    &HYPERX,
    &PULSAR,
    &LAMZU,
    &GLORIOUS,
    &XENON_770,
    &ZIRCON_500,
    &ENDGAME_4K,
    &ENDGAME,
    &ENDGAME_OTHER,
    &EVISION,
    &ROCCAT,
    &K9,
    &DP_ONE,
    &GSKY,
    // Shared vendor collections. Retain the more precise Dark Project rules above.
    &GLORIOUS_BOARD,
    &WITMOD,
    &KD3B,
];

/// Funkcja HID++ i numer jej polecenia. Znak programu w dolnej połowie bajtu
/// nie ma znaczenia.
macro_rules! hidpp {
    ($feature:literal, $($call:literal)|+) => {
        const {
            const CALLS: &[u8] = &[$($call),+];
            const ALL: [u8; 16 * CALLS.len()] = calls(CALLS);
            &[Feature($feature), Any(3, &ALL)]
        }
    };
}

/// Wszystkie bajty z tymi numerami poleceń w górnej połowie.
const fn calls<const N: usize>(calls: &[u8]) -> [u8; N] {
    let mut all = [0; N];
    let mut n = 0;
    while n < N {
        all[n] = calls[n / 16] << 4 | (n % 16) as u8;
        n += 1;
    }
    all
}

/// Kod: `core/src/hidpp.rs`, `device/src/hidpp.rs`, `device/src/gadget.rs`
/// i `device/src/gadget/onboard.rs`.
static HIDPP: Protocol = Protocol {
    name: "HID++ 2.0",
    source: "integrations/life/device/src/gadget.rs",
    models: Models::Vendors(&[0x046d]),
    usages: &[(0xff00, None), (0xff43, None)],
    proof: &[Any(0, &[0x10, 0x11, 0x12])],
    ids: &[0x10, 0x11, 0x12],
    // Zdarzenia, także klawisze G, mają w miejscu znaku programu zero.
    answerable: &[Lit(3, 0x0f)],
    answers: &[
        answer(Read, &[same(1), same(2), same(3)]),
        // Odmowa w HID++ 2.0 i 1.0.
        Answer {
            by: Read,
            marks: &[Any(2, &[0xff, 0x8f])],
            echo: &[same(1), moved(2, 3), moved(3, 4)],
            treat: Some(Keep(6)),
        },
    ],
    index: Some(&Index {
        when: &[Is(2, 0), Bits(3, 0xf0, 0)],
        unit: 1,
        slot: 2,
        asked: 4,
        answered: 4,
    }),
    rules: &[
        keep("feature lookup or ping", &[Is(2, 0)], 7),
        // Rejestry HID++ 1.0. Odbiornik podaje w nich numery i nazwy
        // sparowanych urządzeń.
        both("receiver register", &[Range(2, 0x80, 0xff)], Drop(Serial)),
        // Odpowiedź ma w bajtach 5–8 numer egzemplarza, a dalej cechy, z
        // których znamy tylko numery modelu.
        hide(
            "device information",
            hidpp!(0x0003, 0),
            Keep(4),
            Mask(&[(5, 11), (17, 20)], Serial),
        ),
        keep("firmware version", hidpp!(0x0003, 1), 10),
        both("device information", &[Feature(0x0003)], Drop(Serial)),
        keep("name length or type", hidpp!(0x0005, 0 | 2), 5),
        both("device name", &[Feature(0x0005)], Drop(Name)),
        // Tych funkcji nasz kod nie używa. Wiemy tylko, że niosą nazwę, numer
        // egzemplarza albo przypisania, a do ukrycia to wystarcza.
        both("friendly name", &[Feature(0x0007)], Drop(Name)),
        both("unique identifier", &[Feature(0x0021)], Drop(Serial)),
        both("names of paired computers", &[Feature(0x1815)], Drop(Name)),
        both("saved button map", &[Feature(0x1c00)], Drop(Buttons)),
        both("saved profiles", &[Feature(0x8101)], Drop(Memory)),
        keep("battery", hidpp!(0x1000, 0), 7),
        keep("battery", hidpp!(0x1001, 0), 7),
        keep("battery", hidpp!(0x1004, 0 | 1), 7),
        keep("battery", hidpp!(0x1f20, 0), 7),
        keep("DPI", hidpp!(0x2201, 1), 20),
        keep("DPI", hidpp!(0x2201, 2 | 3), 7),
        keep("DPI", hidpp!(0x2202, 1), 7),
        keep("DPI", hidpp!(0x2202, 2), 20),
        only("DPI", hidpp!(0x2202, 5), &[(0, 7), (9, 11), (13, 14)]),
        keep("DPI", hidpp!(0x2202, 6), 10),
        keep("button list", hidpp!(0x1b04, 0), 5),
        only("button list", hidpp!(0x1b04, 1), &[(0, 6), (8, 9)]),
        // Zostaje numer przycisku i znacznik przejęcia, bez nowej funkcji.
        both("button capture", &[Feature(0x1b04)], Cut(7, Buttons)),
        keep("G keys", hidpp!(0x8010, 0 | 2), 5),
        keep("M keys", hidpp!(0x8020, 0 | 1), 5),
        only("brightness", hidpp!(0x8040, 0), &[(0, 6), (7, 10)]),
        keep("brightness", hidpp!(0x8040, 1 | 2), 6),
        keep("polling rate", hidpp!(0x8060, 0 | 1 | 2), 5),
        keep("polling rate", hidpp!(0x8061, 1 | 2 | 3), 6),
        light("lighting", hidpp!(0x8070, 0 | 1 | 2 | 3 | 8 | 14), Keep(17)),
        light("lighting", hidpp!(0x8071, 0 | 1 | 5 | 7), Keep(17)),
        keep("key light list", hidpp!(0x8080, 0 | 1), 6),
        light("key lights shown", hidpp!(0x8080, 5), Keep(4)),
        both("key lights", &[Feature(0x8080)], Cut(4, Lights)),
        keep("key light list", hidpp!(0x8081, 0), 20),
        light("key lights shown", hidpp!(0x8081, 7), Keep(9)),
        both("key lights", &[Feature(0x8081)], Cut(4, Lights)),
        keep("onboard profile", hidpp!(0x8100, 0), 14),
        keep("onboard profile", hidpp!(0x8100, 1 | 2 | 8), 5),
        keep("onboard profile", hidpp!(0x8100, 3 | 4), 6),
        keep("onboard profile", hidpp!(0x8100, 6), 10),
        // Odczyt podaje w pytaniu sam adres.
        hide(
            "onboard memory read",
            hidpp!(0x8100, 5),
            Keep(8),
            Drop(Memory),
        ),
        both("onboard memory", &[Feature(0x8100)], Drop(Memory)),
        keep("button capture", hidpp!(0x8110, 0 | 1 | 2), 5),
        both("button map", &[Feature(0x8110)], Drop(Buttons)),
        keep("sidetone", hidpp!(0x8300, 0 | 1), 5),
        only("equaliser", hidpp!(0x8310, 0), &[(0, 6), (7, 9)]),
        keep("equaliser", hidpp!(0x8310, 1 | 2 | 3), 20),
        // Bez pytania o funkcję w nagraniu każde polecenie mogłoby być zapisem
        // makra albo światłem jednego klawisza.
        both(
            "function not seen in the recording",
            &[Unmapped],
            Drop(Reason::Unmapped),
        ),
    ],
    ..PLAIN
};

/// Profil w jednym raporcie: kolor, odpytywanie i DPI, a dalej przyciski.
static G300: Protocol = Protocol {
    name: "Logitech G300",
    source: "integrations/life/device/src/report_mouse.rs",
    models: Models::List(&[(0x046d, 0xc246)]),
    asks: &[SetFeature],
    ids: &[0xf0, 0xf3, 0xf4, 0xf5],
    is_direct: true,
    rules: &[
        keep("active profile", &[Is(0, 0xf0)], 2),
        both("profile", &[Range(0, 0xf3, 0xf5)], Only(&[(0, 7)], Buttons)),
    ],
    ..PLAIN
};

static GAMEPANEL: Protocol = Protocol {
    name: "Logitech GamePanel",
    source: "integrations/life/device/src/game_panel/lcd.rs",
    models: Models::Of(0x046d, &[0xc21c, 0xc222, 0xc227, 0xc22d, 0xc22e]),
    ids: &[3],
    rules: &[both("screen image", &[Is(0, 3), Is(1, 0)], Drop(Picture))],
    otherwise: Drop(Picture),
    ..PLAIN
};

static G600: Protocol = Protocol {
    name: "Logitech G600",
    source: "integrations/life/device/src/report_mouse.rs",
    models: Models::List(&[(0x046d, 0xc24a)]),
    asks: &[SetFeature],
    ids: &[0xf0, 0xf3, 0xf4, 0xf5],
    is_direct: true,
    rules: &[
        keep("active profile", &[Is(0, 0xf0)], 2),
        both(
            "profile",
            &[Range(0, 0xf3, 0xf5)],
            Only(&[(0, 6), (11, 12), (13, 18)], Buttons),
        ),
    ],
    ..PLAIN
};

/// Raport Feature 0 o długości 90 bajtów: stan, numer transakcji, długość, klasa,
/// polecenie i do 80 bajtów danych. Kolekcja bywa różna, także zwykłej myszy.
/// Numer seryjny (klasa 00, polecenie 82) jest w OpenRazer, `razerchromacommon.c`.
static RAZER: Protocol = Protocol {
    name: "Razer",
    source: "integrations/razer/src/settings/protocol.rs",
    models: Models::Vendors(&[0x1532]),
    asks: &[SetFeature],
    length: Some(91),
    sum: Some((89, 90)),
    answers: &[answer(GetFeature, &[same(2), same(7), same(8)])],
    rules: &[
        hide(
            "serial number",
            &[Is(7, 0), Is(8, 0x82)],
            Keep(9),
            Cut(9, Serial),
        ),
        both("serial number", &[Is(7, 0), Is(8, 0x02)], Drop(Serial)),
        keep("device mode", &[Is(7, 0), Any(8, &[0x04, 0x84])], 11),
        keep(
            "polling rate",
            &[Is(7, 0), Any(8, &[0x05, 0x85, 0x0e, 0x8e, 0x40, 0xc0])],
            11,
        ),
        keep(
            "wheel",
            &[Is(7, 2), Any(8, &[0x14, 0x94, 0x16, 0x96, 0x17, 0x97])],
            11,
        ),
        // Zostaje profil i numer przycisku.
        both(
            "button",
            &[Is(7, 2), Any(8, &[0x0c, 0x8c])],
            Cut(11, Buttons),
        ),
        // Pozostałe polecenia klasy 02 też przypisują klawisze.
        both("button", &[Is(7, 2)], Cut(9, Buttons)),
        keep("game mode", &[Is(7, 3), Any(8, &[0x00, 0x80])], 12),
        keep("DPI", &[Is(7, 4), Any(8, &[0x05, 0x85])], 16),
        keep("DPI stages", &[Is(7, 4), Any(8, &[0x06, 0x86])], 47),
        keep(
            "profile number",
            &[Is(7, 5), Any(8, &[0x04, 0x80, 0x84])],
            10,
        ),
        keep("profile list", &[Is(7, 5), Is(8, 0x81)], 15),
        both("profile", &[Is(7, 5)], Cut(9, Name)),
        both("macro", &[Is(7, 6)], Cut(9, Macro)),
        keep(
            "battery or sleep",
            &[Is(7, 7), Any(8, &[0x01, 0x03, 0x80, 0x81, 0x83])],
            11,
        ),
        light("lighting", &[Is(7, 0x0f), Any(8, &[0x02, 0x82])], Keep(21)),
        light(
            "light brightness",
            &[Is(7, 0x0f), Any(8, &[0x04, 0x84])],
            Keep(12),
        ),
        both("light frame", &[Is(7, 0x0f), Is(8, 0x03)], Cut(9, Lights)),
    ],
    ..PLAIN
};

// LINK używa tej samej kolekcji co Bragi, ale dodatkowy bajt przesuwa
// polecenie. Odpowiedź na odczyt portów zawiera numery seryjne modułów,
// także w drugim raporcie, który nie ma już znacznika typu.
static LINK_HUB: Protocol = Protocol {
    name: "Corsair iCUE LINK",
    source: "integrations/corsair/src/protocols/link.rs",
    models: Models::Of(0x1b1c, &[0x0c3f]),
    usages: &[(0xff42, Some(1))],
    ids: &[],
    answers: &[answer(Read, &[same(2), same(3)])],
    rules: &[
        both("module inventory", &[Is(3, 0x08)], Drop(Serial)),
        both(
            "LED frame",
            &[Is(1, 0), Is(2, 1), Any(3, &[0x06, 0x07]), Is(4, 0)],
            Cut(5, Lights),
        ),
    ],
    otherwise: Drop(Memory),
    ..PLAIN
};

static LINK_LCD: Protocol = Protocol {
    name: "Corsair iCUE LINK LCD",
    source: "integrations/corsair/src/protocols/link/lcd.rs",
    models: Models::Of(0x1b1c, &[0x0c4e, 0x0c43]),
    ids: &[2],
    rules: &[both("screen image", &[Is(1, 5)], Drop(Picture))],
    otherwise: Drop(Picture),
    ..PLAIN
};

/// Właściwości z `Property` i `Fact`.
const BRAGI_PROPERTIES: &[u8] = &[
    0x01, 0x02, 0x03, 0x07, 0x0d, 0x0e, 0x0f, 0x12, 0x20, 0x21, 0x22, 0x36, 0x44, 0x45, 0x46, 0x47,
    0xd1,
];

// These controllers insert a channel before the opcode. Treating the
// channel as a Bragi property can disclose bytes of a macro or profile.
static CORSAIR_MODERN: Protocol = Protocol {
    name: "Corsair channel protocol",
    source: "integrations/corsair/src/protocols/special/modern.rs",
    models: Models::Of(0x1b1c, &[0x2b1b, 0x2b42, 0x2b43, 0x2b1c, 0x2b31]),
    usages: &[(0xff42, Some(1))],
    otherwise: Drop(Memory),
    ..PLAIN
};

static BRAGI: Protocol = Protocol {
    name: "Corsair Bragi",
    source: "integrations/corsair/src/protocols/bragi.rs",
    models: Models::Vendors(&[0x1b1c]),
    usages: &[(0xff42, Some(1))],
    ids: &[0x00, 0x02],
    answers: &[Answer {
        by: Read,
        marks: &[],
        // Cel 08 odpowiada jako 00. Nazwy właściwości odpowiedź nie powtarza.
        echo: &[
            Echo {
                ask: 1,
                reply: 1,
                mask: 0x07,
                plus: 0,
            },
            same(2),
        ],
        treat: None,
    }],
    rules: &[
        hide(
            "property",
            &[Any(2, &[0x01, 0x02]), Any(3, BRAGI_PROPERTIES)],
            Keep(9),
            Keep(8),
        ),
        offer("unknown property", &[Any(2, &[0x01, 0x02])]),
        keep("open, close or ping", &[Any(2, &[0x05, 0x0d, 0x12])], 6),
        both("resource write", &[Is(2, 0x06)], Cut(8, Lights)),
        both("resource write", &[Is(2, 0x07)], Cut(4, Lights)),
    ],
    // Reszta poleceń czyta i zapisuje pliki, czyli też makra i nazwy profili.
    otherwise: Drop(Memory),
    ..PLAIN
};

static NXP: Protocol = Protocol {
    name: "Corsair NXP",
    source: "integrations/corsair/src/protocols/nxp.rs",
    models: Models::Vendors(&[0x1b1c]),
    usages: &[(0xffc2, None)],
    marks: &[Any(1, &[0x07, 0x0e, 0x7f])],
    answers: &[answer(Read, &[same(1), same(2), same(3)])],
    rules: &[
        // Także inne duże dane niż kolory.
        both("data block", &[Is(1, 0x7f)], Cut(5, Lights)),
        // Z odpowiedzi znamy tylko odpytywanie.
        only("identify", &[Is(1, 0x0e), Is(2, 0x01)], &[(0, 4), (17, 18)]),
        keep("sensor", &[Is(2, 0x13), Any(3, &[2, 3, 4, 5])], 7),
        keep("DPI stage", &[Is(2, 0x13), Range(3, 0xd0, 0xd5)], 13),
        keep("control", &[Is(1, 0x07), Is(2, 0x04)], 4),
        keep("control", &[Is(1, 0x07), Any(2, &[0x05, 0x0a])], 6),
        light("lights shown", &[Is(1, 0x07), Is(2, 0x28)], Keep(6)),
        both(
            "light zones",
            &[Is(1, 0x07), Any(2, &[0x22, 0x25])],
            Cut(5, Lights),
        ),
        both("profile name", &[Any(2, &[0x15, 0x16])], Cut(3, Name)),
        both("key input", &[Is(2, 0x40)], Cut(3, Buttons)),
    ],
    ..PLAIN
};

const COMPX_SPAN: &Span = &Span {
    address: 3,
    is_big: true,
    size: 5,
};

const COMPX_MAP: &Map = &Map {
    span: COMPX_SPAN,
    data: 6,
    known: &[
        (0x00, 0x06),
        (0x0a, 0x4c),
        (0xa0, 0xa7),
        (0xa9, 0xb3),
        (0xb7, 0xb9),
        (0x1b00, 0x1b30),
    ],
};

/// Ramka 17 bajtów, która razem z sumą kontrolną daje 55. Opis pamięci:
/// `docs/protocols/compx.md`.
static COMPX: Protocol = Protocol {
    name: "Compx",
    source: "core/runtime/src/protocols/compx.rs",
    models: Models::Any,
    usages: &[(0xff01, None), (0xff02, None)],
    proof: &[Is(0, 0x08), Long(17)],
    asks: &[Write, SetFeature],
    ids: &[0x08],
    length: Some(17),
    sum: Some((16, 17)),
    marks: &[Sum(0x55)],
    answers: &[Answer {
        by: Read,
        marks: &[Any(0, &[0x08, 0x09])],
        echo: &[same(1), same(3), same(4)],
        treat: None,
    }],
    rules: &[
        // Za rodzajem myszy i połączenia stoją bajty, których nie znamy, a radio
        // ma własny adres.
        hide(
            "handshake",
            &[Is(1, 0x01)],
            Keep(14),
            Mask(&[(6, 10), (13, 17)], Serial),
        ),
        hide("radio address", &[Is(1, 0x02)], Keep(7), Cut(6, Serial)),
        hide("connection", &[Is(1, 0x03)], Keep(6), Cut(7, Serial)),
        hide("battery", &[Is(1, 0x04)], Keep(6), Keep(8)),
        // Zapisy przycisków, a od 0100 klawisze i makra. Kod z adresem zostaje.
        both(
            "button memory",
            &[Any(1, &[0x07, 0x08]), Touches(COMPX_SPAN, 0x60, 0xa0)],
            Cut(6, Buttons),
        ),
        both(
            "key memory",
            &[Any(1, &[0x07, 0x08]), Touches(COMPX_SPAN, 0x100, 0x1b00)],
            Cut(6, Macro),
        ),
        both(
            "settings memory",
            &[Any(1, &[0x07, 0x08]), Inside(COMPX_SPAN, 0x00, 0x4c)],
            Known(COMPX_MAP),
        ),
        both(
            "settings memory",
            &[Any(1, &[0x07, 0x08]), Inside(COMPX_SPAN, 0xa0, 0xb9)],
            Known(COMPX_MAP),
        ),
        both(
            "DPI memory",
            &[Any(1, &[0x07, 0x08]), Inside(COMPX_SPAN, 0x1b00, 0x1b30)],
            Known(COMPX_MAP),
        ),
    ],
    ..PLAIN
};

/// Klawiatury z konfiguratorem w przeglądarce. Opis: `docs/protocols/sonix.md`.
// A screen block may start with any pixel, including a SONiX command prefix.
// Hide the entire payload even if the driver truncates a trace.
static AK820_TFT: Protocol = Protocol {
    name: "AJAZZ AK820 Pro TFT",
    source: "integrations/nubi/src/ajazz.rs",
    models: Models::Of(0x0c45, &[0x8009, 0x800a]),
    usages: &[(0xff68, None)],
    otherwise: Drop(Picture),
    ..PLAIN
};

static AK820_EVISION: Protocol = Protocol {
    name: "AJAZZ AK820 EVision",
    source: "integrations/nubi/src/ak820.rs",
    models: Models::Of(0x320f, &[0x505b]),
    usages: &[(0xff1c, None)],
    otherwise: Drop(Memory),
    ..PLAIN
};

static AK820_CONTROL: Protocol = Protocol {
    name: "AJAZZ AK820 Pro",
    source: "integrations/nubi/src/ajazz.rs",
    models: Models::Of(0x0c45, &[0x8009, 0x800a]),
    usages: &[(0xff13, None)],
    otherwise: Drop(Memory),
    ..PLAIN
};

static SONIX: Protocol = Protocol {
    name: "SONiX keyboard",
    source: "core/runtime/src/protocols/sonix/link.rs",
    models: Models::Vendors(&[0x0c45, 0x05ac]),
    usages: &[
        (0xff68, None),
        (0xff80, None),
        (0xff60, None),
        (0xff00, None),
        (0xff01, None),
        (0xff1b, None),
    ],
    proof: &[Is(1, 0xaa)],
    answers: &[Answer {
        by: Read,
        marks: &[Is(1, 0x55)],
        echo: &[same(2), same(4), same(5)],
        treat: None,
    }],
    rules: &[
        // Znamy tylko kilka bajtów tego bloku.
        offer("device information", &[Is(2, 0x10)]),
        only(
            "settings",
            &[Any(2, &[0x11, 0x21]), Is(4, 0), Is(5, 0)],
            &[(0, 9), (10, 11), (12, 15), (17, 19), (20, 21), (23, 24)],
        ),
        keep("settings", &[Any(2, &[0x11, 0x21])], 9),
        light(
            "lighting",
            &[Any(2, &[0x13, 0x23])],
            Only(&[(0, 13), (14, 21)], Unknown),
        ),
        // Dwa bajty każdego klawisza są nieznane.
        offer("actuation", &[Any(2, &[0x17, 0x27])]),
        keep("profile or factory reset", &[Any(2, &[0x0f, 0x90])], 4),
        both(
            "keys",
            &[Any(2, &[0x12, 0x16, 0x22, 0x26])],
            Cut(9, Buttons),
        ),
        // Zmiana numeru seryjnego i aktualizacja.
        both("factory command", &[Range(2, 0x80, 0x88)], Drop(Serial)),
        both(
            "unknown memory block",
            &[Range(2, 0x10, 0x2f)],
            Drop(Memory),
        ),
    ],
    ..PLAIN
};

/// VIA i Vial. Klawiatura odsyła pytanie z wpisanym wynikiem.
static VIA: Protocol = Protocol {
    name: "QMK VIA",
    source: "core/runtime/src/protocols/qmk/port.rs",
    models: Models::Any,
    usages: &[(0xff60, Some(0x61))],
    length: Some(33),
    answers: &[
        answer(Read, &[same(1), same(2)]),
        // Liczba warstw stoi zaraz za poleceniem, a dalej są zera z pytania.
        Answer {
            by: Read,
            marks: &[Is(1, 0x11)],
            echo: &[same(1), same(3), same(4), same(5)],
            treat: None,
        },
    ],
    rules: &[
        keep("version", &[Is(1, 0x01)], 4),
        hide(
            "layout options",
            &[Is(1, 0x02), Is(2, 0x02)],
            Keep(3),
            Drop(Reason::Input),
        ),
        // Wśród wartości klawiatury jest stan naciśniętych klawiszy.
        both(
            "keyboard value",
            &[Any(1, &[0x02, 0x03])],
            Drop(Reason::Input),
        ),
        // Zostaje warstwa, rząd i kolumna.
        both("keycode", &[Any(1, &[0x04, 0x05])], Cut(5, Buttons)),
        both("live lights", &[Is(1, 0x07), Is(2, 0x42)], Cut(6, Lights)),
        light("lighting", &[Range(1, 0x07, 0x09)], Keep(6)),
        both("macro", &[Range(1, 0x0c, 0x10)], Drop(Macro)),
        both("magnetic profile", &[Is(1, 0xa9)], Drop(Memory)),
        keep("layer count", &[Is(1, 0x11)], 3),
        both("keymap", &[Any(1, &[0x12, 0x13])], Cut(5, Buttons)),
        both("encoder keys", &[Any(1, &[0x14, 0x15])], Cut(4, Buttons)),
        // Vial nie powtarza `FE`, więc jego odpowiedź wygląda jak zdarzenie.
        tell("Vial query", &[Is(1, 0xfe), Any(2, &[0, 1, 2, 5])], 7),
        both("Vial keys", &[Is(1, 0xfe)], Drop(Buttons)),
    ],
    ..PLAIN
};

static WOOTING: Protocol = Protocol {
    name: "Wooting",
    source: "integrations/wooting/src/protocol.rs",
    models: Models::Vendors(&[0x31e3, 0x03eb]),
    usages: &[(0x1337, None), (0xff55, None)],
    proof: &[Any(1, &[0xd0, 0xd1]), Is(2, 0xda)],
    asks: &[SetFeature, Write],
    ids: &[],
    answers: &[answer(Read, &[same(1), same(2), same(3)])],
    rules: &[
        both("light frame", &[By(Write)], Cut(4, Lights)),
        keep("profile", &[Is(1, 0xd1), Any(3, &[9, 11, 23, 38])], 8),
        keep("profile", &[Any(3, &[5, 7, 9, 11, 23, 38])], 7),
        hide("digital profile", &[Is(3, 12)], Keep(5), Drop(Memory)),
        light("lights", &[Any(3, &[29, 32, 33])], Keep(5)),
        hide("profile name", &[Is(3, 55)], Keep(5), Drop(Name)),
        both("serial number", &[Is(3, 3)], Drop(Serial)),
    ],
    ..PLAIN
};

static THOR_230: Protocol = Protocol {
    name: "Genesis Thor 230",
    source: "integrations/genesis/src/thor230.rs",
    models: Models::Of(0x331a, &[0x5020]),
    usages: &[(0xff00, Some(1))],
    asks: &[SetFeature],
    ids: &[8],
    rules: &[both(
        "LED frame",
        &[Is(1, 10), Is(2, 122), Is(3, 1)],
        Cut(4, Lights),
    )],
    otherwise: Drop(Memory),
    ..PLAIN
};

static VIRO: Protocol = Protocol {
    name: "Endorfy VIRO",
    source: "integrations/endorfy/src/viro.rs",
    models: Models::Of(0x3738, &[0x0072]),
    usages: &[(0xff13, Some(1))],
    ids: &[6],
    rules: &[tell(
        "battery",
        &[Is(4, 0x5a), Is(7, 0xd6), Is(8, 0x0c)],
        10,
    )],
    // Odpowiedź RACE może się składać z wielu raportów, również zaległych.
    otherwise: Drop(Memory),
    ..PLAIN
};

static STRIX_GO: Protocol = Protocol {
    name: "ASUS Strix Go",
    source: "integrations/asus/src/protocols/headset/legacy.rs",
    models: Models::Of(0x0b05, &[0x18d6, 0x194f]),
    usages: &[(0xff00, Some(1))],
    asks: &[SetFeature],
    ids: &[0xff],
    rules: &[
        tell("battery", &[Is(3, 0xfd), Is(9, 1)], 10),
        tell("sleep", &[Is(3, 0xff), Is(9, 11)], 12),
    ],
    otherwise: Drop(Memory),
    ..PLAIN
};

static DELTA_S: Protocol = Protocol {
    name: "ASUS Delta S",
    source: "integrations/asus/src/protocols/headset/delta_s.rs",
    models: Models::Of(0x0b05, &[0x1943]),
    usages: &[(0xff00, Some(1))],
    ids: &[0xcc],
    rules: &[
        both("LED frame", &[Is(1, 0x60), Is(2, 0x20)], Cut(5, Lights)),
        tell("RGB mode", &[Is(1, 0x60), Is(2, 0x10)], 6),
        tell(
            "RGB register",
            &[Is(1, 0x80), Is(2, 0), Any(3, &[0xcc, 0xce])],
            10,
        ),
    ],
    otherwise: Drop(Memory),
    ..PLAIN
};

/// Pełna lista poleceń: `asus/src/protocols/command.rs`. Znaczenie bajtów zależy
/// od rodzaju urządzenia, więc przy wątpliwości wygrywa zasłonięcie.
static ASUS: Protocol = Protocol {
    name: "ASUS",
    source: "integrations/asus/src/protocols/command.rs",
    models: Models::Vendors(&[0x0b05]),
    usages: &[
        (0xff00, None),
        (0xff01, None),
        (0xff02, None),
        (0xff53, None),
    ],
    ids: &[],
    answers: &[
        answer(Read, &[same(1), same(2), same(3), same(4)]),
        // Lista sparowanych urządzeń ma na trzecim miejscu ich liczbę.
        Answer {
            by: Read,
            marks: &[Is(1, 0xa0), Is(2, 0x00)],
            echo: &[same(1), same(2)],
            treat: None,
        },
    ],
    rules: &[
        hide(
            "buttons",
            &[Is(1, 0x12), Is(2, 0x05)],
            Keep(5),
            Cut(5, Buttons),
        ),
        hide(
            "key binding",
            &[Is(1, 0x25), Is(2, 0x0d)],
            Keep(7),
            Cut(7, Buttons),
        ),
        both("key binding", &[Is(1, 0x51), Is(2, 0x20)], Cut(5, Buttons)),
        both("button", &[Is(1, 0x51), Is(2, 0x21)], Cut(7, Buttons)),
        // Reszty opisu urządzenia kod nie czyta.
        only(
            "identity",
            &[Is(1, 0x12), Is(2, 0x00)],
            &[(0, 6), (7, 13), (15, 16), (19, 20)],
        ),
        only("power", &[Is(1, 0x12), Is(2, 0x01)], &[(0, 8), (10, 12)]),
        light(
            "light",
            &[Is(1, 0x12), Is(2, 0x03)],
            Only(&[(0, 20), (21, 24)], Unknown),
        ),
        keep("DPI", &[Is(1, 0x12), Is(2, 0x04), Is(3, 0x02)], 21),
        keep("DPI colours", &[Is(1, 0x12), Is(2, 0x04), Is(3, 0x03)], 17),
        only(
            "DPI and polling rate",
            &[Is(1, 0x12), Is(2, 0x04)],
            &[(0, 14), (15, 16), (17, 18)],
        ),
        only("lift-off", &[Is(1, 0x12), Is(2, 0x06)], &[(0, 7), (8, 9)]),
        keep(
            "power or battery",
            &[Is(1, 0x12), Any(2, &[0x07, 0x10, 0x12])],
            8,
        ),
        keep("equaliser", &[Is(1, 0x12), Is(2, 0x21)], 16),
        keep(
            "query",
            &[
                Is(1, 0x12),
                Any(
                    2,
                    &[0x13, 0x15, 0x19, 0x20, 0x22, 0x23, 0x24, 0x28, 0x30, 0x80],
                ),
            ],
            6,
        ),
        light("light", &[Is(1, 0x12), Is(2, 0x31)], Keep(10)),
        keep("query", &[Is(1, 0x25), Any(2, &[0x00, 0x05, 0x0a])], 7),
        light("light", &[Is(1, 0x25), Is(2, 0x0e)], Keep(21)),
        keep("query", &[Is(1, 0x23), Is(2, 0x03)], 6),
        offer("paired devices", &[Is(1, 0xa0)]),
        keep(
            "save or profile",
            &[Is(1, 0x50), Any(2, &[0x02, 0x03, 0x55])],
            5,
        ),
        light("light", &[Is(1, 0x51), Is(2, 0x28)], Keep(13)),
        light("light", &[Is(1, 0x51), Is(2, 0x2c)], Keep(21)),
        light(
            "light, DPI or polling rate",
            &[Is(1, 0x51), Is(2, 0x31)],
            Keep(12),
        ),
        light(
            "light or sleep",
            &[Is(1, 0x51), Any(2, &[0x10, 0x30])],
            Keep(8),
        ),
        keep(
            "setting",
            &[
                Is(1, 0x51),
                Any(
                    2,
                    &[0x00, 0x22, 0x23, 0x37, 0x38, 0x3a, 0x50, 0x58, 0x5c, 0x80],
                ),
            ],
            8,
        ),
        keep("lift-off", &[Is(1, 0x51), Is(2, 0x35)], 7),
        keep("equaliser", &[Is(1, 0x41), Is(2, 0x04)], 15),
        keep(
            "headset setting",
            &[Is(1, 0x41), Any(2, &[0x02, 0x03, 0x0a, 0x11, 0x20])],
            6,
        ),
        keep("sidetone", &[Is(1, 0x61), Is(2, 0x11)], 6),
        keep("screen brightness", &[Is(1, 0x68), Is(2, 0x00)], 6),
        both("screen image", &[Range(1, 0x60, 0x63)], Drop(Picture)),
    ],
    ..PLAIN
};

/// Odpowiedź powtarza sam kod, a zaraz za nim stoi wynik. Dalej mają być zera
/// z pytania, bo inaczej wystarczyłoby zdarzenie z takim pierwszym bajtem.
const STEEL_REPLY: Answer = answer(Read, &[same(1), same(3), same(4), same(5)]);

/// Myszy SteelSeries mają osobne kody w każdej rodzinie. Kody i modele z
/// `steel/core/data/mice.json`; test porównuje z nim te wpisy.
const STEEL: Protocol = Protocol {
    source: "integrations/steel/core/data/mice.json",
    usages: &[(0xffc0, None)],
    asks: &[Write, SetFeature],
    answers: &[STEEL_REPLY],
    ..PLAIN
};

static STEEL_CABLE: Protocol = Protocol {
    name: "SteelSeries mouse on a cable",
    models: Models::Of(
        0x1038,
        &[
            0x1836, 0x183a, 0x187a, 0x183c, 0x183e, 0x1842, 0x184a, 0x184d, 0x1850, 0x1854, 0x185e,
            0x1862, 0x185a, 0x1876, 0x1870,
        ],
    ),
    rules: &[
        tell("setting", &[Any(1, &[0x2d, 0x34])], 14),
        tell("setting", &[Any(1, &[0x2b, 0x23])], 9),
        tell("setting", &[Any(1, &[0x29, 0x11])], 5),
        keep("battery", &[Is(1, 0x92)], 3),
        tell("query", &[Is(1, 0x90)], 2),
        both("buttons", &[Is(1, 0x2a)], Cut(2, Buttons)),
        both("lights", &[Is(1, 0x21)], Cut(3, Lights)),
    ],
    ..STEEL
};

static STEEL_RADIO: Protocol = Protocol {
    name: "SteelSeries wireless mouse",
    models: Models::Of(
        0x1038,
        &[
            0x1838, 0x1878, 0x1840, 0x1848, 0x1852, 0x185c, 0x1860, 0x1858, 0x1874,
        ],
    ),
    rules: &[
        tell("setting", &[Any(1, &[0x6d, 0x63])], 9),
        tell("setting", &[Any(1, &[0x6b, 0x69, 0x51])], 5),
        keep("battery", &[Is(1, 0xd2)], 3),
        tell("query", &[Is(1, 0xd0)], 2),
        both("buttons", &[Is(1, 0x6a)], Cut(2, Buttons)),
        both("lights", &[Is(1, 0x61)], Cut(3, Lights)),
    ],
    ..STEEL
};

static STEEL_OLDER: Protocol = Protocol {
    name: "SteelSeries older mouse",
    models: Models::Of(
        0x1038,
        &[
            0x1362, 0x1369, 0x136d, 0x136f, 0x1380, 0x1390, 0x1366, 0x1378, 0x137a, 0x1384, 0x1392,
            0x1394, 0x1710, 0x1712, 0x1714, 0x1716, 0x1718, 0x171a, 0x171c, 0x1700, 0x1730, 0x1702,
            0x170a, 0x170b, 0x170c, 0x1814, 0x1704, 0x1706, 0x1707, 0x1708, 0x170e, 0x171e, 0x1720,
            0x1736, 0x1722, 0x1724, 0x172e, 0x1729, 0x1810, 0x1816, 0x1832, 0x1834,
        ],
    ),
    rules: &[
        tell("setting", &[Any(1, &[0x03, 0x53])], 7),
        tell("setting", &[Any(1, &[0x04, 0x09, 0x54, 0x59])], 4),
        tell("setting", &[Is(1, 0x55)], 15),
        both("buttons", &[Is(1, 0x31)], Cut(2, Buttons)),
        both(
            "lights",
            &[Any(1, &[0x05, 0x07, 0x08, 0x5b])],
            Cut(3, Lights),
        ),
    ],
    ..STEEL
};

static STEEL_RIVAL_3: Protocol = Protocol {
    name: "SteelSeries Rival 3",
    models: Models::Of(0x1038, &[0x1824, 0x184c]),
    rules: &[
        tell("setting", &[Any(1, &[0x04, 0x09])], 4),
        tell("setting", &[Is(1, 0x0b)], 10),
        both("buttons", &[Is(1, 0x07)], Cut(2, Buttons)),
        both("lights", &[Any(1, &[0x05, 0x06])], Cut(3, Lights)),
    ],
    ..STEEL
};

static STEEL_PRIME: Protocol = Protocol {
    name: "SteelSeries Prime",
    models: Models::Of(0x1038, &[0x182a, 0x182e, 0x1856, 0x182c]),
    rules: &[
        tell("setting", &[Any(1, &[0x59, 0x5d])], 3),
        tell("setting", &[Is(1, 0x61)], 14),
        both("buttons", &[Is(1, 0x5b)], Cut(2, Buttons)),
        both("lights", &[Is(1, 0x62)], Cut(3, Lights)),
    ],
    ..STEEL
};

static STEEL_650: Protocol = Protocol {
    name: "SteelSeries Rival 650 and Rival 3 Wireless",
    models: Models::Of(0x1038, &[0x1726, 0x172b, 0x1830, 0x1872]),
    rules: &[
        tell("setting", &[Any(1, &[0x20, 0x2c])], 14),
        tell("setting", &[Is(1, 0x2b)], 9),
        // Odpowiedź o baterii nie powtarza nawet kodu.
        tell(
            "setting or battery",
            &[Any(1, &[0x09, 0x15, 0x17, 0xaa])],
            4,
        ),
        both("buttons", &[Is(1, 0x19)], Cut(2, Buttons)),
    ],
    ..STEEL
};

/// Słuchawki nie mają klawiszy ani makr. Prywatny jest tylko obraz na ekranie.
static STEEL_HEADSETS: Protocol = Protocol {
    name: "SteelSeries Arctis",
    source: "integrations/steel/core/src/headsets.rs",
    models: Models::Of(
        0x1038,
        &[
            0x12b3, 0x12b6, 0x12d5, 0x12d7, 0x1260, 0x12ad, 0x220e, 0x2236, 0x2212, 0x2216, 0x12c2,
            0x12c4, 0x1290, 0x1280, 0x12ec, 0x2269, 0x226d, 0x12f2, 0x12f6, 0x2232, 0x2253, 0x2264,
            0x2202, 0x2206, 0x2258, 0x220a, 0x223a, 0x227a, 0x22a4, 0x227e, 0x229e, 0x2298, 0x22a1,
            0x22a5, 0x22ad, 0x22a7, 0x22ab, 0x22a9, 0x2290, 0x2244, 0x2270, 0x2272, 0x230a, 0x2317,
            // Stacje Nova Pro z `nova.rs`.
            0x12e0, 0x12e5, 0x225d, 0x12cb, 0x12cd, 0x12fa,
        ],
    ),
    usages: &[(0xffc0, None), (0xff43, None), (0xff00, None)],
    ids: &[0x00, 0x01, 0x06],
    // Stan stoi zaraz za kodem, ale słuchawki nie mają klawiszy.
    answers: &[answer(Read, &[same(0), same(1)])],
    rules: &[
        both("screen image", &[Is(1, 0x93)], Drop(Picture)),
        tell("equaliser", &[Is(1, 0x33)], 62),
        tell(
            "setting",
            &[Any(
                1,
                &[
                    0x04, 0x06, 0x07, 0x09, 0x27, 0x2a, 0x2b, 0x2c, 0x2e, 0x35, 0x37, 0x38, 0x39,
                    0x3a, 0x3c, 0x3e, 0x43, 0x45, 0x47, 0x49, 0x51, 0x53, 0x55, 0x62, 0x63, 0x83,
                    0x85, 0x8d, 0x90, 0x95, 0xa3, 0xae, 0xb2, 0xb3, 0xb8, 0xb9, 0xbd, 0xbf, 0xc1,
                    0xc3, 0xc5,
                ],
            )],
            6,
        ),
        // Stacje Nova Pro: miejsca z `NovaState::apply`.
        keep("firmware version", &[Is(0, 0x06), Is(1, 0x10)], 18),
        only(
            "sound settings",
            &[Is(0, 0x06), Is(1, 0x20)],
            &[(0, 2), (4, 5), (6, 23), (24, 26)],
        ),
        only(
            "status",
            &[Is(0, 0x06), Is(1, 0xb0)],
            &[(0, 4), (6, 8), (9, 16)],
        ),
        only("status", &[Is(1, 0xb0)], &[(0, 14), (15, 17)]),
        keep("values", &[Any(1, &[0x20, 0x36, 0x80, 0xa0])], 5),
        tell(
            "query",
            &[Any(1, &[0x10, 0x12, 0x14, 0x18, 0x30, 0x40, 0x41])],
            4,
        ),
    ],
    ..STEEL
};

/// Kolory klawiszy i obraz idą w nich tymi samymi numerami, zależnie od modelu,
/// a oba są prywatne. Zostaje samo polecenie.
// Feature 83 and 38 contain full profiles and bindings. Their replies
// may omit the report ID. Do not feed any of them to the older Apex rules.
static APEX_PRO_SETTINGS: Protocol = private_reports(
    "Apex Pro profile",
    "integrations/steel/core/src/keyboards.rs",
    Models::Of(0x1038, &[0x1628, 0x1642, 0x1630, 0x1632]),
);
static STEEL_KEYBOARDS: Protocol = Protocol {
    name: "SteelSeries Apex",
    source: "integrations/steel/core/src/keyboards.rs",
    models: Models::Of(
        0x1038,
        &[
            0x161c, 0x1650, 0x1612, 0x1652, 0x1618, 0x1610, 0x1614, 0x1640, 0x161e, 0x1648, 0x1634,
            0x1620, 0x1628, 0x1642, 0x1630, 0x1632, 0x1644, 0x1646, 0x1624, 0x1626, 0x161a, 0x1622,
            0x1616,
        ],
    ),
    rules: &[
        both(
            "colours or screen image",
            &[Any(
                1,
                &[
                    0x0b, 0x0c, 0x1f, 0x21, 0x3a, 0x3b, 0x40, 0x41, 0x4b, 0x4c, 0x61,
                ],
            )],
            Cut(2, Lights),
        ),
        // Punkt zadziałania i Rapid Trigger z `switches.rs`: do pięciu bajtów
        // nagłówka, a dalej numer klawisza i dwie wartości, najwyżej 68 razy.
        // Reszta z `boards.rs`. Odpowiedzi nie powtarzają dość, żeby
        // wykluczyć klawisz.
        tell(
            "switches",
            &[Any(
                1,
                &[0x17, 0x2f, 0x36, 0x37, 0x38, 0x57, 0x6f, 0x76, 0x77],
            )],
            209,
        ),
        tell(
            "setting",
            &[Any(
                1,
                &[0x04, 0x09, 0x0a, 0x0e, 0x1a, 0x23, 0x42, 0x6d, 0x89],
            )],
            9,
        ),
        // Pytanie `E2` wymienia klawisze, o które pyta.
        tell("query", &[Is(1, 0xe2)], 65),
        tell("query", &[Any(1, &[0x90, 0x92, 0x9a, 0x9b, 0xd2])], 4),
    ],
    ..STEEL
};

/// Wspólny język myszy HyperX. Numer raportu jest poleceniem.
static HYPERX: Protocol = Protocol {
    name: "HyperX mouse",
    source: "integrations/hyper/src/memory/universal.rs",
    models: Models::Vendors(&[0x03f0, 0x0951]),
    ids: &[
        0x20, 0x22, 0x32, 0x36, 0x40, 0x42, 0x44, 0x50, 0x52, 0x54, 0xa0, 0xa1, 0xdf,
    ],
    answers: &[
        Answer {
            by: Read,
            marks: &[],
            echo: &[
                Echo {
                    ask: 0,
                    reply: 0,
                    mask: 0xff,
                    plus: 1,
                },
                same(1),
            ],
            treat: None,
        },
        // Potwierdzenie `FF 01` powtarza polecenie dalej.
        Answer {
            by: Read,
            marks: &[Is(0, 0xff), Is(1, 0x01)],
            echo: &[moved(0, 14), moved(1, 15)],
            treat: Some(Keep(17)),
        },
    ],
    rules: &[
        // Mapa klawiszy, przywracanie i aktualizacja z listy zakazanych w `wire.rs`.
        both(
            "key map or update",
            &[Any(0, &[0xa0, 0xa1, 0xdf])],
            Drop(Buttons),
        ),
        keep(
            "DPI and polling rate",
            &[Is(0, 0x32), Any(1, &[0x01, 0x02])],
            32,
        ),
        keep("sensor", &[Is(0, 0x36), Is(1, 0x01)], 9),
        light(
            "light",
            &[Any(0, &[0x40, 0x42, 0x44]), Range(1, 0x01, 0x04)],
            Keep(12),
        ),
        light(
            "light mode",
            &[Any(0, &[0x20, 0x22]), Any(1, &[0x05, 0x07])],
            Keep(2),
        ),
        keep(
            "battery or range",
            &[Any(0, &[0x50, 0x52]), Any(1, &[0x01, 0x02])],
            3,
        ),
        keep("sleep", &[Is(0, 0x54), Any(1, &[0x01, 0x02])], 7),
    ],
    ..PLAIN
};

/// Myszy Pulsar na układzie Sonix. Opis: `docs/protocols/pulsar-sonix.md`.
static PULSAR: Protocol = Protocol {
    name: "Pulsar Sonix",
    source: "integrations/aim/src/protocols/sonix.rs",
    models: Models::Vendors(&[0x3710]),
    usages: &[(0xffff, None)],
    asks: &[SetFeature],
    length: Some(65),
    sum: Some((63, 65)),
    answers: &[answer(GetFeature, &[same(2), same(3)])],
    rules: &[
        keep(
            "firmware or paired mouse",
            &[Is(2, 1), Any(3, &[0x84, 0x87])],
            11,
        ),
        keep("polling rate", &[Is(2, 1), Any(3, &[0x09, 0x89])], 9),
        keep("profile list", &[Is(2, 2), Is(3, 0x82)], 23),
        keep("profile", &[Is(2, 2), Any(3, &[0x06, 0x86])], 8),
        keep("debounce", &[Is(2, 4), Any(3, &[0x03, 0x83])], 9),
        // Zostaje numer przycisku.
        both("button", &[Is(2, 4)], Cut(9, Buttons)),
        keep("DPI", &[Is(2, 5), Any(3, &[0x04, 0x84])], 40),
        keep("DPI colour", &[Is(2, 5), Any(3, &[0x05, 0x85])], 12),
        keep(
            "sensor",
            &[Is(2, 7), Any(3, &[2, 3, 4, 5, 0x82, 0x83, 0x84, 0x85])],
            9,
        ),
        keep("battery", &[Is(2, 8), Any(3, &[0x81, 0x83])], 8),
        keep("sleep", &[Is(2, 8), Any(3, &[0x05, 0x85])], 10),
    ],
    ..PLAIN
};

/// Lamzu od 2024 roku i bezprzewodowe Glorious: ten sam nagłówek.
static LAMZU: Protocol = Protocol {
    name: "Lamzu",
    source: "integrations/aim/src/protocols/lamzu.rs",
    models: Models::Vendors(&[0x37b0, 0x373e, 0x258a]),
    usages: &[(0xffff, None), (0xff00, None), (0xff01, None)],
    asks: &[SetFeature],
    length: Some(65),
    marks: &[Is(3, 0x02)],
    answers: &[answer(GetFeature, &[same(5), same(6)])],
    rules: &[
        keep(
            "power, battery or debounce",
            &[Is(5, 0), Any(6, &[0x07, 0x08, 0x83, 0x85, 0x87, 0x88])],
            10,
        ),
        keep("DPI", &[Is(5, 1), Any(6, &[0x01, 0x81])], 33),
        keep(
            "sensor",
            &[Is(5, 1), Any(6, &[0x00, 0x04, 0x08, 0x80, 0x84, 0x88])],
            9,
        ),
    ],
    ..PLAIN
};

/// Przewodowe Glorious: `docs/protocols/glorious.md`. Za poziomami DPI leżą
/// w bloku kolory i przyciski.
static GLORIOUS: Protocol = Protocol {
    name: "Glorious on a cable",
    source: "integrations/aim/src/protocols/glorious.rs",
    models: Models::List(&[(0x258a, 0x0036), (0x258a, 0x0033), (0x3794, 0xa000)]),
    usages: &[(0xff00, None)],
    asks: &[SetFeature],
    ids: &[0x04, 0x05, 0x06],
    answers: &[answer(GetFeature, &[same(1)])],
    rules: &[
        keep("firmware version", &[Is(1, 0x01)], 6),
        both(
            "settings",
            &[Is(1, 0x11)],
            Only(&[(0, 2), (3, 4), (9, 21)], Buttons),
        ),
    ],
    otherwise: Drop(Memory),
    ..PLAIN
};

static XENON_770: Protocol = Protocol {
    name: "Genesis Xenon 770",
    source: "integrations/genesis/src/protocols/xenon770.rs",
    models: Models::List(&[(0x258a, 0x0027)]),
    usages: &[(0xff00, Some(1))],
    asks: &[SetFeature],
    ids: &[0x04, 0x05],
    answers: &[answer(GetFeature, &[same(1)])],
    rules: &[
        keep("firmware version", &[Is(1, 0x01)], 6),
        keep("active profile", &[Is(1, 0x02)], 3),
        only(
            "settings",
            &[Is(1, 0x11)],
            &[
                (0, 2),
                (3, 4),
                (10, 19),
                (29, 47),
                (53, 55),
                (56, 61),
                (62, 104),
                (116, 125),
            ],
        ),
        both("buttons", &[Is(1, 0x12)], Cut(8, Buttons)),
    ],
    otherwise: Drop(Memory),
    ..PLAIN
};

static ZIRCON_500: Protocol = Protocol {
    name: "Genesis Zircon 500",
    source: "integrations/genesis/src/protocols/zircon500.rs",
    models: Models::List(&[(0x248a, 0x5b2e), (0x248a, 0x5b2f), (0x331a, 0x5024)]),
    usages: &[(0xff00, Some(1))],
    asks: &[SetFeature],
    ids: &[0x0c],
    answers: &[answer(GetFeature, &[same(2)])],
    rules: &[
        keep("DPI", &[Is(2, 0x05)], 25),
        keep("DPI colours", &[Is(2, 0x06)], 31),
        light("light", &[Is(2, 0x08)], Keep(31)),
        keep("setting", &[Any(2, &[0x07, 0x09, 0x0a, 0x0b])], 9),
        only(
            "status",
            &[Is(2, 0x20)],
            &[(0, 3), (4, 5), (6, 7), (8, 12), (15, 17), (18, 20)],
        ),
        both("button", &[Is(2, 0x04)], Cut(7, Buttons)),
    ],
    // Mysz zna też makra, ale numeru polecenia źródła nie podają.
    otherwise: Drop(Macro),
    ..PLAIN
};

/// Cała konfiguracja w raporcie A0. Od bajtu 71 leżą przyciski.
static ENDGAME_4K: Protocol = Protocol {
    name: "Endgame Gear 4K",
    source: "integrations/aim/src/protocols/wireless.rs",
    models: Models::Of(0x3367, &[0x1968, 0x1970, 0x1972, 0x1982, 0x1984]),
    usages: &[(0xff01, None)],
    asks: &[SetFeature],
    ids: &[0xa0, 0xa1],
    is_direct: true,
    rules: &[
        both("button table", &[Is(0, 0xa1), Is(1, 0x16)], Cut(2, Buttons)),
        keep(
            "operation or status",
            &[
                Is(0, 0xa1),
                Any(1, &[1, 3, 8, 17, 0x0e, 0x0f, 0x12, 0x14, 0x15, 0xb4]),
            ],
            2,
        ),
        both("memory", &[Is(0, 0xa0), Is(1, 1)], Cut(2, Buttons)),
    ],
    otherwise: Drop(Macro),
    ..PLAIN
};

static ENDGAME: Protocol = Protocol {
    name: "Endgame Gear 8K",
    source: "integrations/aim/src/protocols/endgame.rs",
    models: Models::Of(0x3367, &[0x1964, 0x1966, 0x1976, 0x1978, 0x1980, 0x1988]),
    usages: &[(0xff01, None)],
    asks: &[SetFeature],
    ids: &[0xa0, 0xa1],
    is_direct: true,
    rules: &[
        keep("load or store", &[Is(0, 0xa1), Any(1, &[0x11, 0x12])], 2),
        both(
            "settings",
            &[Is(0, 0xa0)],
            Only(
                &[(0, 2), (21, 22), (25, 27), (28, 29), (30, 31), (51, 71)],
                Buttons,
            ),
        ),
    ],
    ..PLAIN
};

const EVISION_SPAN: &Span = &Span {
    address: 5,
    is_big: false,
    size: 4,
};

/// Znane miejsca początku profilu, z `evision.rs`. Między nimi są bajty, których
/// kod nie rozumie.
const EVISION_MAP: &Map = &Map {
    span: EVISION_SPAN,
    data: 8,
    known: &[
        (0x00, 0x09),
        (0x15, 0x17),
        (0x41, 0x49),
        (0x55, 0x57),
        (0x81, 0x89),
        (0x95, 0x97),
    ],
};

/// Suma kontrolna stoi w drugim i trzecim bajcie, więc prywatnego raportu nie
/// wolno pokazać nawet w części.
static EVISION: Protocol = Protocol {
    name: "EVision keyboard",
    source: "integrations/endorfy/src/evision.rs",
    models: Models::Vendors(&[0x3299, 0x3738]),
    usages: &[(0xff1c, Some(0x92))],
    ids: &[0x04],
    length: Some(64),
    sum: Some((1, 3)),
    answers: &[answer(Read, &[same(3), same(5), same(6)])],
    rules: &[
        keep(
            "begin, end or battery",
            &[Any(3, &[0x01, 0x02, 0x13, 0x1a])],
            10,
        ),
        // Początki trzech profili: efekt, blokada klawisza Windows, odpytywanie.
        both(
            "settings memory",
            &[Any(3, &[0x05, 0x06]), Inside(EVISION_SPAN, 0x00, 0x17)],
            Known(EVISION_MAP),
        ),
        both(
            "settings memory",
            &[Any(3, &[0x05, 0x06]), Inside(EVISION_SPAN, 0x41, 0x57)],
            Known(EVISION_MAP),
        ),
        both(
            "settings memory",
            &[Any(3, &[0x05, 0x06]), Inside(EVISION_SPAN, 0x81, 0x97)],
            Known(EVISION_MAP),
        ),
        offer("unknown memory", &[Any(3, &[0x05, 0x06])]),
        both("light frame", &[Is(3, 0x12)], Drop(Lights)),
    ],
    // Klawiatura zna też zapis makr, ale numeru polecenia źródła nie podają.
    otherwise: Drop(Macro),
    ..PLAIN
};

/// Myszy i klawiatury Roccat. Raport 06 z ustawieniami ma w każdej rodzinie inny
/// układ i nieznane bajty, więc zostaje do decyzji użytkownika.
static ROCCAT: Protocol = Protocol {
    name: "Roccat",
    source: "integrations/roccat/src/protocols/settings.rs",
    models: Models::Vendors(&[0x1e7d]),
    usages: &[(0x000b, None), (0xff00, None), (0xff01, None)],
    asks: &[SetFeature],
    ids: &[0x04, 0x05, 0x06, 0x11, 0x0e, 0x15],
    is_direct: true,
    rules: &[
        keep("profile", &[Any(0, &[0x04, 0x05])], 4),
        keep("debounce", &[Is(0, 0x11)], 3),
        light("light control", &[Any(0, &[0x0e, 0x15])], Keep(6)),
    ],
    ..PLAIN
};

static K9: Protocol = Protocol {
    name: "AORUS K9",
    source: "integrations/gigabyte/src/k9.rs",
    models: Models::List(&[(0x1044, 0x7a35)]),
    usages: &[(0xff02, Some(1))],
    asks: &[SetFeature],
    length: Some(9),
    answers: &[answer(GetFeature, &[same(1)])],
    rules: &[light("light", &[Any(1, &[0x08, 0x14, 0x20])], Keep(9))],
    ..PLAIN
};

static DP_ONE: Protocol = Protocol {
    name: "Dark Project One 87",
    source: "integrations/dark/src/protocols/dp_one.rs",
    models: Models::List(&[(0x1a2c, 0x1513), (0x1a2c, 0x1514)]),
    usages: &[(0xff00, Some(2))],
    asks: &[SetFeature],
    length: Some(521),
    answers: &[answer(GetFeature, &[same(7), same(8)])],
    rules: &[
        light(
            "effect",
            &[Any(7, &[0x04, 0x84])],
            Only(&[(0, 1), (5, 10)], Unknown),
        ),
        light(
            "effect",
            &[Any(7, &[0x05, 0x85])],
            Only(&[(0, 1), (5, 10), (11, 15)], Unknown),
        ),
        both("keys", &[Any(7, &[0x09, 0x89])], Cut(9, Buttons)),
        both("macro", &[Any(7, &[0x0a, 0x8a])], Cut(9, Macro)),
    ],
    ..PLAIN
};

static GSKY: Protocol = Protocol {
    name: "Dark Project ALU87",
    source: "integrations/dark/src/protocols/gsky.rs",
    models: Models::List(&[(0x342d, 0xe40f), (0x342d, 0xe410), (0x342d, 0xe411)]),
    usages: &[(0xff01, Some(1))],
    asks: &[SetFeature],
    ids: &[0x07],
    length: Some(256),
    answers: &[answer(GetFeature, &[same(1)])],
    rules: &[
        keep("profile", &[Any(1, &[0x01, 0x81])], 3),
        light(
            "lighting",
            &[Any(1, &[0x02, 0x82])],
            Only(&[(0, 3), (9, 54), (59, 60), (67, 68), (75, 76)], Unknown),
        ),
        only("timing", &[Any(1, &[0x0b, 0x8b])], &[(0, 2), (4, 5)]),
        both("keys", &[Any(1, &[0x03, 0x83])], Cut(3, Buttons)),
        both("macro", &[Any(1, &[0x05, 0x85])], Cut(3, Macro)),
    ],
    ..PLAIN
};

static WITMOD: Protocol = Protocol {
    name: "Witmod keyboard",
    source: "integrations/dark/src/protocols/witmod.rs",
    models: Models::List(&[(0x0416, 0xc345)]),
    usages: &[(0xff1b, Some(0x91))],
    ids: &[0x01],
    length: Some(64),
    answers: &[answer(Read, &[same(0), same(1), same(2)])],
    rules: &[
        // Ciąg producenta może zawierać dowolne pola po wersji firmware.
        both("model", &[Is(1, 0x0d)], Cut(6, Unknown)),
        both("light frame", &[Is(1, 0x0f)], Cut(6, Lights)),
        both("keys", &[Is(1, 0x18)], Cut(6, Buttons)),
        both("macro", &[Is(1, 0x19)], Cut(6, Macro)),
        light(
            "effect",
            &[Is(1, 0x07)],
            Only(&[(0, 3), (5, 15), (16, 17)], Unknown),
        ),
    ],
    ..PLAIN
};

static KD3B: Protocol = Protocol {
    name: "Dark Project KD3B",
    source: "integrations/dark/src/protocols/kd3b.rs",
    models: Models::List(&[(0x195d, 0x2061)]),
    usages: &[(0xffc2, Some(4))],
    ids: &[0x08],
    rules: &[both("light frame", &[Is(1, 0x07)], Cut(5, Lights))],
    ..PLAIN
};
