//! Tryb --rgb-only korzysta z tego samego potoku co pełny silnik. Przed
//! aktywacją nie uruchamiamy obsługi kierownicy, gier, makr ani zasobnika.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use lifengine_core::{Command, State, Update};
use ngine_core::desk::ProfileCache;

use crate::app::Event;
use crate::gadgets::Gadgets;

type Clients = Vec<(usize, Sender<Update>)>;

/// None zamyka proces. Some przekazuje otwarte połączenia pełnemu silnikowi.
pub fn run(inbox: &Receiver<Event>, events: Sender<Event>) -> Option<Clients> {
    let mut profile = ProfileCache::default();
    if !profile.current().enabled {
        return None;
    }
    let lights = Gadgets::lights(events);
    let clients = wait(inbox, || profile.current().enabled);
    // Drop czeka na zwolnienie urządzeń HID++. Dopiero po nim pełny silnik
    // może otworzyć te same interfejsy.
    drop(lights);
    clients
}

fn wait(inbox: &Receiver<Event>, mut enabled: impl FnMut() -> bool) -> Option<Clients> {
    let mut clients = Vec::new();
    let mut state = State::default();
    loop {
        match inbox.recv_timeout(Duration::from_millis(250)) {
            Ok(Event::Joined(id, tx)) => clients.push((id, tx)),
            Ok(Event::Left(id)) => clients.retain(|(client, _)| *client != id),
            Ok(Event::Command(_, Command::Activate)) => return Some(clients),
            Ok(Event::Gadgets(devices)) => state.gadgets = devices,
            Ok(Event::Command(id, Command::Probe)) => {
                if let Some((_, tx)) = clients.iter().find(|(client, _)| *client == id) {
                    let _ = tx.send(Update::State(Box::new(state.clone())));
                }
            }
            Ok(Event::Quit | Event::Command(_, Command::Quit))
            | Err(RecvTimeoutError::Disconnected) => return None,
            // Polecenia ustawień, przycisków i zapisu pamięci nie są
            // wykonywane w tym trybie.
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
        }
        if !enabled() {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn probes_do_not_start_the_wheel_and_activation_keeps_the_panel_connection() {
        let (tx, rx) = channel();
        let (panel, messages) = channel();
        tx.send(Event::Joined(1, channel().0)).unwrap();
        tx.send(Event::Left(1)).unwrap();
        tx.send(Event::Joined(2, panel)).unwrap();
        tx.send(Event::Command(2, Command::Activate)).unwrap();
        let waiting = wait(&rx, || true).unwrap();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].0, 2);
        waiting[0].1.send(Update::Live(Default::default())).unwrap();
        assert!(messages.try_recv().is_ok());
    }

    #[test]
    fn disabling_sync_and_quitting_never_activate_the_full_engine() {
        let (tx, rx) = channel();
        tx.send(Event::Command(1, Command::TestLeds)).unwrap();
        assert!(wait(&rx, || false).is_none());
        tx.send(Event::Command(1, Command::Quit)).unwrap();
        assert!(wait(&rx, || true).is_none());
    }

    #[test]
    fn probe_reads_the_cached_devices_without_activating_the_engine() {
        let (tx, rx) = channel();
        let (probe, messages) = channel();
        tx.send(Event::Gadgets(vec![Default::default()])).unwrap();
        tx.send(Event::Joined(1, probe)).unwrap();
        tx.send(Event::Command(1, Command::Probe)).unwrap();
        tx.send(Event::Quit).unwrap();
        assert!(wait(&rx, || true).is_none());
        assert!(
            matches!(messages.try_recv(), Ok(Update::State(state)) if state.gadgets.len() == 1)
        );
    }
}
