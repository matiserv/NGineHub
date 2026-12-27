//! Baterie prosto od silnika, który i tak je zna. Pytanie nie uruchamia
//! silnika ani nie przełącza go z obsługi samych świateł.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use lifengine_core::{Update, gadget::Gadget, ipc};
use ngine_core::device::Battery;
use ngine_ui::Reading;

const PATIENCE: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Backoff(std::collections::BTreeMap<(u16, String), (u8, u8)>);
impl Backoff {
    fn probe<T>(&mut self, pid: u16, id: &str, ask: impl FnOnce() -> Option<T>) -> Option<T> {
        let key = (pid, id.to_owned());
        let (misses, wait) = self.0.entry(key.clone()).or_default();
        if *wait > 0 {
            *wait -= 1;
            return None;
        }
        if let Some(value) = ask() {
            self.0.remove(&key);
            return Some(value);
        }
        *misses = (*misses + 1).min(3);
        *wait = (1 << *misses) - 1;
        None
    }
}

#[test]
fn a_silent_receiver_is_left_alone_after_misses() {
    let mut backoff = Backoff::default();
    let mut asks = Vec::new();
    for round in 1..=10 {
        backoff.probe(1, "silent", || {
            asks.push(round);
            None::<u8>
        });
        assert_eq!(backoff.probe(1, "other", || Some(0)), Some(0));
    }
    assert_eq!(asks, [1, 3, 7]);
    for _ in 11..15 {
        assert_eq!(backoff.probe(1, "silent", || Some(1)), None);
    }
    assert_eq!(backoff.probe(1, "silent", || Some(0)), Some(0));
    assert_eq!(backoff.probe(1, "silent", || Some(1)), Some(1));
}

pub fn read(snapshot: &[ngine_core::adapters::UsbInstance]) -> Vec<Reading> {
    let mut list = engine();
    use lifengine_core::{
        VENDOR,
        catalog::{Product, Protocol},
    };
    use lifengine_device::{audio, centurion};
    if lifengine_device::system::hub_running() {
        return list;
    }
    static BACKOFF: std::sync::Mutex<Backoff> =
        std::sync::Mutex::new(Backoff(std::collections::BTreeMap::new()));
    let mut backoff = BACKOFF.lock().unwrap_or_else(|e| e.into_inner());
    backoff.0.retain(|(pid, id), _| {
        snapshot
            .iter()
            .any(|d| d.vid == VENDOR && d.pid == *pid && d.id == *id)
            && !list.iter().any(|r| r.instance == *id)
    });
    for usb in snapshot
        .iter()
        .filter(|usb| usb.vid == VENDOR && !usb.id.is_empty())
    {
        if list.iter().any(|r| r.instance == usb.id) {
            continue;
        }
        let Some(product) = Product::find(usb.pid) else {
            continue;
        };
        if !matches!(
            product.protocol,
            Protocol::AstroA50 | Protocol::G930 | Protocol::Centurion
        ) {
            continue;
        }
        let state = backoff.probe(usb.pid, &usb.id, || {
            match product.protocol {
                Protocol::AstroA50 | Protocol::G930 => {
                    audio::Headset::new(usb.pid, usb.id.clone()).and_then(|h| h.battery().ok())
                }
                Protocol::Centurion => centurion::Model::find(usb.pid)
                    .and_then(|m| centurion::Headset::new(m, usb.id.clone()).battery().ok()),
                _ => None,
            }
            .filter(|s| s.battery_percent.is_some_and(|n| n <= 100))
        });
        if let Some(state) = state
            && let Some(percent) = state.battery_percent
        {
            list.push(Reading {
                kind: ngine_ui::DeviceKind::Headset,
                instance: usb.id.clone(),
                name: product.name.into(),
                battery: Battery {
                    percent,
                    charging: state.charging,
                },
            });
        }
    }
    list
}

fn engine() -> Vec<Reading> {
    let Ok((mut tx, mut rx)) = ipc::connect() else {
        return Vec::new();
    };
    let (done, answer) = mpsc::channel();
    // Odczyt z potoku nie ma limitu czasu, więc czeka na niego osobny wątek.
    thread::spawn(move || {
        while let Ok(Some(update)) = rx.recv::<Update>() {
            if let Update::State(state) = update {
                let _ = done.send(state.gadgets);
                break;
            }
        }
    });
    let gadgets = answer.recv_timeout(PATIENCE).unwrap_or_default();
    let _ = tx.finish();
    gadgets.iter().filter_map(battery).collect()
}

/// Sam przedział, np. „niska”, nie jest pomiarem, więc go nie zgłaszamy.
fn battery(gadget: &Gadget) -> Option<Reading> {
    let battery = gadget.battery?;
    Some(Reading {
        kind: crate::detect::device_kind(gadget.kind)?,
        name: gadget.name.trim().to_owned(),
        instance: gadget.instance.clone(),
        battery: Battery {
            percent: battery.percent?,
            charging: Some(battery.charging),
        },
    })
}

#[cfg(test)]
mod labels {
    use lifengine_core::gadget::Battery;
    #[test]
    fn battery_reads_naturally() {
        let text = |percent, millivolts, charging| {
            Battery {
                percent,
                millivolts,
                charging,
                ..Battery::default()
            }
            .label()
        };
        let (percent, volts, charging, low) = [
            (
                "Bateria 64%",
                "Ładowanie, 3,95 V",
                "Ładowanie",
                "Niski poziom baterii",
            ),
            ("Battery 64%", "Charging, 3.95 V", "Charging", "Low battery"),
            (
                "Akku 64%",
                "Wird geladen, 3,95 V",
                "Wird geladen",
                "Akku schwach",
            ),
            (
                "Batterie 64%",
                "En charge, 3,95 V",
                "En charge",
                "Batterie faible",
            ),
        ][ngine_core::i18n::language() as usize];
        assert_eq!(text(Some(64), None, false), percent);
        assert_eq!(text(None, Some(3950), true), volts);
        assert_eq!(text(None, None, true), charging);
        let level = Some(lifengine_core::gadget::BatteryLevel::Low);
        assert_eq!(
            Battery {
                level,
                ..Battery::default()
            }
            .label(),
            low
        );
    }
}
