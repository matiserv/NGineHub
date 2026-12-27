//! Baterie prosto od silnika, który i tak je zna. Pytanie nie uruchamia
//! silnika, więc zatrzymany przez użytkownika zostaje zatrzymany.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use ngine_core::adapters::HardwareSnapshot;
use ngine_core::device::Battery;
use ngine_ui::{DeviceKind, Reading};
use steelngine_core::{State, Update, ipc};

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
    let plugged = |pid, id: Option<&str>| {
        let mut matches = usb.iter().filter(|(candidate, instance)| {
            *candidate == pid && id.is_none_or(|selected| selected.eq_ignore_ascii_case(instance))
        });
        let (_, instance) = matches.next()?;
        (matches.next().is_none() && !instance.is_empty()).then(|| instance.clone())
    };
    if let Some(nova) = &state.nova
        && let Some(percent) = nova.battery_level()
        && let Some(instance) = plugged(nova.model, nova.instance.as_deref())
    {
        add(
            DeviceKind::Headset,
            nova.model,
            instance,
            percent,
            nova.charging,
        );
    }
    if let Some(headset) = &state.headset
        && let Some(percent) = headset.battery_level()
        && let Some(instance) = plugged(headset.model, headset.instance.as_deref())
    {
        let kind = DeviceKind::Headset;
        add(kind, headset.model, instance, percent, headset.charging);
    }
    for mouse in &state.mice {
        if let Some((percent, charging)) = mouse.battery
            && percent <= 100
            && steelngine_core::battery_fresh(state.mouse_samples.get(&mouse.session).copied())
            && let Some(instance) = plugged(mouse.pid, Some(&mouse.instance))
        {
            add(DeviceKind::Mouse, mouse.pid, instance, percent, charging);
        }
    }
    readings
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::{
        ConnectedMouse,
        mice::RIVAL_5,
        nova::{self, NovaState},
    };

    #[test]
    fn a_headset_that_is_off_and_a_wired_mouse_have_no_battery() {
        let mut state = State {
            nova: Some(NovaState {
                model: nova::WIRELESS,
                connected: true,
                battery: 6,
                battery_at: Some(std::time::SystemTime::now()),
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

    #[test]
    fn a_reading_requires_a_recent_response_and_the_correct_receiver() {
        let now = std::time::SystemTime::now();
        let usb = [
            (nova::WIRELESS, "first".into()),
            (nova::WIRELESS, "second".into()),
        ];
        let mut s = State {
            nova: Some(NovaState {
                model: nova::WIRELESS,
                connected: true,
                battery: 0,
                battery_at: Some(now),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(batteries(&s, &usb).is_empty());
        s.nova.as_mut().unwrap().instance = Some("second".into());
        let current = batteries(&s, &usb);
        assert_eq!(current.len(), 1);
        assert_eq!(current[0].instance, "second");
        assert_eq!(current[0].battery.percent, 0);
        assert!(batteries(&s, &usb[..1]).is_empty());
        s.nova.as_mut().unwrap().battery_at = Some(now - Duration::from_secs(76));
        assert!(batteries(&s, &usb).is_empty());
        s.nova.as_mut().unwrap().battery_at = Some(now);
        s.nova.as_mut().unwrap().battery = 255;
        assert!(batteries(&s, &usb).is_empty());
    }

    #[test]
    fn unplugged_or_stale_mouse_is_not_republished() {
        let mouse = ConnectedMouse {
            pid: RIVAL_5,
            instance: "mouse".into(),
            session: 3,
            battery: Some((25, false)),
        };
        let mut s = State {
            mice: vec![mouse],
            ..Default::default()
        };
        let usb = [(RIVAL_5, "mouse".into())];
        assert!(batteries(&s, &usb).is_empty());
        s.mouse_samples.insert(3, std::time::SystemTime::now());
        assert_eq!(batteries(&s, &usb).len(), 1);
        assert!(batteries(&s, &[]).is_empty());
        s.mouse_samples
            .insert(3, std::time::SystemTime::now() - Duration::from_secs(76));
        assert!(batteries(&s, &usb).is_empty());
    }
}
