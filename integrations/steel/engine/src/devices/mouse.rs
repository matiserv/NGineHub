//! Myszy: czułość, odświeżanie, przyciski, światła i bateria.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use hidapi::{HidDevice, HidResult};
use steelngine_core::config::{Mouse, Rgb};
use steelngine_core::mice::{self, Profile};

use super::{GAP, Line, RETRY, open, plugged};

const IDLE: Duration = Duration::from_secs(2);
const BATTERY: Duration = Duration::from_secs(60);

pub enum Command {
    /// Ustawienia myszy. `true` zapisuje je też w jej pamięci.
    Apply(Box<Mouse>, bool),
    /// Kolory stref w kolejności, w jakiej zna je mysz.
    Colors(Vec<Rgb>),
    Quit,
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// Podłączony model. Przychodzi też, gdy mysz się obudzi.
    Present(Option<u16>),
    Battery(Option<(u8, bool)>),
}

/// Mysz na kablu ma pierwszeństwo przed odbiornikiem radiowym.
fn choose() -> Option<u16> {
    let models = || mice::profiles().iter().flat_map(|p| &p.models);
    let radio = |name: &str| name.contains("(bezprzewodowo)");
    let cable = models().filter(|(_, name)| !radio(name));
    plugged(
        cable
            .chain(models().filter(|(_, name)| radio(name)))
            .map(|(pid, _)| *pid),
    )
}

pub fn spawn(emit: impl Fn(Event) + Send + 'static) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || {
        let mut settings: Option<(Box<Mouse>, bool)> = None;
        loop {
            let chosen = choose().and_then(|pid| Some((pid, mice::find(pid)?)));
            let device = chosen.and_then(|(pid, profile)| open(pid, profile.interface, 0xffc0));
            if let (Some((pid, profile)), Some(device)) = (chosen, device) {
                // Czekające ustawienia mogą należeć do innego modelu.
                if settings
                    .as_ref()
                    .is_some_and(|(m, _)| m.model != mice::family(pid))
                {
                    settings = None;
                }
                emit(Event::Present(Some(pid)));
                if serve(&device, pid, profile, &rx, &mut settings, &emit).is_ok() {
                    return;
                }
                emit(Event::Battery(None));
                emit(Event::Present(None));
            }
            match rx.recv_timeout(RETRY) {
                Ok(Command::Quit) => return,
                Ok(Command::Apply(mouse, save)) => settings = Some((mouse, save)),
                _ => {}
            }
        }
    });
    (tx, thread)
}

/// `Ok`: koniec pracy. `Err`: mysz odłączona albo podłączono lepszą.
fn serve(
    device: &HidDevice,
    pid: u16,
    profile: &Profile,
    commands: &Receiver<Command>,
    settings: &mut Option<(Box<Mouse>, bool)>,
    emit: &impl Fn(Event),
) -> HidResult<()> {
    // Rival 5 sprawdziliśmy na sprzęcie i nadąża bez odstępów.
    let gap = if pid == mice::RIVAL_5 {
        Duration::ZERO
    } else {
        GAP
    };
    let mut line = Line::new(device, gap);
    let mut shown: Option<Vec<Rgb>> = None;
    let mut battery: Option<(u8, bool)> = None;
    let mut battery_at = profile.battery_query().map(|_| Instant::now());
    loop {
        // Zmiana, która przyszła przy odłączonej myszy, czeka na nią tutaj.
        if let Some((mouse, save)) = settings.take()
            && mouse.model == mice::family(pid)
        {
            let mut packets = profile.setup(&mouse);
            if save {
                packets.push(profile.save());
            }
            if let Err(error) = line.send_all(&packets) {
                *settings = Some((mouse, save));
                return Err(error);
            }
        }
        if battery_at.is_some_and(|at| Instant::now() >= at) {
            let now = read_battery(&mut line, profile)?;
            if now != battery {
                emit(Event::Battery(now));
                if battery.is_none() && shown.is_some() {
                    // Obudzona mysz nie pamięta naszych kolorów.
                    shown = None;
                    emit(Event::Present(Some(pid)));
                }
                battery = now;
            }
            let wait = if battery.is_some() {
                BATTERY
            } else {
                BATTERY / 6
            };
            battery_at = Some(Instant::now() + wait);
        }
        let first = match commands.recv_timeout(IDLE) {
            Ok(command) => command,
            Err(RecvTimeoutError::Timeout) => {
                device.get_product_string()?;
                if choose() != Some(pid) {
                    return Err(hidapi::HidError::HidApiErrorEmpty);
                }
                continue;
            }
            Err(_) => return Ok(()),
        };
        let mut colors = None;
        for command in std::iter::once(first).chain(commands.try_iter()) {
            match command {
                Command::Apply(mouse, save) => *settings = Some((mouse, save)),
                Command::Colors(c) => colors = Some(c),
                Command::Quit => return Ok(()),
            }
        }
        if let Some(colors) = colors {
            if shown.is_none() {
                line.send_all(&profile.steady())?;
            }
            line.send_all(&profile.colors(&colors, shown.as_deref()))?;
            shown = Some(colors);
        }
    }
}

fn read_battery(line: &mut Line, profile: &Profile) -> HidResult<Option<(u8, bool)>> {
    let Some(query) = profile.battery_query() else {
        return Ok(None);
    };
    let mut reply = [0; 64];
    for _ in 0..super::MAX_DRAIN {
        if line.device.read_timeout(&mut reply, 0)? == 0 {
            break;
        }
    }
    // Odpowiedź odczytujemy sami.
    line.send(&steelngine_core::packet::Packet {
        reply: false,
        ..query
    })?;
    let read = line.device.read_timeout(&mut reply, 200)?;
    Ok(profile.battery(&reply[..read]))
}
