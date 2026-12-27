//! Tempo świateł w raporcie: czy urządzenie nadąża i gdzie giną klatki.

use ngine_core::pacing::Stats;

use super::Facts;
use super::devices::is_usb_key;
use super::text::Block;

/// Bez klucza egzemplarza, bo zawiera numer urządzenia albo adres MAC lampy.
fn name(facts: &Facts, key: &str) -> String {
    let (kind, instance) = key.split_once('/').unwrap_or((key, ""));
    let port = instance.split(':').next().unwrap_or_default();
    let unit = facts
        .units
        .iter()
        .find(|unit| is_usb_key(port) && unit.key.eq_ignore_ascii_case(port));
    match unit {
        Some(unit) => format!("{} {kind}", unit.mark()),
        None => kind.to_owned(),
    }
}

fn line(name: &str, stats: &Stats) -> String {
    let ms = |micros: u32| f64::from(micros) / 1000.;
    let mut line = format!(
        "{name}: every {:.1}, shortest {:.1}, frames {}, rate {:.1}, skipped {}, replaced {}, \
         late {:.1}, latest {:.1}, average {:.1}, slowest {:.1}",
        ms(stats.interval),
        ms(stats.shortest),
        stats.frames,
        stats.rate.unwrap_or_default(),
        stats.skipped,
        stats.dropped,
        ms(stats.late_p99),
        ms(stats.late_max),
        ms(stats.took),
        ms(stats.slowest),
    );
    if stats.posted > 0 || stats.repeated > 0 {
        line.push_str(&format!(
            ", queued {}, repeats {}",
            stats.posted, stats.repeated
        ));
    }
    if stats.inactive {
        line.push_str(", inactive");
    }
    line
}

pub(super) fn section(facts: &Facts) -> Block {
    let mut block = Block::new("[pace]");
    for journal in &facts.journals {
        for stats in journal
            .pace
            .iter()
            .filter(|stats| stats.frames > 0 || stats.posted > 0)
        {
            let name = name(facts, &stats.device);
            block.push(line(&format!("{} {name}", journal.program), stats));
        }
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Unit;

    #[test]
    fn a_device_is_named_by_its_number_and_a_lamp_only_by_its_kind() {
        let key = "0123456789abcdef0123456789ABCDEF";
        let facts = Facts {
            units: vec![Unit {
                usb: Some((0x046d, 0xc08b, 1)),
                key: key.into(),
                ..Unit::default()
            }],
            ..Facts::default()
        };
        let of = |instance: &str| name(&facts, &format!("mouse/{instance}").to_lowercase());
        assert_eq!(of(key), "046D:C08B#1 mouse");
        assert_eq!(of(&format!("{key}:left")), "046D:C08B#1 mouse");
        for secret in ["wled:a4cf12fe0001", "", &"f".repeat(32)] {
            assert_eq!(of(secret), "mouse");
        }
    }

    #[test]
    fn times_are_in_milliseconds() {
        let stats = Stats {
            interval: 40_000,
            shortest: 8_000,
            frames: 1234,
            rate: Some(24.93),
            skipped: 2,
            late_p99: 1_240,
            late_max: 5_000,
            took: 900,
            slowest: 4_100,
            ..Stats::default()
        };
        assert_eq!(
            line("mouse", &stats),
            "mouse: every 40.0, shortest 8.0, frames 1234, rate 24.9, skipped 2, replaced 0, \
             late 1.2, latest 5.0, average 0.9, slowest 4.1"
        );
    }
}
