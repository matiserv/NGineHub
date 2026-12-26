//! Wątek myszy, klawiatur, słuchawek i reszty urządzeń z HID++.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::Result;
use lifengine_core::config::{Action, Macro, Profile};
use lifengine_core::gadget::{Dpi, Gadget, GadgetSettings};
use lifengine_core::lights;
use lifengine_core::onboard::Onboard;
use lifengine_core::{OnboardOrder, Reading, Update};
use lifengine_device::gadget::{Session, Talk};
use lifengine_device::hidpp::{Channel, Line, Port, ports};
use ngine_core::desk::{SyncClock, SyncFrame};
use ngine_core::keys::{KEYS, width};
use ngine_core::layout::{Element, Layout};
use ngine_core::lights::{Look, LooksCache, Renderer, Shape, channels};
use ngine_core::live::{Frame, Publisher};

use crate::app::Event;
use crate::copies;
use crate::input::{Input, Presses};

/// Jak często sprawdzamy, co jest podłączone do USB.
const LOOK: Duration = Duration::from_secs(2);
/// Jak często pytamy, czy urządzenia bezprzewodowe się obudziły albo zasnęły.
const PING: Duration = Duration::from_secs(5);
const BATTERY: Duration = Duration::from_secs(60);
const FRAME: Duration = Duration::from_millis(40);

type Settings = BTreeMap<String, GadgetSettings>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Full,
    Lights,
}

enum Order {
    Set(Settings, Vec<Macro>),
    Onboard(String, u64, OnboardOrder),
    /// Numer pytania, identyfikator USB i adres odpowiedzi.
    Read(u64, String, Sender<Update>),
}

/// Zlecenie zapisu do pamięci nie może przeżyć ponownego podłączenia.
fn next_connection() -> u64 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    (u64::from(std::process::id()) << 32) | u64::from(NEXT.fetch_add(1, Relaxed))
}

pub struct Gadgets {
    orders: Option<Sender<Order>>,
    stopping: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Gadgets {
    pub fn new(events: Sender<Event>) -> Self {
        Self::spawn(events, Mode::Full)
    }

    pub fn lights(events: Sender<Event>) -> Self {
        Self::spawn(events, Mode::Lights)
    }

    fn spawn(events: Sender<Event>, mode: Mode) -> Self {
        let (orders, inbox) = channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = stopping.clone();
        let thread = thread::spawn(move || Worker::new(events, mode, stop).run(&inbox));
        Self {
            orders: Some(orders),
            stopping,
            thread: Some(thread),
        }
    }

    pub fn set(&self, settings: Settings, macros: Vec<Macro>) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(Order::Set(settings, macros));
        }
    }

    pub fn onboard(&self, gadget: String, connection: u64, order: OnboardOrder) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(Order::Onboard(gadget, connection, order));
        }
    }

    pub fn read(&self, question: u64, instance: String, answer: Sender<Update>) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(Order::Read(question, instance, answer));
        }
    }
}

impl Drop for Gadgets {
    fn drop(&mut self) {
        self.stopping.store(true, Relaxed);
        self.orders = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Otwarte gniazdo i urządzenia, które w nim odpowiadają.
struct Open {
    port: Port,
    channel: Rc<Channel>,
    lines: Vec<Line>,
    active: Vec<Active>,
    reopen: bool,
}

struct Active {
    session: Session<Line>,
    light: Option<Light>,
    controls: Option<(Input, Presses)>,
    /// Ustawienia tego urządzenia i przypisania z wybranego zestawu.
    wanted: GadgetSettings,
    profile: Profile,
    held: u32,
    /// Przycisk trzymający czułość i ta sprzed jego wciśnięcia.
    aim: Option<(u32, u16)>,
}

/// Diody jednego urządzenia i podgląd, z którego korzysta panel.
struct Light {
    element: Element,
    shape: Shape,
    /// Klucz zapisanego wyglądu i podglądu na żywo.
    key: String,
    preview: Publisher,
}

impl Light {
    fn new(gadget: &Gadget) -> Option<Self> {
        let (element, shape) = lights::shape(gadget)?;
        let key = lights::key(gadget)?;
        Some(Self {
            element,
            shape,
            preview: Publisher::new(&key),
            key,
        })
    }
}

/// Czy wspólne światła biurka obejmują ten egzemplarz. Dwie myszy tego samego
/// modelu mogą mieć różne ustawienia, a pusty identyfikator oznacza każdą.
fn shares(element: Element, gadget: &Gadget, layout: &Layout) -> bool {
    layout.includes(element, instance(gadget))
}

fn instance(gadget: &Gadget) -> Option<&str> {
    (!gadget.instance.is_empty()).then_some(gadget.instance.as_str())
}

/// Wspólna klatka biurka w miejscach, w których leżą diody. `None`, gdy
/// urządzenie nie bierze w niej udziału.
fn shared_frame(
    sync: &SyncFrame,
    element: Element,
    shape: &Shape,
    gadget: &Gadget,
) -> Option<Frame> {
    if !shares(element, gadget, &sync.layout) {
        return None;
    }
    let at = |x, y| sync.instance_point(element, instance(gadget), x, y);
    Some(match shape {
        Shape::Keys { full } => {
            let keys = KEYS.iter().filter(|key| *full || !key.is_numpad());
            let place = |x: f32, row: u8| at(x / width(*full), f32::from(row) / 5.0);
            Frame {
                keys: keys.map(|key| (key.hid, place(key.x, key.row))).collect(),
                ..Default::default()
            }
        }
        lit => Frame {
            zones: lit.spots().iter().map(|spot| at(spot.x, spot.y)).collect(),
            ..Default::default()
        },
    })
}

struct Worker {
    events: Sender<Event>,
    mode: Mode,
    stopping: Arc<AtomicBool>,
    settings: Settings,
    macros: Vec<Macro>,
    /// Wszystko, co widać na USB, także to bez HID++.
    seen: Vec<Port>,
    open: Vec<Open>,
    told: Vec<Gadget>,
    looks: LooksCache,
    renderer: Renderer,
    clock: Option<SyncClock>,
}

impl Worker {
    fn new(events: Sender<Event>, mode: Mode, stopping: Arc<AtomicBool>) -> Self {
        Self {
            events,
            mode,
            stopping,
            settings: Settings::new(),
            macros: Vec::new(),
            seen: Vec::new(),
            open: Vec::new(),
            told: Vec::new(),
            looks: LooksCache::default(),
            renderer: Renderer::default(),
            clock: None,
        }
    }

    fn run(&mut self, orders: &Receiver<Order>) {
        let (mut looked, mut pinged, mut measured) = (None, Instant::now(), Instant::now());
        let mut next_frame = Instant::now();
        let mut pending = None;
        loop {
            // Podczas przeciągania suwaka liczy się tylko ostatnia zmiana.
            let mut latest = None;
            let quit = loop {
                match pending.take().map_or_else(|| orders.try_recv(), Ok) {
                    Ok(_) if self.mode == Mode::Lights => continue,
                    Ok(Order::Set(settings, macros)) => latest = Some((settings, macros)),
                    Ok(Order::Onboard(gadget, connection, order)) => {
                        // Przed zapisem pamięci obowiązuje już ostatnia zmiana trybu.
                        if let Some((settings, macros)) = latest.take() {
                            self.change(settings, macros);
                        }
                        self.onboard(&gadget, connection, order);
                    }
                    Ok(Order::Read(question, instance, answer)) => {
                        if let Some((settings, macros)) = latest.take() {
                            self.change(settings, macros);
                        }
                        let reading = self.read(&instance).map(Box::new);
                        // Kto pytał, może zaraz coś zmienić, a silnik przyjmie
                        // to tylko dla urządzenia, które już ma na liście.
                        self.tell();
                        let _ = answer.send(Update::Reading(question, reading));
                    }
                    Err(error) => break error == TryRecvError::Disconnected,
                }
            };
            if quit {
                break;
            }
            if let Some((settings, macros)) = latest {
                self.change(settings, macros);
                next_frame = Instant::now();
            }
            if looked.is_none_or(|at: Instant| at.elapsed() >= LOOK) {
                if self.look() {
                    pinged = Instant::now();
                    next_frame = Instant::now();
                }
                looked = Some(Instant::now());
            }
            if pinged.elapsed() >= PING {
                self.ping();
                pinged = Instant::now();
                next_frame = Instant::now();
            }
            if self.stopping.load(Relaxed) {
                break;
            }
            if self.mode == Mode::Full && measured.elapsed() >= BATTERY {
                for active in self.active() {
                    if let Ok(battery) = active.session.battery() {
                        active.session.gadget.battery = battery;
                    }
                }
                measured = Instant::now();
            }
            let listening = self.mode == Mode::Full && self.listen();
            if next_frame <= Instant::now() {
                let interval = self.draw();
                next_frame = Instant::now() + interval;
            }
            self.tell();
            if !listening {
                let wait = looked
                    .map_or(LOOK, |at| LOOK.saturating_sub(at.elapsed()))
                    .min(next_frame.saturating_duration_since(Instant::now()))
                    .min(PING.saturating_sub(pinged.elapsed()))
                    .min(if self.mode == Mode::Full {
                        BATTERY.saturating_sub(measured.elapsed())
                    } else {
                        LOOK
                    });
                match orders.recv_timeout(wait) {
                    Ok(order) => pending = Some(order),
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
        }
        for active in self.active() {
            let _ = active.session.release();
        }
    }

    fn active(&mut self) -> impl Iterator<Item = &mut Active> {
        self.open.iter_mut().flat_map(|open| &mut open.active)
    }

    /// Wysyła klatkę każdemu urządzeniu, które przyjmuje kolory. Wspólne światła
    /// biurka mają pierwszeństwo przed własnym wyglądem, a bez obu urządzenie
    /// świeci samo. Zwraca przerwę do następnej klatki.
    fn draw(&mut self) -> Duration {
        let started = Instant::now();
        let active = self.open.iter_mut().flat_map(|open| &mut open.active);
        let mut lit: Vec<(&mut Session<Line>, &mut Light, Look)> = Vec::new();
        for Active { session, light, .. } in active {
            let Some(light) = light else { continue };
            if session.can_sync() {
                let look = self.looks.get(&light.key);
                lit.push((session, light, look));
            } else {
                light.preview.publish(&Frame::default());
            }
        }
        if lit.is_empty() {
            self.clock = None;
            // Bez odbiorców nie słuchamy dźwięku ani klawiszy.
            self.renderer.step(std::iter::empty());
            return LOOK;
        }
        // Po usunięciu ostatniego urządzenia z mapy nie mierzymy dźwięku
        // ani nie śledzimy klawiszy, nawet jeśli synchronizacja jest włączona.
        let sync = self.clock.get_or_insert_default().frame_if(|layout| {
            let mut lit = lit.iter();
            lit.any(|(session, light, _)| shares(light.element, &session.gadget, layout))
        });
        let shared: Vec<Option<Frame>> = lit
            .iter()
            .map(|(session, light, _)| {
                let sync = sync.as_ref()?;
                shared_frame(sync, light.element, &light.shape, &session.gadget)
            })
            .collect();
        let own = lit.iter().zip(&shared);
        let own = own.filter(|(_, shared)| shared.is_none());
        let own = own.map(|((.., look), _)| &look.lighting);
        self.renderer.step(own.clone());
        let mut delay = Renderer::delay(own);
        if shared.iter().any(Option::is_some) && sync.as_ref().is_some_and(SyncFrame::animated) {
            delay = FRAME;
        }
        let channels = channels::current();
        for ((session, light, look), shared) in lit.into_iter().zip(shared) {
            let (element, shape) = (light.element, &light.shape);
            let mut frame = shared.or_else(|| self.renderer.paint(element, shape, &look));
            if let Some(f) = &mut frame {
                ngine_core::lights::outputs::current().mask_native(&light.key, &mut f.zones);
            }
            let wire = frame
                .as_ref()
                .map(|f| channels.mapping(element, &light.key).frame(f));
            let shown = session.show_frame(wire.as_deref());
            let frame = frame.filter(|_| shown).unwrap_or_default();
            light.preview.publish(&frame);
        }
        // Wolne łącze dostaje tyle czasu na przyciski, ile zajęła mu klatka.
        delay.max(started.elapsed())
    }

    fn change(&mut self, settings: Settings, macros: Vec<Macro>) {
        if self.settings == settings && self.macros == macros {
            return;
        }
        let macros_changed = self.macros != macros;
        let previous = std::mem::replace(&mut self.settings, settings);
        self.macros = macros;
        let (settings, macros) = (&self.settings, &self.macros);
        for active in self.open.iter_mut().flat_map(|open| &mut open.active) {
            let gadget = &active.session.gadget;
            if (macros_changed || previous.get(&gadget.id) != settings.get(&gadget.id))
                && (!active.session.talk().wireless() || active.session.alive())
            {
                active.apply(settings, macros);
            }
        }
    }

    /// Zmienia pamięć urządzenia, a potem wraca do ustawień z programu.
    fn onboard(&mut self, gadget: &str, connection: u64, order: OnboardOrder) {
        let (settings, macros) = (&self.settings, &self.macros);
        let mut matching = self
            .open
            .iter_mut()
            .flat_map(|open| &mut open.active)
            .filter(|active| active.session.gadget.id == gadget);
        let Some(active) = matching.next() else {
            return;
        };
        if matching.next().is_some() {
            active.session.gadget.error = Some(ngine_core::t!("life.error.duplicate").into());
            return;
        }
        if active.session.gadget.connection != connection || !active.session.alive() {
            return;
        }
        let result = active.onboard(order);
        active.apply(settings, macros);
        if let Err(error) = result {
            active.session.gadget.error = Some(format!("{error:#}"));
        }
    }

    /// Pyta urządzenie od nowa. Dwóch o tym samym identyfikatorze nie
    /// rozróżnimy, więc wtedy nie odpowiadamy za żadne.
    fn read(&mut self, instance: &str) -> Option<Reading> {
        let mut matching = self
            .active()
            .filter(|active| active.session.gadget.instance == instance);
        let active = matching.next()?;
        if matching.next().is_some() || !active.session.alive() {
            return None;
        }
        active.session.refresh();
        active.session.refresh_memory();
        active.note_copies();
        Some(Reading {
            gadget: active.session.gadget.clone(),
            settings: active.wanted.clone(),
        })
    }

    /// Zauważa podłączone i odłączone urządzenia.
    fn look(&mut self) -> bool {
        let ports = ports();
        if ports == self.seen {
            return false;
        }
        self.open.retain(|open| ports.contains(&open.port));
        for port in ports.iter().filter(|port| !self.seen.contains(port)) {
            if let Some(channel) = Channel::open(port).map(Rc::new) {
                let lines = Line::all(port, &channel);
                self.open.push(Open {
                    port: port.clone(),
                    channel,
                    lines,
                    active: Vec::new(),
                    reopen: false,
                });
            }
        }
        self.seen = ports;
        self.ping();
        true
    }

    /// Uśpione urządzenie znika, a obudzone dostaje ustawienia od nowa.
    fn ping(&mut self) {
        for open in &mut self.open {
            if self.stopping.load(Relaxed) {
                return;
            }
            let had_devices = !open.active.is_empty();
            open.active.retain(|active| active.session.alive());
            for active in &mut open.active {
                active.session.retry_lights();
            }
            // Szybkie wypięcie i wpięcie może nie zmienić listy ścieżek
            // między skanami, ale dotychczasowe uchwyty są już nieważne.
            if open.reopen || (had_devices && open.active.is_empty()) {
                open.reopen = true;
                let Some(channel) = Channel::open(&open.port).map(Rc::new) else {
                    continue;
                };
                open.lines = Line::all(&open.port, &channel);
                open.channel = channel;
                open.reopen = false;
            }
            for line in &open.lines {
                // Odbiornik ma do sześciu miejsc. Przy przekazaniu urządzeń
                // nie czekamy na odpowiedzi z kolejnych pustych miejsc.
                if self.stopping.load(Relaxed) {
                    return;
                }
                let mut known = open.active.iter();
                if known.any(|active| active.session.talk().device == line.device) {
                    continue;
                }
                let session = match self.mode {
                    Mode::Full => Session::open(line.clone(), open.port.product),
                    Mode::Lights => Session::open_lights(line.clone(), open.port.product),
                };
                if let Ok(mut session) = session {
                    session
                        .gadget
                        .bind(open.port.instance(), line.device, next_connection());
                    let mut active = Active::new(session);
                    if self.mode == Mode::Full {
                        active.note_copies();
                        active.apply(&self.settings, &self.macros);
                    }
                    open.active.push(active);
                }
            }
        }
    }

    /// Przejęte przyciski. Bez nich nie ma na co czekać.
    fn listen(&mut self) -> bool {
        let mut waited = false;
        for open in &mut self.open {
            let used = open.active.iter().any(|active| active.session.diverts());
            if !used {
                continue;
            }
            let Ok(packets) = open.channel.events(Duration::from_millis(10)) else {
                // Nie zapętlaj odczytów po wypięciu urządzenia z USB.
                for active in &mut open.active {
                    let _ = active.session.release();
                }
                open.active.clear();
                open.reopen = true;
                continue;
            };
            waited = true;
            for packet in packets {
                for active in &mut open.active {
                    if packet.get(1) == Some(&active.session.talk().device) {
                        active.hear(&packet, &self.macros);
                    }
                }
            }
        }
        waited
    }

    fn tell(&mut self) {
        let now = self
            .open
            .iter()
            .flat_map(|open| &open.active)
            .map(|a| &a.session.gadget);
        if now.clone().eq(self.told.iter()) {
            return;
        }
        self.told = now.cloned().collect();
        let _ = self.events.send(Event::Gadgets(self.told.clone()));
    }
}

impl Active {
    fn new(session: Session<Line>) -> Self {
        Self {
            light: Light::new(&session.gadget),
            session,
            controls: None,
            wanted: GadgetSettings::default(),
            profile: Profile::default(),
            held: 0,
            aim: None,
        }
    }

    fn apply(&mut self, settings: &Settings, macros: &[Macro]) {
        self.wanted = settings
            .get(&self.session.gadget.id)
            .cloned()
            .unwrap_or_default();
        self.session.apply(&self.wanted);
        self.choose(self.session.gadget.bank, macros);
        if !self.session.diverts() {
            // Puszczenia tych przycisków już nie zobaczymy.
            if !self.wanted.managed {
                // Po oddaniu myszy nie włączaj sterowania ponownie przez DPI.
                self.aim = None;
            }
            self.press(0);
        }
    }

    /// Przypisania z zestawu pod wybranym klawiszem M.
    fn choose(&mut self, bank: u8, macros: &[Macro]) {
        let keys = self.wanted.bank(bank);
        let bindings = if self.wanted.managed {
            keys.clone()
        } else {
            Vec::new()
        };
        self.profile = Profile {
            bindings,
            ..Profile::default()
        };
        if !self.session.diverts() {
            self.controls = None;
            return;
        }
        let (input, _) = self.controls.get_or_insert_with(|| {
            let input = Input::new();
            let presses = input.presses();
            (input, presses)
        });
        input.set(self.profile.clone(), macros.to_vec());
    }

    fn hear(&mut self, packet: &[u8], macros: &[Macro]) {
        if let Some(bank) = self.session.bank(packet) {
            self.session.choose_bank(bank);
            self.choose(bank, macros);
        }
        if let Some(pressed) = self.session.pressed(packet) {
            self.press(pressed);
        }
    }

    fn press(&mut self, pressed: u32) {
        let before = std::mem::replace(&mut self.held, pressed);
        let shifted = if let Some((input, presses)) = &mut self.controls {
            presses.send(pressed);
            input.shift().load(Relaxed)
        } else {
            false
        };
        if let Some((_, dpi)) = self.aim.filter(|(button, _)| pressed & button == 0) {
            self.aim = None;
            self.change_dpi(dpi);
        }
        for button in (0..32u8).filter(|n| (pressed & !before) >> n & 1 == 1) {
            let Some(Action::Dpi(dpi)) = self.profile.action(button, shifted) else {
                continue;
            };
            let now = self
                .session
                .gadget
                .dpi
                .as_ref()
                .map_or(0, |dial| dial.value);
            let onboard = self.session.gadget.onboard.as_ref();
            let profile = onboard.and_then(Onboard::current);
            let Some(next) = self.wanted.step(now, *dpi, profile) else {
                continue;
            };
            if *dpi == Dpi::Aim {
                self.aim = Some((1 << button, now));
            }
            self.change_dpi(next);
        }
    }

    fn change_dpi(&mut self, dpi: u16) {
        if self.session.talk().wireless() && !self.session.alive() {
            return;
        }
        if let Err(error) = self.session.change_dpi(dpi) {
            self.session.gadget.error = Some(ngine_core::t!("life.error.dpi_details"));
        }
    }

    fn onboard(&mut self, order: OnboardOrder) -> Result<()> {
        let folder = copies::folder(&self.session.gadget.id);
        let result = match order {
            OnboardOrder::Save(number, stored) => {
                self.session
                    .save_profile(number, &stored, &mut |sector, bytes| {
                        copies::keep(&folder, sector, bytes)
                    })
            }
            OnboardOrder::Use(number) => self.session.use_profile(number),
            OnboardOrder::Light(light) => self.session.store_light(light),
            OnboardOrder::Restore => {
                copies::read(&folder).and_then(|sectors| self.session.restore_memory(sectors))
            }
        };
        self.note_copies();
        result
    }

    fn note_copies(&mut self) {
        let folder = copies::folder(&self.session.gadget.id);
        if let Some(onboard) = &mut self.session.gadget.onboard {
            onboard.backup = copies::read(&folder).is_ok_and(|sectors| !sectors.is_empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lifengine_core::config::Rgb;
    use lifengine_core::gadget::{Effect, Kind};
    use ngine_core::desk::{SyncMode, SyncProfile};

    fn gadget(kind: Kind, instance: &str) -> Gadget {
        Gadget {
            name: "G502".into(),
            instance: instance.into(),
            kind,
            effects: vec![Effect::Solid],
            zones: vec![1, 2],
            volatile_rgb: true,
            ..Default::default()
        }
    }

    #[test]
    fn only_devices_visible_on_the_map_share_the_desk_colours() {
        let left = gadget(Kind::Mouse, "receiver:1");
        let right = gadget(Kind::Mouse, "receiver:2");
        let mut layout = Layout::default();
        for gadget in [&left, &right] {
            layout.assign(Element::Mouse, &gadget.instance, &gadget.name);
        }
        let slots: Vec<_> = layout.slots(Element::Mouse).collect();
        layout.set_visible(slots[0], true);
        layout.set_visible(slots[1], false);
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Solid,
            brightness: 1.0,
            color: Rgb(8, 24, 64),
            ..Default::default()
        };
        let mut frame = SyncFrame::new(profile, layout, vec![], 0);
        let shown = |frame: &SyncFrame, gadget: &Gadget| {
            let (element, shape) = lights::shape(gadget).unwrap();
            shared_frame(frame, element, &shape, gadget)
        };
        let colour = vec![profile.color; 2];
        assert_eq!(shown(&frame, &left).unwrap().zones, colour);
        assert_eq!(shown(&frame, &right), None);
        assert_eq!(shown(&frame, &gadget(Kind::Mouse, "new")), None);
        frame.layout.set_visible(slots[0], false);
        frame.layout.set_visible(slots[1], true);
        assert_eq!(shown(&frame, &left), None);
        assert_eq!(shown(&frame, &right).unwrap().zones, colour);
    }

    #[test]
    fn group_effect_is_bound_to_the_receiver_slot_even_for_identical_mice() {
        let a = gadget(Kind::Mouse, "receiver:1");
        let b = gadget(Kind::Mouse, "receiver:2");
        let mut layout = Layout::default();
        for gadget in [&a, &b] {
            layout.assign(Element::Mouse, &gadget.instance, &gadget.name);
        }
        let slots: Vec<_> = layout.slots(Element::Mouse).collect();
        let base = SyncProfile {
            enabled: true,
            mode: SyncMode::Solid,
            brightness: 1.,
            ..Default::default()
        };
        let mut library = ngine_core::desk::studio::Library::new(base, layout);
        let colors = [Rgb(1, 2, 3), Rgb(4, 5, 6)];
        for (i, &color) in colors.iter().enumerate() {
            let id = library.add_group(&format!("Mouse {i}")).unwrap();
            assert!(library.toggle_group(id));
            assert!(library.toggle_member(id, slots[i]));
            library
                .active_mut()
                .effects
                .insert(id, SyncProfile { color, ..base });
        }
        let frame = SyncFrame::new(base, library.effective_layout(), vec![], 0);
        for (gadget, color) in [(&a, colors[0]), (&b, colors[1])] {
            let (element, shape) = lights::shape(gadget).unwrap();
            let shown = shared_frame(&frame, element, &shape, gadget).unwrap();
            assert_eq!(shown.zones, [color; 2]);
        }
    }

    #[test]
    fn a_keyboard_shares_the_desk_colours_key_by_key() {
        let mut board = gadget(Kind::Keyboard, "usb");
        board.lamps = vec![4, 5];
        let mut layout = Layout::default();
        layout.assign(Element::Keyboard, &board.instance, &board.name);
        let slot = layout.slots(Element::Keyboard).next().unwrap();
        layout.set_visible(slot, true);
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Solid,
            brightness: 1.0,
            color: Rgb(1, 2, 3),
            ..Default::default()
        };
        let frame = SyncFrame::new(profile, layout, vec![], 0);
        let (element, shape) = lights::shape(&board).unwrap();
        let frame = shared_frame(&frame, element, &shape, &board).unwrap();
        let expected = KEYS.iter().filter(|key| !key.is_numpad()).count();
        assert_eq!(frame.keys.len(), expected);
        assert_eq!(frame.key(4), Some(profile.color));
        assert!(frame.zones.is_empty());
    }
}
