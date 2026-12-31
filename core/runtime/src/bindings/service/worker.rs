//! Wysyłka działa poza procedurą Windows. Stan odtwarzacza opisuje kroki
//! zaplanowane, a Delivered tylko faktycznie przyjęte przez SendInput.
use super::{Action, Event, Focus, PAUSE_KEY, Player, Receiver, Router, play, windows};
use crate::bindings::WHEEL_UP;
use crate::osd_sources::{Engine, Publisher};
use ::windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Interrupted {
    Stale,
    Failed,
}

#[derive(Default)]
pub(super) struct Delivered {
    held: Vec<u16>,
}

impl Delivered {
    pub(super) fn flush(
        &mut self,
        events: impl Iterator<Item = (u16, bool)>,
        mut current: impl FnMut() -> bool,
        mut send: impl FnMut(u16, bool) -> bool,
    ) -> Result<(), Interrupted> {
        for (vk, down) in events {
            // Także poprzedni krok tego samego makra mógł zmienić aktywne okno.
            if !current() {
                return Err(Interrupted::Stale);
            }
            if !send(vk, down) {
                return Err(Interrupted::Failed);
            }
            if vk < WHEEL_UP {
                if down {
                    self.held.push(vk);
                } else {
                    self.held.retain(|&key| key != vk);
                }
            }
        }
        Ok(())
    }

    pub(super) fn release(&mut self, mut send: impl FnMut(u16, bool) -> bool) -> bool {
        let mut ok = true;
        for key in self.held.drain(..).rev() {
            ok &= send(key, false);
        }
        ok
    }
}

fn current(router: &Router, focus: Focus) -> bool {
    focus.is_some()
        && !router.stopped.load(Ordering::Acquire)
        && !router.stale.load(Ordering::Acquire)
        && windows::foreground() == focus
}

// Keep allocations, string handling and shared-memory writes entirely off
// the hook thread. Selection includes a profile changed by a device button.
pub(super) fn profiles(router: &Router) -> Vec<(String, String)> {
    let mut selected = Vec::with_capacity(router.targets.len());
    {
        let state = router.state.lock().unwrap();
        selected.extend(state.slots.iter().map(|slot| slot.selected));
    }
    router
        .targets
        .iter()
        .zip(selected)
        .enumerate()
        .map(|(i, ((device, deck), index))| {
            let module = if router.targets.len() > 1 {
                format!("{} #{}", device.provider, i + 1)
            } else {
                device.provider.clone()
            };
            (module, deck.profiles[index].name.clone())
        })
        .collect()
}

pub(super) fn run(router: &Router, inbox: Receiver<Event>, keyboard_hook: bool) {
    let start = Instant::now();
    let mut player = Player::default();
    let mut sent = Delivered::default();
    let linked = router
        .targets
        .iter()
        .any(|(_, deck)| deck.profiles.iter().any(|p| !p.app.is_empty()));
    let mut previous = None;
    let mut pending = None;
    let mut next_pause_check = 0;
    let mut osd = Publisher::new(Engine::Assignments);
    let mut executable = String::new();
    while !router.stopped.load(Ordering::Acquire) {
        // A standalone integration can be running in another process.
        // Leave the recorder alone and cancel pending playback on entry.
        if windows::recording() {
            pending = None;
            if previous.take().is_some() || router.stale.load(Ordering::Acquire) {
                player = Player::default();
                if !sent.release(windows::send) {
                    router.fail();
                    break;
                }
                router.focus(None, "", &inbox);
                osd.profile(None);
            }
            let _ = inbox.recv_timeout(Duration::from_millis(25));
            continue;
        }
        let focus = windows::foreground();
        if previous != focus || router.stale.load(Ordering::Acquire) {
            pending = None;
            player = Player::default();
            if !sent.release(windows::send) {
                router.fail();
                break;
            }
            let exe = if linked && focus.is_some() && !windows::app_focused() {
                windows::foreground_exe().unwrap_or_default()
            } else {
                String::new()
            };
            // Proces mógł się zmienić w trakcie odczytu jego nazwy.
            if windows::foreground() != focus {
                router.stale.store(true, Ordering::Release);
                continue;
            }
            router.focus(focus, &exe, &inbox);
            executable = exe;
            if focus.is_none() || (linked && executable.is_empty()) {
                osd.profile(None);
            } else {
                osd.profiles(&executable, profiles(router));
            }
            previous = focus;
        }

        let now = start.elapsed().as_millis() as u64;
        let starting = matches!(pending, Some(Event::Input(_, _, Action::Macro(_), true)));
        // Hook klawiatury dostarcza F12 zdarzeniowo. Dla samej myszy
        // sprawdzamy tylko F12 i wyłącznie w trakcie odtwarzania lub trzymania.
        if !keyboard_hook
            && (starting || !sent.held.is_empty() || player.deadline().is_some())
            && now >= next_pause_check
        {
            next_pause_check = now + 50;
            if unsafe { GetAsyncKeyState(i32::from(PAUSE_KEY)) } < 0 {
                router.pause();
                break;
            }
        }
        if let Some(event) = pending.take() {
            if matches!(event, Event::Reset(_)) && (!linked || !executable.is_empty()) {
                osd.profiles(&executable, profiles(router));
            }
            play(event, &router.targets, &mut player, now);
        }
        osd.refresh();
        player.advance(now);
        match sent.flush(player.events(), || current(router, focus), windows::send) {
            Ok(()) => {}
            Err(Interrupted::Stale) => {
                router.stale.store(true, Ordering::Release);
                continue;
            }
            Err(Interrupted::Failed) => {
                router.fail();
                break;
            }
        }
        let wait = player
            .deadline()
            .map_or(50, |due| due.saturating_sub(now).min(50));
        pending = inbox.recv_timeout(Duration::from_millis(wait)).ok();
    }
    // Zakończenie nie może wysłać oczekującego Down, nawet gdy odtwarzacz
    // zaplanował już całe naciśnięcie przed otrzymaniem F12.
    if !sent.release(windows::send) {
        router.fail();
    }
}
