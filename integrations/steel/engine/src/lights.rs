//! Efekty świetlne rysowane na żywo na klawiaturze, myszy i podkładce.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::desk::{DeskInput, RIPPLE_LIFETIME, SyncClock, SyncFrame};
use ngine_core::layout::{Element, Layout, LayoutCache};
use steelngine_core::config::{Effect, Lighting, Rgb};
use steelngine_core::effects::{self, ZONES, animated, nearest_zone};
use steelngine_core::keys::{KEYS, Key};
use steelngine_core::mice;
use steelngine_core::moment::{Input, Moment};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

use crate::devices::{keyboard, lamp, mouse};
use crate::gamesense::{GameLights, GameSense};
use crate::{spectrum, system};

const FRAME: Duration = Duration::from_millis(33);
/// Obserwujemy też zmianę profilu z huba, nawet przy efektach fabrycznych.
const CHECK: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    /// Każda klatka trafia wyłącznie do modelu, dla którego powstała.
    pub keyboard_pid: Option<u16>,
    pub lamp_pid: Option<u16>,
    pub keyboard: Lighting,
    pub keys: BTreeMap<u8, Rgb>,
    /// Klawiatura ma blok numeryczny.
    pub full: bool,
    pub mice: Vec<MouseLight>,
    pub lamp: Lighting,
    pub lamps: usize,
    /// Światła, które wolno przejąć mimo wybranego efektu fabrycznego:
    /// tylko w modelach sprawdzonych na sprzęcie.
    pub keyboard_known: bool,
    pub lamp_known: bool,
    /// Po ilu minutach bez ruchu światła gasną. 0: nigdy.
    pub sleep: u16,
    /// Ekran pokazuje tempo pisania, więc trzeba je liczyć.
    pub count_keys: bool,
}

impl Scene {
    // Dla niesprawdzonych modeli nadal wymagana jest zgoda w panelu
    // lub wcześniejsze przejęcie podświetlenia przez efekt lokalny.
    fn sync_keyboard(&self) -> bool {
        self.keyboard_known || self.keyboard.effect != Effect::Device
    }

    pub fn lighting(&self) -> impl Iterator<Item = &Lighting> {
        [&self.keyboard, &self.lamp]
            .into_iter()
            .chain(self.mice.iter().map(|m| &m.lighting))
    }

    fn sync_pad(&self) -> bool {
        self.lamps > 0 && (self.lamp_known || self.lamp.effect != Effect::Device)
    }

    fn can_sync(&self) -> bool {
        self.sync_keyboard() || self.mice.iter().any(MouseLight::sync) || self.sync_pad()
    }

    fn on_map(&self, layout: &Layout) -> bool {
        (self.sync_keyboard() && layout.includes(Element::Keyboard, None))
            || (self.sync_pad() && layout.includes(Element::Mousepad, None))
            || self.mice.iter().any(|mouse| mouse.on_map(layout))
    }

    fn keyboard_shared(&self, frame: Option<&SyncFrame>) -> bool {
        self.sync_keyboard() && frame.is_some_and(|f| f.layout.includes(Element::Keyboard, None))
    }

    fn pad_shared(&self, frame: Option<&SyncFrame>) -> bool {
        self.sync_pad() && frame.is_some_and(|f| f.layout.includes(Element::Mousepad, None))
    }

    /// Każde urządzenie poza mapą nadal ma swój zegar efektu, wejście
    /// klawiatury i kolory. Statyczny profil wspólny nie zatrzymuje animacji.
    fn local<'a>(&'a self, frame: Option<&'a SyncFrame>) -> impl Iterator<Item = &'a Lighting> {
        (!self.keyboard_shared(frame))
            .then_some(&self.keyboard)
            .into_iter()
            .chain((!self.pad_shared(frame)).then_some(&self.lamp))
            .chain(
                self.mice
                    .iter()
                    .filter(move |m| !m.shared(frame))
                    .map(|m| &m.lighting),
            )
    }

    fn uses_local_game(&self, frame: Option<&SyncFrame>) -> bool {
        (self.sync_keyboard() && !self.keyboard_shared(frame))
            || self.mice.iter().any(|m| m.sync() && !m.shared(frame))
    }

    fn black_keys(&self) -> KeyColors {
        KEYS.iter()
            .filter(|key| self.full || !key.is_numpad())
            .map(|key| (key.hid, Rgb::default()))
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MouseLight {
    pub pid: u16,
    pub instance: String,
    pub session: u64,
    pub lighting: Lighting,
    pub known: bool,
    pub spots: Vec<f32>,
}

impl MouseLight {
    fn sync(&self) -> bool {
        !self.spots.is_empty() && (self.known || self.lighting.effect != Effect::Device)
    }

    fn on_map(&self, layout: &Layout) -> bool {
        self.sync() && layout.includes(Element::Mouse, Some(&self.instance))
    }

    fn shared(&self, frame: Option<&SyncFrame>) -> bool {
        frame.is_some_and(|f| self.on_map(&f.layout))
    }

    fn colors(&self, moment: &Moment, shared: Option<&SyncFrame>) -> Option<Vec<Rgb>> {
        mice::light_colors(
            self.pid,
            Some(&self.instance),
            &self.spots,
            &self.lighting,
            moment,
            shared.filter(|f| self.on_map(&f.layout)),
        )
    }

    fn apply_game_zones(&self, colors: &mut [Rgb], zones: &[Option<Rgb>; ZONES]) {
        for (index, (color, &spot)) in colors.iter_mut().zip(&self.spots).enumerate() {
            // GameSense numeruje strefy Rival 5 w kolejności HID. Wybór
            // najbliższej pozycji gubił drugą diodę każdej pary.
            let zone = if self.spots.len() == ZONES {
                index
            } else {
                nearest_zone(spot)
            };
            if let Some(new) = zones[zone] {
                *color = new;
            }
        }
    }
}

/// Same liczby, bez wiedzy o tym, które klawisze to były.
#[derive(Default)]
pub struct Typing {
    pub keys: AtomicU32,
    pub pace: AtomicU32,
}

pub enum Command {
    Scene(Box<Scene>),
    /// Ten sam odbiornik radiowy, ale mysz właśnie się obudziła.
    MouseAwake(u64),
    /// Gra przysłała zdarzenie.
    Wake,
    Quit,
}

type KeyColors = Vec<(u8, Rgb)>;

/// Co ostatnio pokazaliśmy. Bez zmian nic nie wysyłamy.
#[derive(Default)]
struct Shown {
    keys: Option<KeyColors>,
    zones: BTreeMap<u64, Vec<Rgb>>,
    lamps: Option<Vec<Rgb>>,
}

impl Shown {
    fn reconnect(&mut self, old: &Scene, new: &Scene) {
        if old.keyboard_pid != new.keyboard_pid {
            self.keys = None;
        }
        self.zones
            .retain(|session, _| new.mice.iter().any(|m| m.session == *session));
        if old.lamp_pid != new.lamp_pid {
            self.lamps = None;
        }
    }

    fn sample(scene: &Scene, moment: &Moment, shared: Option<&SyncFrame>) -> Self {
        let sides = (0..scene.lamps).map(|n| (n as f32 + 0.5) / scene.lamps as f32);
        let keys = if let Some(frame) = shared.filter(|_| scene.keyboard_shared(shared)) {
            Some(
                KEYS.iter()
                    .filter(|key| scene.full || !key.is_numpad())
                    .map(|key| {
                        let at = frame.layout.keyboard(key.x, key.row as f32);
                        (key.hid, frame.at(at))
                    })
                    .collect(),
            )
        } else {
            effects::keys(&scene.keyboard, &scene.keys, moment, scene.full)
        };
        let zones = scene
            .mice
            .iter()
            .filter_map(|m| Some((m.session, m.colors(moment, shared)?)))
            .collect();
        let lamps = if let Some(frame) = shared.filter(|_| scene.pad_shared(shared)) {
            Some(
                sides
                    .map(|spot| frame.color(Element::Mousepad, spot))
                    .collect(),
            )
        } else {
            effects::zones_for(
                Element::Mousepad,
                &scene.lamp,
                moment,
                &sides.collect::<Vec<_>>(),
            )
        };
        Self { keys, zones, lamps }
    }

    fn apply_game(&mut self, scene: &Scene, frame: Option<&SyncFrame>, game: &GameLights) {
        if !game.keys.is_empty() && scene.sync_keyboard() && !scene.keyboard_shared(frame) {
            let keys = self.keys.get_or_insert_with(|| scene.black_keys());
            for (hid, color) in keys {
                if let Some(new) = game.keys.get(hid) {
                    *color = *new;
                }
            }
        }
        if game.zones.iter().any(Option::is_some) {
            for mouse in scene.mice.iter().filter(|m| m.sync() && !m.shared(frame)) {
                let base = self
                    .zones
                    .entry(mouse.session)
                    .or_insert_with(|| vec![Rgb::default(); mouse.spots.len()]);
                mouse.apply_game_zones(base, &game.zones);
            }
        }
    }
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
    let mut clock: Option<SyncClock> = None;
    let mut desk_input: Option<DeskInput> = None;
    let mut shown = Shown::default();
    let mut last = Instant::now();
    loop {
        let now = Instant::now();
        let passed = (now - last).as_secs_f32();
        last = now;
        let shared = if scene.can_sync() {
            clock
                .get_or_insert_default()
                .frame_if(|layout| scene.on_map(layout))
        } else {
            clock = None;
            None
        };
        let shared = shared.as_ref();
        let desk = scene
            .local(shared)
            .any(|l| l.effect == Effect::Desk && l.brightness > 0.0);
        if desk {
            moment.refresh_layout(&mut layout);
            let mut pulses = desk_input.get_or_insert_default().sample(&moment.layout);
            pulses.retain(|event| event.age < RIPPLE_LIFETIME);
            moment.desk = Some(pulses);
        } else {
            desk_input = None;
            moment.desk = None;
        }
        // Biurko dostaje impulsy z rdzenia. Odczytu stanu przytrzymanych
        // klawiszy potrzebują tylko pozostałe efekty i licznik pisania.
        let watched = scene.count_keys
            || scene
                .local(shared)
                .any(|l| l.effect != Effect::Desk && l.effect.needs_keys());
        let down = |vk: u16| watched && unsafe { GetAsyncKeyState(vk as i32) } < 0;
        moment.step(
            if desk { passed } else { passed.min(0.2) },
            Input {
                down: |key: &Key| key.vk != 0 && down(key.vk),
                // Lewy, prawy, środkowy i dwa boczne przyciski myszy.
                click: [1, 2, 4, 5, 6].into_iter().any(down),
                spectrum: sound.bands(),
                cooling: scene.keyboard.speed,
            },
        );
        typing.keys.store(moment.count, Relaxed);
        typing.pace.store(moment.pace() as u32, Relaxed);

        let game = if scene.uses_local_game(shared) {
            games.lock().unwrap().lights(now)
        } else {
            None
        };
        let mut sample = Shown::sample(&scene, &moment, shared);
        if let Some(game) = &game {
            sample.apply_game(&scene, shared, game);
        }
        let Shown {
            mut keys,
            mut zones,
            mut lamps,
        } = sample;
        let limit = Duration::from_secs(scene.sleep as u64 * 60);
        let asleep = scene.sleep > 0 && game.is_none() && system::idle() >= limit;
        if asleep {
            // Fabryczny efekt klawiatury też trzeba zakryć czernią. Potem wraca
            // sam, a w myszy i podkładce nie, więc tam go nie ruszamy.
            if keys.is_some() || scene.keyboard_known {
                keys = Some(scene.black_keys());
            }
            for colors in zones.values_mut() {
                colors.fill(Rgb::default());
            }
            lamps = lamps.map(|_| vec![Rgb::default(); scene.lamps]);
        }

        if let Some(pid) = scene.keyboard_pid
            && keys != shown.keys
        {
            let command = match &keys {
                Some(keys) => keyboard::Command::Colors(pid, keys.clone()),
                None => keyboard::Command::Release,
            };
            let _ = keyboard.send(command);
            shown.keys = keys;
        }
        for target in &scene.mice {
            let session = target.session;
            let next = zones.get(&session);
            if next == shown.zones.get(&session) {
                continue;
            }
            let command = match next {
                Some(colors) => mouse::Command::Colors(session, colors.clone()),
                None => mouse::Command::Release(session),
            };
            let _ = mouse.send(command);
        }
        shown.zones = zones;
        if let Some(pid) = scene.lamp_pid
            && lamps != shown.lamps
        {
            let command = match &lamps {
                Some(lamps) => lamp::Command::Colors(pid, lamps.clone()),
                None => lamp::Command::Release,
            };
            let _ = lamp.send(command);
            shown.lamps = lamps;
        }

        let moving = scene.count_keys
            || game.is_some()
            || scene.local(shared).any(animated)
            || shared.is_some_and(|f| f.profile.animated() && f.profile.brightness > 0.0);
        // Uśpione światła dalej liczą klawisze, bo one właśnie je budzą.
        let command = if moving && (!asleep || scene.count_keys) {
            commands.recv_timeout(FRAME)
        } else if scene.can_sync() || scene.sleep > 0 {
            commands.recv_timeout(CHECK)
        } else {
            commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match command {
            Ok(Command::Scene(new)) => {
                shown.reconnect(&scene, &new);
                scene = *new;
            }
            Ok(Command::MouseAwake(session)) => {
                shown.zones.remove(&session);
            }
            Ok(Command::Wake) | Err(RecvTimeoutError::Timeout) => {}
            Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::desk::{Impulse, SyncMode, SyncProfile, WAVE_SPEED};
    use ngine_core::moment::Spark;
    use steelngine_core::{ConnectedMouse, State, config::Config, keyboards, mice};

    fn rival(session: u64) -> ConnectedMouse {
        ConnectedMouse {
            session,
            instance: format!("mouse-{session}"),
            pid: mice::RIVAL_5,
            battery: None,
        }
    }

    fn equipped(state: &State) -> Scene {
        let mut config = Config::default();
        config.attach_mice(&state.mice);
        crate::app::scene(&config, state)
    }

    fn solid(layout: Layout) -> SyncFrame {
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Solid,
            color: Rgb(1, 200, 3),
            brightness: 1.0,
            ..Default::default()
        };
        SyncFrame::new(profile, layout, vec![], 0)
    }

    #[test]
    fn hidden_rival_keeps_local_background_and_input_while_the_other_is_synced() {
        let mut scene = equipped(&State {
            keyboard: Some(keyboards::APEX_7_TKL),
            mice: vec![rival(1), rival(2)],
            ..Default::default()
        });
        scene.mice[1].lighting = Lighting {
            effect: Effect::Desk,
            brightness: 0.5,
            background: Rgb(120, 10, 20),
            ..Default::default()
        };
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "mouse-1", "Rival 5 #1");
        layout.assign(Element::Mouse, "mouse-2", "Rival 5 #2");
        let second = layout.slots(Element::Mouse).nth(1).unwrap();
        layout.set_visible(second, false);
        let frame = solid(layout);
        assert!(scene.local(Some(&frame)).any(animated));
        assert!(scene.local(Some(&frame)).any(|l| l.effect.needs_keys()));
        assert!(scene.uses_local_game(Some(&frame)));
        let mut shown = Shown::sample(&scene, &Moment::default(), Some(&frame));
        assert_eq!(shown.zones[&1], [frame.profile.color; ZONES]);
        assert_eq!(shown.zones[&2], [Rgb(60, 5, 10); ZONES]);
        let mut game = GameLights::default();
        let red = Rgb(255, 0, 0);
        game.keys.insert(26, red);
        game.zones[0] = Some(red);
        shown.apply_game(&scene, Some(&frame), &game);
        assert_eq!(shown.zones[&1][0], frame.profile.color);
        assert_eq!(shown.zones[&2][0], red);
        assert!(shown.keys.unwrap().contains(&(26, frame.profile.color)));
    }

    #[test]
    fn hiding_keyboard_and_pad_returns_local_effect_without_stopping_other_devices() {
        let mut scene = equipped(&State {
            keyboard: Some(keyboards::APEX_7_TKL),
            lamp: Some(0x150a),
            mice: vec![rival(1)],
            ..Default::default()
        });
        let local = Lighting {
            effect: Effect::Desk,
            background: Rgb(90, 8, 70),
            brightness: 1.0,
            ..Default::default()
        };
        scene.keyboard = local.clone();
        scene.lamp = local.clone();
        let mut layout = Layout::default();
        layout.set_visible(Element::Mousepad, true);
        let now = Moment::default();
        let frame = solid(layout.clone());
        let shown = Shown::sample(&scene, &now, Some(&frame));
        assert_eq!(shown.lamps.unwrap(), [frame.profile.color; 2]);
        assert!(shown.keys.unwrap().contains(&(26, frame.profile.color)));
        layout.set_visible(Element::Keyboard, false);
        layout.set_visible(Element::Mousepad, false);
        assert!(scene.on_map(&layout));
        let frame = solid(layout.clone());
        let shown = Shown::sample(&scene, &now, Some(&frame));
        assert_eq!(shown.lamps.unwrap(), [local.background; 2]);
        assert!(shown.keys.unwrap().contains(&(26, local.background)));
        assert_eq!(shown.zones[&1][0], frame.profile.color);
        scene.keyboard.effect = Effect::Device;
        scene.lamp.effect = Effect::Device;
        let factory = Shown::sample(&scene, &now, Some(&frame));
        assert!(factory.keys.is_none() && factory.lamps.is_none());
        layout.set_visible(Element::Mouse, false);
        assert!(!scene.on_map(&layout));
    }

    #[test]
    fn identical_rivals_get_independent_colors_and_restore_after_sync() {
        let mut state = State {
            mice: vec![rival(1), rival(2)],
            ..Default::default()
        };
        let mut config = Config::default();
        config.attach_mice(&state.mice);
        for (id, color) in [("mouse-1", Rgb(255, 0, 0)), ("mouse-2", Rgb(0, 255, 0))] {
            config.select_mouse(id);
            config.mouse.lighting.effect = Effect::Solid;
            config.mouse.lighting.color = color;
        }
        let scene = crate::app::scene(&config, &state);
        let now = Moment::default();
        let mut shown = Shown::sample(&scene, &now, None);
        assert_eq!(shown.zones[&1], [Rgb(255, 0, 0); ZONES]);
        assert_eq!(shown.zones[&2], [Rgb(0, 255, 0); ZONES]);
        let frame = SyncFrame::new(
            SyncProfile {
                enabled: true,
                mode: SyncMode::Solid,
                color: Rgb(0, 0, 240),
                brightness: 1.0,
                ..Default::default()
            },
            Layout::default(),
            vec![],
            0,
        );
        let synced = Shown::sample(&scene, &now, Some(&frame));
        assert_eq!(synced.zones[&1], synced.zones[&2]);
        assert_eq!(shown.zones, Shown::sample(&scene, &now, None).zones);
        state.mice.remove(0);
        shown.reconnect(&scene, &crate::app::scene(&config, &state));
        assert_eq!(shown.zones.keys().copied().collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn shared_wave_uses_each_rivals_own_position() {
        let state = State {
            mice: vec![rival(1), rival(2)],
            ..Default::default()
        };
        let scene = equipped(&state);
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "mouse-1", "Rival 5 #1");
        layout.assign(Element::Mouse, "mouse-2", "Rival 5 #2");
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Rainbow,
            brightness: 1.0,
            ..Default::default()
        };
        let frame = SyncFrame::new(profile, layout, vec![], 0);
        let shown = Shown::sample(&scene, &Moment::default(), Some(&frame));
        assert_ne!(shown.zones[&1], shown.zones[&2]);
    }

    #[test]
    fn rival_game_zones_and_shared_wave_keep_left_and_right_separate() {
        let state = State {
            mice: vec![rival(1)],
            ..Default::default()
        };
        let scene = equipped(&state);
        let zones = std::array::from_fn(|i| Some(Rgb(i as u8, 0, 0)));
        let mut base = [Rgb::default(); ZONES];
        scene.mice[0].apply_game_zones(&mut base, &zones);
        assert_eq!(base.map(Some), zones);

        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Rainbow,
            brightness: 1.0,
            ..Default::default()
        };
        let frame = SyncFrame::new(profile, Layout::default(), vec![], 0);
        let shown = Shown::sample(&scene, &Moment::default(), Some(&frame));
        let colors = &shown.zones[&1];
        for pair in colors[1..9].chunks_exact(2) {
            assert_ne!(pair[0], pair[1]);
        }
    }

    #[test]
    fn switching_mouse_preserves_keyboard_release_and_unchanged_pad() {
        let mut state = State {
            keyboard: Some(keyboards::APEX_7_TKL),
            mice: vec![rival(1)],
            lamp: Some(0x150a),
            ..Default::default()
        };
        let before = equipped(&state);
        let mut shown = Shown {
            keys: Some(vec![(26, Rgb(1, 0, 1))]),
            zones: BTreeMap::from([(1, vec![Rgb(2, 0, 2); ZONES])]),
            lamps: Some(vec![Rgb(3, 0, 3); 2]),
        };
        state.mice.clear();
        shown.reconnect(&before, &equipped(&state));
        assert!(shown.zones.is_empty());
        assert!(shown.keys.is_some());
        assert!(shown.lamps.is_some());
    }

    #[test]
    fn ending_sync_restores_custom_keyboard_keys_and_local_mouse_color() {
        let state = State {
            keyboard: Some(keyboards::APEX_7_TKL),
            mice: vec![rival(1)],
            ..Default::default()
        };
        let mut scene = equipped(&state);
        scene.keyboard.effect = Effect::Solid;
        scene.keyboard.brightness = 1.0;
        scene.keys.insert(26, Rgb(200, 30, 30));
        scene.mice[0].lighting.effect = Effect::Solid;
        scene.mice[0].lighting.color = Rgb(10, 20, 30);
        scene.mice[0].lighting.brightness = 1.0;
        let now = Moment::default();
        let own = Shown::sample(&scene, &now, None);
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Solid,
            brightness: 1.0,
            color: Rgb(0, 200, 200),
            ..Default::default()
        };
        let frame = SyncFrame::new(profile, Layout::default(), vec![], 0);
        let overlay = Shown::sample(&scene, &now, Some(&frame));
        assert_ne!(overlay.keys, own.keys);
        assert_ne!(overlay.zones, own.zones);
        let after = Shown::sample(&scene, &now, None);
        assert_eq!(after.keys, own.keys);
        assert_eq!(after.zones, own.zones);
        assert!(after.keys.unwrap().contains(&(26, Rgb(200, 30, 30))));
        assert_eq!(after.zones[&1], [Rgb(10, 20, 30); ZONES]);
    }

    #[test]
    fn shared_w_reaches_apex_7_tkl_and_rival_5_with_factory_effects() {
        let state = State {
            keyboard: Some(keyboards::APEX_7_TKL),
            mice: vec![rival(1)],
            ..Default::default()
        };
        let scene = equipped(&state);
        assert!(scene.can_sync());
        let layout = Layout::default();
        let profile = SyncProfile {
            enabled: true,
            brightness: 1.0,
            color: Rgb(255, 40, 0),
            ..Default::default()
        };
        let moment = Moment::default();
        let sample = |age| {
            let w = Spark {
                x: 3.0,
                y: 2.0,
                age,
                seed: 1,
            };
            let frame = SyncFrame::new(profile, layout.clone(), vec![w], 0);
            Shown::sample(&scene, &moment, Some(&frame))
        };
        let keyboard = keyboards::find(keyboards::APEX_7_TKL).unwrap();
        let mouse = mice::find(mice::RIVAL_5).unwrap();
        let first = sample(0.0);
        let colors = first.keys.unwrap();
        let report = keyboard.colors(&colors, keyboard.codes(None)).remove(0);
        assert_eq!(report.bytes[0], 0x3a);
        assert!(
            report.bytes[2..]
                .chunks_exact(4)
                .any(|led| led == [26, 255, 40, 0])
        );
        assert!(first.zones[&1][0].0 < 20);
        let from = layout.keyboard(3.0, 2.0);
        let to = layout.strip(Element::Mouse, scene.mice[0].spots[0]);
        let next = sample((to.x - from.x).hypot(to.y - from.y) / WAVE_SPEED);
        let reports = mouse.colors(&next.zones[&1], None);
        assert_eq!(reports[0].bytes[..6], [0x21, 0xff, 0x03, 255, 40, 0]);
        let restored = Shown::sample(&scene, &moment, None);
        assert!(restored.keys.is_none() && restored.zones.is_empty());
    }

    #[test]
    fn rival_click_reaches_apex_w_in_both_local_and_shared_desk_reports() {
        let mut scene = equipped(&State {
            keyboard: Some(keyboards::APEX_7_TKL),
            mice: vec![rival(1), rival(2)],
            ..Default::default()
        });
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "mouse-1", "Rival 5 #1");
        layout.assign(Element::Mouse, "mouse-2", "Rival 5 #2");
        let clicked = layout.slots(Element::Mouse).next().unwrap();
        layout.move_to(clicked, 57., 26.);
        let origin = DeskInput::first_mouse(&layout).unwrap();
        let wheel = layout.strip(clicked, scene.mice[0].spots[0]);
        let wheel_arrival = (origin.x - wheel.x).hypot(origin.y - wheel.y) / WAVE_SPEED;
        let w = layout.keyboard(3., 2.);
        let arrival = (origin.x - w.x).hypot(origin.y - w.y) / WAVE_SPEED;
        let keyboard = keyboards::find(keyboards::APEX_7_TKL).unwrap();
        let mouse = mice::find(mice::RIVAL_5).unwrap();
        let light = Lighting {
            effect: Effect::Desk,
            brightness: 1.0,
            color: Rgb(255, 40, 0),
            background: Rgb(1, 2, 3),
            ..Default::default()
        };
        let profile = SyncProfile {
            enabled: true,
            brightness: light.brightness,
            color: light.color,
            background: light.background,
            ..Default::default()
        };
        scene.keyboard = light.clone();
        for device in &mut scene.mice {
            device.lighting = light.clone();
        }
        for shared in [false, true] {
            let sample = |age| {
                let events = vec![Impulse { origin, age }];
                let mut moment = Moment::default();
                moment.layout = layout.clone();
                if shared {
                    let frame = SyncFrame::from_impulses(profile, layout.clone(), events, 0);
                    Shown::sample(&scene, &moment, Some(&frame))
                } else {
                    moment.desk = Some(events);
                    Shown::sample(&scene, &moment, None)
                }
            };
            let first = sample(wheel_arrival);
            assert_eq!(first.zones[&2][0], light.background);
            let reports = mouse.colors(&first.zones[&1], None);
            assert_eq!(reports[0].bytes[..6], [0x21, 0xff, 0x03, 255, 40, 0]);
            assert!(first.keys.unwrap().contains(&(26, light.background)));
            let keys = sample(arrival).keys.unwrap();
            let report = keyboard.colors(&keys, keyboard.codes(None)).remove(0);
            assert!(
                report.bytes[2..]
                    .chunks_exact(4)
                    .any(|led| led == [26, 255, 40, 0])
            );
        }
    }

    #[test]
    fn sync_needs_connected_trusted_devices_and_never_uses_persistent_lights() {
        let mut scene = crate::app::scene(&Config::default(), &State::default());
        assert!(!scene.can_sync());
        scene.mice.push(MouseLight {
            pid: mice::RIVAL_5,
            session: 1,
            instance: "a".into(),
            spots: vec![0.5],
            known: false,
            lighting: Lighting::default(),
        });
        assert!(!scene.can_sync());
        scene.mice[0].known = true;
        assert!(scene.can_sync());
        assert!(!scene.sync_pad());

        let config = Config {
            trust_models: true,
            ..Default::default()
        };
        let mut state = State {
            headset_lamp: Some(0x1250),
            ..Default::default()
        };
        assert!(!crate::app::scene(&config, &state).can_sync());
        state.lamp = Some(0x1250);
        assert!(!crate::app::scene(&config, &state).can_sync());
        state.lamp = Some(0x150a);
        let scene = crate::app::scene(&config, &state);
        assert!(scene.sync_pad());
        assert_eq!(scene.lamp_pid, Some(0x150a));
    }
}
