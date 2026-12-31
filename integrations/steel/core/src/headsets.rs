//! Słuchawki Arctis poza rodziną Nova Pro, którą opisuje moduł `nova`.
//!
//! Znaczenie poleceń według dokumentacji społeczności (HeadsetControl,
//! Linux-Arctis-Manager, steelmc). Każda rodzina to tabela: co można ustawić
//! i jak odczytać stan.

use std::collections::BTreeMap;
use std::sync::Arc;

use ngine_core::device::{Choice, Setting, Value};
use ngine_core::t;

use crate::controls::{Control, Shape, choice, minutes, percent, range, switch};
use crate::family::{COMMON, Family, Field, Query, query};
use crate::onboard_eq::Scale;
use crate::settings::{Adjustable, Port, Values};

#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub pid: u16,
    pub name: &'static str,
    pub family: &'static Family,
}

fn off_times() -> Arc<[Choice]> {
    minutes(&[0, 5, 10, 15, 30, 45, 60, 90])
}

fn levels() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("steel.headset.low_off")),
        (1, t!("steel.headset.quiet")),
        (2, t!("steel.headset.medium")),
        (3, t!("steel.headset.loud")),
    ])
}

fn light() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("steel.controls.off")),
        (1, t!("steel.controls.low")),
        (2, t!("steel.controls.medium")),
        (3, t!("steel.controls.bright")),
    ])
}

fn light_of_nova_5() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("steel.controls.off")),
        (1, t!("steel.controls.low")),
        (4, t!("steel.controls.medium")),
        (10, t!("steel.controls.bright")),
    ])
}

pub(crate) fn calls() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("steel.headset.unchanged")),
        (1, t!("steel.headset.reduce")),
        (2, t!("steel.headset.mute")),
    ])
}

pub(crate) fn surroundings() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("steel.headset.disabled")),
        (1, t!("steel.controls.ambient")),
        (2, t!("steel.headset.anc")),
    ])
}

pub(crate) fn line_outputs() -> Arc<[Choice]> {
    Choice::list(&[(1, t!("steel.headset.speakers")), (2, "Stream")])
}

const fn sidetone(command: &'static [u8]) -> Control {
    choice(Setting::Sidetone, command, levels)
}

const fn sidetone_up_to(command: &'static [u8], max: u32) -> Control {
    range(Setting::Sidetone, command, 0, max).starting_at(0)
}

const fn microphone(min: u32, max: u32) -> Control {
    range(Setting::MicrophoneVolume, &[0x37], min, max)
}

const fn sleep(command: &'static [u8]) -> Control {
    choice(Setting::SleepTime, command, off_times).starting_at(30)
}

const fn limiter(command: &'static [u8]) -> Control {
    switch(Setting::VolumeLimiter, command)
}

const MUTE_LIGHT: Control = choice(Setting::MicrophoneLight, &[0xae], light).starting_at(3);
const BLUETOOTH: Control = switch(Setting::BluetoothAtStart, &[0xb2]);
const CALLS: Control = choice(Setting::BluetoothCalls, &[0xb3], calls);
const LINE_OUTPUT: Control = choice(Setting::LineOutput, &[0x43], line_outputs).starting_at(1);
const SURROUNDINGS: Control = choice(Setting::NoiseCancelling, &[0xbd], surroundings);
const NOISE_CANCELLING_LEVEL: Control = choice(Setting::NoiseCancellingLevel, &[0xb8], || {
    Choice::list(&[
        (1, t!("steel.controls.weak")),
        (2, t!("steel.controls.normal")),
        (3, t!("steel.controls.strong")),
    ])
})
.starting_at(2);
const AMBIENT_VOLUME: Control = range(Setting::AmbientVolume, &[0xb9], 1, 10);

const fn port(interface: i32, page: u16) -> Port {
    Port { interface, page }
}

/// Decybele jako bajt ze znakiem, tak jak trafiają do słuchawek.
fn microphone_decibels() -> Arc<[Choice]> {
    Choice::list(&[
        (0x05, "+5 dB"),
        (0x00, "0 dB"),
        (0xfb, "−5 dB"),
        (0xf6, "−10 dB"),
        (0xf1, "−15 dB"),
        (0xec, "−20 dB"),
        (0xe7, "−25 dB"),
        (0xe2, "−30 dB"),
        (0xdd, "−35 dB"),
        (0xd8, "−40 dB"),
        (0xd3, "−45 dB"),
        (0xce, "−50 dB"),
        (0xc9, "−55 dB"),
        (0xc4, "−60 dB"),
        (0xbf, "−65 dB"),
        (0xba, "−70 dB"),
    ])
}

const ARCTIS_5_END: &[&[u8]] = &[&[0x40, 0x01, 0x11, 0x54, 0x9b]];

/// Przewodowe Arctis 5 i Arctis Pro. Zapis w pamięci nie jest znany.
static ARCTIS_5: Family = Family {
    id: 4,
    length: 38,
    port: port(0, 0x000c),
    controls: &[
        percent(Setting::Sidetone, &[0x40, 0x02, 0x12, 0xc6])
            .starting_at(0)
            .shaped(Shape::Times(327))
            .wrapped(&[&[0x40, 0x01, 0x11, 0x51, 0x84]], ARCTIS_5_END),
        choice(
            Setting::MicrophoneVolume,
            &[0x40, 0x02, 0x10, 0x10],
            microphone_decibels,
        )
        .shaped(Shape::Twice)
        .wrapped(&[], ARCTIS_5_END),
    ],
    save: None,
    ..COMMON
};

/// Słuchawki Diablo III i Siberia v2 Frost Blue. Zapis nie jest znany.
static SIBERIA_V2: Family = Family {
    id: 4,
    length: 36,
    port: port(3, 0x000c),
    controls: &[
        range(Setting::MicrophoneVolume, &[0x40, 0x01, 0x10, 0x17], 0, 7)
            .starting_at(0)
            .wrapped(&[], &[&[0x40, 0x01, 0x11, 0x54, 0x93]]),
    ],
    save: None,
    ..COMMON
};

/// Siberia na układzie C-Media. Opisany zapis dotyczy tylko kolorów.
static SIBERIA: Family = Family {
    id: 1,
    length: 15,
    port: port(3, 0x000c),
    controls: &[switch(Setting::MicrophoneLevelling, &[0, 0xf0, 0x01])
        .shaped(Shape::Switch { off: 0, on: 0xf1 })],
    save: None,
    ..COMMON
};

/// Arctis 1, 7X i 7P.
static ARCTIS_1: Family = Family {
    controls: &[ARCTIS_1_SIDETONE, sleep(&[0x53])],
    ..ARCTIS_1_BASE
};

static ARCTIS_1_CYBERPUNK: Family = Family {
    controls: &[
        ARCTIS_1_SIDETONE,
        percent(Setting::MicrophoneVolume, &[0x33, 0]),
        sleep(&[0x53]),
    ],
    ..ARCTIS_1_BASE
};

const ARCTIS_1_SIDETONE: Control = sidetone_up_to(&[0x35], 0x12).shaped(Shape::Level(&[0]));

const ARCTIS_1_BASE: Family = Family {
    id: 6,
    length: 30,
    port: port(3, 0xff43),
    queries: &[query(
        &[0x12],
        &[
            (1, Field::Online(3)),
            (2, Field::Percent),
            (3, Field::Muted(1)),
        ],
    )],
    ..COMMON
};

/// Arctis 7. Pokrętło miesza dźwięk samo, wewnątrz nadajnika.
static ARCTIS_7: Family = Family {
    id: 6,
    length: 30,
    port: port(5, 0xff43),
    controls: &[
        sidetone_up_to(&[0x35], 0x12).shaped(Shape::Level(&[0])),
        sleep(&[0x51]),
        choice(Setting::MicrophoneLight, &[0x45], || {
            Choice::list(&[
                (1, t!("steel.controls.steady")),
                (2, t!("steel.controls.pulse")),
            ])
        })
        .starting_at(1),
        choice(Setting::TransmitterLight, &[0x55, 0x01], || {
            Choice::list(&[
                (0, t!("steel.controls.off")),
                (2, t!("steel.controls.steady")),
            ])
        })
        .starting_at(2),
    ],
    queries: &[
        query(&[0x14], &[(1, Field::Online(3))]),
        query(&[0x18], &[(1, Field::Percent)]),
        query(&[0x30], &[(1, Field::Muted(1))]),
    ],
    ..COMMON
};

/// Arctis 9. Pokrętło miesza dźwięk samo, wewnątrz nadajnika.
static ARCTIS_9: Family = Family {
    length: 30,
    port: port(2, 0xffc0),
    controls: &[
        range(Setting::Sidetone, &[0x06, 0], 0xc0, 0xfd).starting_at(0xc0),
        sleep(&[0x04, 0]).shaped(Shape::Seconds),
        switch(Setting::Surround, &[0x07, 0]),
        switch(Setting::BluetoothAtStart, &[0x2b, 0]),
        // Ta rodzina numeruje wyciszenie i ściszenie odwrotnie.
        choice(Setting::BluetoothCalls, &[0x2c, 0], || {
            Choice::list(&[
                (0, t!("steel.headset.unchanged")),
                (2, t!("steel.headset.reduce")),
                (1, t!("steel.headset.mute")),
            ])
        }),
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
    save: Some(&[0x09, 0]),
    ..COMMON
};

/// Arctis Pro Wireless.
static ARCTIS_PRO: Family = Family {
    length: 30,
    port: port(0, 0xff00),
    controls: &[
        sidetone_up_to(&[0x39, 0xaa], 9),
        limiter(&[0x27, 0xaa]),
        choice(Setting::SleepTime, &[0x3c, 0xaa], || {
            minutes(&[0, 10, 20, 30, 60, 90, 120])
        })
        .starting_at(30)
        .shaped(Shape::Tens),
        range(Setting::ScreenBrightness, &[0x85, 0xaa], 0, 10),
        range(Setting::MicrophoneLight, &[0x3e, 0xaa], 0, 10),
        switch(Setting::BluetoothAtStart, &[0x62, 0xaa]),
        choice(Setting::BluetoothCalls, &[0x63, 0xaa], || {
            Choice::list(&[
                (0, t!("steel.headset.unchanged")),
                (1, t!("steel.headset.mute")),
            ])
        }),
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
    // Inaczej niż w nowszych słuchawkach, gdzie zapis to 09. Zgodnie
    // z HeadsetControl, bez próby na sprzęcie.
    save: Some(&[0x90, 0xaa]),
    ..COMMON
};

/// Przewodowa stacja GameDAC pierwszej generacji.
static GAME_DAC: Family = Family {
    port: port(2, 0xffc0),
    controls: &[
        sidetone(&[0x39]),
        switch(Setting::HighGain, &[0x27]).shaped(Shape::Switch { off: 1, on: 2 }),
        switch(Setting::Surround, &[0x2a]),
        switch(Setting::MicrophoneLevelling, &[0x3a]),
        switch(Setting::MicrophoneGate, &[0x3c]),
        LINE_OUTPUT,
        // Źródło podaje tylko numery kształtów, bez nazw.
        range(Setting::EqualiserPreset, &[0x2e], 0, 4).starting_at(0),
    ],
    ..COMMON
};

/// Status słuchawek, które podają baterię w czterech kreskach.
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

/// To samo z baterią w procentach.
const STATUS_PERCENT: &[Query] = &[query(
    &[0xb0],
    &[
        (1, Field::Online(3)),
        (2, Field::Percent),
        (3, Field::Charging(1)),
        (4, Field::Game),
        (5, Field::Chat),
    ],
)];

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

/// Arctis 7+, 7P+ i 7X+.
static ARCTIS_7_PLUS: Family = Family {
    controls: &[
        sidetone(&[0x39]),
        microphone(1, 7),
        MUTE_LIGHT,
        sleep(&[0xa3]),
    ],
    equaliser: Some(Scale::Plain(24)),
    queries: STATUS_BARS,
    has_dial: true,
    ..COMMON
};

static NOVA_3: Family = Family {
    id: 6,
    feature: true,
    length: 63,
    port: port(4, 0xffc0),
    controls: &[sidetone(&[0x39]), microphone(1, 10), MUTE_LIGHT],
    equaliser: Some(Scale::SixBands(20)),
    ..COMMON
};

static NOVA_3_WIRELESS: Family = Family {
    controls: &[
        sidetone_up_to(&[0x39], 10),
        microphone(0, 15),
        limiter(&[0x27]),
        sleep(&[0xa3]),
    ],
    equaliser: Some(Scale::Tenth),
    queries: STATUS_WIDE,
    dial: Some(0x49),
    has_dial: true,
    ..COMMON
};

static NOVA_4: Family = Family {
    controls: &[
        sidetone(&[0x39]),
        microphone(0, 7),
        limiter(&[0x3a]),
        sleep(&[0xa3]),
    ],
    equaliser: Some(Scale::Plain(24)),
    queries: STATUS_BARS,
    has_dial: true,
    ..COMMON
};

static NOVA_5: Family = Family {
    controls: &[
        sidetone_up_to(&[0x39], 10),
        microphone(0, 15),
        limiter(&[0x27]),
        choice(Setting::MicrophoneLight, &[0xae], light_of_nova_5).starting_at(10),
        sleep(&[0xa3]),
        choice(Setting::RadioMode, &[0x35], || {
            Choice::list(&[
                (0, t!("steel.controls.range")),
                (1, t!("steel.controls.latency")),
            ])
        }),
    ],
    equaliser: Some(Scale::Half),
    queries: &[
        STATUS_WIDE[0],
        query(
            &[0xa0],
            &[
                (1, Field::Value(Setting::SleepTime)),
                (2, Field::Value(Setting::MicrophoneLight)),
            ],
        ),
        query(&[0x36], &[(1, Field::Value(Setting::RadioMode))]),
    ],
    has_dial: true,
    ..COMMON
};

const NOVA_7_CONTROLS: &[Control] = &[
    sidetone(&[0x39]),
    microphone(0, 7),
    limiter(&[0x3a]),
    MUTE_LIGHT,
    sleep(&[0xa3]),
    BLUETOOTH,
    CALLS,
];

static NOVA_7: Family = Family {
    controls: NOVA_7_CONTROLS,
    equaliser: Some(Scale::Plain(20)),
    queries: STATUS_BARS,
    has_dial: true,
    ..COMMON
};

static NOVA_7_PERCENT: Family = Family {
    controls: NOVA_7_CONTROLS,
    equaliser: Some(Scale::Plain(20)),
    queries: STATUS_PERCENT,
    has_dial: true,
    ..COMMON
};

/// Druga generacja mówi więcej o sobie.
const GEN_2: Family = Family {
    controls: NOVA_7_CONTROLS,
    queries: &[
        query(
            &[0xb0],
            &[
                (1, Field::Online(3)),
                (2, Field::Percent),
                (3, Field::Charging(1)),
                (4, Field::Game),
                (5, Field::Chat),
                (7, Field::Value(Setting::BluetoothAtStart)),
                (8, Field::Value(Setting::BluetoothCalls)),
            ],
        ),
        query(
            &[0x20],
            &[
                (1, Field::Value(Setting::MicrophoneVolume)),
                (2, Field::Value(Setting::Sidetone)),
                (3, Field::Value(Setting::VolumeLimiter)),
            ],
        ),
        query(
            &[0xa0],
            &[
                (1, Field::Value(Setting::SleepTime)),
                (2, Field::Value(Setting::MicrophoneLight)),
            ],
        ),
    ],
    has_dial: true,
    ..COMMON
};

static NOVA_7_GEN_2: Family = Family {
    equaliser: Some(Scale::Plain(20)),
    ..GEN_2
};

/// Korektora tej odmiany nie wymienia żadne źródło.
static NOVA_7_GEN_2_WOW: Family = GEN_2;

fn station_times() -> Arc<[Choice]> {
    minutes(&crate::nova::MINUTES)
}

/// Nova Elite i Nova Pro Omni.
static NOVA_ELITE: Family = Family {
    id: 1,
    length: 63,
    controls: &[
        sidetone_up_to(&[0x38], 10).shaped(Shape::Level(&[])),
        microphone(1, 10),
        range(Setting::MicrophoneNoiseReduction, &[0x3c], 0, 3)
            .starting_at(0)
            .shaped(Shape::Twice),
        SURROUNDINGS,
        NOISE_CANCELLING_LEVEL,
        AMBIENT_VOLUME,
        limiter(&[0x27]),
        range(Setting::MicrophoneLight, &[0xbf], 0, 10),
        range(Setting::ScreenBrightness, &[0x85], 1, 10),
        choice(Setting::ScreenTimeout, &[0x83], station_times).shaped(Shape::Index),
        choice(Setting::SleepTime, &[0xc1], station_times)
            .starting_at(30)
            .shaped(Shape::Index),
        BLUETOOTH,
        CALLS,
        LINE_OUTPUT,
    ],
    queries: &[
        query(
            &[0xb0],
            &[
                (1, Field::Value(Setting::BluetoothAtStart)),
                (2, Field::Value(Setting::BluetoothCalls)),
                (5, Field::Percent),
                (7, Field::Value(Setting::AmbientVolume)),
                (8, Field::Muted(1)),
                (9, Field::Value(Setting::NoiseCancelling)),
                (10, Field::Value(Setting::MicrophoneLight)),
                (11, Field::Value(Setting::SleepTime)),
                (14, Field::Offline(1)),
                (14, Field::Charging(2)),
                (15, Field::Value(Setting::NoiseCancellingLevel)),
            ],
        ),
        query(&[0x80], &[(2, Field::Value(Setting::ScreenBrightness))]),
    ],
    dial: Some(0x49),
    has_dial: true,
    ..COMMON
};

static GAME_BUDS: Family = Family {
    controls: &[
        sidetone(&[0x39]),
        microphone(1, 10),
        SURROUNDINGS,
        NOISE_CANCELLING_LEVEL,
        AMBIENT_VOLUME,
        limiter(&[0x27]),
        switch(Setting::WearDetection, &[0xc5]),
        sleep(&[0xc1]),
    ],
    queries: &[query(
        &[0xb0],
        &[
            (3, Field::Online(3)),
            (4, Field::Online(3)),
            (5, Field::Percent),
            (6, Field::Percent),
            (7, Field::Value(Setting::AmbientVolume)),
            (8, Field::Value(Setting::NoiseCancellingLevel)),
            (9, Field::Value(Setting::NoiseCancelling)),
            (11, Field::Value(Setting::SleepTime)),
            (12, Field::Value(Setting::WearDetection)),
        ],
    )],
    ..COMMON
};

const fn model(pid: u16, name: &'static str, family: &'static Family) -> Model {
    Model { pid, name, family }
}

/// Drugie urządzenie USB tych samych słuchawek. Obok nadajnika `12C2` ma tylko
/// klawisze multimedialne, więc niczego nie ustawia.
pub const ARCTIS_9_SOUND: u16 = 0x12c4;
pub const ARCTIS_9_STATION: u16 = 0x12c2;

pub static MODELS: [Model; 59] = [
    model(0x1250, "Arctis 5", &ARCTIS_5),
    model(0x1251, "Arctis 5 Dota 2", &ARCTIS_5),
    model(0x12a8, "Arctis 5 PUBG", &ARCTIS_5),
    model(0x12aa, "Arctis 5 (2018)", &ARCTIS_5),
    model(0x1252, "Arctis Pro", &ARCTIS_5),
    model(0x1228, "Siberia 150", &SIBERIA),
    model(0x1229, "Siberia 350", &SIBERIA),
    model(0x1226, "Siberia v3 Prism", &SIBERIA),
    model(0x1224, "Siberia [RAW] Prism", &SIBERIA),
    model(0x1222, "The Sims 4", &SIBERIA),
    model(0x122a, "Dell Performance AE2", &SIBERIA),
    model(0x1210, "Diablo III", &SIBERIA_V2),
    model(0x1211, "Siberia v2 Frost Blue", &SIBERIA_V2),
    model(0x12b3, "Arctis 1 Wireless", &ARCTIS_1),
    model(0x12b6, "Arctis 1 Wireless Xbox", &ARCTIS_1),
    model(
        0x12d0,
        "Arctis 1 Wireless Cyberpunk 2077",
        &ARCTIS_1_CYBERPUNK,
    ),
    model(
        0x12d2,
        "Arctis 1 Wireless Xbox Cyberpunk 2077",
        &ARCTIS_1_CYBERPUNK,
    ),
    model(0x12d5, "Arctis 7P", &ARCTIS_1),
    model(0x12d7, "Arctis 7X", &ARCTIS_1),
    model(0x1260, "Arctis 7", &ARCTIS_7),
    model(0x12ad, "Arctis 7 (2019)", &ARCTIS_7),
    model(0x220e, "Arctis 7+", &ARCTIS_7_PLUS),
    model(0x2236, "Arctis 7+ Destiny 2", &ARCTIS_7_PLUS),
    model(0x2212, "Arctis 7P+", &ARCTIS_7_PLUS),
    model(0x2216, "Arctis 7X+", &ARCTIS_7_PLUS),
    model(ARCTIS_9_STATION, "Arctis 9", &ARCTIS_9),
    model(ARCTIS_9_SOUND, "Arctis 9", &ARCTIS_9),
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
    model(0x2258, "Arctis Nova 7X White", &NOVA_7_PERCENT),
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
    model(0x22ab, "Arctis Nova 7 WoW", &NOVA_7_GEN_2_WOW),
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

pub fn adjustable(pid: u16) -> Option<(Port, &'static dyn Adjustable)> {
    let family = find(pid)?.family;
    Some((family.port, family))
}

/// Wartości z plików sprzed wspólnego panelu.
pub fn old_values(pid: u16, stored: &BTreeMap<String, u8>) -> Values {
    let controls = find(pid).map_or(&[][..], |model| model.family.controls);
    let known = stored.iter().filter_map(|(id, value)| {
        let setting = old_setting(id)?;
        let value = match controls.iter().find(|c| c.setting == setting) {
            Some(control) if control.accepts(Value::Toggle(true)) => Value::Toggle(*value != 0),
            Some(control) if !control.accepts(Value::Number(*value as u32)) => return None,
            Some(_) => Value::Number(*value as u32),
            None if setting == Setting::EqualiserPreset => Value::Number(*value as u32),
            None => return None,
        };
        Some((setting, value))
    });
    known.collect::<Vec<_>>().into()
}

/// Dawne nazwy ustawień.
fn old_setting(id: &str) -> Option<Setting> {
    Some(match id {
        "sidetone" => Setting::Sidetone,
        "mic" => Setting::MicrophoneVolume,
        "off" => Setting::SleepTime,
        "limiter" => Setting::VolumeLimiter,
        "mute-light" => Setting::MicrophoneLight,
        "eq" => Setting::EqualiserPreset,
        "bt-start" => Setting::BluetoothAtStart,
        "bt-call" | "bt-mute" => Setting::BluetoothCalls,
        "led" => Setting::TransmitterLight,
        "surround" => Setting::Surround,
        "screen" => Setting::ScreenBrightness,
        "mic-level" => Setting::MicrophoneLevelling,
        "mic-gate" => Setting::MicrophoneGate,
        "line-out" => Setting::LineOutput,
        "radio" => Setting::RadioMode,
        "anc" => Setting::NoiseCancelling,
        "anc-level" => Setting::NoiseCancellingLevel,
        "around" => Setting::AmbientVolume,
        "wear" => Setting::WearDetection,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::family::HeadsetState;
    use crate::settings::fake::Recorder;
    use crate::settings::{Action, Reading, perform};
    use ngine_core::device::{Error, Origin, Storage};

    fn family(pid: u16) -> &'static Family {
        find(pid).unwrap().family
    }

    fn write(setting: Setting, value: Value) -> Action {
        Action::Write {
            wanted: vec![(setting, value)].into(),
            changed: vec![setting],
            shown_profile: None,
        }
    }

    /// Polecenia, które wysłała zmiana jednego ustawienia, bez pytań o stan.
    fn sent(pid: u16, setting: Setting, value: Value, online: &[u8]) -> Vec<Vec<u8>> {
        let queries = family(pid).queries();
        let question = queries.first().map(|q| q.bytes[..2].to_vec());
        let replies: Vec<_> = question.iter().map(|q| (&q[..], online)).collect();
        let mut wire = Recorder::answering(&replies);
        perform(family(pid), &mut wire, &write(setting, value)).unwrap();
        let own = |packet: &&crate::packet::Packet| !queries.contains(packet);
        wire.sent.iter().filter(own).map(|p| p.raw()).collect()
    }

    fn number(pid: u16, setting: Setting, value: u32, online: &[u8]) -> Vec<Vec<u8>> {
        sent(pid, setting, Value::Number(value), online)
    }

    const ARCTIS_ONE: &[u8] = &[6, 0x12, 3, 64, 0];
    const NOVA_SEVEN: &[u8] = &[0xb0, 3, 2, 1, 100, 40];

    #[test]
    fn a_change_is_sent_once_and_then_saved_once() {
        let packets = number(0x12b3, Setting::Sidetone, 9, ARCTIS_ONE);
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[0][..5], [6, 0x35, 1, 0, 9]);
        assert_eq!(packets[0].len(), 31);
        assert_eq!(packets[1][..3], [6, 9, 0]);
        let packets = sent(
            0x2202,
            Setting::VolumeLimiter,
            Value::Toggle(true),
            NOVA_SEVEN,
        );
        assert_eq!(packets[0][..3], [0, 0x3a, 1]);
        assert_eq!(packets[1][..2], [0, 9]);
    }

    #[test]
    fn settings_encode_as_documented() {
        let first = |pid, setting, value, online| number(pid, setting, value, online).remove(0);
        let station = [0, 1, 0, 0x7f, 0, 0];
        assert_eq!(
            first(0x12c2, Setting::SleepTime, 10, &station)[..5],
            [0, 4, 0, 2, 0x58]
        );
        assert_eq!(
            first(0x1290, Setting::SleepTime, 30, &[4])[..4],
            [0, 0x3c, 0xaa, 3]
        );
        let mut elite = [0u8; 20];
        elite[..2].copy_from_slice(&[1, 0xb0]);
        assert_eq!(
            first(0x2290, Setting::Sidetone, 10, &elite)[..4],
            [1, 0x38, 1, 10]
        );
        assert_eq!(
            first(0x2290, Setting::MicrophoneNoiseReduction, 2, &elite)[..4],
            [1, 0x3c, 2, 2]
        );
        let arctis_5 = number(0x1251, Setting::Sidetone, 100, &[]);
        assert_eq!(arctis_5[0][..6], [4, 0x40, 1, 0x11, 0x51, 0x84]);
        assert_eq!(arctis_5[1][..7], [4, 0x40, 2, 0x12, 0xc6, 0xbc, 0x7f]);
        assert_eq!(arctis_5[2][..6], [4, 0x40, 1, 0x11, 0x54, 0x9b]);
        assert_eq!((arctis_5.len(), arctis_5[0].len()), (3, 39));
        let boost = number(0x1210, Setting::MicrophoneVolume, 7, &[]);
        assert_eq!(boost[0][..6], [4, 0x40, 1, 0x10, 0x17, 7]);
        assert_eq!((boost.len(), boost[0].len()), (2, 37));
    }

    #[test]
    fn arctis_pro_wireless_has_its_own_save_command() {
        let packets = number(0x1290, Setting::Sidetone, 3, &[4]);
        assert_eq!(packets.last().unwrap()[..3], [0, 0x90, 0xaa]);
    }

    #[test]
    fn a_headset_that_is_off_gets_no_settings() {
        let mut wire = Recorder::answering(&[(&[0xb0], &[0xb0, 1, 0, 0, 0, 0])]);
        let action = write(Setting::Sidetone, Value::Number(1));
        assert_eq!(
            perform(family(0x2202), &mut wire, &action),
            Err(Error::Asleep)
        );
        assert!(wire.commands().is_empty());
    }

    #[test]
    fn one_changed_band_sends_the_whole_curve() {
        let band = Setting::EqualiserBand(31);
        let packets = number(0x2202, band, 40, NOVA_SEVEN);
        assert_eq!(packets[0][..5], [0, 0x33, 40, 20, 20]);
        assert_eq!(packets[1][..2], [0, 9]);
    }

    #[test]
    fn models_without_a_known_save_command_say_so() {
        let describe = |pid| family(pid).describe(&Reading::default());
        assert_eq!(describe(0x1250).storage, Storage::UntilReconnected);
        assert_eq!(describe(0x2202).storage, Storage::Device);
        assert_eq!(describe(0x2202).origin, Origin::Assumed);
        assert_eq!(describe(0x22ab).origin, Origin::Device);
        assert!(describe(0x22ab).not_reported.is_empty());
        let silent = describe(0x227e).not_reported;
        assert!(silent.contains(&Setting::EqualiserPreset));
        assert!(!silent.contains(&Setting::SleepTime));
    }

    #[test]
    fn status_is_read_as_documented() {
        let mut state = HeadsetState::default();
        family(0x2202).apply(0, NOVA_SEVEN, &mut state);
        assert_eq!(
            (state.connected, state.battery, state.charging),
            (true, Some(50), true)
        );
        assert_eq!(state.dial, Some((100, 40)));

        let mut state = HeadsetState::default();
        family(0x2258).apply(0, &[0xb0, 3, 77, 0, 100, 40], &mut state);
        assert_eq!(state.battery, Some(77));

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
        let values = &state.values;
        assert_eq!(values.number(Setting::NoiseCancelling), Some(2));
        assert_eq!(values.number(Setting::SleepTime), Some(60));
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
        assert_eq!(status(3, 3, 80, 0), (true, Some(0)));
        assert_eq!(status(3, 3, 255, 60), (true, None));
        assert_eq!(status(3, 1, 80, 25), (true, Some(80)));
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
            // Opisanie ustawienia dwa razy przerywa program.
            let settings = family.describe(&Reading::default());
            for (setting, value) in Values::of(&settings).iter() {
                let packets = crate::controls::changes(
                    family.controls,
                    &vec![(setting, value)].into(),
                    &[setting],
                );
                assert!(
                    packets.iter().all(|bytes| bytes.len() <= family.length),
                    "{} {setting:?}",
                    model.name
                );
            }
            for query in family.queries {
                for (_, field) in query.fields {
                    if let Field::Value(setting) = field {
                        let known = family.controls.iter().any(|c| c.setting == *setting);
                        assert!(known, "{} {setting:?}", model.name);
                    }
                }
            }
        }
    }
}
