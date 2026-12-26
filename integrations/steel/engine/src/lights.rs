//! Efekty świetlne rysowane na żywo na klawiaturze, myszy i podkładce.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::desk::{DeskInput, RIPPLE_LIFETIME, SyncClock, SyncFrame};
use ngine_core::layout::{Element, Layout, LayoutCache};
use ngine_core::lights::{
    Look, Looks, LooksCache, Shape, Spot, channels, key as lights_key, paint,
};
use ngine_core::live::Frame;
use ngine_core::spectrum;
use steelngine_core::config::{Effect, Lighting, Rgb};
use steelngine_core::effects::{ZONES, animated, nearest_zone};
use steelngine_core::keys::{KEYS, Key};
use steelngine_core::moment::{Input, Moment};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

use crate::devices::{keyboard, lamp, mouse};
use crate::gamesense::{GameLights, GameSense};
use crate::system;

const FRAME: Duration = Duration::from_millis(33);
/// Tak często sprawdzamy zapisany wygląd i profil z huba, gdy nic się nie rusza.
const CHECK: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    /// Podłączone urządzenia ze światłami, którymi sterujemy klatka po klatce.
    pub lights: Vec<Light>,
    /// Po ilu minutach bez ruchu światła gasną. 0: nigdy.
    pub sleep: u16,
    /// Ekran pokazuje tempo pisania, więc trzeba je liczyć.
    pub count_keys: bool,
}

impl Scene {
    /// Wspólny panel zapisuje wygląd do pliku i nie rozmawia z silnikiem.
    fn refresh(&mut self, looks: &Looks) {
        for light in &mut self.lights {
            let look = looks.get(&lights_key(light.element, &light.instance));
            if look != Some(&light.look) {
                light.look = look.cloned().unwrap_or_default();
            }
        }
    }

    fn can_sync(&self) -> bool {
        self.lights.iter().any(Light::sync)
    }

    fn on_map(&self, layout: &Layout) -> bool {
        self.lights.iter().any(|light| light.on_map(layout))
    }

    /// Każde urządzenie poza mapą nadal ma swój zegar efektu, wejście
    /// klawiatury i kolory. Statyczny profil wspólny nie zatrzymuje animacji.
    fn local<'a>(&'a self, frame: Option<&'a SyncFrame>) -> impl Iterator<Item = &'a Lighting> {
        let own = self.lights.iter().filter(move |light| !light.shared(frame));
        own.map(Light::lighting)
    }

    fn uses_local_game(&self, frame: Option<&SyncFrame>) -> bool {
        self.lights.iter().any(|light| light.takes_game(frame))
    }

    /// Klawisze stygną w tempie klawiatury, a bez niej pierwszego urządzenia.
    fn cooling(&self) -> f32 {
        let keyboard = |light: &&Light| light.element == Element::Keyboard;
        let found = self.lights.iter().find(keyboard).or(self.lights.first());
        found.map_or(0.0, |light| light.lighting().speed)
    }
}

/// Jedno urządzenie i jego diody. Każda klatka trafia wyłącznie do egzemplarza,
/// dla którego powstała.
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub element: Element,
    pub pid: u16,
    pub instance: String,
    /// Połączenie myszy. Pozostałe urządzenia są pojedyncze i mają 0.
    pub session: u64,
    pub shape: Shape,
    /// Klawisze, których kolory z gry przejmują kolejne strefy klawiatury.
    pub zone_keys: Vec<u8>,
    /// Światła wolno przejąć mimo wybranego efektu fabrycznego: tylko
    /// w modelach sprawdzonych na sprzęcie albo za zgodą z ustawień.
    pub known: bool,
    /// Efekt z profilu gry zamiast wybranego we wspólnym panelu.
    pub game: Option<Lighting>,
    pub look: Look,
}

type Id = (Element, u64);

impl Light {
    fn id(&self) -> Id {
        (self.element, self.session)
    }

    fn lighting(&self) -> &Lighting {
        self.game.as_ref().unwrap_or(&self.look.lighting)
    }

    fn sync(&self) -> bool {
        self.known || self.lighting().effect != Effect::Device
    }

    fn on_map(&self, layout: &Layout) -> bool {
        self.sync() && layout.includes(self.element, Some(&self.instance))
    }

    fn shared(&self, frame: Option<&SyncFrame>) -> bool {
        frame.is_some_and(|frame| self.on_map(&frame.layout))
    }

    fn takes_game(&self, frame: Option<&SyncFrame>) -> bool {
        self.element != Element::Mousepad && self.sync() && !self.shared(frame)
    }

    fn colors(&self, moment: &Moment, shared: Option<&SyncFrame>) -> Option<Frame> {
        if let Some(frame) = shared.filter(|_| self.shared(shared)) {
            return Some(self.desk_colors(frame));
        }
        let look = Look {
            lighting: self.lighting().clone(),
            ..self.look.clone()
        };
        let mut colors = paint(moment, self.element, &self.shape, &look)?;
        if self.element == Element::Mouse && look.lighting.effect == Effect::Desk {
            // Fala ma dotrzeć do każdej myszy tam, gdzie stoi ona na mapie.
            for (n, (color, spot)) in colors.zones.iter_mut().zip(self.shape.spots()).enumerate() {
                if !look.zones.contains_key(&(n as u16)) {
                    *color = self.ripple(moment, spot);
                }
            }
        }
        Some(colors)
    }

    fn ripple(&self, moment: &Moment, spot: &Spot) -> Rgb {
        let (layout, id) = (&moment.layout, Some(self.instance.as_str()));
        let at = if on_side(spot) {
            layout.instance_point(self.element, id, spot.x, spot.y)
        } else {
            layout.instance_strip(self.element, id, spot.y)
        };
        let light = self.lighting();
        let tinted = light.tinted(spot.y, moment.time * (0.05 + light.speed * 0.6));
        moment.desk_color(at, &tinted).scale(light.brightness)
    }

    fn desk_colors(&self, frame: &SyncFrame) -> Frame {
        let id = Some(self.instance.as_str());
        let board = frame.for_device(self.element, id);
        let key = |key: &Key| board.at(board.layout.keyboard(key.x, key.row as f32));
        let zone = |spot: &Spot| match self.element {
            Element::Mouse if on_side(spot) => {
                frame.instance_point(self.element, id, spot.x, spot.y)
            }
            Element::Mouse => frame.instance_color(self.element, id, spot.y),
            _ => frame.instance_color(self.element, id, spot.x),
        };
        let under = |hid: &u8| KEYS.iter().find(|key| key.hid == *hid);
        let zones = if self.element == Element::Keyboard {
            let keys = self.zone_keys.iter().filter_map(under);
            keys.map(key).collect()
        } else {
            self.shape.spots().iter().map(zone).collect()
        };
        Frame {
            keys: self.keys().map(|own| (own.hid, key(own))).collect(),
            zones,
        }
    }

    fn black(&self) -> Frame {
        let dark = Rgb::default();
        Frame {
            keys: self.keys().map(|key| (key.hid, dark)).collect(),
            zones: vec![dark; self.shape.spots().len()],
        }
    }

    /// Klawisze z własną diodą.
    fn keys(&self) -> impl Iterator<Item = &'static Key> {
        let shape = &self.shape;
        let own = move |key: &&Key| match shape {
            Shape::Keys { full } => *full || !key.is_numpad(),
            Shape::Zones(_) | Shape::Board { .. } => false,
        };
        KEYS.iter().filter(own)
    }

    /// Kolory z gry na wierzchu `base`. Bez nich nic się nie zmienia.
    fn with_game(&self, base: Option<Frame>, game: &GameLights) -> Option<Frame> {
        if self.element == Element::Keyboard {
            if game.keys.is_empty() {
                return base;
            }
            let mut frame = base.unwrap_or_else(|| self.black());
            let zones = self.zone_keys.iter().zip(&mut frame.zones);
            let keys = frame.keys.iter_mut().map(|(hid, color)| (&*hid, color));
            for (hid, color) in keys.chain(zones) {
                if let Some(new) = game.keys.get(hid) {
                    *color = *new;
                }
            }
            return Some(frame);
        }
        if game.zones.iter().all(Option::is_none) {
            return base;
        }
        let mut frame = base.unwrap_or_else(|| self.black());
        self.apply_game_zones(&mut frame.zones, &game.zones);
        Some(frame)
    }

    fn apply_game_zones(&self, colors: &mut [Rgb], zones: &[Option<Rgb>; ZONES]) {
        let spots = self.shape.spots();
        for (index, (color, spot)) in colors.iter_mut().zip(spots).enumerate() {
            // GameSense numeruje strefy Rival 5 w kolejności HID. Wybór
            // najbliższej pozycji gubił drugą diodę każdej pary.
            let zone = if spots.len() == ZONES {
                index
            } else {
                nearest_zone(spot.y)
            };
            if let Some(new) = zones[zone] {
                *color = new;
            }
        }
    }

    fn command(&self, frame: Option<Frame>, out: &Outputs) {
        // Wątek urządzenia kończy się dopiero razem z całym silnikiem.
        match self.element {
            Element::Keyboard => {
                let _ = out.keyboard.send(match frame {
                    Some(frame) => keyboard::Command::Colors(self.pid, frame),
                    None => keyboard::Command::Release,
                });
            }
            Element::Mouse => {
                let _ = out.mouse.send(match frame {
                    Some(frame) => mouse::Command::Colors(self.session, frame.zones),
                    None => mouse::Command::Release(self.session),
                });
            }
            _ => {
                let _ = out.lamp.send(match frame {
                    Some(frame) => lamp::Command::Colors(self.pid, frame.zones),
                    None => lamp::Command::Release,
                });
            }
        }
    }
}

/// Diody po bokach myszy, które fala z boku mija w różnych chwilach.
fn on_side(spot: &Spot) -> bool {
    spot.x != 0.5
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

/// Wątki, które trzymają otwarte urządzenia.
pub struct Outputs {
    pub keyboard: Sender<keyboard::Command>,
    pub mouse: Sender<mouse::Command>,
    pub lamp: Sender<lamp::Command>,
}

/// Co ostatnio pokazaliśmy. Bez zmian nic nie wysyłamy.
#[derive(Debug, Default, PartialEq)]
struct Shown(HashMap<Id, Frame>);

impl Shown {
    /// Podłączone od nowa urządzenie nie pamięta dawnych kolorów.
    fn reconnect(&mut self, old: &Scene, new: &Scene) {
        let find = |scene: &Scene, id: Id| {
            let found = scene.lights.iter().find(|light| light.id() == id);
            found.map(|light| (light.pid, light.instance.clone()))
        };
        self.0.retain(|id, _| {
            let now = find(new, *id);
            now.is_some() && now == find(old, *id)
        });
    }

    fn sample(scene: &Scene, moment: &Moment, shared: Option<&SyncFrame>) -> Self {
        let colors = |light: &Light| Some((light.id(), light.colors(moment, shared)?));
        Self(scene.lights.iter().filter_map(colors).collect())
    }

    fn apply_game(&mut self, scene: &Scene, frame: Option<&SyncFrame>, game: &GameLights) {
        for light in scene.lights.iter().filter(|light| light.takes_game(frame)) {
            let base = self.0.remove(&light.id());
            if let Some(colors) = light.with_game(base, game) {
                self.0.insert(light.id(), colors);
            }
        }
    }

    fn sleep(&mut self, scene: &Scene) {
        for light in &scene.lights {
            // Fabryczny efekt klawiatury też trzeba zakryć czernią. Potem wraca
            // sam, a w myszy i podkładce nie, więc tam go nie ruszamy.
            let factory = light.element == Element::Keyboard && light.known;
            if factory || self.0.contains_key(&light.id()) {
                self.0.insert(light.id(), light.black());
            }
        }
    }
}

pub fn spawn(
    out: Outputs,
    games: Arc<Mutex<GameSense>>,
    typing: Arc<Typing>,
    scene: Scene,
) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || run(rx, out, games, typing, scene));
    (tx, thread)
}

fn run(
    commands: Receiver<Command>,
    out: Outputs,
    games: Arc<Mutex<GameSense>>,
    typing: Arc<Typing>,
    mut scene: Scene,
) {
    let mut moment = Moment::default();
    let mut looks = LooksCache::default();
    let mut layout = LayoutCache::default();
    let mut clock: Option<SyncClock> = None;
    let mut desk_input: Option<DeskInput> = None;
    let mut shown = Shown::default();
    let mut previous_channels = channels::Settings::default();
    let mut last = Instant::now();
    loop {
        let now = Instant::now();
        let passed = (now - last).as_secs_f32();
        last = now;
        if !scene.lights.is_empty() {
            scene.refresh(looks.current());
        }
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
        let dancing = |l: &Lighting| l.effect.needs_sound() && l.brightness > 0.0;
        moment.step(
            if desk { passed } else { passed.min(0.2) },
            Input {
                down: |key: &Key| key.vk != 0 && down(key.vk),
                // Lewy, prawy, środkowy i dwa boczne przyciski myszy.
                click: [1, 2, 4, 5, 6].into_iter().any(down),
                spectrum: if scene.local(shared).any(dancing) {
                    spectrum::bands()
                } else {
                    Vec::new()
                },
                cooling: scene.cooling(),
            },
        );
        typing.keys.store(moment.count, Relaxed);
        typing.pace.store(moment.pace() as u32, Relaxed);

        let game = if scene.uses_local_game(shared) {
            games.lock().unwrap().lights(now)
        } else {
            None
        };
        let mut next = Shown::sample(&scene, &moment, shared);
        if let Some(game) = &game {
            next.apply_game(&scene, shared, game);
        }
        let limit = Duration::from_secs(scene.sleep as u64 * 60);
        let asleep = scene.sleep > 0 && game.is_none() && system::idle() >= limit;
        if asleep {
            next.sleep(&scene);
        }
        let channels = channels::current();
        let outputs = ngine_core::lights::outputs::current();
        for light in &scene.lights {
            let key = lights_key(light.element, &light.instance);
            if let Some(f) = next.0.get_mut(&light.id())
                && !f.zones.is_empty()
            {
                outputs.mask_native(&key, &mut f.zones);
            }
            let frame = next.0.get(&light.id());
            if frame != shown.0.get(&light.id())
                || (frame.is_some()
                    && channels.mapping(light.element, &key)
                        != previous_channels.mapping(light.element, &key))
            {
                light.command(frame.cloned(), &out);
            }
        }
        previous_channels = channels;
        shown = next;

        let moving = scene.count_keys
            || game.is_some()
            || scene.local(shared).any(animated)
            || shared.is_some_and(SyncFrame::animated);
        // Uśpione światła dalej liczą klawisze, bo one właśnie je budzą.
        let command = if moving && (!asleep || scene.count_keys) {
            commands.recv_timeout(FRAME)
        } else if !scene.lights.is_empty() {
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
                shown.0.remove(&(Element::Mouse, session));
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

    const BOARD: Id = (Element::Keyboard, 0);
    const PAD: Id = (Element::Mousepad, 0);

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

    /// Klawiatura, dwie myszy i podkładka.
    fn desk() -> Scene {
        equipped(&State {
            keyboard: Some(keyboards::APEX_7_TKL),
            keyboard_id: Some("board".into()),
            lamp: Some(0x150a),
            lamp_id: Some("pad".into()),
            mice: vec![rival(1), rival(2)],
            ..Default::default()
        })
    }

    fn light(scene: &mut Scene, id: Id) -> &mut Light {
        scene.lights.iter_mut().find(|l| l.id() == id).unwrap()
    }

    fn mouse(session: u64) -> Id {
        (Element::Mouse, session)
    }

    fn solid_light(color: Rgb) -> Lighting {
        Lighting {
            effect: Effect::Solid,
            brightness: 1.0,
            color,
            ..Default::default()
        }
    }

    fn shared(mode: SyncMode, color: Rgb, layout: Layout) -> SyncFrame {
        let profile = SyncProfile {
            enabled: true,
            mode,
            color,
            brightness: 1.0,
            ..Default::default()
        };
        SyncFrame::new(profile, layout, vec![], 0)
    }

    fn solid(layout: Layout) -> SyncFrame {
        shared(SyncMode::Solid, Rgb(1, 200, 3), layout)
    }

    #[test]
    fn group_effect_on_keys_and_keyboard_zones_is_independent_of_the_mouse() {
        let base = solid(Layout::default()).profile;
        let mut library = ngine_core::desk::studio::Library::new(base, Layout::default());
        let keys = library.add_group("Keys").unwrap();
        let mouse_group = library.add_group("Mouse").unwrap();
        assert!(library.toggle_group(keys) && library.toggle_group(mouse_group));
        assert!(library.toggle_member(keys, Element::Keyboard.into()));
        assert!(library.toggle_member(mouse_group, Element::Mouse.into()));
        let effect = SyncProfile {
            color: Rgb(211, 3, 5),
            ..base
        };
        library.active_mut().effects.insert(keys, effect);
        let frame = SyncFrame::new(base, library.effective_layout(), vec![], 0);
        let shown = Shown::sample(&desk(), &Moment::default(), Some(&frame));
        assert_eq!(shown.0[&BOARD].key(26), Some(effect.color));
        assert_eq!(shown.0[&mouse(1)].zones, [base.color; ZONES]);
        let mut zoned = equipped(&State {
            keyboard: Some(0x161a),
            ..Default::default()
        });
        light(&mut zoned, BOARD).known = true;
        let shown = Shown::sample(&zoned, &Moment::default(), Some(&frame));
        assert_eq!(shown.0[&BOARD].zones, [effect.color; 10]);
    }

    #[test]
    fn game_then_shared_desk_then_own_look_then_the_device_decide_about_colours() {
        let mut scene = desk();
        let now = Moment::default();
        let w = |shown: &Shown| shown.0.get(&BOARD).and_then(|frame| frame.key(26));
        assert_eq!(w(&Shown::sample(&scene, &now, None)), None);

        let (own, saved) = (Rgb(10, 20, 30), Rgb(40, 50, 60));
        let look = Look {
            lighting: solid_light(own),
            ..Default::default()
        };
        let key = lights_key(Element::Keyboard, "board");
        scene.refresh(&Looks::from([(key.clone(), look.clone())]));
        assert_eq!(w(&Shown::sample(&scene, &now, None)), Some(own));

        // Profil gry zasłania efekt, a pomalowane klawisze zostają.
        let mut painted = look.clone();
        painted.keys.insert(4, Rgb(9, 9, 9));
        scene.refresh(&Looks::from([(key, painted)]));
        light(&mut scene, BOARD).game = Some(solid_light(saved));
        let shown = Shown::sample(&scene, &now, None);
        assert_eq!(w(&shown), Some(saved));
        assert_eq!(shown.0[&BOARD].key(4), Some(Rgb(9, 9, 9)));

        let frame = solid(Layout::default());
        let mut synced = Shown::sample(&scene, &now, Some(&frame));
        assert_eq!(w(&synced), Some(frame.profile.color));
        let mut game = GameLights::default();
        game.keys.insert(26, Rgb(255, 0, 0));
        synced.apply_game(&scene, Some(&frame), &game);
        assert_eq!(w(&synced), Some(frame.profile.color));
        let mut local = Shown::sample(&scene, &now, None);
        local.apply_game(&scene, None, &game);
        assert_eq!(w(&local), Some(Rgb(255, 0, 0)));

        // Usunięty zapis oddaje światła urządzeniu.
        light(&mut scene, BOARD).game = None;
        scene.refresh(&Looks::new());
        assert_eq!(w(&Shown::sample(&scene, &now, None)), None);
    }

    #[test]
    fn painted_zones_cover_the_effect_of_a_mouse_and_a_pad() {
        let mut scene = desk();
        let red = Rgb(255, 0, 0);
        for id in [mouse(1), PAD] {
            for effect in [Effect::Solid, Effect::Desk] {
                let target = light(&mut scene, id);
                target.look.lighting = Lighting {
                    effect,
                    background: Rgb(0, 0, 9),
                    ..solid_light(Rgb(0, 0, 9))
                };
                target.look.zones.insert(1, red);
                let shown = Shown::sample(&scene, &Moment::default(), None);
                let zones = &shown.0[&id].zones;
                assert_eq!((zones[0], zones[1]), (Rgb(0, 0, 9), red), "{effect:?}");
            }
        }
    }

    #[test]
    fn a_keyboard_with_zones_gets_effects_shared_colours_and_games() {
        let mut scene = equipped(&State {
            keyboard: Some(0x161a),
            ..Default::default()
        });
        let own = Rgb(5, 6, 7);
        light(&mut scene, BOARD).look.lighting = solid_light(own);
        let now = Moment::default();
        let mut shown = Shown::sample(&scene, &now, None);
        assert_eq!(shown.0[&BOARD].zones, [own; 10]);
        let mut game = GameLights::default();
        let third = scene.lights[0].zone_keys[2];
        game.keys.insert(third, Rgb(255, 0, 0));
        shown.apply_game(&scene, None, &game);
        let zones = &shown.0[&BOARD].zones;
        assert_eq!((zones[1], zones[2]), (own, Rgb(255, 0, 0)));
        let frame = solid(Layout::default());
        let shown = Shown::sample(&scene, &now, Some(&frame));
        assert_eq!(shown.0[&BOARD].zones, [frame.profile.color; 10]);
    }

    #[test]
    fn idle_blackout_covers_factory_keys_but_leaves_factory_mice_and_pads() {
        let mut scene = desk();
        light(&mut scene, mouse(2)).look.lighting = solid_light(Rgb(9, 9, 9));
        let mut shown = Shown::sample(&scene, &Moment::default(), None);
        shown.sleep(&scene);
        assert!(
            shown.0[&BOARD]
                .keys
                .iter()
                .all(|(_, c)| *c == Rgb::default())
        );
        assert_eq!(shown.0[&mouse(2)].zones, [Rgb::default(); ZONES]);
        assert!(!shown.0.contains_key(&mouse(1)) && !shown.0.contains_key(&PAD));
        light(&mut scene, BOARD).known = false;
        let mut unknown = Shown::sample(&scene, &Moment::default(), None);
        unknown.sleep(&scene);
        assert!(!unknown.0.contains_key(&BOARD));
    }

    #[test]
    fn hidden_rival_keeps_local_background_and_input_while_the_other_is_synced() {
        let mut scene = desk();
        light(&mut scene, mouse(2)).look.lighting = Lighting {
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
        assert_eq!(shown.0[&mouse(1)].zones, [frame.profile.color; ZONES]);
        assert_eq!(shown.0[&mouse(2)].zones, [Rgb(60, 5, 10); ZONES]);
        let mut game = GameLights::default();
        let red = Rgb(255, 0, 0);
        game.keys.insert(26, red);
        game.zones[0] = Some(red);
        shown.apply_game(&scene, Some(&frame), &game);
        assert_eq!(shown.0[&mouse(1)].zones[0], frame.profile.color);
        assert_eq!(shown.0[&mouse(2)].zones[0], red);
        assert_eq!(shown.0[&BOARD].key(26), Some(frame.profile.color));
    }

    #[test]
    fn hiding_keyboard_and_pad_returns_local_effect_without_stopping_other_devices() {
        let mut scene = desk();
        let local = Lighting {
            effect: Effect::Desk,
            background: Rgb(90, 8, 70),
            brightness: 1.0,
            ..Default::default()
        };
        for id in [BOARD, PAD] {
            light(&mut scene, id).look.lighting = local.clone();
        }
        let mut layout = Layout::default();
        layout.set_visible(Element::Mousepad, true);
        let now = Moment::default();
        let frame = solid(layout.clone());
        let shown = Shown::sample(&scene, &now, Some(&frame));
        assert_eq!(shown.0[&PAD].zones, [frame.profile.color; 2]);
        assert_eq!(shown.0[&BOARD].key(26), Some(frame.profile.color));
        layout.set_visible(Element::Keyboard, false);
        layout.set_visible(Element::Mousepad, false);
        assert!(scene.on_map(&layout));
        let frame = solid(layout.clone());
        let shown = Shown::sample(&scene, &now, Some(&frame));
        assert_eq!(shown.0[&PAD].zones, [local.background; 2]);
        assert_eq!(shown.0[&BOARD].key(26), Some(local.background));
        assert_eq!(shown.0[&mouse(1)].zones[0], frame.profile.color);
        for id in [BOARD, PAD] {
            light(&mut scene, id).look = Look::default();
        }
        let factory = Shown::sample(&scene, &now, Some(&frame));
        assert!(!factory.0.contains_key(&BOARD) && !factory.0.contains_key(&PAD));
        layout.set_visible(Element::Mouse, false);
        assert!(!scene.on_map(&layout));
    }

    #[test]
    fn identical_rivals_get_independent_colors_and_restore_after_sync() {
        let mut state = State {
            mice: vec![rival(1), rival(2)],
            ..Default::default()
        };
        let mut scene = equipped(&state);
        let looks: Looks = [("mouse-1", Rgb(255, 0, 0)), ("mouse-2", Rgb(0, 255, 0))]
            .map(|(id, color)| {
                let look = Look {
                    lighting: solid_light(color),
                    ..Default::default()
                };
                (lights_key(Element::Mouse, id), look)
            })
            .into();
        scene.refresh(&looks);
        let now = Moment::default();
        let mut shown = Shown::sample(&scene, &now, None);
        assert_eq!(shown.0[&mouse(1)].zones, [Rgb(255, 0, 0); ZONES]);
        assert_eq!(shown.0[&mouse(2)].zones, [Rgb(0, 255, 0); ZONES]);
        let frame = solid(Layout::default());
        let synced = Shown::sample(&scene, &now, Some(&frame));
        assert_eq!(synced.0[&mouse(1)], synced.0[&mouse(2)]);
        assert_eq!(shown, Shown::sample(&scene, &now, None));
        state.mice.remove(0);
        shown.reconnect(&scene, &equipped(&state));
        assert_eq!(shown.0.keys().copied().collect::<Vec<_>>(), [mouse(2)]);
    }

    #[test]
    fn shared_wave_uses_each_rivals_own_position() {
        let scene = desk();
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "mouse-1", "Rival 5 #1");
        layout.assign(Element::Mouse, "mouse-2", "Rival 5 #2");
        let frame = shared(SyncMode::Rainbow, Rgb::default(), layout);
        let shown = Shown::sample(&scene, &Moment::default(), Some(&frame));
        assert_ne!(shown.0[&mouse(1)], shown.0[&mouse(2)]);
    }

    #[test]
    fn rival_game_zones_and_shared_wave_keep_left_and_right_separate() {
        let mut scene = desk();
        let zones = std::array::from_fn(|i| Some(Rgb(i as u8, 0, 0)));
        let mut base = [Rgb::default(); ZONES];
        light(&mut scene, mouse(1)).apply_game_zones(&mut base, &zones);
        assert_eq!(base.map(Some), zones);

        let frame = shared(SyncMode::Rainbow, Rgb::default(), Layout::default());
        let shown = Shown::sample(&scene, &Moment::default(), Some(&frame));
        for pair in shown.0[&mouse(1)].zones[1..9].chunks_exact(2) {
            assert_ne!(pair[0], pair[1]);
        }
    }

    #[test]
    fn switching_mouse_preserves_keyboard_release_and_unchanged_pad() {
        let before = desk();
        let mut shown = Shown::default();
        for light in &before.lights {
            shown.0.insert(light.id(), light.black());
        }
        let mut after = before.clone();
        after.lights.retain(|l| l.element != Element::Mouse);
        shown.reconnect(&before, &after);
        assert_eq!(shown.0.len(), 2);
        assert!(shown.0.contains_key(&BOARD) && shown.0.contains_key(&PAD));
        // Inny egzemplarz tego samego modelu zaczyna od nowa.
        let mut other = after.clone();
        light(&mut other, BOARD).instance = "other".into();
        shown.reconnect(&after, &other);
        assert_eq!(shown.0.keys().copied().collect::<Vec<_>>(), [PAD]);
    }

    #[test]
    fn shared_w_reaches_apex_7_tkl_and_rival_5_with_factory_effects() {
        let scene = desk();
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
        let rival = mice::find(mice::RIVAL_5).unwrap();
        let first = sample(0.0);
        let report = keyboard
            .colors(&first.0[&BOARD], keyboard.codes(None))
            .remove(0);
        assert_eq!(report.bytes[0], 0x3a);
        assert!(
            report.bytes[2..]
                .chunks_exact(4)
                .any(|led| led == [26, 255, 40, 0])
        );
        assert!(first.0[&mouse(1)].zones[0].0 < 20);
        let from = layout.keyboard(3.0, 2.0);
        let to = layout.strip(Element::Mouse, rival.spots()[0].y);
        let next = sample((to.x - from.x).hypot(to.y - from.y) / WAVE_SPEED);
        let reports = rival.colors(&next.0[&mouse(1)].zones, None);
        assert_eq!(reports[0].bytes[..6], [0x21, 0xff, 0x03, 255, 40, 0]);
        assert_eq!(Shown::sample(&scene, &moment, None), Shown::default());
    }

    #[test]
    fn rival_click_reaches_apex_w_in_both_local_and_shared_desk_reports() {
        let mut scene = desk();
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "mouse-1", "Rival 5 #1");
        layout.assign(Element::Mouse, "mouse-2", "Rival 5 #2");
        let clicked = layout.slots(Element::Mouse).next().unwrap();
        layout.move_to(clicked, 57., 26.);
        let origin = DeskInput::first_mouse(&layout).unwrap();
        let rival = mice::find(mice::RIVAL_5).unwrap();
        let wheel = layout.strip(clicked, rival.spots()[0].y);
        let wheel_arrival = (origin.x - wheel.x).hypot(origin.y - wheel.y) / WAVE_SPEED;
        let w = layout.keyboard(3., 2.);
        let arrival = (origin.x - w.x).hypot(origin.y - w.y) / WAVE_SPEED;
        let keyboard = keyboards::find(keyboards::APEX_7_TKL).unwrap();
        let own = Lighting {
            effect: Effect::Desk,
            brightness: 1.0,
            color: Rgb(255, 40, 0),
            background: Rgb(1, 2, 3),
            ..Default::default()
        };
        let profile = SyncProfile {
            enabled: true,
            brightness: own.brightness,
            color: own.color,
            background: own.background,
            ..Default::default()
        };
        for light in &mut scene.lights {
            light.look.lighting = own.clone();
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
            assert_eq!(first.0[&mouse(2)].zones[0], own.background);
            let reports = rival.colors(&first.0[&mouse(1)].zones, None);
            assert_eq!(reports[0].bytes[..6], [0x21, 0xff, 0x03, 255, 40, 0]);
            assert_eq!(first.0[&BOARD].key(26), Some(own.background));
            let keys = &sample(arrival).0[&BOARD];
            let report = keyboard.colors(keys, keyboard.codes(None)).remove(0);
            assert!(
                report.bytes[2..]
                    .chunks_exact(4)
                    .any(|led| led == [26, 255, 40, 0])
            );
        }
    }

    #[test]
    fn sync_needs_connected_trusted_devices_and_never_uses_persistent_lights() {
        assert!(!equipped(&State::default()).can_sync());
        let mut scene = desk();
        for light in &mut scene.lights {
            light.known = false;
        }
        assert!(!scene.can_sync());
        light(&mut scene, mouse(1)).look.lighting.effect = Effect::Solid;
        assert!(scene.can_sync());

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
        assert_eq!((scene.lights.len(), scene.lights[0].pid), (1, 0x150a));
        assert!(scene.can_sync());
    }
}
