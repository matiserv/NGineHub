//! Efekty świetlne rysowane na żywo na klawiaturze, myszy i podkładce.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::desk::{DeskInput, RIPPLE_LIFETIME, SyncClock, SyncFrame};
use ngine_core::layout::{Element, Layout, LayoutCache};
use ngine_core::lights::{
    Look, Looks, LooksCache, Shape, Spot, channels, is_moving, key as lights_key, outputs, paint,
    rates, watch,
};
use ngine_core::live::Frame;
use ngine_core::pacing::{Alarm, Pace};
use ngine_core::spectrum;
use steelngine_core::config::{Effect, Lighting, Rgb};
use steelngine_core::effects::{ZONES, nearest_zone};
use steelngine_core::keys::{KEYS, Key};
use steelngine_core::mice;
use steelngine_core::moment::{Input, Moment};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

use crate::devices::{keyboard, lamp, mouse, queue};
use crate::gamesense::{GameLights, GameSense};
use crate::system;

pub(crate) const FRAME: Duration = Duration::from_millis(33);
/// Klawiatury i podkładki na kablu przyjmują całą klatkę w kilka milisekund.
pub(crate) const WIRED_FRAME: Duration = Duration::from_millis(16);
pub(crate) const RIVAL_5_DESTINY: u16 = 0x183e;
/// Klawisze i dźwięk odczytujemy też między klatkami wolnej myszy, bo krótkie
/// naciśnięcie mogłoby zginąć.
const INPUT: Duration = Duration::from_millis(40);
/// Tak często sprawdzamy, czy ktoś wrócił do komputera z uśpionymi światłami.
const DOZE: Duration = Duration::from_millis(250);
/// Bez świateł i licznika klawiszy wątek czeka tylko na polecenia.
const FOREVER: Duration = Duration::from_secs(24 * 60 * 60);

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
            let look = looks.get(&light.key());
            if look != Some(&light.look) {
                light.look = look.cloned().unwrap_or_default();
            }
        }
    }

    fn can_sync(&self) -> bool {
        self.lights.iter().any(Light::sync)
    }

    fn consumers(
        &self,
        layout: &Layout,
        idle: bool,
        game: &mut Option<GameLights>,
    ) -> Option<bool> {
        if !self
            .lights
            .iter()
            .any(|light| light.takes_game(None) && !light.on_map(layout))
        {
            *game = None;
        }
        if idle && game.is_none() {
            return None;
        }
        self.lights
            .iter()
            .filter(|light| light.on_map(layout))
            .map(|light| layout.uses_global(light.element, Some(&light.instance)))
            .max()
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

    /// Klucz zapisanego wyglądu i pomiarów.
    fn key(&self) -> String {
        lights_key(self.element, &self.instance)
    }

    /// Przerwa między klatkami i najkrótsza, jaką znosi urządzenie.
    fn interval(&self) -> (Duration, Duration) {
        match (self.element, self.pid) {
            // 60 Hz tylko na życzenie. OpenRGB podaje, że mysz może zapisywać
            // kolory w swojej pamięci.
            (Element::Mouse, mice::RIVAL_5 | RIVAL_5_DESTINY) => (FRAME, WIRED_FRAME),
            (Element::Keyboard | Element::Mousepad, _) => (WIRED_FRAME, WIRED_FRAME),
            _ => (FRAME, FRAME),
        }
    }

    /// Tempo wybrane przez użytkownika, w granicach tego urządzenia.
    fn tune(&self, pace: &mut Pace) {
        let (usual, shortest) = self.interval();
        let rate = rates::current().rate(&self.key());
        pace.tune(rate.interval(shortest, usual), shortest);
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

    /// Czy obraz zmienia się sam. Ruch u sąsiada tego urządzenia nie dotyczy.
    fn moves(&self, frame: Option<&SyncFrame>, in_game: bool) -> bool {
        match frame.filter(|_| self.shared(frame)) {
            Some(frame) => {
                let own = frame.for_device(self.element, Some(&self.instance));
                own.profile.brightness > 0.0 && own.profile.animated()
            }
            None => in_game && self.takes_game(frame) || is_moving(self.lighting()),
        }
    }

    fn render(
        &self,
        moment: &Moment,
        shared: Option<&SyncFrame>,
        game: Option<&GameLights>,
        asleep: bool,
        was_lit: bool,
    ) -> Option<Frame> {
        if asleep {
            // Efekt fabryczny klawiatury wróci po oddaniu. W myszy i podkładce
            // nie umiemy go przywrócić, więc gasimy tylko własne kolory.
            let factory = self.element == Element::Keyboard && self.known;
            return (factory || was_lit || self.lighting().effect != Effect::Device)
                .then(|| self.black());
        }
        let base = self.colors(moment, shared);
        match game.filter(|_| self.takes_game(shared)) {
            Some(game) => self.with_game(base, game),
            None => base,
        }
    }

    fn colors(&self, moment: &Moment, shared: Option<&SyncFrame>) -> Option<Frame> {
        if let Some(frame) = shared.filter(|_| self.shared(shared)) {
            return Some(self.desk_colors(frame));
        }
        let game = self.game.as_ref().map(|lighting| Look {
            lighting: lighting.clone(),
            ..self.look.clone()
        });
        let look = game.as_ref().unwrap_or(&self.look);
        let mut colors = paint(moment, self.element, &self.shape, look)?;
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
        let tinted = light.tinted(spot.y, moment.time * ngine_core::tempo::turns(light.speed));
        moment.desk_color(at, &tinted).scale(light.brightness)
    }

    fn desk_colors(&self, frame: &SyncFrame) -> Frame {
        let light = frame.sampler(self.element, Some(&self.instance));
        let key = |key: &Key| light.key(key.x, key.row.into());
        let zone = |spot: &Spot| match self.element {
            Element::Mouse if on_side(spot) => light.point(spot.x, spot.y),
            Element::Mouse => light.strip(spot.y),
            _ => light.strip(spot.x),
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

    fn command(&self, frame: Option<Frame>, out: &Outputs) -> Result<bool, queue::Closed> {
        match self.element {
            Element::Keyboard => out.keyboard.send(match frame {
                Some(frame) => keyboard::Command::Colors(self.pid, frame),
                None => keyboard::Command::Release,
            }),
            Element::Mouse => out.mouse.send(match frame {
                Some(frame) => mouse::Command::Colors(self.session, frame.zones),
                None => mouse::Command::Release(self.session),
            }),
            _ => out.lamp.send(match frame {
                Some(frame) => lamp::Command::Colors(self.pid, frame.zones),
                None => lamp::Command::Release,
            }),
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
    pub keyboard: queue::Sender<keyboard::Command>,
    pub mouse: queue::Sender<mouse::Command>,
    pub lamp: queue::Sender<lamp::Command>,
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

    #[cfg(test)]
    fn sample(scene: &Scene, moment: &Moment, shared: Option<&SyncFrame>) -> Self {
        Self::render(scene, moment, shared, None, false)
    }

    #[cfg(test)]
    fn render(
        scene: &Scene,
        moment: &Moment,
        shared: Option<&SyncFrame>,
        game: Option<&GameLights>,
        asleep: bool,
    ) -> Self {
        let colors = |light: &Light| {
            Some((
                light.id(),
                light.render(moment, shared, game, asleep, false)?,
            ))
        };
        Self(scene.lights.iter().filter_map(colors).collect())
    }
}

/// Rytm jednego urządzenia.
struct Beat {
    pace: Pace,
    resume: u64,
    resend: bool,
    dropped: u64,
    /// Kolejność kanałów, w jakiej poszła ostatnia klatka.
    order: channels::Mapping,
    /// Coś mogło się zmienić od ostatniej klatki.
    stale: bool,
    /// Obraz zmienia się sam.
    moving: bool,
}

impl Beat {
    fn new(key: &str, light: &Light) -> Self {
        let mut pace = Pace::new(key);
        light.tune(&mut pace);
        Self {
            pace,
            resume: watch::resume_revision(),
            resend: false,
            dropped: 0,
            order: channels::Mapping::default(),
            stale: true,
            moving: false,
        }
    }

    /// Termin następnej klatki. Nieruchomy obraz go nie ma.
    fn next(&self, now: Instant) -> Option<Instant> {
        (self.stale || self.moving).then(|| self.pace.next().unwrap_or(now))
    }
}

/// Rytmy urządzeń według klucza świateł.
#[derive(Default)]
struct Beats(HashMap<String, Beat>);

impl Beats {
    /// Urządzenie, które zostało, zachowuje swoje terminy.
    fn follow(&mut self, scene: &Scene) {
        let mut old = std::mem::take(&mut self.0);
        let beats = scene.lights.iter().map(|light| {
            let key = light.key();
            let mut beat = old.remove(&key).unwrap_or_else(|| Beat::new(&key, light));
            light.tune(&mut beat.pace);
            (key, beat)
        });
        self.0 = beats.collect();
    }

    fn refresh(&mut self) {
        self.0.values_mut().for_each(|beat| beat.stale = true);
    }

    fn resumed(&mut self, revision: u64) {
        for beat in self.0.values_mut().filter(|beat| beat.resume != revision) {
            beat.resume = revision;
            beat.stale = true;
            beat.resend = true;
            beat.pace.restart();
        }
    }

    fn next(&self, now: Instant) -> Option<Instant> {
        self.0.values().filter_map(|beat| beat.next(now)).min()
    }

    fn is_moving(&self) -> bool {
        self.0.values().any(|beat| beat.moving)
    }

    /// Zmienione klatki dla urządzeń, którym minął termin. Pozostałe dostaną
    /// w swoim czasie nowsze.
    fn deliver(&mut self, scene: &Scene, moment: &Moment, shown: &mut Shown, turn: &Turn) {
        for light in &scene.lights {
            let (key, id) = (light.key(), light.id());
            let Some(beat) = self.0.get_mut(&key) else {
                continue;
            };
            if beat.next(turn.now).is_none_or(|at| at > turn.now) {
                continue;
            }
            beat.stale = false;
            beat.moving = !turn.asleep && light.moves(turn.shared, turn.game.is_some());
            // Próbkujemy dopiero po sprawdzeniu terminu konkretnej lampy.
            let mut frame = light.render(
                moment,
                turn.shared,
                turn.game,
                turn.asleep,
                shown.0.contains_key(&id),
            );
            if let Some(frame) = frame.as_mut().filter(|frame| !frame.zones.is_empty()) {
                turn.outputs.mask_native(&key, &mut frame.zones);
            }
            let order = turn.channels.mapping(light.element, &key);
            let reordered = frame.is_some() && order != beat.order;
            if (reordered || (beat.resend && frame.is_some()) || frame.as_ref() != shown.0.get(&id))
                && let Ok(replaced) = light.command(frame.clone(), turn.out)
            {
                if replaced {
                    beat.dropped += 1;
                    beat.pace.dropped(beat.dropped);
                }
                match frame {
                    Some(frame) => {
                        beat.pace.posted(turn.now);
                        shown.0.insert(id, frame);
                    }
                    None => drop(shown.0.remove(&id)),
                }
            }
            beat.resend = false;
            beat.order = order;
            // Wysyła osobny wątek, więc pracy tutaj prawie nie ma.
            beat.pace.finish(turn.now, turn.now, beat.moving);
        }
    }
}

/// Wszystko, od czego zależą klatki w jednym obrocie pętli.
struct Turn<'a> {
    now: Instant,
    shared: Option<&'a SyncFrame>,
    game: Option<&'a GameLights>,
    asleep: bool,
    channels: &'a channels::Settings,
    outputs: &'a outputs::Settings,
    out: &'a Outputs,
}

pub fn spawn(
    out: Outputs,
    games: Arc<Mutex<GameSense>>,
    typing: Arc<Typing>,
    scene: Scene,
) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, commands) = channel();
    let (relay, inbox) = channel();
    let alarm = Alarm::default();
    let waker = alarm.waker();
    // Czekanie na kanał kończy się z tyknięciem zegara Windows, a budzik jest
    // dokładny. Ten wątek tylko dzwoni po każdym poleceniu.
    thread::spawn(move || {
        for command in commands {
            if relay.send(command).is_err() {
                return;
            }
            waker.wake();
        }
        drop(relay);
        waker.wake();
    });
    let thread = thread::spawn(move || run(&inbox, &alarm, &out, &games, &typing, scene));
    (tx, thread)
}

fn run(
    commands: &Receiver<Command>,
    alarm: &Alarm,
    out: &Outputs,
    games: &Mutex<GameSense>,
    typing: &Typing,
    mut scene: Scene,
) {
    watch::subscribe(alarm);
    let mut moment = Moment::default();
    let mut looks = LooksCache::default();
    let mut layout = LayoutCache::default();
    let mut clock: Option<SyncClock> = None;
    let mut desk_input: Option<DeskInput> = None;
    let mut shown = Shown::default();
    let mut beats = Beats::default();
    beats.follow(&scene);
    let mut last = Instant::now();
    let mut checks = watch::Checks::new(last);
    let mut asleep = false;
    loop {
        loop {
            match commands.try_recv() {
                Ok(Command::Scene(new)) => {
                    shown.reconnect(&scene, &new);
                    scene = *new;
                    beats.follow(&scene);
                }
                Ok(Command::MouseAwake(session)) => {
                    shown.0.remove(&(Element::Mouse, session));
                }
                Ok(Command::Wake) => {}
                Ok(Command::Quit) | Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => break,
            }
            beats.refresh();
        }
        let now = Instant::now();
        let passed = (now - last).as_secs_f32();
        last = now;
        beats.resumed(watch::resume_revision());
        if checks.is_due(now) {
            beats.follow(&scene);
            beats.refresh();
        }
        if !scene.lights.is_empty() {
            scene.refresh(looks.current());
        }
        // Zdarzenia gry podtrzymują światła wyłącznie na urządzeniach,
        // których nie przejęła wspólna mapa.
        let mut game = scene
            .uses_local_game(None)
            .then(|| games.lock().unwrap().lights(now))
            .flatten();
        let left = (scene.sleep > 0 && !scene.lights.is_empty()).then(|| {
            let limit = Duration::from_secs(u64::from(scene.sleep) * 60);
            limit.saturating_sub(system::idle())
        });
        let idle = left == Some(Duration::ZERO);
        let synced = if scene.can_sync() && (!idle || game.is_some()) {
            clock
                .get_or_insert_default()
                .frame_when(|layout, _| scene.consumers(layout, idle, &mut game))
        } else {
            clock = None;
            None
        };
        let shared = synced.as_ref();
        let left = left.filter(|_| game.is_none());
        if asleep != (left == Some(Duration::ZERO)) {
            asleep = !asleep;
            beats.refresh();
        }
        let desk = !asleep
            && scene
                .local(shared)
                .any(|l| l.effect == Effect::Desk && l.brightness > 0.0);
        if desk {
            moment.refresh_layout(&mut layout);
            let input = desk_input.get_or_insert_default();
            let mut pulses = moment.desk.take().unwrap_or_default();
            input.sample_into(&moment.layout, &mut pulses);
            pulses.retain(|event| event.age < RIPPLE_LIFETIME);
            moment.desk = Some(pulses);
        } else {
            desk_input = None;
            moment.desk = None;
        }
        // Biurko dostaje impulsy z rdzenia. Odczytu stanu przytrzymanych
        // klawiszy potrzebują tylko pozostałe efekty i licznik pisania.
        let watched = scene.count_keys
            || !asleep
                && scene
                    .local(shared)
                    .any(|l| l.effect != Effect::Desk && l.effect.needs_keys());
        let down = |vk: u16| watched && unsafe { GetAsyncKeyState(vk as i32) } < 0;
        let dancing = |l: &Lighting| l.effect.needs_sound() && l.brightness > 0.0;
        let mut bands = std::mem::take(&mut moment.spectrum);
        bands.clear();
        if !asleep && scene.local(shared).any(dancing) {
            spectrum::bands_into(&mut bands);
        }
        moment.step(
            if desk { passed } else { passed.min(0.2) },
            Input {
                down: |key: &Key| key.vk != 0 && down(key.vk),
                // Lewy, prawy, środkowy i dwa boczne przyciski myszy.
                click: [1, 2, 4, 5, 6].into_iter().any(down),
                spectrum: bands,
                cooling: scene.cooling(),
            },
        );
        typing.keys.store(moment.count, Relaxed);
        typing.pace.store(moment.pace() as u32, Relaxed);

        if beats.next(now).is_some_and(|at| at <= now) {
            let turn = Turn {
                now,
                shared,
                game: game.as_ref(),
                asleep,
                channels: &channels::current(),
                outputs: &outputs::current(),
                out,
            };
            beats.deliver(&scene, &moment, &mut shown, &turn);
        }
        if let (Some(clock), Some(frame)) = (&mut clock, synced) {
            clock.recycle(frame);
        }
        let until = [
            beats.next(now),
            (scene.count_keys || beats.is_moving()).then(|| now + INPUT),
            (!scene.lights.is_empty()).then(|| checks.next(now)),
            // Uśpione światła budzi klawisz albo mysz, a o tym nikt nie powie.
            left.map(|left| now + if asleep { DOZE } else { left }),
        ];
        alarm.wait(
            until
                .into_iter()
                .flatten()
                .fold(now + FOREVER, Instant::min),
        );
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

    /// Strona urządzeń: polecenia, które do nich dotarły.
    struct Wires {
        keyboard: queue::Receiver<keyboard::Command>,
        mouse: queue::Receiver<mouse::Command>,
        lamp: queue::Receiver<lamp::Command>,
        counts: [usize; 3],
    }

    impl Wires {
        fn new() -> (Outputs, Self) {
            let (keyboard, a) = queue::channel();
            let (mouse, b) = queue::channel();
            let (lamp, c) = queue::channel();
            let out = Outputs {
                keyboard,
                mouse,
                lamp,
            };
            let wires = Self {
                keyboard: a,
                mouse: b,
                lamp: c,
                counts: [0; 3],
            };
            (out, wires)
        }

        /// Ile poleceń dostała klawiatura, pierwsza mysz i podkładka.
        fn count(&mut self) -> [usize; 3] {
            std::mem::take(&mut self.counts)
        }

        fn collect(&mut self) {
            let first = |command: &mouse::Command| matches!(command, mouse::Command::Colors(1, _));
            self.counts[0] += self.keyboard.try_iter().count();
            self.counts[1] += self.mouse.try_iter().filter(first).count();
            self.counts[2] += self.lamp.try_iter().count();
        }
    }

    /// Wątek świateł z udawanym zegarem i urządzeniami.
    struct Stage {
        scene: Scene,
        beats: Beats,
        shown: Shown,
        start: Instant,
        out: Outputs,
        wires: Wires,
        channels: channels::Settings,
        asleep: bool,
    }

    impl Stage {
        /// Każdy test ma własne egzemplarze, bo pomiary są wspólne dla procesu.
        fn new(name: &str) -> Self {
            let mut scene = desk();
            for light in &mut scene.lights {
                light.instance = format!("{name}/{}", light.instance);
            }
            let mut beats = Beats::default();
            beats.follow(&scene);
            let (out, wires) = Wires::new();
            Self {
                scene,
                beats,
                shown: Shown::default(),
                start: Instant::now(),
                out,
                wires,
                channels: Default::default(),
                asleep: false,
            }
        }

        fn turn(&mut self, shared: Option<&SyncFrame>, millis: u64) {
            let turn = Turn {
                now: self.start + Duration::from_millis(millis),
                shared,
                game: None,
                asleep: self.asleep,
                channels: &self.channels,
                outputs: &Default::default(),
                out: &self.out,
            };
            self.beats
                .deliver(&self.scene, &Moment::default(), &mut self.shown, &turn);
            self.wires.collect();
        }

        /// Termin następnej klatki w milisekundach od początku.
        fn next(&self, millis: u64) -> Option<u64> {
            let next = self
                .beats
                .next(self.start + Duration::from_millis(millis))?;
            Some((next - self.start).as_millis() as u64)
        }
    }

    #[test]
    fn every_device_has_its_own_deadlines_and_a_still_one_none() {
        let mut stage = Stage::new("rhythm");
        let mut layout = Layout::default();
        // Podkładka poza mapą świeci własnym, stałym kolorem.
        layout.set_visible(Element::Mousepad, false);
        light(&mut stage.scene, PAD).look.lighting = solid_light(Rgb(1, 2, 3));
        let profile = shared(SyncMode::Rainbow, Rgb::default(), layout.clone()).profile;
        let mut now = 0;
        while now <= 3300 {
            let frame = SyncFrame::new(profile, layout.clone(), vec![], now);
            stage.turn(Some(&frame), now);
            now = stage.next(now).unwrap();
        }
        // Klawiatura co 16 ms, Rival 5 co 33 ms.
        assert_eq!(stage.wires.count(), [207, 101, 1]);
        assert!(!stage.beats.0[&light(&mut stage.scene, PAD).key()].moving);
        let stats = ngine_core::pacing::stats();
        let rival = stats.iter().find(|s| s.device == "mouse/rhythm/mouse-1");
        assert_eq!(rival.unwrap().shortest, 16_000);
    }

    #[test]
    fn allocation_budget_for_mixed_keyboard_and_mouse_deadlines() {
        let mut stage = Stage::new("memory");
        let mut layout = Layout::default();
        layout.set_visible(Element::Mousepad, false);
        light(&mut stage.scene, PAD).look.lighting = solid_light(Rgb(1, 2, 3));
        let profile = shared(SyncMode::Rainbow, Rgb::default(), layout.clone()).profile;
        let mut tick = |millis| {
            let frame = SyncFrame::new(profile, layout.clone(), vec![], millis);
            stage.turn(Some(&frame), millis);
            stage.next(millis).unwrap()
        };
        let mut now = tick(0);
        let mut calls = 0;
        let mut bytes = 0;
        let mut peak = 0;
        let mut mouse_peak = 0;
        let mut turns = 0;
        while now <= 3300 {
            let keyboard = now % 16 == 0;
            let (n, size) = crate::memory::measure(|| now = tick(now));
            calls += n;
            bytes += size;
            peak = peak.max(size);
            if !keyboard {
                mouse_peak = mouse_peak.max(size);
            }
            turns += 1;
        }
        eprintln!(
            "Steel 16/33 ms: {turns} turns, {calls} allocations, {bytes} bytes, peak {peak}, mouse-only {mouse_peak}"
        );
        assert_eq!(stage.wires.count(), [207, 101, 1]);
        assert_eq!(turns, 300);
        assert!(calls <= 30 * turns && bytes <= 2_048 * turns as usize && peak <= 4_096);
        assert!(mouse_peak > 0 && mouse_peak < peak);
    }

    #[test]
    fn a_flood_of_game_events_does_not_exceed_the_rate_of_the_device() {
        let mut stage = Stage::new("flood");
        for millis in 0..=990 {
            // Każde zdarzenie zmienia kolor.
            let color = Rgb((millis % 251) as u8, (millis / 251) as u8, 9);
            for id in [BOARD, mouse(1), PAD] {
                light(&mut stage.scene, id).look.lighting = solid_light(color);
            }
            stage.beats.refresh();
            stage.turn(None, millis);
        }
        assert_eq!(stage.wires.count(), [62, 31, 62]);
        // Ostatni kolor nie przepada, tylko czeka na swój termin.
        let last = Rgb(200, 100, 9);
        light(&mut stage.scene, mouse(1)).look.lighting = solid_light(last);
        stage.beats.refresh();
        stage.turn(None, 995);
        assert_eq!(stage.wires.count()[1], 0);
        stage.turn(None, 1100);
        assert_eq!(stage.shown.0[&mouse(1)].zones, [last; ZONES]);
        assert_eq!(stage.next(1100), None);
    }

    #[test]
    fn resume_but_not_refresh_requeues_each_static_colour_once() {
        let mut stage = Stage::new("resume");
        let frame = solid(Layout::default());
        stage.turn(Some(&frame), 0);
        let first = stage.wires.count();
        assert_eq!(first[0], 1);
        assert_eq!(first[1], 1);
        stage.beats.refresh();
        stage.turn(Some(&frame), 1000);
        assert_eq!(stage.wires.count(), [0; 3]);
        let revision = watch::resume_revision() + 1;
        stage.beats.resumed(revision);
        stage.turn(Some(&frame), 1001);
        assert_eq!(stage.wires.count(), first);
        stage.beats.resumed(revision);
        stage.turn(Some(&frame), 2000);
        assert_eq!(stage.wires.count(), [0; 3]);
        let stats = ngine_core::pacing::stats();
        let mouse = stats
            .iter()
            .find(|s| s.device == "mouse/resume/mouse-1")
            .unwrap();
        assert_eq!((mouse.posted, mouse.frames), (2, 0));
    }

    #[test]
    fn sleeping_lights_go_dark_once_and_come_back_after_a_key() {
        let mut stage = Stage::new("sleep");
        let rainbow = Lighting {
            effect: Effect::Cycle,
            ..solid_light(Rgb(9, 9, 9))
        };
        light(&mut stage.scene, BOARD).look.lighting = rainbow;
        stage.turn(None, 0);
        assert_eq!(stage.next(0), Some(16));
        stage.asleep = true;
        stage.beats.refresh();
        stage.turn(None, 200);
        assert_eq!(stage.shown.0[&BOARD].key(26), Some(Rgb::default()));
        assert_eq!(stage.next(200), None);
        assert_eq!(stage.wires.count(), [2, 0, 0]);
        stage.asleep = false;
        stage.beats.refresh();
        stage.turn(None, 5000);
        assert_ne!(stage.shown.0[&BOARD].key(26), Some(Rgb::default()));
        assert!(stage.beats.is_moving());
    }

    #[test]
    fn a_new_channel_order_resends_the_still_colour_only_to_that_device() {
        let mut stage = Stage::new("order");
        for id in [BOARD, PAD] {
            light(&mut stage.scene, id).look.lighting = solid_light(Rgb(1, 2, 3));
        }
        stage.turn(None, 0);
        assert_eq!(stage.wires.count(), [1, 0, 1]);
        let key = light(&mut stage.scene, PAD).key();
        stage.channels.set(&key, None, Some(channels::Order::Grb));
        for millis in [1000, 2000] {
            stage.beats.refresh();
            stage.turn(None, millis);
        }
        assert_eq!(stage.wires.count(), [0, 0, 1]);
    }

    #[test]
    fn a_reconnected_device_keeps_its_deadline_and_a_new_one_starts_at_once() {
        let mut stage = Stage::new("follow");
        light(&mut stage.scene, BOARD).look.lighting = solid_light(Rgb(1, 2, 3));
        stage.turn(None, 0);
        let mut scene = stage.scene.clone();
        light(&mut scene, mouse(2)).instance = "follow/new".into();
        stage.beats.follow(&scene);
        assert_eq!(stage.beats.0.len(), scene.lights.len());
        let next = |id| {
            let key = light(&mut scene.clone(), id).key();
            stage.beats.0[&key].pace.next()
        };
        assert_eq!(next(BOARD), Some(stage.start + WIRED_FRAME));
        assert_eq!(next(mouse(2)), None);
    }

    #[test]
    fn a_resting_thread_quits_at_once() {
        let (out, _wires) = Wires::new();
        let nothing = equipped(&State::default());
        let (tx, thread) = spawn(out, Arc::default(), Arc::default(), nothing);
        thread::sleep(Duration::from_millis(50));
        let start = Instant::now();
        tx.send(Command::Quit).unwrap();
        thread.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(5));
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
        let mut scene = desk();
        let mut game = Some(GameLights::default());
        assert_eq!(scene.consumers(&frame.layout, true, &mut game), None);
        assert!(game.is_none());
        assert_eq!(scene.consumers(&frame.layout, false, &mut game), Some(true));
        scene
            .lights
            .retain(|light| light.element == Element::Keyboard);
        assert_eq!(
            scene.consumers(&frame.layout, false, &mut game),
            Some(false)
        );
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
        synced = Shown::render(&scene, &now, Some(&frame), Some(&game), false);
        assert_eq!(w(&synced), Some(frame.profile.color));
        let local = Shown::render(&scene, &now, None, Some(&game), false);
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
        shown = Shown::render(&scene, &now, None, Some(&game), false);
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
        let shown = Shown::render(&scene, &Moment::default(), None, None, true);
        assert!(
            shown.0[&BOARD]
                .keys
                .iter()
                .all(|(_, c)| *c == Rgb::default())
        );
        assert_eq!(shown.0[&mouse(2)].zones, [Rgb::default(); ZONES]);
        assert!(!shown.0.contains_key(&mouse(1)) && !shown.0.contains_key(&PAD));
        light(&mut scene, BOARD).known = false;
        let unknown = Shown::render(&scene, &Moment::default(), None, None, true);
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
        assert!(scene.local(Some(&frame)).any(is_moving));
        assert!(scene.local(Some(&frame)).any(|l| l.effect.needs_keys()));
        assert!(scene.uses_local_game(Some(&frame)));
        let mut shown = Shown::sample(&scene, &Moment::default(), Some(&frame));
        assert_eq!(shown.0[&mouse(1)].zones, [frame.profile.color; ZONES]);
        assert_eq!(shown.0[&mouse(2)].zones, [Rgb(60, 5, 10); ZONES]);
        let mut game = GameLights::default();
        let red = Rgb(255, 0, 0);
        game.keys.insert(26, red);
        game.zones[0] = Some(red);
        shown = Shown::render(&scene, &Moment::default(), Some(&frame), Some(&game), false);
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
        assert_eq!(scene.consumers(&layout, false, &mut None), Some(true));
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
        assert_eq!(scene.consumers(&layout, false, &mut None), None);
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
        for pair in shown.0[&mouse(1)].zones[1..9].as_chunks::<2>().0 {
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
                .as_chunks::<4>()
                .0
                .contains(&[26, 255, 40, 0])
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
                    .as_chunks::<4>()
                    .0
                    .contains(&[26, 255, 40, 0])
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
