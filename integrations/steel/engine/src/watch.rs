//! Wolne odczyty z Windows: co gra, co jest na wierzchu, jakie są urządzenia.
//! Mają własny wątek, żeby nie wstrzymywały pokrętła i ekranów.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use steelngine_core::Device;
use steelngine_core::oled::{Stats, Track};

use crate::app::Event;
use crate::media::Player;
use crate::system::{self, Monitor};
use crate::wasapi;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
    pub foreground: Option<String>,
    pub gg_running: bool,
    /// Urządzenia SteelSeries, których nie umiemy obsłużyć.
    pub unknown: Vec<(u16, String)>,
    pub track: Option<Track>,
    pub stats: Stats,
    pub stats_at: Option<std::time::Instant>,
    pub music_at: Option<std::time::Instant>,
}

/// Czego teraz potrzebuje reszta programu.
#[derive(Default)]
pub struct Wanted {
    pub music: AtomicBool,
    pub stats: AtomicBool,
    pub gpu: AtomicBool,
    pub stop: AtomicBool,
    pub dial: AtomicBool,
    /// Odczytaj listę urządzeń od razu.
    pub devices: AtomicBool,
}

pub fn spawn(wanted: Arc<Wanted>, events: Sender<Event>) -> JoinHandle<()> {
    thread::spawn(move || {
        wasapi::init_thread();
        let mut now = Snapshot::default();
        let mut dial = Dial::default();
        let (mut player, mut monitor) = (None, None);
        for turn in 0u32.. {
            // Wracające słuchawki mają się pojawić od razu, a nie po chwili.
            let asked = wanted.devices.swap(false, Relaxed);
            if crate::audio() {
                dial.update(wanted.dial.load(Relaxed), &events);
            }
            if crate::audio() && (asked || turn.is_multiple_of(2)) {
                now.outputs = wasapi::outputs().unwrap_or_default();
                now.inputs = wasapi::inputs().unwrap_or_default();
            }
            // Refresh outside the frame loop so language changes reach a running OLED.
            if !crate::audio() {
                ngine_core::i18n::refresh_language();
            }
            if !crate::audio() && (asked || turn.is_multiple_of(5)) {
                now.gg_running = system::gg_running();
                now.unknown = crate::devices::unknown();
            }
            now.foreground = system::foreground();
            now.music_at = None;
            now.stats_at = None;
            now.track = if wanted.music.load(Relaxed) {
                if player.is_none() {
                    player = Player::new().ok();
                }
                let track = player.as_ref().and_then(Player::track);
                now.music_at = Some(std::time::Instant::now());
                track
            } else {
                None
            };
            if wanted.stats.load(Relaxed)
                && let Some((stats, sampled)) = monitor
                    .get_or_insert_with(Monitor::new)
                    .read(wanted.gpu.load(Relaxed))
            {
                now.stats = stats;
                now.stats_at = Some(sampled);
            }
            if events.send(Event::Seen(Box::new(now.clone()))).is_err() {
                return;
            }
            for _ in 0..10 {
                if wanted.stop.load(Relaxed) {
                    return;
                }
                if wanted.devices.load(Relaxed) {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    })
}

/// The optional dial stays with the single HID owner. A pipe disconnect
/// releases the dial even if the AudioNGine process crashes.
#[derive(Default)]
struct Dial {
    connection: Option<(steelngine_core::ipc::Sender, JoinHandle<()>)>,
    tried: bool,
    probe_at: Option<std::time::Instant>,
}

impl Dial {
    fn update(&mut self, wanted: bool, events: &Sender<Event>) {
        use steelngine_core::{Command, Update, ipc};
        if !wanted {
            self.close();
            self.tried = false;
            self.probe_at = None;
            return;
        }
        if let Some((_, reader)) = &self.connection {
            if !reader.is_finished() {
                return;
            }
            self.close();
        }
        let Ok((mut tx, mut rx)) = ipc::connect() else {
            let now = std::time::Instant::now();
            if self.tried || ipc::is_apart() || self.probe_at.is_some_and(|t| t > now) {
                return;
            }
            self.probe_at = Some(now + Duration::from_secs(5));
            if ngine_core::adapters::present_usb_devices()
                .iter()
                .any(|&(vid, pid)| {
                    vid == 0x1038
                        && (steelngine_core::nova::find(pid).is_some()
                            || steelngine_core::headsets::find(pid).is_some())
                })
                && let Ok(exe) = std::env::current_exe()
            {
                self.tried = true;
                let _ =
                    std::process::Command::new(exe.with_file_name("steelngine-engine.exe")).spawn();
            }
            return;
        };
        if tx.send(&Command::MonitorDial).is_err() {
            return;
        }
        let events = events.clone();
        let reader = thread::spawn(move || {
            while let Ok(Some(update)) = rx.recv::<Update>() {
                if let Update::State(state) = update
                    && events
                        .send(Event::DialValue(state.chatmix, state.nova, state.headset))
                        .is_err()
                {
                    return;
                }
            }
            let _ = events.send(Event::DialValue((100, 100), None, None));
        });
        self.connection = Some((tx, reader));
    }
    fn close(&mut self) {
        if let Some((mut tx, _)) = self.connection.take() {
            let _ = tx.finish();
        }
    }
}
impl Drop for Dial {
    fn drop(&mut self) {
        self.close();
    }
}
