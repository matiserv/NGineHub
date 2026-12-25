//! Słuchawki Arctis poza rodziną Nova Pro, którą opisuje moduł `nova`.
//!
//! Znaczenie poleceń według dokumentacji społeczności (HeadsetControl,
//! Linux-Arctis-Manager). Każda rodzina to tabela: co można ustawić i jak
//! odczytać stan.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::packet::Packet;

/// Jak wartość trafia do pakietu, zaraz za kodem polecenia.
#[derive(Clone, Copy, Debug)]
enum Shape {
    Byte,
    /// Włącznik, przerwa i poziom.
    Level(&'static [u8]),
    /// Sekundy, starszy bajt pierwszy. Wartość jest w minutach.
    Seconds,
    /// Dziesiątki minut.
    Tens,
    /// Numer na liście minut.
    Index,
    /// Gotowa krzywa korektora.
    Curve(Curve),
}

#[derive(Clone, Copy, Debug)]
enum Curve {
    /// Bajt na pasmo: zero decybeli i kroki po 0,5 dB. Liczba pasm.
    Plain(u8, usize),
    /// Częstotliwość, rodzaj, wzmocnienie i dobroć. Kroki po 0,5 dB od 20.
    Half,
    /// To samo, ale wzmocnienie ze znakiem w krokach po 0,1 dB.
    Tenth,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Switch,
    Choice(&'static [(u8, &'static str)]),
    Range(u8, u8),
    Minutes(&'static [u8]),
}

#[derive(Clone, Copy, Debug)]
pub struct Control {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    pub kind: Kind,
    command: &'static [u8],
    shape: Shape,
}

const fn control(
    id: &'static str,
    name: &'static str,
    command: &'static [u8],
    kind: Kind,
) -> Control {
    Control {
        id,
        name,
        hint: "",
        kind,
        command,
        shape: Shape::Byte,
    }
}

const fn shaped(control: Control, shape: Shape) -> Control {
    Control { shape, ..control }
}

const fn noted(control: Control, hint: &'static str) -> Control {
    Control { hint, ..control }
}

/// Co znaczy bajt odpowiedzi.
#[derive(Clone, Copy, Debug)]
enum Field {
    /// Procent baterii. Przy dwóch polach liczy się słabsza.
    Percent,
    /// Cztery kreski.
    Bars,
    /// Zakres baterii od – do.
    Between(u8, u8),
    /// Połączone, gdy bajt jest równy.
    Online(u8),
    /// Wyłączone, gdy bajt jest równy.
    Offline(u8),
    Charging(u8),
    Game,
    Chat,
    Muted(u8),
    /// Bieżąca wartość ustawienia.
    Value(&'static str),
}

#[derive(Clone, Copy, Debug)]
struct Query {
    command: &'static [u8],
    /// Odpowiedź zaczyna się kodem polecenia.
    tagged: bool,
    fields: &'static [(usize, Field)],
}

const fn query(command: &'static [u8], fields: &'static [(usize, Field)]) -> Query {
    Query {
        command,
        tagged: true,
        fields,
    }
}

#[derive(Debug)]
pub struct Family {
    /// Numer raportu, a zarazem pierwszy bajt poleceń nowszych słuchawek.
    id: u8,
    feature: bool,
    length: usize,
    pub interface: i32,
    pub page: u16,
    pub controls: &'static [Control],
    queries: &'static [Query],
    save: &'static [u8],
    /// Prosi słuchawki, żeby pokrętło sterowało programem, a nie nimi.
    dial: Option<u8>,
    /// Pokrętło przysyła zdarzenia, które rozumiemy.
    pub has_dial: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub pid: u16,
    pub name: &'static str,
    pub family: &'static Family,
}

/// Stan odczytany ze słuchawek.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HeadsetState {
    pub model: u16,
    pub connected: bool,
    pub battery: Option<u8>,
    pub charging: bool,
    pub muted: Option<bool>,
    pub dial: Option<(u8, u8)>,
    /// Ustawienia, które słuchawki same podały.
    pub values: BTreeMap<String, u8>,
}

const OFF_TIMES: &[u8] = &[0, 5, 10, 15, 30, 45, 60, 90];
const LEVELS: &[(u8, &str)] = &[(0, "wyłączony"), (1, "cichy"), (2, "średni"), (3, "głośny")];
const LIGHT: &[(u8, &str)] = &[(0, "zgaszona"), (1, "słaba"), (2, "średnia"), (3, "jasna")];
const CALLS: &[(u8, &str)] = &[(0, "bez zmian"), (1, "ciszej o 12 dB"), (2, "wycisz")];
const CURVES: &[(u8, &str)] = &[(0, "płaski"), (1, "bas"), (2, "uśmiech"), (3, "kroki")];
const AROUND: &[(u8, &str)] = &[
    (0, "wyłączone"),
    (1, "słychać otoczenie"),
    (2, "redukcja hałasu"),
];
const THREE: &[(u8, &str)] = &[(1, "słabo"), (2, "średnio"), (3, "mocno")];

const EQ: &str = "Korektor zapisany w słuchawkach";
const EQ_NOTE: &str = "Działa też bez komputera. Gdy korzystasz z korektora programu, wybierz tu \
                       „płaski”, żeby się nie nakładały.";

const fn sidetone(command: &'static [u8], kind: Kind) -> Control {
    control("sidetone", "Własny głos w słuchawkach", command, kind)
}

const fn mic(command: &'static [u8], low: u8, high: u8) -> Control {
    control(
        "mic",
        "Czułość mikrofonu słuchawek",
        command,
        Kind::Range(low, high),
    )
}

const fn off(command: &'static [u8]) -> Control {
    control(
        "off",
        "Wyłącz nieużywane słuchawki",
        command,
        Kind::Minutes(OFF_TIMES),
    )
}

const fn limiter(command: &'static [u8]) -> Control {
    let control = control("limiter", "Ogranicznik głośności", command, Kind::Switch);
    noted(
        control,
        "Chroni słuch przed nagłymi, bardzo głośnymi dźwiękami.",
    )
}

const fn light(command: &'static [u8]) -> Control {
    control(
        "mute-light",
        "Dioda wyciszenia przy mikrofonie",
        command,
        Kind::Choice(LIGHT),
    )
}

const fn curve(shape: Curve) -> Control {
    noted(
        shaped(
            control("eq", EQ, &[0x33], Kind::Choice(CURVES)),
            Shape::Curve(shape),
        ),
        EQ_NOTE,
    )
}

const fn bluetooth(command: &'static [u8]) -> Control {
    control(
        "bt-start",
        "Bluetooth razem ze słuchawkami",
        command,
        Kind::Switch,
    )
}

const fn call(command: &'static [u8]) -> Control {
    control(
        "bt-call",
        "Gdy dzwoni telefon, dźwięk komputera",
        command,
        Kind::Choice(CALLS),
    )
}

const NOVA: Family = Family {
    id: 0,
    feature: false,
    length: 64,
    interface: 3,
    page: 0xffc0,
    controls: &[],
    queries: &[],
    save: &[0x09],
    dial: None,
    has_dial: true,
};

/// Arctis 1, 7X i 7P.
static ARCTIS_1: Family = Family {
    id: 6,
    length: 30,
    interface: 3,
    page: 0xff43,
    has_dial: false,
    controls: &[
        shaped(sidetone(&[0x35], Kind::Range(0, 0x12)), Shape::Level(&[0])),
        off(&[0x53]),
    ],
    queries: &[query(
        &[0x12],
        &[
            (1, Field::Online(3)),
            (2, Field::Percent),
            (3, Field::Muted(1)),
        ],
    )],
    ..NOVA
};

/// Arctis 7. Pokrętło miesza dźwięk samo, wewnątrz nadajnika.
static ARCTIS_7: Family = Family {
    id: 6,
    length: 30,
    interface: 5,
    page: 0xff43,
    has_dial: false,
    controls: &[
        shaped(sidetone(&[0x35], Kind::Range(0, 0x12)), Shape::Level(&[0])),
        off(&[0x51]),
        control(
            "mute-light",
            "Podświetlenie po wyciszeniu",
            &[0x45],
            Kind::Choice(&[(1, "świeci"), (2, "pulsuje")]),
        ),
        control(
            "led",
            "Dioda nadajnika",
            &[0x55, 0x01],
            Kind::Choice(&[(0, "zgaszona"), (2, "świeci")]),
        ),
    ],
    queries: &[
        query(&[0x14], &[(1, Field::Online(3))]),
        query(&[0x18], &[(1, Field::Percent)]),
        query(&[0x30], &[(1, Field::Muted(1))]),
    ],
    ..NOVA
};

/// Arctis 9. Pokrętło miesza dźwięk samo, wewnątrz nadajnika.
static ARCTIS_9: Family = Family {
    length: 30,
    interface: 2,
    has_dial: false,
    controls: &[
        sidetone(&[0x06, 0], Kind::Range(0xc0, 0xfd)),
        shaped(off(&[0x04, 0]), Shape::Seconds),
        control(
            "surround",
            "Dźwięk przestrzenny DTS",
            &[0x07, 0],
            Kind::Switch,
        ),
        bluetooth(&[0x2b, 0]),
        control(
            "bt-call",
            "Gdy dzwoni telefon, dźwięk komputera",
            &[0x2c, 0],
            Kind::Choice(&[(0, "bez zmian"), (2, "ciszej o 12 dB"), (1, "wycisz")]),
        ),
    ],
    queries: &[Query {
        command: &[0x20, 0],
        tagged: false,
        fields: &[
            (1, Field::Online(1)),
            (3, Field::Between(0x64, 0x9a)),
            (4, Field::Charging(1)),
            (5, Field::Muted(1)),
        ],
    }],
    save: &[0x09, 0],
    ..NOVA
};

/// Arctis Pro Wireless.
static ARCTIS_PRO: Family = Family {
    length: 30,
    interface: 0,
    page: 0xff00,
    has_dial: false,
    controls: &[
        sidetone(&[0x39, 0xaa], Kind::Range(0, 9)),
        limiter(&[0x27, 0xaa]),
        shaped(
            control(
                "off",
                "Wyłącz nieużywane słuchawki",
                &[0x3c, 0xaa],
                Kind::Minutes(&[0, 10, 20, 30, 60, 90, 120]),
            ),
            Shape::Tens,
        ),
        control(
            "screen",
            "Jasność ekranu",
            &[0x85, 0xaa],
            Kind::Range(0, 10),
        ),
        control(
            "mute-light",
            "Dioda wyciszenia przy mikrofonie",
            &[0x3e, 0xaa],
            Kind::Range(0, 10),
        ),
        bluetooth(&[0x62, 0xaa]),
        control(
            "bt-mute",
            "Wycisz grę podczas rozmowy Bluetooth",
            &[0x63, 0xaa],
            Kind::Switch,
        ),
    ],
    queries: &[
        Query {
            command: &[0x41, 0xaa],
            tagged: false,
            fields: &[(0, Field::Online(4))],
        },
        Query {
            command: &[0x40, 0xaa],
            tagged: false,
            fields: &[(0, Field::Bars)],
        },
    ],
    save: &[0x09, 0xaa],
    ..NOVA
};

/// Przewodowa stacja GameDAC pierwszej generacji.
static GAME_DAC: Family = Family {
    interface: 2,
    has_dial: false,
    controls: &[
        control("surround", "Dźwięk przestrzenny DTS", &[0x2a], Kind::Switch),
        control(
            "mic-level",
            "Wyrównywanie głośności mikrofonu",
            &[0x3a],
            Kind::Switch,
        ),
        control("mic-gate", "Bramka szumów mikrofonu", &[0x3c], Kind::Switch),
        control(
            "line-out",
            "Wyjście liniowe",
            &[0x43],
            Kind::Choice(&[(1, "Głośniki"), (2, "Stream")]),
        ),
    ],
    ..NOVA
};

/// Arctis 7+, 7P+ i 7X+.
static ARCTIS_7_PLUS: Family = Family {
    controls: &[
        sidetone(&[0x39], Kind::Choice(LEVELS)),
        mic(&[0x37], 1, 7),
        light(&[0xae]),
        off(&[0xa3]),
        curve(Curve::Plain(0x18, 10)),
    ],
    queries: STATUS_BARS,
    ..NOVA
};

const STATUS_BARS: &[Query] = &[query(
    &[0xb0],
    &[
        (1, Field::Online(3)),
        (2, Field::Bars),
        (3, Field::Charging(1)),
        (4, Field::Game),
        (5, Field::Chat),
    ],
)];

static NOVA_3: Family = Family {
    id: 6,
    feature: true,
    length: 63,
    interface: 4,
    has_dial: false,
    controls: &[
        sidetone(&[0x39], Kind::Choice(LEVELS)),
        mic(&[0x37], 1, 10),
        light(&[0xae]),
        curve(Curve::Plain(0x14, 6)),
    ],
    ..NOVA
};

/// Status słuchawek, które podają baterię w procentach na trzecim miejscu.
const STATUS_WIDE: &[Query] = &[query(
    &[0xb0],
    &[
        (1, Field::Online(3)),
        (3, Field::Percent),
        (4, Field::Charging(1)),
        (5, Field::Game),
        (6, Field::Chat),
    ],
)];

static NOVA_3_WIRELESS: Family = Family {
    controls: &[
        sidetone(&[0x39], Kind::Range(0, 10)),
        mic(&[0x37], 0, 15),
        limiter(&[0x27]),
        off(&[0xa3]),
        curve(Curve::Tenth),
    ],
    queries: STATUS_WIDE,
    dial: Some(0x49),
    ..NOVA
};

static NOVA_4: Family = Family {
    controls: &[
        sidetone(&[0x39], Kind::Choice(LEVELS)),
        mic(&[0x37], 0, 7),
        limiter(&[0x3a]),
        off(&[0xa3]),
        curve(Curve::Plain(0x18, 10)),
    ],
    queries: STATUS_BARS,
    ..NOVA
};

static NOVA_5: Family = Family {
    controls: &[
        sidetone(&[0x39], Kind::Range(0, 10)),
        mic(&[0x37], 0, 15),
        limiter(&[0x27]),
        control(
            "mute-light",
            "Dioda wyciszenia przy mikrofonie",
            &[0xae],
            Kind::Choice(&[(0, "zgaszona"), (1, "słaba"), (4, "średnia"), (10, "jasna")]),
        ),
        off(&[0xa3]),
        control(
            "radio",
            "Połączenie radiowe",
            &[0x35],
            Kind::Choice(&[(0, "większy zasięg"), (1, "najmniejsze opóźnienie")]),
        ),
        curve(Curve::Half),
    ],
    queries: &[
        STATUS_WIDE[0],
        query(
            &[0xa0],
            &[(1, Field::Value("off")), (2, Field::Value("mute-light"))],
        ),
        query(&[0x36], &[(1, Field::Value("radio"))]),
    ],
    ..NOVA
};

static NOVA_7: Family = Family {
    controls: &[
        sidetone(&[0x39], Kind::Choice(LEVELS)),
        mic(&[0x37], 0, 7),
        limiter(&[0x3a]),
        light(&[0xae]),
        off(&[0xa3]),
        bluetooth(&[0xb2]),
        call(&[0xb3]),
        curve(Curve::Plain(0x14, 10)),
    ],
    queries: STATUS_BARS,
    ..NOVA
};

/// Druga generacja mówi więcej o sobie, a korektor zapisuje inaczej.
static NOVA_7_GEN_2: Family = Family {
    controls: &[
        sidetone(&[0x39], Kind::Choice(LEVELS)),
        mic(&[0x37], 0, 7),
        limiter(&[0x3a]),
        light(&[0xae]),
        off(&[0xa3]),
        bluetooth(&[0xb2]),
        call(&[0xb3]),
    ],
    queries: &[
        query(
            &[0xb0],
            &[
                (1, Field::Online(3)),
                (2, Field::Percent),
                (3, Field::Charging(1)),
                (4, Field::Game),
                (5, Field::Chat),
                (7, Field::Value("bt-start")),
                (8, Field::Value("bt-call")),
            ],
        ),
        query(
            &[0x20],
            &[
                (1, Field::Value("mic")),
                (2, Field::Value("sidetone")),
                (3, Field::Value("limiter")),
            ],
        ),
        query(
            &[0xa0],
            &[(1, Field::Value("off")), (2, Field::Value("mute-light"))],
        ),
    ],
    ..NOVA
};

/// Nova Elite i Nova Pro Omni.
static NOVA_ELITE: Family = Family {
    id: 1,
    length: 63,
    controls: &[
        shaped(sidetone(&[0x38], Kind::Range(0, 10)), Shape::Level(&[])),
        mic(&[0x37], 1, 10),
        control("anc", "Dźwięki z otoczenia", &[0xbd], Kind::Choice(AROUND)),
        control(
            "anc-level",
            "Siła redukcji hałasu",
            &[0xb8],
            Kind::Choice(THREE),
        ),
        control("around", "Głośność otoczenia", &[0xb9], Kind::Range(1, 10)),
        limiter(&[0x27]),
        control(
            "mute-light",
            "Dioda wyciszenia przy mikrofonie",
            &[0xbf],
            Kind::Range(1, 10),
        ),
        control("screen", "Jasność ekranu", &[0x85], Kind::Range(1, 10)),
        shaped(
            control(
                "off",
                "Wyłącz nieużywane słuchawki",
                &[0xc1],
                Kind::Minutes(&crate::nova::MINUTES),
            ),
            Shape::Index,
        ),
        bluetooth(&[0xb2]),
        call(&[0xb3]),
        control(
            "line-out",
            "Wyjście liniowe",
            &[0x43],
            Kind::Choice(&[(1, "Głośniki"), (2, "Stream")]),
        ),
    ],
    queries: &[
        query(
            &[0xb0],
            &[
                (1, Field::Value("bt-start")),
                (2, Field::Value("bt-call")),
                (5, Field::Percent),
                (7, Field::Value("around")),
                (8, Field::Muted(1)),
                (9, Field::Value("anc")),
                (10, Field::Value("mute-light")),
                (11, Field::Value("off")),
                (14, Field::Offline(1)),
                (14, Field::Charging(2)),
                (15, Field::Value("anc-level")),
            ],
        ),
        query(&[0x80], &[(2, Field::Value("screen"))]),
    ],
    dial: Some(0x49),
    ..NOVA
};

static GAME_BUDS: Family = Family {
    has_dial: false,
    controls: &[
        sidetone(&[0x39], Kind::Choice(LEVELS)),
        mic(&[0x37], 1, 10),
        control("anc", "Dźwięki z otoczenia", &[0xbd], Kind::Choice(AROUND)),
        control(
            "anc-level",
            "Siła redukcji hałasu",
            &[0xb8],
            Kind::Choice(THREE),
        ),
        control("around", "Głośność otoczenia", &[0xb9], Kind::Range(1, 10)),
        limiter(&[0x27]),
        control("wear", "Wykrywaj wyjęcie z ucha", &[0xc5], Kind::Switch),
        off(&[0xc1]),
    ],
    queries: &[query(
        &[0xb0],
        &[
            (3, Field::Online(3)),
            (4, Field::Online(3)),
            (5, Field::Percent),
            (6, Field::Percent),
            (7, Field::Value("around")),
            (8, Field::Value("anc-level")),
            (9, Field::Value("anc")),
            (11, Field::Value("off")),
            (12, Field::Value("wear")),
        ],
    )],
    ..NOVA
};

const fn model(pid: u16, name: &'static str, family: &'static Family) -> Model {
    Model { pid, name, family }
}

pub static MODELS: [Model; 46] = [
    model(0x12b3, "Arctis 1 Wireless", &ARCTIS_1),
    model(0x12b6, "Arctis 1 Wireless Xbox", &ARCTIS_1),
    model(0x12d0, "Arctis 1 Wireless Cyberpunk 2077", &ARCTIS_1),
    model(0x12d2, "Arctis 1 Wireless Xbox Cyberpunk 2077", &ARCTIS_1),
    model(0x12d5, "Arctis 7P", &ARCTIS_1),
    model(0x12d7, "Arctis 7X", &ARCTIS_1),
    model(0x1260, "Arctis 7", &ARCTIS_7),
    model(0x12ad, "Arctis 7 (2019)", &ARCTIS_7),
    model(0x220e, "Arctis 7+", &ARCTIS_7_PLUS),
    model(0x2236, "Arctis 7+ Destiny 2", &ARCTIS_7_PLUS),
    model(0x2212, "Arctis 7P+", &ARCTIS_7_PLUS),
    model(0x2216, "Arctis 7X+", &ARCTIS_7_PLUS),
    model(0x12c2, "Arctis 9", &ARCTIS_9),
    model(0x12c4, "Arctis 9 (nowsza)", &ARCTIS_9),
    model(0x1290, "Arctis Pro Wireless", &ARCTIS_PRO),
    model(0x1280, "Arctis Pro + GameDAC", &GAME_DAC),
    model(0x12ec, "Arctis Nova 3", &NOVA_3),
    model(0x2269, "Arctis Nova 3P Wireless", &NOVA_3_WIRELESS),
    model(0x226d, "Arctis Nova 3X Wireless", &NOVA_3_WIRELESS),
    model(0x12f2, "Arctis Nova 4", &NOVA_4),
    model(0x12f6, "Arctis Nova 4X", &NOVA_4),
    model(0x2232, "Arctis Nova 5", &NOVA_5),
    model(0x2253, "Arctis Nova 5X", &NOVA_5),
    model(0x2264, "Arctis Nova 5X White", &NOVA_5),
    model(0x2202, "Arctis Nova 7", &NOVA_7),
    model(0x2206, "Arctis Nova 7X", &NOVA_7),
    model(0x2258, "Arctis Nova 7X White", &NOVA_7),
    model(0x220a, "Arctis Nova 7P", &NOVA_7),
    model(0x223a, "Arctis Nova 7 Diablo IV", &NOVA_7),
    model(0x227a, "Arctis Nova 7 WoW", &NOVA_7),
    model(0x22a4, "Arctis Nova 7X", &NOVA_7),
    model(0x227e, "Arctis Nova 7 Gen 2", &NOVA_7_GEN_2),
    model(0x229e, "Arctis Nova 7X Gen 2", &NOVA_7_GEN_2),
    model(0x2298, "Arctis Nova 7P Gen 2", &NOVA_7_GEN_2),
    model(0x22a1, "Arctis Nova 7", &NOVA_7_GEN_2),
    model(0x22a5, "Arctis Nova 7X", &NOVA_7_GEN_2),
    model(0x22ad, "Arctis Nova 7X White", &NOVA_7_GEN_2),
    model(0x22a7, "Arctis Nova 7P", &NOVA_7_GEN_2),
    model(0x22ab, "Arctis Nova 7 WoW", &NOVA_7_GEN_2),
    model(0x22a9, "Arctis Nova 7 Diablo IV", &NOVA_7_GEN_2),
    model(0x2290, "Arctis Nova Pro Omni", &NOVA_ELITE),
    model(0x2244, "Arctis Nova Elite", &NOVA_ELITE),
    model(0x2270, "Arctis Nova Elite SNG", &NOVA_ELITE),
    model(0x2272, "Arctis Nova Elite", &NOVA_ELITE),
    model(0x230a, "Arctis GameBuds", &GAME_BUDS),
    model(0x2317, "Arctis GameBuds X", &GAME_BUDS),
];

pub fn find(pid: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.pid == pid)
}

/// Krzywe w decybelach dla dziesięciu pasm od 32 Hz do 16 kHz.
const SHAPES: [[f32; 10]; 4] = [
    [0.0; 10],
    [5.0, 5.0, 4.0, 2.0, 0.0, -1.0, -1.0, 0.0, 0.0, 0.0],
    [4.0, 3.5, 2.0, -1.0, -2.5, -2.5, -1.0, 2.0, 3.5, 4.0],
    [-5.0, -4.0, -2.0, -1.0, 0.0, 2.0, 5.0, 5.0, 2.0, 0.0],
];
const CENTERS: [u16; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16_000];

impl Curve {
    fn bytes(self, choice: u8) -> Vec<u8> {
        let shape = SHAPES[(choice as usize).min(SHAPES.len() - 1)];
        let half = |db: f32| (db * 2.0).round() as i16;
        match self {
            Curve::Plain(zero, 10) => shape.map(|db| (zero as i16 + half(db)) as u8).to_vec(),
            // Sześć pasm bierzemy równomiernie z dziesięciu.
            Curve::Plain(zero, bands) => (0..bands)
                .map(|n| shape[n * 9 / (bands - 1)])
                .map(|db| (zero as i16 + half(db)) as u8)
                .collect(),
            Curve::Half | Curve::Tenth => CENTERS
                .iter()
                .zip(shape)
                .flat_map(|(center, db)| {
                    let gain = match self {
                        Curve::Half => (20 + half(db)) as u8,
                        _ => (db * 10.0).round() as i8 as u8,
                    };
                    let [low, high] = center.to_le_bytes();
                    let [q_low, q_high] = 1414u16.to_le_bytes();
                    [low, high, 1, gain, q_low, q_high]
                })
                .collect(),
        }
    }
}

impl Control {
    /// Najbliższa wartość, którą słuchawki rozumieją.
    pub fn nearest(&self, value: u8) -> u8 {
        let near = |list: &mut dyn Iterator<Item = u8>| {
            list.min_by_key(|v| v.abs_diff(value)).unwrap_or(0)
        };
        match self.kind {
            Kind::Switch => (value != 0) as u8,
            Kind::Range(low, high) => value.clamp(low, high),
            Kind::Choice(list) => near(&mut list.iter().map(|(v, _)| *v)),
            Kind::Minutes(list) => near(&mut list.iter().copied()),
        }
    }

    fn payload(&self, value: u8) -> Vec<u8> {
        let value = self.nearest(value);
        let mut bytes = self.command.to_vec();
        match self.shape {
            Shape::Byte => bytes.push(value),
            Shape::Level(gap) => {
                bytes.push((value > 0) as u8);
                bytes.extend(gap);
                bytes.push(value);
            }
            Shape::Seconds => bytes.extend((value as u16 * 60).to_be_bytes()),
            Shape::Tens => bytes.push(value / 10),
            Shape::Index => {
                let Kind::Minutes(list) = self.kind else {
                    return bytes;
                };
                bytes.push(list.iter().position(|m| *m == value).unwrap_or(0) as u8);
            }
            Shape::Curve(curve) => bytes.extend(curve.bytes(value)),
        }
        bytes
    }

    /// Odczytany bajt jako wartość ustawienia.
    fn read(&self, raw: u8) -> Option<u8> {
        let value = match (self.shape, self.kind) {
            (Shape::Index, Kind::Minutes(list)) => *list.get(raw as usize)?,
            _ => raw,
        };
        match self.kind {
            Kind::Range(low, high) => (low..=high).contains(&value).then_some(value),
            Kind::Switch => (value <= 1).then_some(value),
            _ => Some(self.nearest(value)),
        }
    }
}

impl Family {
    fn packet(&self, bytes: Vec<u8>) -> Packet {
        let packet = if self.feature {
            Packet::feature(self.id, bytes)
        } else {
            Packet::write(self.id, bytes)
        };
        packet.padded(self.length)
    }

    pub fn control(&self, id: &str) -> Option<&'static Control> {
        self.controls.iter().find(|c| c.id == id)
    }

    pub fn set(&self, id: &str, value: u8) -> Option<Packet> {
        self.control(id).map(|c| self.packet(c.payload(value)))
    }

    pub fn save(&self) -> Packet {
        self.packet(self.save.to_vec())
    }

    /// Oddaje pokrętło programowi albo z powrotem słuchawkom.
    pub fn dial(&self, on: bool) -> Option<Packet> {
        self.dial.map(|code| self.packet(vec![code, on as u8]))
    }

    /// Zapytania o stan, które niczego nie zmieniają.
    pub fn queries(&self) -> Vec<Packet> {
        self.queries
            .iter()
            .map(|q| self.packet(q.command.to_vec()))
            .collect()
    }

    /// Obcina numer raportu, jeśli słuchawki go używają.
    fn body<'a>(&self, raw: &'a [u8]) -> &'a [u8] {
        &raw[raw.len().min((self.id != 0) as usize)..]
    }

    /// Czy to odpowiedź na zapytanie o tym numerze.
    pub fn answers(&self, query: usize, raw: &[u8]) -> bool {
        let Some(query) = self.queries.get(query) else {
            return false;
        };
        let body = self.body(raw);
        (!query.tagged || body.starts_with(query.command))
            && query.fields.iter().all(|(index, _)| *index < body.len())
    }

    pub fn apply(&self, query: usize, raw: &[u8], state: &mut HeadsetState) {
        if !self.answers(query, raw) {
            return;
        }
        let body = self.body(raw);
        let (mut battery, mut online, mut dial) = (None, None, (None, None));
        for (at, field) in self.queries[query].fields {
            let Some(byte) = body.get(*at).copied() else {
                continue;
            };
            let level = match field {
                Field::Percent => Some(byte.min(100)),
                Field::Bars => Some(byte.min(4) * 25),
                Field::Between(low, high) => {
                    let span = (high - low) as u16;
                    Some((byte.clamp(*low, *high) - low) as u16 * 100 / span).map(|v| v as u8)
                }
                _ => None,
            };
            if let Some(level) = level {
                // Wyłączona słuchawka z pary podaje zero.
                let paired = battery.filter(|b| *b > 0 && level > 0);
                battery =
                    Some(paired.map_or(level.max(battery.unwrap_or(0)), |b: u8| b.min(level)));
            }
            match field {
                Field::Online(v) => online = Some(online.unwrap_or(false) || byte == *v),
                Field::Offline(v) => online = Some(byte != *v),
                Field::Charging(v) => state.charging = byte == *v,
                Field::Muted(v) => state.muted = Some(byte == *v),
                Field::Game => dial.0 = Some(byte.min(100)),
                Field::Chat => dial.1 = Some(byte.min(100)),
                Field::Value(id) => {
                    if let Some(value) = self.control(id).and_then(|c| c.read(byte)) {
                        state.values.insert((*id).to_string(), value);
                    }
                }
                _ => {}
            }
        }
        state.battery = battery.or(state.battery);
        state.connected = online.unwrap_or(state.connected);
        if let (Some(game), Some(chat), true) = (dial.0, dial.1, state.connected) {
            state.dial = Some((game, chat));
        }
    }

    /// Zdarzenie wysłane bez pytania. `true`: warto zapytać o stan od nowa.
    pub fn event(&self, raw: &[u8], state: &mut HeadsetState) -> bool {
        match self.body(raw) {
            [0x45, game, chat, ..] if self.has_dial => {
                state.dial = Some(((*game).min(100), (*chat).min(100)));
                false
            }
            [code, ..] => (0xb0..=0xc5).contains(code),
            [] => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn family(pid: u16) -> &'static Family {
        find(pid).unwrap().family
    }

    fn set(pid: u16, id: &str, value: u8) -> Vec<u8> {
        family(pid).set(id, value).unwrap().raw()
    }

    #[test]
    fn settings_encode_as_documented() {
        assert_eq!(set(0x12b3, "sidetone", 9)[..5], [6, 0x35, 1, 0, 9]);
        assert_eq!(set(0x12b3, "sidetone", 0)[..5], [6, 0x35, 0, 0, 0]);
        assert_eq!(set(0x12b3, "sidetone", 9).len(), 31);
        assert_eq!(set(0x1260, "off", 30)[..3], [6, 0x51, 30]);
        assert_eq!(set(0x1260, "led", 2)[..4], [6, 0x55, 1, 2]);
        assert_eq!(set(0x12c2, "off", 10)[..5], [0, 4, 0, 2, 0x58]);
        assert_eq!(set(0x12c2, "sidetone", 0)[..4], [0, 6, 0, 0xc0]);
        assert_eq!(set(0x1290, "off", 30)[..4], [0, 0x3c, 0xaa, 3]);
        assert_eq!(set(0x2202, "limiter", 1)[..3], [0, 0x3a, 1]);
        assert_eq!(set(0x2232, "limiter", 1)[..3], [0, 0x27, 1]);
        assert_eq!(set(0x2290, "sidetone", 10)[..4], [1, 0x38, 1, 10]);
        assert_eq!(set(0x2290, "off", 15)[..3], [1, 0xc1, 4]);
        assert!(family(0x12ec).set("sidetone", 2).unwrap().feature);
        assert_eq!(family(0x2202).save().raw()[..2], [0, 9]);
    }

    #[test]
    fn curves_use_the_scale_of_each_family() {
        assert_eq!(
            set(0x220e, "eq", 0)[..13],
            [0, 0x33, 24, 24, 24, 24, 24, 24, 24, 24, 24, 24, 0]
        );
        assert_eq!(set(0x2202, "eq", 1)[2..8], [30, 30, 28, 24, 20, 18]);
        assert_eq!(set(0x12ec, "eq", 3)[2..8], [10, 12, 18, 24, 30, 20]);
        let nova_5 = set(0x2232, "eq", 1);
        assert_eq!(nova_5[2..8], [32, 0, 1, 30, 0x86, 0x05]);
        assert_eq!(nova_5.len(), 65);
        assert_eq!(set(0x2269, "eq", 3)[2..8], [32, 0, 1, 206, 0x86, 0x05]);
    }

    #[test]
    fn status_is_read_as_documented() {
        let mut state = HeadsetState::default();
        family(0x2202).apply(0, &[0xb0, 3, 2, 1, 100, 40], &mut state);
        assert_eq!(
            (state.connected, state.battery, state.charging),
            (true, Some(50), true)
        );
        assert_eq!(state.dial, Some((100, 40)));

        let mut state = HeadsetState::default();
        family(0x2232).apply(0, &[0xb0, 2, 0, 77, 0, 100, 100], &mut state);
        assert_eq!(
            (state.connected, state.battery, state.dial),
            (false, Some(77), None)
        );

        let mut state = HeadsetState::default();
        let reply = [6, 0x12, 3, 64, 1];
        assert!(family(0x12b3).answers(0, &reply) && !family(0x12b3).answers(0, &[6, 0x30, 3]));
        family(0x12b3).apply(0, &reply, &mut state);
        assert_eq!(
            (state.connected, state.battery, state.muted),
            (true, Some(64), Some(true))
        );

        let mut state = HeadsetState::default();
        let mut reply = [0u8; 20];
        reply[..2].copy_from_slice(&[1, 0xb0]);
        (reply[6], reply[10], reply[12], reply[15]) = (80, 2, 6, 2);
        family(0x2290).apply(0, &reply, &mut state);
        assert_eq!(
            (state.connected, state.battery, state.charging),
            (true, Some(80), true)
        );
        assert_eq!((state.values["anc"], state.values["off"]), (2, 60));
    }

    #[test]
    fn incomplete_status_does_not_mix_old_and_new_readings() {
        let nova = family(0x2202);
        let mut state = HeadsetState::default();
        nova.apply(0, &[0xb0, 3, 2, 1, 100, 40], &mut state);
        let previous = state.clone();
        for invalid in [
            &[0xb0, 0, 1][..],
            &[0xb0, 3, 4, 0, 50],
            &[0xc0, 0, 1, 0, 0, 0],
        ] {
            assert!(!nova.answers(0, invalid));
            nova.apply(0, invalid, &mut state);
            assert_eq!(state, previous);
        }
        assert!(!family(0x12c2).answers(0, &[]));
        assert!(!nova.answers(usize::MAX, &[0xff; 64]));
    }

    #[test]
    fn the_weaker_earbud_counts() {
        let status = |left: u8, right: u8, a: u8, b: u8| {
            let mut state = HeadsetState::default();
            let reply = [0xb0, 0, 0, left, right, a, b, 5, 2, 1, 0, 30, 1];
            family(0x230a).apply(0, &reply, &mut state);
            (state.connected, state.battery)
        };
        assert_eq!(status(3, 3, 80, 60), (true, Some(60)));
        assert_eq!(status(3, 1, 80, 0), (true, Some(80)));
        assert_eq!(status(1, 3, 0, 55), (true, Some(55)));
        assert!(!status(1, 1, 0, 0).0);
    }

    #[test]
    fn dial_events_move_only_dials_that_talk_to_us() {
        let mut state = HeadsetState::default();
        assert!(!family(0x2202).event(&[0x45, 100, 30], &mut state));
        assert_eq!(state.dial, Some((100, 30)));
        assert!(family(0x2202).event(&[0xb7, 3], &mut state));
        let mut state = HeadsetState::default();
        family(0x2290).event(&[7, 0x45, 20, 100], &mut state);
        assert_eq!(state.dial, Some((20, 100)));
        let mut state = HeadsetState::default();
        family(0x1260).event(&[6, 0x45, 20, 100], &mut state);
        assert_eq!(state.dial, None);
    }

    #[test]
    fn tables_are_consistent() {
        let mut ids: Vec<u16> = MODELS.iter().map(|m| m.pid).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), MODELS.len());
        for model in &MODELS {
            let family = model.family;
            for (n, control) in family.controls.iter().enumerate() {
                assert!(family.controls[..n].iter().all(|c| c.id != control.id));
                for value in [0, 1, 10, 255] {
                    let raw = family.set(control.id, value).unwrap().raw();
                    assert!(raw.len() <= 65, "{} {}", model.name, control.id);
                }
            }
            for query in family.queries {
                for (_, field) in query.fields {
                    if let Field::Value(id) = field {
                        assert!(family.control(id).is_some(), "{} {id}", model.name);
                    }
                }
            }
        }
    }
}
