//! Słuchawki.

use super::{Cell, Change, Command, Packet, Protocol, battery, charge};
use crate::devices::{Charge, Noise};

/// Numery poleceń w jednej rodzinie słuchawek. Zero oznacza brak.
struct Table {
    /// Buduje raport z numeru polecenia i wartości.
    frame: fn(Kind, u8, &[u8]) -> Vec<u8>,
    awake: u8,
    battery: u8,
    charge: u8,
    /// Pary: ustaw, zapytaj.
    mute: (u8, u8),
    sidetone: (u8, u8),
    auto_off: (u8, u8),
    noise: (u8, u8),
    voice_prompts: (u8, u8),
    gate: (u8, u8),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Set,
    Get,
}

const NOTHING: (u8, u8) = (0, 0);

const CLOUD_II: Table = Table {
    frame: |_, command, value| {
        let mut report = vec![
            0x06, 0, 0x02, 0, 0x9A, 0, 0, 0x68, 0x4A, 0x8E, 0x0A, 0, 0, 0, 0xBB, command,
        ];
        report.extend(value);
        report
    },
    awake: 0x01,
    battery: 0x02,
    charge: 0x03,
    mute: NOTHING,
    sidetone: (0x19, 0),
    auto_off: (0x18, 0x1A),
    noise: NOTHING,
    voice_prompts: NOTHING,
    gate: NOTHING,
};

/// O odsłuch pyta się numerem 9, a o mikrofon numerem 1D.
const FLIGHT_S: Table = Table {
    mute: (0, 0x1D),
    sidetone: (0x19, 0x09),
    auto_off: NOTHING,
    ..CLOUD_II
};

const DTS: Table = Table {
    frame: |_, command, value| [&[0x06, 0xFF, 0xBB, command], value].concat(),
    awake: 0x01,
    battery: 0x02,
    charge: 0x03,
    mute: (0x20, 0x05),
    sidetone: (0x21, 0x06),
    auto_off: (0x22, 0x07),
    noise: NOTHING,
    voice_prompts: NOTHING,
    gate: NOTHING,
};

const DTS_WITHOUT_MUTE: Table = Table {
    mute: NOTHING,
    ..DTS
};

const ALPHA: Table = Table {
    frame: |_, command, value| [&[0x21, 0xBB, command], value].concat(),
    awake: 0x03,
    battery: 0x0B,
    charge: 0x0C,
    mute: (0x15, 0x0A),
    sidetone: (0x10, 0x05),
    auto_off: (0x12, 0x07),
    noise: NOTHING,
    voice_prompts: (0x13, 0x09),
    gate: NOTHING,
};

const CLOUD_CORE: Table = Table {
    frame: |_, command, value| [&[0x66, command], value].concat(),
    awake: 0x82,
    battery: 0x89,
    charge: 0x8A,
    mute: (0x03, 0x86),
    sidetone: (0x01, 0x84),
    auto_off: (0x02, 0x85),
    noise: NOTHING,
    voice_prompts: NOTHING,
    gate: NOTHING,
};

const CLOUD_CORE_WITH_GATE: Table = Table {
    gate: (0x0F, 0x8D),
    ..CLOUD_CORE
};

const CLOUD_S: Table = Table {
    frame: |kind, command, value| {
        [&[0x0C, 2, 3, (kind == Kind::Get) as u8, 0, command], value].concat()
    },
    awake: 0x02,
    battery: 0x06,
    charge: 0x48,
    mute: (0x01, 0x04),
    sidetone: (0x0D, 0x16),
    auto_off: (0x4A, 0x4B),
    noise: NOTHING,
    voice_prompts: (0x0B, 0x14),
    gate: NOTHING,
};

const MIX_2: Table = Table {
    charge: 0,
    auto_off: NOTHING,
    noise: (0x07, 0x0E),
    voice_prompts: NOTHING,
    ..CLOUD_S
};

const LAPTOP: Table = Table {
    frame: |kind, command, value| {
        // Tylko o połączenie pyta się nadajnik, a nie słuchawki.
        if command == 0x01 {
            return vec![0x0C, 1, 1, 2, 1];
        }
        let kind = if kind == Kind::Get { 2 } else { 1 };
        [&[0x0C, 2, 2, kind, command], value].concat()
    },
    awake: 0x01,
    battery: 0x0D,
    charge: 0x0E,
    mute: (0x04, 0x04),
    sidetone: (0x05, 0x05),
    auto_off: (0x03, 0x03),
    noise: NOTHING,
    voice_prompts: NOTHING,
    gate: NOTHING,
};

fn table(protocol: Protocol) -> Option<&'static Table> {
    Some(match protocol {
        Protocol::CloudII => &CLOUD_II,
        Protocol::FlightS => &FLIGHT_S,
        Protocol::Dts { mutes: true } => &DTS,
        Protocol::Dts { mutes: false } => &DTS_WITHOUT_MUTE,
        Protocol::Alpha => &ALPHA,
        Protocol::CloudCore { gate: false } => &CLOUD_CORE,
        Protocol::CloudCore { gate: true } => &CLOUD_CORE_WITH_GATE,
        Protocol::CloudS => &CLOUD_S,
        Protocol::Mix2 => &MIX_2,
        Protocol::Laptop => &LAPTOP,
        _ => return None,
    })
}

fn noise_code(noise: Noise) -> u8 {
    match noise {
        Noise::Off => 0,
        Noise::Cancel => 1,
        Noise::Ambient => 2,
    }
}

fn noise(raw: u8) -> Vec<Change> {
    let known = [Noise::Off, Noise::Cancel, Noise::Ambient];
    known
        .get(raw as usize)
        .map(|n| Change::Noise(*n))
        .into_iter()
        .collect()
}

pub fn packets(protocol: Protocol, command: Command) -> Vec<Packet> {
    match protocol {
        Protocol::CloudIII { answers } => cloud_iii(answers, command),
        Protocol::Dock => match command {
            Command::Refresh => vec![
                Packet::Output(vec![0x50, 0x02]),
                Packet::Output(vec![0x60, 0x02]),
            ],
            Command::Poll => vec![Packet::Output(vec![0x50, 0x02])],
            _ => vec![],
        },
        Protocol::Flight => match command {
            Command::Refresh | Command::Poll => vec![Packet::Output(vec![0x21, 0xFF, 0x05])],
            _ => vec![],
        },
        Protocol::Voltage(_) => match command {
            Command::Refresh | Command::Poll => vec![Packet::Ask(VOLTAGE_REQUEST.into())],
            _ => vec![],
        },
        Protocol::Buds | Protocol::Buds2 => buds(protocol, command),
        _ => table(protocol).map_or(vec![], |table| from_table(protocol, table, command)),
    }
}

fn from_table(protocol: Protocol, table: &Table, command: Command) -> Vec<Packet> {
    let ask = |commands: &[u8]| -> Vec<Packet> {
        let known = commands.iter().filter(|c| **c != 0);
        known
            .map(|c| Packet::Output((table.frame)(Kind::Get, *c, &[])))
            .collect()
    };
    let set = |(set, get): (u8, u8), value: &[u8]| -> Vec<Packet> {
        if set == 0 {
            return vec![];
        }
        // Potem pytamy o stan, żeby panel pokazywał to, co naprawdę ustawiono.
        let mut all = vec![Packet::Output((table.frame)(Kind::Set, set, value))];
        all.extend(ask(&[get]));
        all
    };
    match command {
        Command::Refresh => ask(&[
            table.awake,
            table.battery,
            table.charge,
            table.mute.1,
            table.sidetone.1,
            table.auto_off.1,
            table.noise.1,
            table.voice_prompts.1,
            table.gate.1,
        ]),
        Command::Poll => ask(&[table.awake, table.battery, table.charge]),
        Command::Mute(on) => set(table.mute, &[on as u8]),
        Command::Sidetone(on) => set(table.sidetone, &[on as u8]),
        Command::VoicePrompts(on) => set(table.voice_prompts, &[on as u8]),
        Command::Gate(on) => set(table.gate, &[on as u8]),
        Command::AutoOff(minutes) if protocol == Protocol::CloudS => {
            set(table.auto_off, &(minutes * 60).to_be_bytes())
        }
        Command::AutoOff(minutes) => set(table.auto_off, &[minutes as u8]),
        Command::Noise(noise) => set(table.noise, &[noise_code(noise)]),
        // O połączenie pyta już samo odświeżenie.
        Command::Reach | Command::Polar(_) | Command::HighPass(_) | Command::Motion(_) => vec![],
    }
}

/// Cloud III na kablu: tylko odsłuch własnego głosu, w raportach funkcji.
fn cloud_iii(answers: bool, command: Command) -> Vec<Packet> {
    if !answers {
        return match command {
            Command::Sidetone(on) => vec![Packet::Feature(vec![0x20, 0x86, on as u8])],
            _ => vec![],
        };
    }
    let state = Packet::Ask(vec![0x20, 0x06]);
    match command {
        Command::Refresh => vec![state],
        // Przy najniższej głośności odsłuchu włączenie nic by nie dało.
        Command::Sidetone(true) => vec![
            Packet::Feature(vec![0x20, 0x85, 0xF0]),
            Packet::Feature(vec![0x20, 0x86, 1]),
            state,
        ],
        Command::Sidetone(false) => vec![Packet::Feature(vec![0x20, 0x86, 0]), state],
        _ => vec![],
    }
}

fn buds(protocol: Protocol, command: Command) -> Vec<Packet> {
    let second = protocol == Protocol::Buds2;
    let ask = |command: u8| Packet::Ask(vec![0x0C, 0x1E, command]);
    let set = |command: u8, value: u8| Packet::Feature(vec![0x0C, 0x1E, command, value]);
    let (awake, battery) = (0x02, if second { 0x06 } else { 0x22 });
    match command {
        Command::Refresh if second => vec![ask(awake), ask(battery), ask(0x04), ask(0x10)],
        Command::Refresh | Command::Poll => vec![ask(awake), ask(battery)],
        // Tu jedynka oznacza włączony mikrofon.
        Command::Mute(on) if second => vec![set(0x03, !on as u8), ask(0x04)],
        Command::Noise(noise) if second => vec![set(0x0F, noise_code(noise)), ask(0x10)],
        _ => vec![],
    }
}

pub fn parse(protocol: Protocol, report: &[u8]) -> Vec<Change> {
    match protocol {
        Protocol::CloudII | Protocol::FlightS if matches!(report, [0x0B, _, 0xBB, _, _, ..]) => {
            let value = report[4];
            match (report[3], protocol) {
                (0x01, Protocol::CloudII) => vec![Change::Awake(matches!(value, 1 | 4))],
                (0x01, _) => vec![Change::Awake(value == 1)],
                (0x02, _) if report.len() >= 8 => battery(report[7]),
                (0x03, _) => charge(value),
                (0x08, Protocol::CloudII) => vec![Change::Muted(value == 1)],
                (0x19, Protocol::CloudII) => vec![Change::Sidetone(value == 1)],
                (0x1A, Protocol::CloudII) => vec![Change::AutoOff(value.into())],
                (0x08 | 0x09, _) => vec![Change::Sidetone(value == 1)],
                // Odwrotnie: jedynka oznacza włączony mikrofon.
                (0x1D, Protocol::FlightS) => vec![Change::Muted(value != 1)],
                _ => vec![],
            }
        }
        Protocol::Dts { .. } if matches!(report, [0x06, 0xFF, 0xBB, _, _, ..]) => {
            let value = report[4];
            match report[3] {
                0x01 => vec![Change::Awake(matches!(value, 1 | 4))],
                0x02 if report.len() >= 8 => battery(report[7]),
                0x03 => charge(value),
                0x05 | 0x20 => vec![Change::Muted(value == 1)],
                0x06 | 0x21 => vec![Change::Sidetone(value == 1)],
                0x07 => vec![Change::AutoOff(value.into())],
                _ => vec![],
            }
        }
        Protocol::Alpha if matches!(report, [0x21, 0xBB, _, _, ..]) => {
            let value = report[3];
            match report[2] {
                0x03 | 0x24 => vec![Change::Awake(value == 2)],
                0x0B | 0x25 => battery(value),
                0x0C | 0x26 => charge(value),
                0x0A | 0x23 => vec![Change::Muted(value == 1)],
                0x05 | 0x22 => vec![Change::Sidetone(value == 1)],
                0x07 => vec![Change::AutoOff(value.into())],
                0x09 | 0x13 => vec![Change::VoicePrompts(value == 1)],
                _ => vec![],
            }
        }
        Protocol::CloudCore { gate } if matches!(report, [0x66, _, _, ..]) => {
            let value = report[2];
            match report[1] {
                0x82 | 0x0B => vec![Change::Awake(value == 1)],
                0x89 | 0x0D if report.len() >= 5 && report[2..4] != [0, 0] => battery(report[4]),
                0x8A | 0x0C => vec![charging(value == 1)],
                0x86 | 0x0A => vec![Change::Muted(value == 1)],
                0x84 | 0x09 => vec![Change::Sidetone(value == 1)],
                0x85 => vec![Change::AutoOff(value.into())],
                0x8D if gate => vec![Change::Gate(value == 1)],
                _ => vec![],
            }
        }
        Protocol::CloudS | Protocol::Mix2 if report.len() >= 6 => cloud_s(protocol, report),
        Protocol::Laptop if report.len() >= 6 => laptop(report),
        // Przełącznik mikrofonu na słuchawce.
        Protocol::Flight if report[0] == 0x65 => vec![Change::Muted(report[1] == 4)],
        Protocol::Dock => match *report {
            [0x51, 0x02, percent, ..] | [0xFB, 0x13, percent, ..] => battery(percent),
            [0x61, 0x02, 0x5A, 0, muted, ..] | [0xFB, 0x0D, muted, ..] => {
                vec![Change::Muted(muted == 1)]
            }
            _ => vec![],
        },
        Protocol::Flight if matches!(report, [0x21, 0xFF, 0x05, _, _, ..]) => {
            flight(u16::from_be_bytes([report[3], report[4]]))
        }
        Protocol::Buds2 if matches!(report, [0x0D, 0x3E, _, _, ..]) => match report[2] {
            0x01 if report.len() >= 5 => ears(report[3], report[4]),
            0x03 => vec![Change::Muted(report[3] == 0)],
            0x04 => vec![Change::Awake(report[3] != 3)],
            0x05 => noise(report[3]),
            _ => vec![],
        },
        _ => vec![],
    }
}

fn charging(on: bool) -> Change {
    Change::Charge(if on { Charge::Charging } else { Charge::None })
}

fn cloud_s(protocol: Protocol, report: &[u8]) -> Vec<Change> {
    let mix = protocol == Protocol::Mix2;
    match report[0] {
        // Odpowiedź na pytanie. FF oznacza, że słuchawki nie odpowiedziały.
        0x0C if report.len() >= 7 && report[6] != 0xFF => {
            let value = report[6];
            match report[5] {
                0x02 => vec![Change::Awake(value == if mix { 1 } else { 2 })],
                0x04 => vec![Change::Muted(value == 1)],
                0x06 => battery(value),
                0x0E if mix => noise(value),
                0x14 if !mix => vec![Change::VoicePrompts(value == 1)],
                0x16 => vec![Change::Sidetone(value == 1)],
                0x48 if !mix => vec![charging(value == 1)],
                0x4B if !mix && report.len() >= 8 => {
                    let seconds = u16::from_be_bytes([value, report[7]]);
                    vec![Change::AutoOff(seconds / 60)]
                }
                _ => vec![],
            }
        }
        // Zdarzenie zgłoszone bez pytania.
        0x0D => {
            let value = report[5];
            match report[4] {
                0x01 => battery(value),
                0x03 => vec![Change::Muted(value == 1)],
                0x04 if mix => vec![Change::Awake(value == 1)],
                0x05 if !mix => vec![Change::Sidetone(value == 1)],
                0x06 if mix => noise(value),
                0x0A if !mix => vec![charging(value == 1)],
                0x0C if !mix => vec![Change::Awake(value == 1)],
                _ => vec![],
            }
        }
        _ => vec![],
    }
}

fn laptop(report: &[u8]) -> Vec<Change> {
    let value = report[5];
    match (report[0], &report[1..3], report[4]) {
        (0x0C | 0x0D, [1, 1], 0x01) => vec![Change::Awake(value == 2)],
        (0x0C | 0x0D, [2, 2], command) => match command {
            0x03 if report[0] == 0x0C => vec![Change::AutoOff(value.into())],
            0x04 => vec![Change::Muted(value == 1)],
            0x05 => vec![Change::Sidetone(value == 1)],
            0x0D if report.len() >= 8 && report[5..7] != [0, 0] => battery(report[7]),
            0x0E => vec![charging(value == 1)],
            _ => vec![],
        },
        _ => vec![],
    }
}

/// Cloud Flight podaje napięcie baterii w miliwoltach.
fn flight(millivolts: u16) -> Vec<Change> {
    /// Najwyższe napięcie dla danej liczby procent.
    const CURVE: [(u16, u8); 20] = [
        (0x0DFF, 5),
        (0x0E59, 10),
        (0x0E77, 15),
        (0x0E94, 20),
        (0x0E9F, 25),
        (0x0EA9, 30),
        (0x0EB3, 35),
        (0x0EBD, 40),
        (0x0EC7, 45),
        (0x0ED1, 50),
        (0x0EDB, 55),
        (0x0EEF, 60),
        (0x0EFF, 65),
        (0x0F13, 70),
        (0x0F31, 75),
        (0x0F45, 80),
        (0x0F63, 85),
        (0x0F77, 90),
        (0x0F81, 95),
        (0x11FF, 100),
    ];
    if !(0x0D00..=0x11FF).contains(&millivolts) {
        return vec![];
    }
    let percent = CURVE.iter().find(|(top, _)| millivolts <= *top);
    let mut changes = vec![charging(millivolts >= 0x1014)];
    changes.extend(percent.map(|(_, percent)| Change::Battery(*percent)));
    changes
}

const VOLTAGE_REQUEST: [u8; 12] = [0xFF, 7, 0, 0xFD, 4, 12, 0xF1, 2, 1, 4, 0xF0, 12];

/// `FF 12 05 FE .. <3 bateria, 5 ładowanie, 6 pełna> .. <mV>`. Między
/// odpowiedziami odbiornik podaje `FF 01 00` i resztę poprzedniej.
fn voltage(cell: Cell, reply: &[u8]) -> Vec<Change> {
    let Some(&[0xFF, 0x12, 5, 0xFE, _, _, _, _, _, state, _, low, high]) = reply.first_chunk()
    else {
        return vec![];
    };
    let millivolts = u16::from_le_bytes([low, high]);
    match state {
        3 => match cell {
            Cell::Flight => flight(millivolts),
            Cell::Stinger => stinger(millivolts),
        },
        // Ładowarka podnosi napięcie, więc procent byłby za wysoki.
        5 => vec![charging(true)],
        6 => vec![Change::Charge(Charge::Full), Change::Battery(100)],
        _ => vec![],
    }
}

/// Napięcia Cloud Stinger Core co 10 procent, od zera.
fn stinger(millivolts: u16) -> Vec<Change> {
    const CURVE: [u16; 11] = [
        3517, 3651, 3700, 3738, 3763, 3785, 3838, 3905, 3954, 4042, 4121,
    ];
    if !(3000..=4400).contains(&millivolts) {
        return vec![];
    }
    let percent = match CURVE.iter().position(|point| millivolts < *point) {
        None => 100,
        Some(0) => 0,
        Some(above) => {
            let (low, high) = (CURVE[above - 1], CURVE[above]);
            (above as u16 - 1) * 10 + (millivolts - low) * 10 / (high - low)
        }
    };
    vec![charging(false), Change::Battery(percent as u8)]
}

/// Słuchawki douszne: liczy się ta, która padnie pierwsza. Zero podaje ta,
/// która leży w etui.
fn ears(left: u8, right: u8) -> Vec<Change> {
    match (left, right) {
        (0, one) | (one, 0) => battery(one),
        (left, right) => battery(left.min(right)),
    }
}

pub fn answer(protocol: Protocol, asked: &[u8], reply: &[u8]) -> Vec<Change> {
    let [first, second, third, ..] = *reply else {
        return vec![];
    };
    match (protocol, asked) {
        (Protocol::Voltage(cell), _) => voltage(cell, reply),
        (Protocol::CloudIII { .. }, [_, 0x06, ..]) => vec![Change::Sidetone(third == 1)],
        (Protocol::Buds, [_, _, 0x02, ..]) => vec![Change::Awake(second == 1)],
        (Protocol::Buds, [_, _, 0x22, ..]) => ears(second, third),
        // Pierwszy bajt mówi, na które pytanie to odpowiedź.
        (Protocol::Buds2, [_, _, 0x02, ..]) if first == 0x01 => vec![Change::Awake(second == 1)],
        (Protocol::Buds2, [_, _, 0x06, ..]) if first == 0x06 => ears(second, third),
        (Protocol::Buds2, [_, _, 0x04, ..]) if first == 0x12 => vec![Change::Muted(second == 0)],
        (Protocol::Buds2, [_, _, 0x10, ..]) if first == 0x10 => noise(second),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::super::{named, packets, parse};
    use super::*;

    fn sent(name: &str, command: Command) -> Vec<Vec<u8>> {
        let bytes = |packet| match packet {
            Packet::Output(b) | Packet::Feature(b) | Packet::Ask(b) => b,
        };
        packets(named(name), command)
            .into_iter()
            .map(bytes)
            .collect()
    }

    fn heard(name: &str, report: &[u8]) -> Vec<Change> {
        parse(named(name), report)
    }

    #[test]
    fn cloud_ii_wireless() {
        let name = "Cloud II Wireless";
        assert_eq!(
            sent(name, Command::AutoOff(20))[0],
            [
                6, 0, 2, 0, 0x9A, 0, 0, 0x68, 0x4A, 0x8E, 0x0A, 0, 0, 0, 0xBB, 0x18, 20
            ]
        );
        assert_eq!(sent(name, Command::Sidetone(true)).len(), 1);
        assert_eq!(heard(name, &[0x0B, 0, 0xBB, 1, 1]), [Change::Awake(true)]);
        assert_eq!(
            heard(name, &[0x0B, 0, 0xBB, 2, 0, 0, 0, 75]),
            [Change::Battery(75)]
        );
        assert_eq!(heard(name, &[0x0B, 0, 0xBB, 8, 1]), [Change::Muted(true)]);
        assert_eq!(
            heard(name, &[0x0B, 0, 0xBB, 3, 2]),
            [Change::Charge(Charge::Full)]
        );
        assert_eq!(heard(name, &[0x0A, 0, 0xBB, 8, 1]), []);
    }

    #[test]
    fn flight_s_reuses_the_numbers_for_other_things() {
        let name = "Cloud Flight S";
        assert_eq!(
            heard(name, &[0x0B, 0, 0xBB, 8, 1]),
            [Change::Sidetone(true)]
        );
        assert_eq!(
            heard(name, &[0x0B, 0, 0xBB, 0x1D, 1]),
            [Change::Muted(false)]
        );
        assert!(sent(name, Command::AutoOff(10)).is_empty());
    }

    #[test]
    fn dts_headsets() {
        let name = "Cloud II Wireless DTS";
        assert_eq!(
            sent(name, Command::Mute(true)),
            [[6, 0xFF, 0xBB, 0x20, 1].to_vec(), [6, 0xFF, 0xBB, 5].into()]
        );
        for value in [1, 4] {
            assert_eq!(
                heard(name, &[6, 0xFF, 0xBB, 1, value]),
                [Change::Awake(true)]
            );
        }
        assert_eq!(
            heard(name, &[6, 0xFF, 0xBB, 0x21, 0]),
            [Change::Sidetone(false)]
        );
        let stinger = "Cloud Stinger 2 Wireless";
        assert!(sent(stinger, Command::Mute(true)).is_empty());
        assert_eq!(sent(stinger, Command::Refresh).len(), 5);
    }

    #[test]
    fn alpha_wireless() {
        let name = "Cloud Alpha Wireless";
        assert_eq!(sent(name, Command::Mute(false))[0], [0x21, 0xBB, 0x15, 0]);
        assert_eq!(heard(name, &[0x21, 0xBB, 3, 2]), [Change::Awake(true)]);
        assert_eq!(heard(name, &[0x21, 0xBB, 0x24, 1]), [Change::Awake(false)]);
        assert_eq!(heard(name, &[0x21, 0xBB, 0x25, 60]), [Change::Battery(60)]);
        assert_eq!(heard(name, &[0x21, 0xBB, 7, 30]), [Change::AutoOff(30)]);
    }

    #[test]
    fn cloud_core_and_cloud_iii_wireless() {
        for name in ["Cloud II Core Wireless", "Cloud III Wireless"] {
            assert_eq!(
                sent(name, Command::Mute(true)),
                [[0x66, 3, 1].to_vec(), [0x66, 0x86].into()]
            );
            assert_eq!(
                heard(name, &[0x66, 0x89, 0x0F, 0xA0, 88]),
                [Change::Battery(88)]
            );
            // Bez napięcia procent jest zmyślony.
            assert_eq!(heard(name, &[0x66, 0x0D, 0, 0, 88]), []);
            assert_eq!(heard(name, &[0x66, 0x0B, 0]), [Change::Awake(false)]);
        }
    }

    #[test]
    fn cloud_iii_s_counts_in_seconds() {
        let name = "Cloud III S Wireless";
        assert_eq!(
            sent(name, Command::AutoOff(30)),
            [
                vec![0x0C, 2, 3, 0, 0, 0x4A, 0x07, 0x08],
                vec![0x0C, 2, 3, 1, 0, 0x4B]
            ]
        );
        assert_eq!(
            heard(name, &[0x0C, 2, 3, 1, 0, 0x4B, 0x07, 0x08]),
            [Change::AutoOff(30)]
        );
        assert_eq!(
            heard(name, &[0x0C, 2, 3, 1, 0, 2, 2]),
            [Change::Awake(true)]
        );
        assert_eq!(heard(name, &[0x0C, 2, 3, 1, 0, 6, 0xFF]), []);
        assert_eq!(heard(name, &[0x0D, 2, 3, 0, 3, 1]), [Change::Muted(true)]);
    }

    #[test]
    fn voice_prompts_and_noise_gate_follow_their_own_models() {
        assert_eq!(
            sent("Cloud Alpha Wireless", Command::VoicePrompts(true)),
            [vec![0x21, 0xBB, 0x13, 1], vec![0x21, 0xBB, 0x09]]
        );
        assert_eq!(
            sent("Cloud III S Wireless", Command::VoicePrompts(false)),
            [
                vec![0x0C, 2, 3, 0, 0, 0x0B, 0],
                vec![0x0C, 2, 3, 1, 0, 0x14]
            ]
        );
        assert_eq!(
            heard("Cloud III S Wireless", &[0x0C, 2, 3, 1, 0, 0x14, 1]),
            [Change::VoicePrompts(true)]
        );
        assert_eq!(
            sent("Cloud II Core Wireless", Command::Gate(true)),
            [vec![0x66, 0x0F, 1], vec![0x66, 0x8D]]
        );
        assert_eq!(
            heard("Cloud II Core Wireless", &[0x66, 0x8D, 1]),
            [Change::Gate(true)]
        );
        assert_eq!(heard("Cloud III Wireless", &[0x66, 0x8D, 1]), []);
    }

    #[test]
    fn the_dock_reports_battery_and_its_own_mute() {
        let name = "Cloud Alpha 2 Wireless";
        assert_eq!(heard(name, &[0x51, 2, 80, 0]), [Change::Battery(80)]);
        assert_eq!(heard(name, &[0xFB, 0x0D, 1]), [Change::Muted(true)]);
        assert_eq!(
            heard(name, &[0x61, 2, 0x5A, 0, 0, 12]),
            [Change::Muted(false)]
        );
    }

    #[test]
    fn cloud_iii_2026_gets_only_the_documented_switch() {
        let packets = packets(named("Cloud III (2026)"), Command::Sidetone(true));
        assert_eq!(packets, [Packet::Feature(vec![0x20, 0x86, 1])]);
    }

    #[test]
    fn mix_2_controls_noise() {
        let name = "Cloud Mix 2";
        assert_eq!(
            sent(name, Command::Noise(Noise::Ambient))[0],
            [0x0C, 2, 3, 0, 0, 7, 2]
        );
        assert_eq!(
            heard(name, &[0x0C, 2, 3, 1, 0, 0x0E, 1]),
            [Change::Noise(Noise::Cancel)]
        );
        assert_eq!(heard(name, &[0x0D, 2, 3, 0, 4, 1]), [Change::Awake(true)]);
        assert!(sent(name, Command::AutoOff(10)).is_empty());
    }

    #[test]
    fn laptop_module() {
        let name = "Słuchawki HyperX";
        assert_eq!(sent(name, Command::Poll)[0], [0x0C, 1, 1, 2, 1]);
        assert_eq!(
            sent(name, Command::Sidetone(true)),
            [vec![0x0C, 2, 2, 1, 5, 1], vec![0x0C, 2, 2, 2, 5]]
        );
        assert_eq!(heard(name, &[0x0C, 1, 1, 2, 1, 2]), [Change::Awake(true)]);
        assert_eq!(
            heard(name, &[0x0D, 2, 2, 3, 0x0D, 0x0F, 0, 40]),
            [Change::Battery(40)]
        );
    }

    #[test]
    fn wired_cloud_iii_answers_when_asked() {
        let model = named("Cloud III");
        assert_eq!(sent("Cloud III", Command::Refresh), [[0x20, 6]]);
        assert_eq!(sent("Cloud III", Command::Sidetone(true)).len(), 3);
        assert_eq!(
            super::super::answer(model, &[0x20, 6], &[0x20, 6, 1]),
            [Change::Sidetone(true)]
        );
    }

    #[test]
    fn flight_battery_follows_the_voltage() {
        let name = "Cloud Flight Wireless";
        let shown = |high, low| heard(name, &[0x21, 0xFF, 5, high, low]);
        assert_eq!(shown(0x0E, 0xCF), [charging(false), Change::Battery(50)]);
        assert_eq!(shown(0x0F, 0x82), [charging(false), Change::Battery(100)]);
        assert_eq!(shown(0x10, 0x14), [charging(true), Change::Battery(100)]);
        assert_eq!(shown(0x00, 0x00), []);
    }

    #[test]
    fn stinger_core_receivers_answer_with_a_voltage() {
        let asked = |name, state, low, high| {
            let reply = [
                0xFF, 0x12, 5, 0xFE, 12, 4, 0x1F, 11, 1, state, 5, low, high, 0, 0, 3,
            ];
            super::super::answer(named(name), &VOLTAGE_REQUEST, &reply)
        };
        let (stinger, core) = ("Cloud Stinger Core Wireless", "Cloud Core Wireless");
        assert_eq!(sent(stinger, Command::Poll), [VOLTAGE_REQUEST]);
        // Nagrania z Cloud Core: 3602 i 4085 mV na baterii, 4102 mV na ładowarce.
        let on_battery = |percent| vec![charging(false), Change::Battery(percent)];
        assert_eq!(asked(stinger, 3, 0x12, 0x0E), on_battery(6));
        assert_eq!(asked(stinger, 3, 0xF5, 0x0F), on_battery(95));
        assert_eq!(asked(core, 3, 0x12, 0x0E), on_battery(10));
        assert_eq!(asked(stinger, 5, 0x06, 0x10), [charging(true)]);
        assert_eq!(asked(stinger, 6, 0x20, 0x10)[1], Change::Battery(100));
        // Puste napięcie i odpowiedź odbiornika, który nic nie wie.
        assert_eq!(asked(stinger, 3, 0, 0), []);
        assert_eq!(asked(stinger, 10, 0x12, 0x0E), []);
        let idle = [0xFF, 1, 0, 0xFE, 12, 4, 0x1F, 11, 1, 3, 5, 0x12, 0x0E];
        assert_eq!(
            super::super::answer(named(stinger), &VOLTAGE_REQUEST, &idle),
            []
        );
    }

    #[test]
    fn earbuds_show_the_weaker_one() {
        let model = named("Cloud Mix Buds 2");
        let answer =
            |command, reply: &[u8]| super::super::answer(model, &[0x0C, 0x1E, command], reply);
        assert_eq!(answer(6, &[6, 80, 70, 100]), [Change::Battery(70)]);
        assert_eq!(answer(6, &[6, 0, 70, 100]), [Change::Battery(70)]);
        assert_eq!(answer(6, &[7, 80, 70, 100]), []);
        assert_eq!(answer(4, &[0x12, 0, 0]), [Change::Muted(true)]);
        assert_eq!(
            sent("Cloud Mix Buds 2", Command::Mute(true))[0],
            [0x0C, 0x1E, 3, 0]
        );
    }
}
