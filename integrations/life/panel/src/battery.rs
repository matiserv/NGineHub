//! Baterie prosto od silnika, który i tak je zna. Pytanie nie uruchamia
//! silnika ani nie przełącza go z obsługi samych świateł.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use lifengine_core::{Update, gadget::Gadget, ipc};
use ngine_core::device::Battery;
use ngine_ui::Reading;

const PATIENCE: Duration = Duration::from_secs(3);

pub fn read() -> Vec<Reading> {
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
