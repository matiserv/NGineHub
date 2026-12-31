//! Obsługiwane urządzenia HyperX.
//!
//! Identyfikatory i polecenia pochodzą z NGENUITY 2.35, a nowsze modele ze
//! źródeł wymienionych w `docs/review-hyper.md`. Na prawdziwym sprzęcie
//! sprawdzony jest tylko QuadCast 2.

use crate::devices::{BLANK, Format, Kind, Lights, Model, Polar};
use crate::layouts::{
    self, BOTTOM, LOGO, SEVENTY_FIVE, SIXTY, SIXTY_FIVE, TOP, WHEEL, across, along,
};
use crate::memory;
use crate::protocol::{Cell, Protocol};
use ngine_core::lights::{Board, Spot};

/// Numeracja z QuadCast S i QuadCast 2 S. QuadCast 2 ma inną.
const SELECTOR: &[(u8, Polar)] = &[
    (1, Polar::Cardioid),
    (2, Polar::Omni),
    (0, Polar::Bidirectional),
    (3, Polar::Stereo),
];

const MICROPHONE: Model = BLANK;
const HEADSET: Model = Model {
    kind: Kind::Headset,
    ..BLANK
};
const MOUSE: Model = Model {
    kind: Kind::Mouse,
    ..BLANK
};
const MOUSEPAD: Model = Model {
    kind: Kind::Mousepad,
    ..BLANK
};
const KEYBOARD: Model = Model {
    kind: Kind::Keyboard,
    ..BLANK
};

/// Podświetlenie, którym steruje główny interfejs urządzenia.
const fn lights(format: Format, leds: &'static [Option<Spot>]) -> Option<Lights> {
    Some(Lights {
        paths: &[],
        format,
        leds,
        board: None,
        color: true,
    })
}

const fn keys(format: Format, board: Board, leds: &'static [Option<Spot>]) -> Option<Lights> {
    Some(Lights {
        paths: &[],
        format,
        leds,
        board: Some(board),
        color: true,
    })
}

const UNIVERSAL: Format = Format::Universal { announced: true };
const ONE_LOGO: &[Option<Spot>] = &[Some(LOGO)];
const WHEEL_AND_LOGO: &[Option<Spot>] = &[Some(WHEEL), Some(LOGO)];
/// Jedna dioda, której miejsca źródła nie podają.
const ONE_LED: &[Option<Spot>] = &[Some(Spot::new(0.5, 0.5))];
/// Dwie strefy, od przodu do tyłu.
const TWO_ZONES: &[Option<Spot>] = &along([64, 191]);

pub static MODELS: &[Model] = &[
    // ---------------------------------------------------------- Mikrofony
    Model {
        name: "QuadCast 2",
        // Identyfikator zmienia się po podłączeniu słuchawek.
        control: &[
            "VID_03F0&PID_07B4&MI_02&COL04",
            "VID_03F0&PID_07AF&MI_03&COL04",
        ],
        protocol: Protocol::Codec {
            report: 0x77,
            mute: 0x06,
            polled: false,
            monitors: false,
        },
        polars: &[
            (0, Polar::Cardioid),
            (1, Polar::Omni),
            (3, Polar::Bidirectional),
            (2, Polar::Stereo),
        ],
        high_pass: true,
        audio: &["VID_03F0&PID_07B4", "VID_03F0&PID_07AF"],
        lights: Some(Lights {
            paths: &["VID_03F0&PID_09AF&MI_00"],
            format: Format::Pages(1),
            // Tylko tu pierwsza jest strefa dolna.
            leds: &[Some(BOTTOM), Some(TOP)],
            board: None,
            color: false,
        }),
        ..MICROPHONE
    },
    Model {
        name: "QuadCast 2 S",
        control: &["VID_03F0&PID_0D84&MI_03&COL06"],
        protocol: Protocol::Codec {
            report: 0x77,
            mute: 0x06,
            polled: false,
            monitors: false,
        },
        polars: SELECTOR,
        high_pass: true,
        audio: &["VID_03F0&PID_0D84"],
        lights: Some(Lights {
            paths: &["VID_03F0&PID_02B5&MI_01&COL02"],
            format: UNIVERSAL,
            leds: &layouts::QUADCAST_2_S,
            board: None,
            color: true,
        }),
        memory: Some(memory::QUADCAST_2_S),
        ..MICROPHONE
    },
    Model {
        name: "QuadCast S",
        control: &[
            "VID_0951&PID_171F&MI_01&COL02",
            "VID_03F0&PID_0F8B&MI_01&COL02",
            "VID_03F0&PID_048C&MI_01&COL02",
        ],
        protocol: Protocol::ReportsOnly {
            mute_at: 13,
            polar_at: 17,
            acknowledged: true,
        },
        polars: SELECTOR,
        audio: &["VID_0951&PID_171D", "VID_03F0&PID_0D8B"],
        lights: Some(Lights {
            paths: &[
                "VID_0951&PID_171F&MI_00",
                "VID_03F0&PID_0F8B&MI_00",
                "VID_03F0&PID_048C&MI_00",
            ],
            format: Format::Pages(1),
            leds: &[Some(TOP), Some(BOTTOM)],
            board: None,
            color: true,
        }),
        memory: Some(memory::QUADCAST_S),
        ..MICROPHONE
    },
    // Późniejsza wersja sprzętu, z zewnątrz taka sama.
    Model {
        name: "QuadCast S",
        control: &[
            "VID_03F0&PID_028C&MI_01&COL02",
            "VID_03F0&PID_068C&MI_01&COL02",
        ],
        protocol: Protocol::ReportsOnly {
            mute_at: 6,
            polar_at: 7,
            acknowledged: false,
        },
        polars: SELECTOR,
        audio: &["VID_03F0&PID_0294"],
        lights: Some(Lights {
            paths: &["VID_03F0&PID_028C&MI_00", "VID_03F0&PID_068C&MI_00"],
            format: Format::Pages(1),
            leds: &[Some(TOP), Some(BOTTOM)],
            board: None,
            color: true,
        }),
        memory: Some(memory::QUADCAST_S),
        ..MICROPHONE
    },
    Model {
        name: "DuoCast",
        // Starsze oprogramowanie mikrofonu nie dzieli interfejsu na kolekcje.
        control: &["VID_03F0&PID_0A8C&MI_03&COL02", "VID_03F0&PID_0A8C&MI_03#"],
        protocol: Protocol::Codec {
            report: 0x66,
            mute: 0x06,
            polled: true,
            monitors: true,
        },
        polars: &[(1, Polar::Cardioid), (2, Polar::Omni)],
        high_pass: true,
        audio: &["VID_03F0&PID_0A8C"],
        lights: Some(Lights {
            paths: &["VID_03F0&PID_098C&MI_00"],
            format: Format::Pages(1),
            leds: &[Some(TOP), Some(BOTTOM)],
            board: None,
            color: true,
        }),
        keeps_settings: true,
        memory: Some(memory::DUOCAST),
        ..MICROPHONE
    },
    Model {
        name: "SoloCast",
        control: &[
            "VID_0951&PID_170F&MI_02&COL01",
            "VID_03F0&PID_078B&MI_02&COL01",
            "VID_03F0&PID_0592&MI_02&COL01",
        ],
        protocol: Protocol::Codec {
            report: 0x66,
            mute: 0x01,
            polled: true,
            monitors: false,
        },
        audio: &[
            "VID_0951&PID_170F",
            "VID_03F0&PID_078B",
            "VID_03F0&PID_0592",
        ],
        ..MICROPHONE
    },
    Model {
        name: "SoloCast",
        control: &[
            "VID_03F0&PID_0992&MI_02&COL02",
            "VID_03F0&PID_0B8B&MI_02&COL02",
        ],
        protocol: Protocol::Conexant,
        audio: &["VID_03F0&PID_0992", "VID_03F0&PID_0B8B"],
        ..MICROPHONE
    },
    // ---------------------------------------------------------- Słuchawki
    Model {
        name: "Cloud II Wireless",
        dongle: &[
            "VID_0951&PID_1718&MI_03&COL03",
            "VID_03F0&PID_0C8A&MI_03&COL03",
        ],
        protocol: Protocol::CloudII,
        audio: &["VID_0951&PID_1718", "VID_03F0&PID_0C8A"],
        ..HEADSET
    },
    Model {
        name: "Cloud II Wireless DTS",
        control: &["VID_03F0&PID_058B&COL02", "VID_03F0&PID_038B&COL02"],
        dongle: &[
            "VID_03F0&PID_018B&MI_03&COL03",
            "VID_03F0&PID_0696&MI_03&COL03",
        ],
        protocol: Protocol::Dts { mutes: true },
        audio: &["VID_03F0&PID_018B", "VID_03F0&PID_0696"],
        ..HEADSET
    },
    Model {
        name: "Cloud II Core Wireless",
        dongle: &[
            "VID_03F0&PID_0995&MI_03&COL02",
            "VID_03F0&PID_069F&MI_03&COL02",
            // Numer na czas ładowania.
            "VID_03F0&PID_0795&MI_03&COL02",
        ],
        protocol: Protocol::CloudCore { gate: true },
        audio: &[
            "VID_03F0&PID_0995",
            "VID_03F0&PID_069F",
            "VID_03F0&PID_0795",
        ],
        ..HEADSET
    },
    Model {
        name: "Cloud III",
        control: &["VID_03F0&PID_089D&MI_03&COL02"],
        protocol: Protocol::CloudIII { answers: true },
        audio: &["VID_03F0&PID_089D"],
        ..HEADSET
    },
    Model {
        name: "Cloud III (2026)",
        control: &["VID_03F0&PID_03CC&MI_03&COL02"],
        protocol: Protocol::CloudIII { answers: false },
        audio: &["VID_03F0&PID_03CC"],
        ..HEADSET
    },
    Model {
        name: "Cloud III Wireless",
        dongle: &[
            "VID_03F0&PID_0C9D&MI_03&COL01",
            "VID_03F0&PID_05B7&MI_03&COL01",
            "VID_03F0&PID_0FCC&MI_03&COL01",
        ],
        protocol: Protocol::CloudCore { gate: false },
        audio: &[
            "VID_03F0&PID_0C9D",
            "VID_03F0&PID_05B7",
            "VID_03F0&PID_0FCC",
        ],
        ..HEADSET
    },
    Model {
        name: "Cloud III S Wireless",
        dongle: &[
            "VID_03F0&PID_06BE&MI_03&COL05",
            "VID_03F0&PID_02CC&MI_03&COL05",
        ],
        protocol: Protocol::CloudS,
        audio: &["VID_03F0&PID_06BE", "VID_03F0&PID_02CC"],
        memory: Some(memory::CLOUD_III_S),
        ..HEADSET
    },
    Model {
        name: "Cloud Alpha S",
        control: &["VID_0951&PID_16ED&MI_05&COL03"],
        audio: &["VID_0951&PID_16ED"],
        memory: Some(memory::CLOUD_ALPHA_S),
        ..HEADSET
    },
    // Nikt nie potwierdził, że wersja z numerem HP zna te same polecenia.
    Model {
        name: "Cloud Alpha S",
        control: &["VID_03F0&PID_0C91&MI_05&COL03"],
        audio: &["VID_03F0&PID_0C91"],
        ..HEADSET
    },
    Model {
        name: "Cloud Alpha 2 Wireless",
        // Steruje się stacją. Jej karta dźwiękowa to osobne urządzenie USB.
        control: &["VID_03F0&PID_08BE&MI_02"],
        protocol: Protocol::Dock,
        audio: &["VID_03F0&PID_0ABE"],
        lights: lights(Format::Dock, &layouts::DOCK),
        memory: Some(memory::CLOUD_ALPHA_2),
        ..HEADSET
    },
    Model {
        name: "Cloud Alpha Wireless",
        dongle: &[
            "VID_0951&PID_1743&MI_03&COL01",
            "VID_0951&PID_1765&MI_03&COL01",
            "VID_03F0&PID_098D&MI_03&COL01",
        ],
        protocol: Protocol::Alpha,
        audio: &[
            "VID_0951&PID_1743",
            "VID_0951&PID_1765",
            "VID_03F0&PID_098D",
        ],
        ..HEADSET
    },
    Model {
        name: "Cloud Flight S",
        dongle: &[
            "VID_0951&PID_16EA&MI_05&COL03",
            "VID_0951&PID_16EB&MI_05&COL03",
        ],
        protocol: Protocol::FlightS,
        audio: &["VID_0951&PID_16EA", "VID_0951&PID_16EB"],
        ..HEADSET
    },
    Model {
        name: "Cloud Flight Wireless",
        // Odbiornik nie mówi, czy słuchawki są włączone.
        control: &[
            "VID_0951&PID_16C4&MI_03&COL03",
            "VID_0951&PID_1723&MI_03&COL03",
            "VID_0951&PID_1749&MI_03&COL03",
            "VID_03F0&PID_0E90&MI_03&COL03",
        ],
        protocol: Protocol::Flight,
        audio: &[
            "VID_0951&PID_16C4",
            "VID_0951&PID_1723",
            "VID_0951&PID_1749",
            "VID_03F0&PID_0E90",
        ],
        ..HEADSET
    },
    Model {
        name: "Cloud Flight 2",
        dongle: &["VID_03F0&PID_0AC1&MI_03&COL04"],
        protocol: Protocol::Universal,
        audio: &["VID_03F0&PID_0AC1"],
        lights: lights(UNIVERSAL, &along([32, 96, 159, 223])),
        ..HEADSET
    },
    Model {
        name: "Cloud Stinger 2 Wireless",
        dongle: &["VID_03F0&PID_0D93&MI_03&COL03"],
        protocol: Protocol::Dts { mutes: false },
        audio: &["VID_03F0&PID_0D93"],
        ..HEADSET
    },
    Model {
        name: "Cloud Stinger Core Wireless",
        // Kolejne numery to odbiorniki do PlayStation i wersja DTS.
        control: &[
            "VID_0951&PID_170B&MI_03&COL03",
            "VID_0951&PID_1713&MI_03&COL03",
            "VID_03F0&PID_0A93&MI_03&COL03",
            "VID_03F0&PID_0A8E&MI_03&COL03",
        ],
        protocol: Protocol::Voltage(Cell::Stinger),
        audio: &[
            "VID_0951&PID_170B",
            "VID_0951&PID_1713",
            "VID_03F0&PID_0A93",
            "VID_03F0&PID_0A8E",
        ],
        ..HEADSET
    },
    Model {
        name: "Cloud Core Wireless",
        // Źródło podaje tylko stronę FF00, bez numeru kolekcji.
        control: &["VID_0951&PID_173F", "VID_0951&PID_1740"],
        protocol: Protocol::Voltage(Cell::Flight),
        audio: &["VID_0951&PID_173F", "VID_0951&PID_1740"],
        ..HEADSET
    },
    Model {
        name: "Cloud Stinger Core 7.1",
        control: &["VID_0951&PID_1709&MI_03&COL02"],
        audio: &["VID_0951&PID_1709"],
        ..HEADSET
    },
    Model {
        name: "Cloud Stinger S",
        control: &["VID_0951&PID_1715&MI_03&COL02"],
        audio: &["VID_0951&PID_1715"],
        ..HEADSET
    },
    Model {
        name: "Cloud Mix 2",
        dongle: &["VID_03F0&PID_0FAE&MI_03&COL06"],
        protocol: Protocol::Mix2,
        audio: &["VID_03F0&PID_0FAE"],
        ..HEADSET
    },
    Model {
        name: "Cloud MIX Buds",
        dongle: &["VID_03F0&PID_078A&MI_03&COL04"],
        protocol: Protocol::Buds,
        audio: &["VID_03F0&PID_078A"],
        ..HEADSET
    },
    Model {
        name: "Cloud Mix Buds 2",
        dongle: &["VID_03F0&PID_039E&MI_03&COL05"],
        protocol: Protocol::Buds2,
        audio: &["VID_03F0&PID_039E"],
        ..HEADSET
    },
    // Laptopy z nadajnikiem HyperX w środku.
    Model {
        name: "Słuchawki HyperX",
        dongle: &[
            "VID_03F0&PID_099C&COL03",
            "VID_03F0&PID_0EBC&COL03",
            "VID_03F0&PID_0AA0&MI_03&COL03",
            "VID_03F0&PID_089F&MI_03&COL03",
            "VID_03F0&PID_0A9F&MI_03&COL03",
            "VID_03F0&PID_08B7&MI_03&COL03",
        ],
        protocol: Protocol::Laptop,
        audio: &[
            "VID_03F0&PID_099C",
            "VID_03F0&PID_0EBC",
            "VID_03F0&PID_0AA0",
            "VID_03F0&PID_089F",
            "VID_03F0&PID_0A9F",
            "VID_03F0&PID_08B7",
        ],
        ..HEADSET
    },
    // -------------------------------------------------------------- Myszy
    Model {
        name: "Pulsefire Surge",
        control: &[
            "VID_0951&PID_16D3&MI_01&COL05",
            "VID_03F0&PID_0490&MI_01&COL05",
        ],
        lights: lights(Format::Ring, &layouts::SURGE),
        ..MOUSE
    },
    Model {
        name: "Pulsefire Raid",
        control: &[
            "VID_0951&PID_16E4&MI_01&COL05",
            "VID_03F0&PID_0290&MI_01&COL05",
        ],
        lights: lights(Format::Zones, WHEEL_AND_LOGO),
        ..MOUSE
    },
    Model {
        name: "Pulsefire FPS Pro",
        control: &[
            "VID_0951&PID_16D7&MI_01&COL05",
            "VID_03F0&PID_0E8F&MI_01&COL05",
        ],
        lights: lights(Format::Zones, ONE_LOGO),
        ..MOUSE
    },
    // Druga wersja tej samej myszy, z innym układem w środku.
    Model {
        name: "Pulsefire FPS Pro",
        control: &["VID_0951&PID_1729&MI_02", "VID_03F0&PID_0693&MI_02"],
        protocol: Protocol::Radio,
        lights: lights(Format::WheelAndLogo, WHEEL_AND_LOGO),
        max_dpi: Some(16000),
        ..MOUSE
    },
    Model {
        name: "Pulsefire Core",
        control: &[
            "VID_0951&PID_16DE&MI_01&COL05",
            "VID_03F0&PID_0D8F&MI_01&COL05",
        ],
        lights: lights(Format::Zones, ONE_LOGO),
        ..MOUSE
    },
    Model {
        name: "Pulsefire Dart",
        control: &["VID_0951&PID_16E2&MI_01"],
        dongle: &["VID_0951&PID_16E1&MI_02"],
        memory: Some(memory::DART),
        ..DART
    },
    // Opis zapisu do pamięci nie obejmuje wersji z numerem HP.
    Model {
        name: "Pulsefire Dart",
        control: &["VID_03F0&PID_088E&MI_01"],
        dongle: &["VID_03F0&PID_068E&MI_02"],
        max_dpi: Some(16000),
        ..DART
    },
    Model {
        name: "Pulsefire Haste",
        control: &["VID_0951&PID_1727&MI_03", "VID_03F0&PID_0F8F&MI_03"],
        lights: lights(Format::Pages(2), ONE_LOGO),
        ..MOUSE
    },
    Model {
        name: "Pulsefire Haste Wireless",
        control: &["VID_03F0&PID_048E&MI_02"],
        dongle: &["VID_03F0&PID_028E&MI_02"],
        protocol: Protocol::Radio,
        lights: lights(Format::Radio { zones: &[0x00] }, ONE_LED),
        memory: Some(memory::HASTE_WIRELESS),
        ..MOUSE
    },
    Model {
        name: "Pulsefire Haste 2",
        control: &["VID_03F0&PID_0B97&MI_02"],
        protocol: Protocol::Universal,
        lights: lights(UNIVERSAL, ONE_LED),
        max_dpi: Some(26000),
        ..MOUSE
    },
    // Oprogramowanie myszy i odbiornika ma osobne numery. Kabel jest przed
    // odbiornikiem, bo z urządzeń o tej samej nazwie program pokazuje pierwsze.
    Model {
        name: "Pulsefire Haste 2 Wireless",
        control: &["VID_03F0&PID_0D97&MI_02"],
        firmware: 0x1000..=0x1109,
        ..HASTE_2_WIRELESS_OLD
    },
    Model {
        name: "Pulsefire Haste 2 Wireless",
        control: &["VID_03F0&PID_0D97&MI_02"],
        firmware: 0x110A..=u16::MAX,
        ..HASTE_2_WIRELESS
    },
    Model {
        name: "Pulsefire Haste 2 Wireless",
        dongle: &["VID_03F0&PID_0F98&MI_02"],
        firmware: 0x1000..=0x4104,
        max_dpi: None,
        memory: Some(memory::HASTE_2_WIRELESS),
        ..HASTE_2_WIRELESS_OLD
    },
    Model {
        name: "Pulsefire Haste 2 Wireless",
        dongle: &["VID_03F0&PID_0F98&MI_02"],
        firmware: 0x4105..=u16::MAX,
        max_dpi: None,
        memory: Some(memory::HASTE_2_WIRELESS),
        ..HASTE_2_WIRELESS
    },
    Model {
        name: "Pulsefire Haste 2 Mini Wireless",
        control: &["VID_03F0&PID_0BA0&MI_02"],
        dongle: &["VID_03F0&PID_0DA0&MI_02"],
        ..HASTE_2_WIRELESS
    },
    Model {
        name: "Pulsefire Haste 2 Pro",
        control: &["VID_03F0&PID_0ABD&MI_02"],
        dongle: &["VID_03F0&PID_0CBD&MI_03"],
        ..HASTE_2_WIRELESS
    },
    Model {
        name: "Pulsefire Haste 2 S Wireless",
        control: &["VID_03F0&PID_0AB8&MI_02"],
        dongle: &["VID_03F0&PID_0BB8&MI_02"],
        ..HASTE_2_WIRELESS
    },
    Model {
        name: "Pulsefire Haste 2 Core Wireless",
        dongle: &["VID_03F0&PID_0AB5&MI_02"],
        max_dpi: Some(12000),
        ..HASTE_2_WIRELESS
    },
    Model {
        name: "Pulsefire Fuse Wireless",
        dongle: &["VID_03F0&PID_0FBD&MI_02"],
        protocol: Protocol::Universal,
        lights: lights(UNIVERSAL, TWO_ZONES),
        max_dpi: Some(12000),
        ..MOUSE
    },
    Model {
        name: "Pulsefire Saga",
        control: &["VID_03F0&PID_0EBE&MI_02"],
        protocol: Protocol::Universal,
        lights: lights(UNIVERSAL, &along([128, 0, 85, 170, 255])),
        max_dpi: Some(26000),
        ..MOUSE
    },
    Model {
        name: "Pulsefire Saga Pro",
        control: &["VID_03F0&PID_04BF&MI_02"],
        dongle: &["VID_03F0&PID_06BF&MI_03"],
        max_dpi: None,
        memory: Some(memory::SAGA_PRO),
        ..HASTE_2_WIRELESS
    },
    // ---------------------------------------------------------- Podkładki
    Model {
        name: "FURY Ultra",
        control: &["VID_0951&PID_1705&MI_00", "VID_03F0&PID_0493&MI_00"],
        lights: lights(Format::Pages(2), &layouts::FURY_ULTRA),
        ..MOUSEPAD
    },
    Model {
        name: "Pulsefire Mat RGB",
        control: &["VID_0951&PID_1741&MI_01", "VID_03F0&PID_0F8D&MI_01"],
        lights: lights(Format::Pages(2), &across::<2>()),
        ..MOUSEPAD
    },
    // --------------------------------------------------------- Klawiatury
    Model {
        name: "Alloy Elite RGB",
        control: &["VID_0951&PID_16BE&MI_02&COL05"],
        lights: keys(
            Format::Planes {
                bar: &layouts::ELITE_BAR,
            },
            Board::FULL,
            &layouts::ELITE,
        ),
        ..KEYBOARD
    },
    Model {
        name: "Alloy FPS RGB",
        control: &["VID_0951&PID_16DC&MI_02&COL05"],
        lights: keys(Format::Planes { bar: &[] }, Board::FULL, &layouts::FPS),
        memory: Some(memory::ALLOY_FPS),
        ..KEYBOARD
    },
    Model {
        name: "Alloy Elite 2",
        control: &["VID_0951&PID_1711&MI_03", "VID_03F0&PID_058F&MI_03"],
        lights: keys(Format::Pages(9), Board::FULL, &layouts::ELITE_2),
        ..KEYBOARD
    },
    Model {
        name: "Alloy Origins",
        control: &["VID_0951&PID_16E5&MI_03", "VID_03F0&PID_0591&MI_03"],
        lights: keys(Format::Pages(9), Board::FULL, &layouts::ORIGINS),
        memory: Some(memory::ALLOY_ORIGINS),
        ..KEYBOARD
    },
    Model {
        name: "Alloy Origins Core",
        control: &["VID_0951&PID_16E6&MI_02", "VID_03F0&PID_098F&MI_02"],
        lights: keys(
            Format::Interleaved,
            Board::TENKEYLESS,
            &layouts::ORIGINS_CORE,
        ),
        ..KEYBOARD
    },
    Model {
        name: "Alloy Origins 60",
        control: &["VID_0951&PID_1734&MI_03", "VID_03F0&PID_0C8E&MI_03"],
        lights: keys(Format::Pages(5), SIXTY, &layouts::ORIGINS_60),
        ..KEYBOARD
    },
    Model {
        name: "Alloy Origins 65",
        control: &["VID_03F0&PID_038F&MI_03"],
        lights: keys(Format::Pages(5), SIXTY_FIVE, &layouts::ORIGINS_65),
        ..KEYBOARD
    },
    Model {
        name: "Alloy MKW100",
        control: &["VID_03F0&PID_0B8F&MI_00"],
        memory: Some(memory::MKW100),
        ..KEYBOARD
    },
    Model {
        name: "Eve 1800",
        control: &["VID_03F0&PID_08C2&MI_02"],
        lights: keys(
            Format::Origins2 { pages: 1 },
            Board::FULL,
            &layouts::EVE_1800,
        ),
        ..KEYBOARD
    },
    Model {
        name: "Origins 2 65",
        control: &["VID_03F0&PID_0CC2&MI_03"],
        lights: keys(
            Format::Origins2 { pages: 4 },
            SIXTY_FIVE,
            &layouts::ORIGINS_2_65,
        ),
        ..KEYBOARD
    },
    Model {
        name: "Alloy Rise",
        control: &["VID_03F0&PID_0FA0&MI_02"],
        protocol: Protocol::Universal,
        lights: keys(UNIVERSAL, Board::FULL, &layouts::RISE),
        ..KEYBOARD
    },
    Model {
        name: "Alloy Rise 75",
        control: &["VID_03F0&PID_02A1&MI_02"],
        protocol: Protocol::Universal,
        lights: keys(UNIVERSAL, SEVENTY_FIVE, &layouts::RISE_75),
        ..KEYBOARD
    },
    Model {
        name: "Alloy Rise 75 Wireless",
        control: &["VID_03F0&PID_0EB8&MI_02"],
        dongle: &["VID_03F0&PID_01B9&MI_02"],
        protocol: Protocol::Universal,
        lights: keys(UNIVERSAL, SEVENTY_FIVE, &layouts::RISE_75),
        ..KEYBOARD
    },
];

const DART: Model = Model {
    protocol: Protocol::Radio,
    lights: lights(
        Format::Radio {
            zones: &[0x00, 0x10],
        },
        &[Some(LOGO), Some(WHEEL)],
    ),
    ..MOUSE
};

const HASTE_2_WIRELESS: Model = Model {
    protocol: Protocol::Universal,
    lights: lights(UNIVERSAL, ONE_LED),
    max_dpi: Some(26000),
    ..MOUSE
};

const HASTE_2_WIRELESS_OLD: Model = Model {
    lights: lights(Format::Universal { announced: false }, ONE_LED),
    ..HASTE_2_WIRELESS
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Identyfikatory, pod którymi urządzenia zgłaszają się w trybie
    /// aktualizacji. Otwarcie ich przez program byłoby błędem.
    const UPDATE_MODE: &[&str] = &[
        "0951&PID_1712",
        "0951&PID_16F5",
        "0951&PID_16F6",
        "0951&PID_1735",
        "0951&PID_16F9",
        "0951&PID_16F7",
        "0951&PID_16F8",
        "0951&PID_172A",
        "0951&PID_1728",
        "0951&PID_1706",
        "0951&PID_1742",
        "0951&PID_1720",
        "0951&PID_1774",
        "0951&PID_175F",
        "03F0&PID_0A8F",
        "03F0&PID_068F",
        "03F0&PID_0691",
        "03F0&PID_0D8E",
        "03F0&PID_048F",
        "03F0&PID_0C8F",
        "03F0&PID_0390",
        "03F0&PID_078E",
        "03F0&PID_098E",
        "03F0&PID_0793",
        "03F0&PID_0190",
        "03F0&PID_038E",
        "03F0&PID_058E",
        "03F0&PID_0593",
        "03F0&PID_018E",
        "03F0&PID_0E9D",
        "03F0&PID_06B7",
        "03F0&PID_088C",
        "03F0&PID_0AAF",
        "03F0&PID_0EB4",
        "03F0&PID_03B5",
        "03F0&PID_0C97",
        "03F0&PID_0199",
        "03F0&PID_0E97",
        "03F0&PID_0DBD",
        "03F0&PID_0BBD",
        "03F0&PID_0CA0",
        "03F0&PID_0EA0",
        "03F0&PID_05B5",
        "03F0&PID_01A1",
        "03F0&PID_03A1",
        "03F0&PID_0BB5",
        "03F0&PID_02B9",
        "03F0&PID_0FB8",
        "03F0&PID_0DB8",
        "03F0&PID_0CB8",
        "03F0&PID_0FBE",
        "03F0&PID_05BF",
        "03F0&PID_07BF",
    ];

    fn paths(model: &Model) -> impl Iterator<Item = &&'static str> {
        let lights = model.lights.iter().flat_map(|l| l.paths);
        model.control.iter().chain(model.dongle).chain(lights)
    }

    #[test]
    fn no_two_models_claim_the_same_device() {
        let mut seen: Vec<(&str, &Model)> = vec![];
        for model in MODELS {
            assert!(paths(model).next().is_some(), "{}", model.name);
            for path in paths(model) {
                assert_eq!(*path, path.to_ascii_uppercase());
                for (other, owner) in &seen {
                    let apart = model.firmware.start() > owner.firmware.end()
                        || owner.firmware.start() > model.firmware.end();
                    assert!(apart || !path.contains(other), "{path}");
                }
                seen.push((path, model));
            }
        }
    }

    #[test]
    fn devices_being_updated_are_never_opened() {
        for model in MODELS {
            assert!(!model.firmware.contains(&1), "{}", model.name);
            for path in paths(model) {
                assert!(!UPDATE_MODE.iter().any(|id| path.contains(id)), "{path}");
            }
        }
    }

    #[test]
    fn sound_cards_belong_to_one_model() {
        let mut seen = HashSet::new();
        for model in MODELS {
            assert_eq!(model.has_microphone(), !model.audio.is_empty());
            for card in model.audio {
                assert!(seen.insert(card), "{card}");
            }
        }
    }

    #[test]
    fn every_led_fits_in_its_report() {
        for model in MODELS {
            let Some(lights) = &model.lights else {
                continue;
            };
            let room = match lights.format {
                Format::Pages(pages) => pages as usize * 16,
                Format::Universal { .. } => 0xFF * 20,
                Format::Origins2 { pages } => pages as usize * 20,
                Format::Dock => 2 * 20,
                Format::Planes { bar } => 144 + bar.len(),
                Format::Interleaved => 128,
                Format::Zones | Format::WheelAndLogo => 2,
                Format::Ring => 33,
                Format::Radio { zones } => zones.len(),
            };
            assert!((1..=room).contains(&lights.leds.len()), "{}", model.name);
        }
    }
}
