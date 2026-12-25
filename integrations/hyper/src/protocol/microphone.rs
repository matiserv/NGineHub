//! Mikrofony.

use super::{Change, Command, Packet, Protocol};
use crate::devices::Model;

const POLAR: u8 = 0x05;
const HIGH_PASS: u8 = 0x07;
/// Jedynka wyłącza odsłuch, odwrotnie niż w pozostałych przełącznikach.
const MONITOR_OFF: u8 = 0x09;
const QUERY: u8 = 0x80;

pub fn packets(model: &Model, command: Command) -> Vec<Packet> {
    let raw: Vec<[u8; 3]> = match model.protocol {
        Protocol::Codec {
            report,
            mute,
            monitors,
            ..
        } => {
            // Po każdym zapisie pytamy o stan, żeby panel pokazywał to, co
            // mikrofon naprawdę ustawił.
            let ask = |cmd: u8| [report, cmd | QUERY, 0];
            let set = |cmd: u8, value: u8| vec![[report, cmd, value], ask(cmd)];
            match command {
                Command::Mute(on) => set(mute, on as u8),
                Command::Polar(polar) => model
                    .raw(polar)
                    .map(|raw| set(POLAR, raw))
                    .unwrap_or_default(),
                Command::HighPass(on) if model.high_pass => set(HIGH_PASS, on as u8),
                Command::Sidetone(on) if monitors => set(MONITOR_OFF, !on as u8),
                Command::Refresh => {
                    let mut all = vec![ask(mute)];
                    if !model.polars.is_empty() {
                        all.push(ask(POLAR));
                    }
                    if model.high_pass {
                        all.push(ask(HIGH_PASS));
                    }
                    if monitors {
                        all.push(ask(MONITOR_OFF));
                    }
                    all
                }
                Command::Poll if model.protocol.poll(model).is_some() => vec![ask(mute)],
                _ => vec![],
            }
        }
        Protocol::Conexant => {
            let ask = [0x30, 0x01, 0];
            match command {
                Command::Mute(on) => vec![[0x30, 0x81, on as u8], ask],
                Command::Refresh | Command::Poll => vec![ask],
                _ => vec![],
            }
        }
        _ => vec![],
    };
    raw.into_iter().map(|p| Packet::Output(p.into())).collect()
}

pub fn parse(model: &Model, report: &[u8]) -> Option<Change> {
    let [first, command, value, ..] = *report else {
        return None;
    };
    match model.protocol {
        Protocol::Codec {
            report,
            mute,
            polled,
            monitors,
        } if first == report => match command & !QUERY {
            // Bez pytania przychodzi tu też echo poleceń, a nie tylko stan.
            c if c == mute && value <= 1 && (!polled || command & QUERY != 0) => {
                Some(Change::Muted(value == 1))
            }
            POLAR if !model.polars.is_empty() => model.polar(value).map(Change::Polar),
            HIGH_PASS if model.high_pass && value <= 1 => Some(Change::HighPass(value == 1)),
            MONITOR_OFF if monitors && value <= 1 => Some(Change::Sidetone(value == 0)),
            _ => None,
        },
        Protocol::Conexant if (first, command) == (0x03, 0x00) && value <= 1 => {
            Some(Change::Muted(value == 1))
        }
        Protocol::ReportsOnly { .. } if first == 0x05 => match command {
            // Tu zero oznacza wyciszenie, odwrotnie niż w raporcie stanu.
            0x10 if value <= 1 => Some(Change::Muted(value == 0)),
            0x11 => model.polar(value).map(Change::Polar),
            _ => None,
        },
        _ => None,
    }
}

/// Pytanie o stan początkowy QuadCast S, wysyłane do kontrolera diod.
/// Bajt 0 to numer raportu (0), właściwy pakiet ma 64 bajty.
pub const STATUS_REQUEST: [u8; 65] = {
    let mut report = [0; 65];
    report[1] = 0x04;
    report[2] = 0x58;
    report[9] = 0x01;
    report
};

pub fn status(model: &Model, report: &[u8]) -> Option<[Change; 2]> {
    let Protocol::ReportsOnly {
        mute_at, polar_at, ..
    } = model.protocol
    else {
        return None;
    };
    let muted = match *report.get(mute_at)? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let polar = model.polar(*report.get(polar_at)?)?;
    Some([Change::Muted(muted), Change::Polar(polar)])
}

#[cfg(test)]
mod tests {
    use super::super::{Command, named, packets, parse};
    use super::*;
    use crate::devices::Polar;
    use crate::models::MODELS;

    fn all(name: &str) -> Vec<&'static Model> {
        MODELS.iter().filter(|m| m.name == name).collect()
    }

    fn sent(model: &Model, command: Command) -> Vec<Vec<u8>> {
        let bytes = |packet| match packet {
            Packet::Output(bytes) => bytes,
            other => panic!("{other:?}"),
        };
        packets(model, command).into_iter().map(bytes).collect()
    }

    #[test]
    fn duocast_monitoring_is_inverted_and_belongs_to_that_model_only() {
        let duocast = named("DuoCast");
        assert_eq!(
            sent(duocast, Command::Sidetone(true)),
            [[0x66, 0x09, 0], [0x66, 0x89, 0]]
        );
        assert_eq!(
            parse(duocast, &[0x66, 0x89, 1, 0]),
            [Change::Sidetone(false)]
        );
        for name in ["SoloCast", "QuadCast 2"] {
            assert!(sent(named(name), Command::Sidetone(true)).is_empty());
        }
    }

    #[test]
    fn quadcast_2_reports_replies_and_touches() {
        let model = named("QuadCast 2");
        let parse = |report: &[u8]| parse(model, report);
        assert_eq!(
            parse(&[0x77, 0x85, 3, 0]),
            [Change::Polar(Polar::Bidirectional)]
        );
        assert_eq!(parse(&[0x77, 0x85, 0, 0]), [Change::Polar(Polar::Cardioid)]);
        assert_eq!(parse(&[0x77, 0x06, 1]), [Change::Muted(true)]);
        assert_eq!(parse(&[0x77, 0x87, 0]), [Change::HighPass(false)]);
        for foreign in [
            &[0x05, 0x06, 1][..],
            &[0x77, 0x06],
            &[0x77, 0x06, 0xFF],
            &[0x77, 0x05, 9],
            &[0x77, 0x81, 0xF0],
            &[],
        ] {
            assert_eq!(parse(foreign), [], "{foreign:?}");
        }
    }

    #[test]
    fn quadcast_2_s_numbers_polar_patterns_differently() {
        let model = named("QuadCast 2 S");
        assert_eq!(
            sent(model, Command::Polar(Polar::Cardioid)),
            [[0x77, 0x05, 1], [0x77, 0x85, 0]]
        );
        assert_eq!(
            parse(model, &[0x77, 0x05, 0]),
            [Change::Polar(Polar::Bidirectional)]
        );
    }

    #[test]
    fn every_write_is_followed_by_a_query() {
        let model = named("QuadCast 2");
        assert_eq!(
            sent(model, Command::Mute(true)),
            [[0x77, 0x06, 1], [0x77, 0x86, 0]]
        );
        assert_eq!(
            sent(model, Command::Polar(Polar::Stereo)),
            [[0x77, 0x05, 2], [0x77, 0x85, 0]]
        );
        assert_eq!(sent(model, Command::Refresh).len(), 3);
    }

    #[test]
    fn duocast_trusts_only_answers_about_mute() {
        let model = named("DuoCast");
        assert_eq!(parse(model, &[0x66, 0x06, 1]), []);
        assert_eq!(parse(model, &[0x66, 0x86, 1]), [Change::Muted(true)]);
        assert_eq!(sent(model, Command::Poll), [[0x66, 0x86, 0]]);
        assert_eq!(
            sent(model, Command::Polar(Polar::Omni)),
            [[0x66, 0x05, 2], [0x66, 0x85, 0]]
        );
        assert!(sent(model, Command::Polar(Polar::Stereo)).is_empty());
    }

    #[test]
    fn solocast_only_mutes() {
        let [classic, conexant] = all("SoloCast")[..] else {
            panic!("dwie wersje")
        };
        assert_eq!(
            sent(classic, Command::Mute(true)),
            [[0x66, 0x01, 1], [0x66, 0x81, 0]]
        );
        assert_eq!(sent(classic, Command::Refresh), [[0x66, 0x81, 0]]);
        assert_eq!(parse(classic, &[0x66, 0x81, 1]), [Change::Muted(true)]);
        assert_eq!(
            sent(conexant, Command::Mute(false)),
            [[0x30, 0x81, 0], [0x30, 0x01, 0]]
        );
        assert_eq!(parse(conexant, &[0x03, 0, 1]), [Change::Muted(true)]);
        for model in [classic, conexant] {
            assert!(sent(model, Command::HighPass(true)).is_empty());
            assert!(sent(model, Command::Polar(Polar::Omni)).is_empty());
        }
    }

    #[test]
    fn quadcast_s_only_reports() {
        for model in all("QuadCast S") {
            assert!(sent(model, Command::Mute(true)).is_empty());
            assert_eq!(parse(model, &[0x05, 0x10, 0]), [Change::Muted(true)]);
            assert_eq!(parse(model, &[0x05, 0x10, 1]), [Change::Muted(false)]);
            assert_eq!(
                parse(model, &[0x05, 0x11, 3]),
                [Change::Polar(Polar::Stereo)]
            );
        }
    }

    #[test]
    fn quadcast_s_status_depends_on_the_hardware_version() {
        let [first, second] = all("QuadCast S")[..] else {
            panic!("dwie wersje")
        };
        let mut report = [0u8; 65];
        (report[13], report[17]) = (1, 2);
        assert_eq!(status(first, &report[..17]), None);
        assert_eq!(
            status(first, &report),
            Some([Change::Muted(true), Change::Polar(Polar::Omni)])
        );
        let mut report = [0u8; 65];
        (report[6], report[7]) = (0, 1);
        assert_eq!(
            status(second, &report),
            Some([Change::Muted(false), Change::Polar(Polar::Cardioid)])
        );
        report[6] = 0xFF;
        assert_eq!(status(second, &report), None);
        assert_eq!(status(&MODELS[0], &report), None);
    }
}
