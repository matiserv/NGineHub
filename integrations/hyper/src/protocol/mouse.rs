//! Myszy oraz nowsze klawiatury i słuchawki, które mówią tym samym językiem.

use super::{Change, Command, Dpi, Motion, Packet, Protocol, battery, charge};
use crate::devices::Model;

/// Tyle minut NGENUITY wpisuje zamiast „nigdy".
const NEVER: u32 = 18000;

pub fn packets(model: &Model, command: Command) -> Vec<Packet> {
    let raw = match model.protocol {
        Protocol::Universal => universal(model, command),
        Protocol::Radio(dpi) => radio(model, dpi, command),
        _ => vec![],
    };
    raw.into_iter().map(Packet::Output).collect()
}

fn universal(model: &Model, command: Command) -> Vec<Vec<u8>> {
    let battery = vec![0x50, 0x02];
    let idle = vec![0x54, 0x02, 0x00];
    match command {
        Command::Reach => vec![vec![0x52, 0x01]],
        Command::Refresh if model.has_microphone() => vec![battery, idle],
        Command::Refresh | Command::Poll if !model.dongle.is_empty() => vec![battery],
        Command::AutoOff(minutes) if model.has_microphone() => {
            let minutes = if minutes == 0 { NEVER } else { minutes.into() };
            let [a, b, c, _] = (minutes * 60).to_le_bytes();
            vec![vec![0x54, 0x01, 0x01, 0, a, b, c], idle]
        }
        Command::Motion(motion) if model.max_dpi.is_some() => vec![resolution(motion)],
        _ => vec![],
    }
}

/// Jeden poziom rozdzielczości, bez wpisywania go do profilu w myszy.
fn resolution(motion: Motion) -> Vec<u8> {
    let rate = match motion.rate {
        125 => 64,
        250 => 32,
        500 => 16,
        _ => 8,
    };
    let [low, high] = (motion.dpi / 50 - 1).to_le_bytes();
    vec![0x32, 0x01, 0, 0, rate, 0b1, 0, low, high, 0xFF, 0xFF, 0xFF]
}

fn radio(model: &Model, dpi: Dpi, command: Command) -> Vec<Vec<u8>> {
    match command {
        Command::Reach => vec![vec![0, 0x46]],
        Command::Refresh | Command::Poll if !model.dongle.is_empty() => vec![vec![0, 0x51]],
        Command::Motion(motion) => {
            let one_level = vec![0, 0xD3, 0x01, 0, 0x01, 0b1];
            let first_level = vec![0, 0xD3, 0x00, 0, 0x01, 0];
            match dpi {
                Dpi::Fine => {
                    let [low, high] = (motion.dpi / 50).to_le_bytes();
                    vec![
                        vec![0, 0xD3, 0x02, 0, 0x02, low, high],
                        one_level,
                        first_level,
                    ]
                }
                Dpi::Coarse => vec![
                    one_level,
                    vec![0, 0xD3, 0x02, 0, 0x02, (motion.dpi / 100) as u8],
                    first_level,
                    // Ta mysz przyjmuje zmianę dopiero po zatwierdzeniu.
                    vec![0, 0xDE, 0x03],
                ],
            }
        }
        _ => vec![],
    }
}

pub fn parse(model: &Model, report: &[u8]) -> Vec<Change> {
    match model.protocol {
        Protocol::Universal => parse_universal(model, report),
        Protocol::Radio(_) => parse_radio(report),
        _ => vec![],
    }
}

fn parse_universal(model: &Model, report: &[u8]) -> Vec<Change> {
    let [first, second, value, ..] = *report else {
        return vec![];
    };
    // Dwa najwyższe bity to numer urządzenia za wspólnym odbiornikiem.
    match (first, second) {
        (0x51, 0x02) if report.len() >= 4 => [battery(value), charge(report[3])].concat(),
        (0x53, 0x01) | (0xFB, 0x0A) => vec![Change::Awake(value != 0)],
        (0xFB, 0x09) => charge(value),
        (0xFB, 0x0D) if model.has_microphone() => vec![Change::Muted(value == 1)],
        (0x55, 0x02) if model.has_microphone() && report.len() >= 5 => {
            let seconds = u32::from_le_bytes([value, report[3], report[4], 0]);
            let minutes = seconds / 60;
            vec![Change::AutoOff(if minutes >= NEVER {
                0
            } else {
                minutes as u16
            })]
        }
        _ => vec![],
    }
}

/// Numer raportu 0 gubi się po drodze, więc polecenie jest na początku.
fn parse_radio(report: &[u8]) -> Vec<Change> {
    match *report {
        [0x46, _, _, first, second, ..] => vec![Change::Awake(first == 1 && second == 1)],
        [0x51, _, _, _, percent, state, ..] => [battery(percent), charge(state)].concat(),
        // Zdarzenie zgłoszone bez pytania.
        [0xFF, 0x03, _, state, awake, ..] => {
            [charge(state), vec![Change::Awake(awake == 1)]].concat()
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::super::{named, packets, parse};
    use super::*;
    use crate::devices::Charge;

    fn sent(name: &str, command: Command) -> Vec<Vec<u8>> {
        let bytes = |packet| match packet {
            Packet::Output(bytes) => bytes,
            other => panic!("{other:?}"),
        };
        packets(named(name), command)
            .into_iter()
            .map(bytes)
            .collect()
    }

    const MOTION: Command = Command::Motion(Motion {
        dpi: 1600,
        rate: 500,
    });

    #[test]
    fn wired_mice_have_no_battery_to_ask_about() {
        for (name, asks) in [
            ("Pulsefire Haste 2", 0),
            ("Alloy Rise", 0),
            ("Pulsefire Dart", 1),
            ("Pulsefire Fuse Wireless", 1),
        ] {
            assert_eq!(sent(name, Command::Refresh).len(), asks, "{name}");
        }
    }

    #[test]
    fn universal_mouse() {
        let name = "Pulsefire Haste 2";
        assert_eq!(
            sent(name, MOTION),
            [[0x32, 1, 0, 0, 16, 1, 0, 31, 0, 0xFF, 0xFF, 0xFF]]
        );
        let model = named(name);
        assert_eq!(
            parse(model, &[0x51, 2, 64, 1]),
            [Change::Battery(64), Change::Charge(Charge::Charging)]
        );
        assert_eq!(parse(model, &[0xFB, 0x0A, 0]), [Change::Awake(false)]);
        // Inne urządzenie za tym samym odbiornikiem.
        assert_eq!(parse(model, &[0x51, 0x42, 64, 1]), []);
    }

    #[test]
    fn universal_headset_sleeps_after_a_while() {
        let name = "Cloud Flight 2";
        assert_eq!(
            sent(name, Command::AutoOff(20))[0],
            [0x54, 1, 1, 0, 0xB0, 0x04, 0]
        );
        let model = named(name);
        assert_eq!(
            parse(model, &[0x55, 2, 0xB0, 0x04, 0]),
            [Change::AutoOff(20)]
        );
        let never = &sent(name, Command::AutoOff(0))[0];
        assert_eq!(
            parse(model, &[0x55, 2, never[4], never[5], never[6]]),
            [Change::AutoOff(0)]
        );
    }

    #[test]
    fn radio_mice_write_resolution_their_own_way() {
        assert_eq!(sent("Pulsefire Dart", MOTION)[0], [0, 0xD3, 2, 0, 2, 32, 0]);
        let haste = sent("Pulsefire Haste Wireless", MOTION);
        assert_eq!(haste[1], [0, 0xD3, 2, 0, 2, 16]);
        assert_eq!(haste[3], [0, 0xDE, 3]);
    }

    #[test]
    fn radio_mouse_reports_battery_and_sleep() {
        let model = named("Pulsefire Haste Wireless");
        assert_eq!(parse(model, &[0x46, 0, 0, 1, 1]), [Change::Awake(true)]);
        assert_eq!(parse(model, &[0x46, 0, 0, 1, 0]), [Change::Awake(false)]);
        assert_eq!(
            parse(model, &[0x51, 0, 0, 0, 42, 2]),
            [Change::Battery(42), Change::Charge(Charge::Full)]
        );
        assert_eq!(
            parse(model, &[0xFF, 3, 0, 1, 0]),
            [Change::Charge(Charge::Charging), Change::Awake(false)]
        );
    }
}
