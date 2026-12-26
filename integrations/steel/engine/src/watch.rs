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
}

/// Czego teraz potrzebuje reszta programu.
#[derive(Default)]
pub struct Wanted {
    pub music: AtomicBool,
    pub stats: AtomicBool,
    pub stop: AtomicBool,
    /// Odczytaj listę urządzeń od razu.
    pub devices: AtomicBool,
}

pub fn spawn(wanted: Arc<Wanted>, events: Sender<Event>) -> JoinHandle<()> {
    thread::spawn(move || {
        wasapi::init_thread();
        let mut now = Snapshot::default();
        let (mut player, mut monitor) = (None, None);
        for turn in 0u32.. {
            // Wracające słuchawki mają się pojawić od razu, a nie po chwili.
            let asked = wanted.devices.swap(false, Relaxed);
            if asked || turn.is_multiple_of(2) {
                now.outputs = wasapi::outputs().unwrap_or_default();
                now.inputs = wasapi::inputs().unwrap_or_default();
            }
            if asked || turn.is_multiple_of(5) {
                now.gg_running = system::gg_running();
                now.unknown = crate::devices::unknown();
            }
            now.foreground = system::foreground();
            now.track = if wanted.music.load(Relaxed) {
                if player.is_none() {
                    player = Player::new().ok();
                }
                player.as_ref().and_then(Player::track)
            } else {
                None
            };
            if wanted.stats.load(Relaxed) {
                now.stats = monitor.get_or_insert_with(Monitor::new).read();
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
