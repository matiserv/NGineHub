//! Wątek myszy, klawiatur, słuchawek i reszty urządzeń z HID++.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use lifengine_core::config::{Action, Macro, Profile};
use lifengine_core::gadget::{Dpi, Gadget, GadgetSettings};
use lifengine_core::lights;
use lifengine_core::onboard::Onboard;
use lifengine_core::{OnboardOrder, Reading, Update};
use lifengine_device::gadget::{NoReply, Session, Talk};
use lifengine_device::hidpp::{Channel, Line, Port, ports};
use ngine_core::desk::{SyncClock, SyncFrame};
use ngine_core::device::Error;
use ngine_core::hid::lent;
use ngine_core::keys::{KEYS, width};
use ngine_core::layout::{Element, Layout};
use ngine_core::lights::{Look, LooksCache, Renderer, Shape, channels, is_moving, outputs, watch};
use ngine_core::live::{Frame, Publisher};
use ngine_core::pacing::{Alarm, Pace, Waker};
use ngine_core::trace;

use crate::app::Event;
use crate::copies;
use crate::input::{Input, Presses};

/// Jak często sprawdzamy, co jest podłączone do USB.
const LOOK: Duration = Duration::from_secs(2);
/// Jak często pytamy, czy urządzenia bezprzewodowe się obudziły albo zasnęły.
const PING: Duration = Duration::from_secs(5);
const BATTERY: Duration = Duration::from_secs(60);
/// Tak samo na kablu i za odbiornikiem. Nie mamy źródła, które pozwalałoby
/// na więcej.
const FRAME: Duration = Duration::from_millis(40);
/// Najdłuższa przerwa dla przycisków po wolnej klatce. Zegar biegnie też we
/// śnie, więc klatka wysyłana podczas usypiania trwałaby całą noc.
const REST: Duration = Duration::from_secs(1);
/// Tak długo czekamy na przejęte przyciski, zanim sprawdzimy resztę.
const LISTEN: Duration = Duration::from_millis(10);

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
    waker: Waker,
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
        let alarm = Alarm::default();
        let waker = alarm.waker();
        let thread = thread::spawn(move || Worker::new(events, mode, stop).run(&inbox, &alarm));
        Self {
            orders: Some(orders),
            waker,
            stopping,
            thread: Some(thread),
        }
    }

    pub fn set(&self, settings: Settings, macros: Vec<Macro>) {
        self.send(Order::Set(settings, macros));
    }

    pub fn onboard(&self, gadget: String, connection: u64, order: OnboardOrder) {
        self.send(Order::Onboard(gadget, connection, order));
    }

    pub fn read(&self, question: u64, instance: String, answer: Sender<Update>) {
        self.send(Order::Read(question, instance, answer));
    }

    fn send(&self, order: Order) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(order);
            self.waker.wake();
        }
    }
}

impl Drop for Gadgets {
    fn drop(&mut self) {
        self.stopping.store(true, Relaxed);
        self.orders = None;
        self.waker.wake();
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
    /// Powody, dla których sesja się nie otwiera, wpisane już do dziennika.
    trouble: BTreeMap<u8, String>,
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
    shown: Frame,
    pace: Pace,
    /// Coś mogło się zmienić od ostatniej klatki.
    stale: bool,
    /// Obraz zmienia się sam.
    moving: bool,
}

impl Light {
    fn new(gadget: &Gadget) -> Option<Self> {
        let (element, shape) = lights::shape(gadget)?;
        let key = lights::key(gadget)?;
        let mut pace = Pace::new(&key);
        pace.tune(FRAME, FRAME);
        Some(Self {
            element,
            shape,
            preview: Publisher::new(&key),
            key,
            shown: Frame::default(),
            pace,
            stale: true,
            moving: false,
        })
    }

    fn is_due(&self, now: Instant) -> bool {
        self.next(now).is_some_and(|at| at <= now)
    }

    /// Termin następnej klatki. Nieruchomy obraz go nie ma.
    fn next(&self, now: Instant) -> Option<Instant> {
        (self.stale || self.moving).then(|| self.pace.next().unwrap_or(now))
    }

    fn publish(&mut self, frame: Frame) {
        self.preview.publish(&frame);
        self.shown = frame;
    }
}

/// Urządzenie, które przyjmuje kolory. W testach udawane.
trait Lamp {
    fn gadget(&self) -> &Gadget;
    fn show(&mut self, frame: Option<&Frame>) -> bool;
}

impl Lamp for Session<Line> {
    fn gadget(&self) -> &Gadget {
        &self.gadget
    }

    fn show(&mut self, frame: Option<&Frame>) -> bool {
        self.show_frame(frame)
    }
}

type Lit<'a> = (&'a mut dyn Lamp, &'a mut Light);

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
    let light = sync.sampler(element, instance(gadget));
    let at = |x, y| light.point(x, y);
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

/// Klatki wszystkich urządzeń jednego wątku.
struct Painter {
    looks: LooksCache,
    renderer: Renderer,
    clock: Option<SyncClock>,
    checks: watch::Checks,
    /// Do tej chwili łącze jest wolne dla przycisków.
    quiet: Instant,
}

impl Painter {
    fn new(now: Instant) -> Self {
        Self {
            looks: LooksCache::default(),
            renderer: Renderer::default(),
            clock: None,
            checks: watch::Checks::new(now),
            quiet: now,
        }
    }

    /// Wysyła klatkę urządzeniom, którym minął termin. Wspólne światła biurka
    /// mają pierwszeństwo przed własnym wyglądem, a bez obu urządzenie świeci
    /// samo.
    fn draw(&mut self, mut lit: Vec<Lit>, now: Instant) {
        if lit.is_empty() {
            self.clock = None;
            // Bez odbiorców nie słuchamy dźwięku ani klawiszy.
            self.renderer.step(std::iter::empty());
            return;
        }
        if now < self.quiet || !lit.iter().any(|(_, light)| light.is_due(now)) {
            return;
        }
        let looks = lit.iter().map(|(_, light)| self.looks.get(&light.key));
        let looks: Vec<Look> = looks.collect();
        // Po usunięciu ostatniego urządzenia z mapy nie mierzymy dźwięku
        // ani nie śledzimy klawiszy, nawet jeśli synchronizacja jest włączona.
        let sync = self.clock.get_or_insert_default().frame_if(|layout| {
            let mut lit = lit.iter();
            lit.any(|(lamp, light)| shares(light.element, lamp.gadget(), layout))
        });
        self.paint(&mut lit, &looks, sync.as_ref(), now);
        if let Some(sync) = sync {
            self.clock.get_or_insert_default().recycle(sync);
        }
    }

    fn paint(&mut self, lit: &mut [Lit], looks: &[Look], sync: Option<&SyncFrame>, now: Instant) {
        let due: Vec<bool> = lit.iter().map(|(_, light)| light.is_due(now)).collect();
        let is_shared = |(lamp, light): &Lit| {
            sync.is_some_and(|sync| shares(light.element, lamp.gadget(), &sync.layout))
        };
        // Zegar efektów jest wspólny, więc liczą się też urządzenia, które
        // czekają na swój termin.
        let own = lit.iter().zip(looks);
        let own = own.filter(|(one, _)| !is_shared(one));
        self.renderer.step(own.map(|(_, look)| &look.lighting));
        let (channels, outputs) = (channels::current(), outputs::current());
        let all = lit.iter_mut().zip(looks).zip(&due);
        for (((lamp, light), look), _) in all.filter(|(_, due)| **due) {
            let (element, gadget) = (light.element, lamp.gadget());
            let shared = sync.and_then(|sync| {
                let frame = shared_frame(sync, element, &light.shape, gadget)?;
                let own = sync.for_device(element, instance(gadget)).profile;
                Some((frame, own.brightness > 0. && own.animated()))
            });
            let (mut frame, moving) = match shared {
                Some((frame, moving)) => (Some(frame), moving),
                None => (
                    self.renderer.paint(element, &light.shape, look),
                    is_moving(&look.lighting),
                ),
            };
            (light.stale, light.moving) = (false, moving);
            if let Some(frame) = &mut frame {
                outputs.mask_native(&light.key, &mut frame.zones);
            }
            let order = channels.mapping(element, &light.key);
            let wire = frame.as_ref().map(|frame| order.frame(frame));
            let start = Instant::now();
            // Oddanie świateł urządzeniu nie jest klatką.
            let streaming = wire.is_some().then(trace::streaming);
            let shown = lamp.show(wire.as_deref());
            drop(streaming);
            let frame = frame.filter(|_| shown).unwrap_or_default();
            // Tej samej klatki sesja nie wysyła drugi raz.
            if !frame.is_empty() && frame != light.shown {
                light.pace.sent(start, Instant::now());
            }
            light.publish(frame);
        }
        let end = Instant::now().max(now);
        for ((_, light), _) in lit.iter_mut().zip(due).filter(|(_, due)| *due) {
            light.pace.finish(now, end, light.moving);
        }
        self.rest(now, end);
    }

    /// Wolne łącze dostaje tyle czasu na przyciski, ile zajęła mu klatka.
    fn rest(&mut self, start: Instant, end: Instant) {
        self.quiet = end + (end - start).min(REST);
    }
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
    painter: Painter,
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
            painter: Painter::new(Instant::now()),
        }
    }

    fn run(&mut self, orders: &Receiver<Order>, alarm: &Alarm) {
        watch::subscribe(alarm);
        let (mut looked, mut pinged, mut measured) = (None, Instant::now(), Instant::now());
        loop {
            // Podczas przeciągania suwaka liczy się tylko ostatnia zmiana.
            let mut latest = None;
            let quit = loop {
                match orders.try_recv() {
                    Ok(_) if self.mode == Mode::Lights => continue,
                    Ok(Order::Set(settings, macros)) => latest = Some((settings, macros)),
                    Ok(Order::Onboard(gadget, connection, order)) => {
                        // Przed zapisem pamięci obowiązuje już ostatnia zmiana trybu.
                        if let Some((settings, macros)) = latest.take() {
                            self.change(settings, macros);
                        }
                        self.onboard(&gadget, connection, order);
                        self.painter.checks.hurry();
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
                        self.painter.checks.hurry();
                    }
                    Err(error) => break error == TryRecvError::Disconnected,
                }
            };
            if quit {
                break;
            }
            if let Some((settings, macros)) = latest {
                self.change(settings, macros);
                self.painter.checks.hurry();
            }
            if looked.is_none_or(|at: Instant| at.elapsed() >= LOOK) {
                if self.look() {
                    pinged = Instant::now();
                    self.painter.checks.hurry();
                }
                looked = Some(Instant::now());
            }
            if pinged.elapsed() >= PING {
                self.ping();
                pinged = Instant::now();
                self.painter.checks.hurry();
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
            self.draw();
            self.tell();
            if !listening {
                let now = Instant::now();
                let until = [
                    looked.map(|at| at + LOOK),
                    (self.mode == Mode::Full).then(|| measured + BATTERY),
                    Some(self.painter.checks.next(now)),
                    self.next_frame(now),
                ];
                alarm.wait(
                    until
                        .into_iter()
                        .flatten()
                        .fold(pinged + PING, Instant::min),
                );
            }
        }
        for active in self.active() {
            let _ = active.session.release();
        }
    }

    fn active(&mut self) -> impl Iterator<Item = &mut Active> {
        self.open.iter_mut().flat_map(|open| &mut open.active)
    }

    fn draw(&mut self) {
        let now = Instant::now();
        let fresh = self.painter.checks.is_due(now);
        let mut lit: Vec<Lit> = Vec::new();
        let active = self.open.iter_mut().flat_map(|open| &mut open.active);
        for Active { session, light, .. } in active {
            let Some(light) = light else { continue };
            light.stale |= fresh;
            if session.can_sync() {
                lit.push((session, light));
            } else {
                // Po odmowie następną szansę daje `retry_lights`.
                (light.stale, light.moving) = (false, false);
                light.publish(Frame::default());
            }
        }
        self.painter.draw(lit, now);
    }

    fn next_frame(&self, now: Instant) -> Option<Instant> {
        let active = self.open.iter().flat_map(|open| &open.active);
        let lights = active.filter_map(|active| active.light.as_ref());
        let next = lights.filter_map(|light| light.next(now)).min()?;
        Some(next.max(self.painter.quiet))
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
            active
                .session
                .note("memory order dropped, the device reconnected or sleeps");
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
                    trouble: BTreeMap::new(),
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
                let mut session = match session {
                    Ok(session) => session,
                    Err(error) => {
                        let is_usual = line.wireless() && error.is::<NoReply>();
                        let why = format!("{error:#}");
                        // Próbujemy co kilka sekund, a wpisujemy tylko zmianę.
                        if !is_usual && open.trouble.get(&line.device) != Some(&why) {
                            let (pid, slot) = (open.port.product, line.device);
                            let text = format!("046D:{pid:04X} slot {slot} does not open: {why}");
                            trace::error("logingine", text);
                            open.trouble.insert(slot, why);
                        }
                        continue;
                    }
                };
                open.trouble.remove(&line.device);
                session
                    .gadget
                    .bind(open.port.instance(), line.device, next_connection());
                let mut active = Active::new(session);
                if self.mode == Mode::Full {
                    active.note_copies();
                    active.apply(&self.settings, &self.macros);
                }
                open.active.push(active);
                // Przerwa po poprzednim połączeniu nowego nie dotyczy.
                self.painter.quiet = Instant::now();
            }
        }
    }

    /// Przejęte przyciski. Bez nich nie ma na co czekać.
    fn listen(&mut self) -> bool {
        let now = Instant::now();
        let frame = self.next_frame(now);
        let wait = frame.map_or(LISTEN, |at| at.saturating_duration_since(now).min(LISTEN));
        let mut waited = false;
        for open in &mut self.open {
            let used = open.active.iter().any(|active| active.session.diverts());
            if !used {
                continue;
            }
            let Ok(packets) = open.channel.events(wait) else {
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
            let profile = self.session.gadget.memory().and_then(Onboard::current);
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
        let what = match &order {
            OnboardOrder::Save(number, _) => format!("save of profile {number}"),
            OnboardOrder::Use(number) => format!("switch to profile {number}"),
            OnboardOrder::Light(_) => "save of the light".into(),
            OnboardOrder::Restore => "restore of the memory copy".into(),
        };
        // Nagrywanie czeka na koniec całego zapisu razem z cofaniem zmian.
        let _saving = lent::saving(&self.session.gadget.instance)
            .map_err(|_| anyhow!(Error::Recorded.message()))?;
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
        match &result {
            Ok(()) => self.session.note(format_args!("{what} done")),
            Err(error) => self.session.complain(&what, error),
        }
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
    use lifengine_core::gadget::{Effect as Onboard, Kind};
    use ngine_core::config::{Effect, Lighting};
    use ngine_core::desk::{SyncMode, SyncProfile};

    fn gadget(kind: Kind, instance: &str) -> Gadget {
        Gadget {
            name: "G502".into(),
            instance: instance.into(),
            kind,
            effects: vec![Onboard::Solid],
            zones: vec![1, 2],
            volatile_rgb: true,
            ..Default::default()
        }
    }

    struct Fake {
        gadget: Gadget,
        cost: Duration,
        /// Odrzuca każdą klatkę.
        refuses: bool,
        frames: Vec<Option<Frame>>,
    }

    impl Fake {
        fn new(instance: &str, cost: Duration) -> (Self, Light) {
            let gadget = gadget(Kind::Mouse, instance);
            let light = Light::new(&gadget).unwrap();
            let fake = Self {
                gadget,
                cost,
                refuses: false,
                frames: Vec::new(),
            };
            (fake, light)
        }
    }

    impl Lamp for Fake {
        fn gadget(&self) -> &Gadget {
            &self.gadget
        }

        fn show(&mut self, frame: Option<&Frame>) -> bool {
            thread::sleep(self.cost);
            self.frames.push(frame.cloned());
            frame.is_some() && !self.refuses
        }
    }

    fn look(effect: Effect) -> Look {
        Look {
            lighting: Lighting {
                effect,
                brightness: 1.,
                color: Rgb(9, 8, 7),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn every_device_has_its_own_deadlines_and_a_still_one_none() {
        let (mut shared, mut own) = (
            Fake::new("pace:1", Duration::ZERO),
            Fake::new("pace:2", Duration::ZERO),
        );
        let mut still = Fake::new("pace:3", Duration::ZERO);
        let looks = [Effect::Device, Effect::Cycle, Effect::Solid].map(look);
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "pace:1", "A");
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Rainbow,
            brightness: 1.,
            ..Default::default()
        };
        let start = Instant::now();
        let mut painter = Painter::new(start);
        let mut now = start;
        let mut turns = 0;
        while now <= start + FRAME * 25 {
            let millis = (now - start).as_millis() as u64;
            let sync = SyncFrame::new(profile, layout.clone(), vec![], millis);
            let mut lit: Vec<Lit> = vec![
                (&mut shared.0, &mut shared.1),
                (&mut own.0, &mut own.1),
                (&mut still.0, &mut still.1),
            ];
            painter.paint(&mut lit, &looks, Some(&sync), now);
            let next = lit.iter().filter_map(|(_, light)| light.next(now)).min();
            now = next.unwrap();
            turns += 1;
        }
        // Jedna pobudka na klatkę obu urządzeń.
        assert_eq!(turns, 26);
        assert_eq!((shared.0.frames.len(), own.0.frames.len()), (26, 26));
        assert_eq!(still.0.frames.len(), 1);
        assert_eq!(still.1.next(now), None);
        let stats = ngine_core::pacing::stats();
        let stats = stats.iter().find(|one| one.device == "mouse/pace:1");
        assert_eq!(stats.unwrap().frames, 26);
    }

    #[test]
    fn a_slow_link_stays_free_for_as_long_as_the_frame_took() {
        let cost = Duration::from_millis(30);
        let (mut a, mut b) = (Fake::new("slow:1", cost), Fake::new("slow:2", cost));
        let looks = [look(Effect::Cycle), Look::default()];
        let start = Instant::now();
        let mut painter = Painter::new(start);
        let mut lit: Vec<Lit> = vec![(&mut a.0, &mut a.1), (&mut b.0, &mut b.1)];
        painter.paint(&mut lit, &looks, None, start);
        assert!(painter.quiet >= start + cost * 4);
        // Zmiana wyglądu też nie zajmuje tej przerwy.
        lit[1].1.stale = true;
        painter.draw(lit, painter.quiet - Duration::from_millis(1));
        assert_eq!((a.0.frames.len(), b.0.frames.len()), (1, 1));
    }

    #[test]
    fn a_frame_sent_while_the_computer_fell_asleep_does_not_block_the_lights() {
        let start = Instant::now();
        let mut painter = Painter::new(start);
        for seconds in [10, 5 * 60, 8 * 60 * 60] {
            let woken = start + Duration::from_secs(seconds);
            painter.rest(start, woken);
            assert_eq!(painter.quiet, woken + REST);
        }
    }

    #[test]
    fn a_refused_frame_is_neither_counted_nor_shown_in_the_preview() {
        let (mut fake, mut light) = Fake::new("refused:1", Duration::ZERO);
        fake.refuses = true;
        let mut painter = Painter::new(Instant::now());
        let looks = [look(Effect::Solid)];
        let mut paint = |fake: &mut Fake, light: &mut Light, now| {
            light.stale = true;
            painter.paint(&mut [(fake, light)], &looks, None, now);
        };
        let start = Instant::now();
        paint(&mut fake, &mut light, start);
        assert!(light.shown.is_empty());
        fake.refuses = false;
        for n in 1..=3 {
            paint(&mut fake, &mut light, start + FRAME * n);
        }
        assert_eq!(light.shown.zones, [Rgb(9, 8, 7); 2]);
        let stats = ngine_core::pacing::stats();
        let stats = stats.iter().find(|one| one.device == "mouse/refused:1");
        // Ta sama klatka drugi raz do urządzenia nie idzie.
        assert_eq!(stats.unwrap().frames, 1);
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
