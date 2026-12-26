//! Baterie prosto od silnika, który i tak je zna. Pytanie nie uruchamia
//! silnika, więc zatrzymany przez użytkownika zostaje zatrzymany.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use ngine_core::adapters::HardwareSnapshot;
use ngine_core::device::Battery;
use ngine_ui::{DeviceKind, Reading};
use steelngine_core::{State, Update, ipc, nova};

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
                let _ = done.send(state);
                break;
            }
        }
    });
    let state = answer.recv_timeout(PATIENCE);
    let _ = tx.finish();
    let Ok(state) = state else {
        return Vec::new();
    };
    let scan = HardwareSnapshot::default();
    let usb: Vec<(u16, String)> = scan
        .usb()
        .iter()
        .filter(|usb| usb.vid == 0x1038)
        .map(|usb| (usb.pid, usb.id.clone()))
        .collect();
    batteries(&state, &usb)
}

fn batteries(state: &State, usb: &[(u16, String)]) -> Vec<Reading> {
    let mut readings = Vec::new();
    let mut add = |kind, pid, instance: String, percent, charging| {
        let device = crate::identify(0x1038, pid, instance.clone());
        readings.extend(device.map(|device| Reading {
            kind,
            name: device.name,
            instance,
            battery: Battery {
                percent,
                charging: Some(charging),
            },
        }));
    };
    let plugged = |pid| usb.iter().find(|usb| usb.0 == pid).map(|usb| usb.1.clone());
    if let Some(nova) = &state.nova
        && nova.connected
        && !nova::is_wired(nova.model)
        && let Some(instance) = plugged(nova.model)
    {
        let percent = nova.battery_percent();
        add(
            DeviceKind::Headset,
            nova.model,
            instance,
            percent,
            nova.charging,
        );
    }
    if let Some(headset) = &state.headset
        && headset.connected
        && let Some(percent) = headset.battery
        && let Some(instance) = plugged(headset.model)
    {
        let kind = DeviceKind::Headset;
        add(kind, headset.model, instance, percent, headset.charging);
    }
    for mouse in &state.mice {
        if let Some((percent, charging)) = mouse.battery {
            let instance = mouse.instance.clone();
            add(DeviceKind::Mouse, mouse.pid, instance, percent, charging);
        }
    }
    readings
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::{ConnectedMouse, mice::RIVAL_5, nova::NovaState};

    #[test]
    fn a_headset_that_is_off_and_a_wired_mouse_have_no_battery() {
        let mut state = State {
            nova: Some(NovaState {
                model: nova::WIRELESS,
                connected: true,
                battery: 6,
                ..Default::default()
            }),
            mice: vec![ConnectedMouse {
                pid: RIVAL_5,
                instance: "mouse".into(),
                session: 1,
                battery: None,
            }],
            ..Default::default()
        };
        let usb = [(nova::WIRELESS, "station".to_owned())];
        let found = batteries(&state, &usb);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].instance.as_str(), found[0].battery.percent),
            ("station", 75)
        );
        state.nova.as_mut().unwrap().connected = false;
        assert!(batteries(&state, &usb).is_empty());
    }
}
