//! Efekty świetlne rysowane na żywo na klawiaturze, myszy i podkładce.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::layout::{Element, LayoutCache};
use steelngine_core::config::{Effect, Lighting, Rgb};
use steelngine_core::effects::{self, animated, nearest_zone};
use steelngine_core::keys::{KEYS, Key};
use steelngine_core::moment::{Input, Moment};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

use crate::devices::{keyboard, lamp, mouse};
use crate::gamesense::GameSense;
use crate::{spectrum, system};

const FRAME: Duration = Duration::from_millis(33);
/// Tak często sprawdzamy, czy pora zgasić światła, gdy nic się nie rusza.
const CHECK: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub keyboard: Lighting,
    pub keys: BTreeMap<u8, Rgb>,
    /// Klawiatura ma blok numeryczny.
    pub full: bool,
    pub mouse: Lighting,
    /// Miejsca stref podłączonej myszy.
    pub spots: Vec<f32>,
    pub lamp: Lighting,
    pub lamps: usize,
    /// Światła, które wolno przejąć mimo wybranego efektu fabrycznego:
    /// tylko w modelach sprawdzonych na sprzęcie.
    pub keyboard_known: bool,
    pub mouse_known: bool,
    /// Kolor trafia do pamięci urządzenia, więc nie gasimy go na chwilę.
    pub lamp_still: bool,
    /// Po ilu minutach bez ruchu światła gasną. 0: nigdy.
    pub sleep: u16,
    /// Ekran pokazuje tempo pisania, więc trzeba je liczyć.
    pub count_keys: bool,
}

/// Same liczby, bez wiedzy o tym, które klawisze to były.
#[derive(Default)]
pub struct Typing {
    pub keys: AtomicU32,
    pub pace: AtomicU32,
}

pub enum Command {
    Scene(Box<Scene>),
    /// Urządzenie właśnie wróciło i nie zna naszych kolorów.
    Resend,
    /// Gra przysłała zdarzenie.
    Wake,
    Quit,
}

type KeyColors = Vec<(u8, Rgb)>;

/// Co ostatnio pokazaliśmy. Bez zmian nic nie wysyłamy.
#[derive(Default)]
struct Shown {
    keys: Option<KeyColors>,
    zones: Option<Vec<Rgb>>,
    lamps: Option<Vec<Rgb>>,
}

pub fn spawn(
    keyboard: Sender<keyboard::Command>,
    mouse: Sender<mouse::Command>,
    lamp: Sender<lamp::Command>,
    games: Arc<Mutex<GameSense>>,
    sound: Arc<spectrum::Shared>,
    typing: Arc<Typing>,
    scene: Scene,
) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || run(rx, keyboard, mouse, lamp, games, sound, typing, scene));
    (tx, thread)
}

#[allow(clippy::too_many_arguments)]
fn run(
    commands: Receiver<Command>,
    keyboard: Sender<keyboard::Command>,
    mouse: Sender<mouse::Command>,
    lamp: Sender<lamp::Command>,
    games: Arc<Mutex<GameSense>>,
    sound: Arc<spectrum::Shared>,
    typing: Arc<Typing>,
    mut scene: Scene,
) {
    let mut moment = Moment::default();
    let mut layout = LayoutCache::default();
    let mut shown = Shown::default();
    let mut last = Instant::now();
    loop {
        let now = Instant::now();
        let passed = (now - last).as_secs_f32();
        last = now;
        let lights = [&scene.keyboard, &scene.mouse, &scene.lamp];
        let desk = lights.iter().any(|light| light.effect == Effect::Desk);
        if desk {
            moment.refresh_layout(&mut layout);
        }
        // Stan odczytujemy z Windows, bez podsłuchiwania klawiatury, i tylko
        // wtedy, gdy ktoś go potrzebuje.
        let watched = scene.count_keys || lights.iter().any(|l| l.effect.needs_keys());
        let down = |vk: u16| watched && unsafe { GetAsyncKeyState(vk as i32) } < 0;
        moment.step(
            if desk { passed } else { passed.min(0.2) },
            Input {
                down: |key: &Key| key.vk != 0 && down(key.vk),
                // Lewy, prawy i środkowy przycisk myszy.
                click: [1, 2, 4].into_iter().any(down),
                spectrum: sound.bands(),
                cooling: scene.keyboard.speed,
            },
        );
        typing.keys.store(moment.count, Relaxed);
        typing.pace.store(moment.pace() as u32, Relaxed);

        let game = games.lock().unwrap().lights(now);
        let all_keys = || {
            let own = KEYS.iter().filter(|k| scene.full || !k.is_numpad());
            own.map(|k| (k.hid, Rgb::default())).collect::<KeyColors>()
        };
        let black = |count: usize| vec![Rgb::default(); count];
        let sides: Vec<f32> = (0..scene.lamps)
            .map(|n| (n as f32 + 0.5) / scene.lamps as f32)
            .collect();
        let mut keys = effects::keys(&scene.keyboard, &scene.keys, &moment, scene.full);
        let mut zones = effects::zones(&scene.mouse, &moment, &scene.spots);
        // Ruchomy efekt zużywałby pamięć takiego urządzenia.
        let mut lamps = (!scene.lamp_still || !animated(&scene.lamp))
            .then(|| effects::zones_for(Element::Mousepad, &scene.lamp, &moment, &sides))
            .flatten();
        let limit = Duration::from_secs(scene.sleep as u64 * 60);
        let asleep = scene.sleep > 0 && game.is_none() && system::idle() >= limit;
        if asleep {
            // Fabryczny efekt klawiatury też trzeba zakryć czernią. Potem wraca
            // sam, a w myszy i podkładce nie, więc tam go nie ruszamy.
            if keys.is_some() || scene.keyboard_known {
                keys = Some(all_keys());
            }
            zones = zones.map(|_| black(scene.spots.len()));
            if !scene.lamp_still {
                lamps = lamps.map(|_| black(scene.lamps));
            }
        }
        if let Some(game) = &game {
            if !game.keys.is_empty() && (keys.is_some() || scene.keyboard_known) {
                let base = keys.get_or_insert_with(all_keys);
                for (hid, color) in base {
                    if let Some(new) = game.keys.get(hid) {
                        *color = *new;
                    }
                }
            }
            let zoned = game.zones.iter().any(Option::is_some);
            if zoned && (zones.is_some() || scene.mouse_known) {
                let base = zones.get_or_insert_with(|| black(scene.spots.len()));
                for (slot, spot) in base.iter_mut().zip(&scene.spots) {
                    *slot = game.zones[nearest_zone(*spot)].unwrap_or(*slot);
                }
            }
        }

        if keys != shown.keys {
            let command = match &keys {
                Some(keys) => keyboard::Command::Colors(keys.clone()),
                None => keyboard::Command::Release,
            };
            let _ = keyboard.send(command);
            shown.keys = keys;
        }
        if zones != shown.zones {
            if let Some(zones) = &zones {
                let _ = mouse.send(mouse::Command::Colors(zones.clone()));
            }
            shown.zones = zones;
        }
        if lamps != shown.lamps {
            if let Some(lamps) = &lamps {
                let _ = lamp.send(lamp::Command::Colors(lamps.clone()));
            }
            shown.lamps = lamps;
        }

        let moving = scene.count_keys || game.is_some() || lights.iter().any(|l| animated(l));
        // Uśpione światła dalej liczą klawisze, bo one właśnie je budzą.
        let command = if moving && (!asleep || scene.count_keys) {
            commands.recv_timeout(FRAME)
        } else if scene.sleep > 0 {
            commands.recv_timeout(CHECK)
        } else {
            commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match command {
            Ok(Command::Scene(new)) => scene = *new,
            Ok(Command::Resend) => shown = Shown::default(),
            Ok(Command::Wake) | Err(RecvTimeoutError::Timeout) => {}
            Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
