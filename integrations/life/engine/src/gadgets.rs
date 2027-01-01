//! Wątek myszy, klawiatur, słuchawek i reszty urządzeń z HID++.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use lifengine_core::config::{Action, Macro, Profile};
use lifengine_core::gadget::{Dpi, Gadget, GadgetSettings};
use lifengine_core::lights;
use lifengine_core::onboard::Onboard;
use lifengine_core::{OnboardOrder, Reading, Update};
use lifengine_device::gadget::{DpiShift, FrameStatus, NoReply, Session, Talk};
use lifengine_device::hidpp::{Channel, Line, Port, ports};
use ngine_core::desk::{SyncClock, SyncFrame};
use ngine_core::device::Error;
use ngine_core::hid::lent;
use ngine_core::keys::KEYS;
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
mod panels;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Full,
    Lights,
}

enum Order {
    Set(Settings, Vec<Macro>),
    Shift(String, u64, u16, Weak<()>),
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

    pub fn shift(&self, instance: String, connection: u64, dpi: u16, owner: Weak<()>) {
        self.send(Order::Shift(instance, connection, dpi, owner));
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
    shift: Option<(Weak<()>, DpiShift)>,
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
    resume: u64,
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
            resume: watch::resume_revision(),
            stale: true,
            moving: false,
        })
    }

    fn resumed(&mut self, revision: u64) -> bool {
        if self.resume == revision {
            return false;
        }
        self.resume = revision;
        self.stale = true;
        self.pace.restart();
        true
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
    fn show(&mut self, frame: Option<&Frame>) -> FrameStatus;
}

impl Lamp for Session<Line> {
    fn gadget(&self) -> &Gadget {
        &self.gadget
    }

    fn show(&mut self, frame: Option<&Frame>) -> FrameStatus {
        self.show_frame_status(frame)
    }
}

type Lit<'a> = (&'a mut dyn Lamp, &'a mut Light);

/// Czy wspólne światła biurka obejmują ten egzemplarz. Dwie myszy tego samego
/// modelu mogą mieć różne ustawienia, a pusty identyfikator oznacza każdą.
fn shares(element: Element, gadget: &Gadget, layout: &Layout) -> bool {
    layout.includes(element, instance(gadget))
}

fn consumers(lit: &[Lit], layout: &Layout) -> Option<bool> {
    lit.iter()
        .filter(|(lamp, light)| shares(light.element, lamp.gadget(), layout))
        .map(|(lamp, light)| layout.uses_global(light.element, instance(lamp.gadget())))
        .max()
}

fn instance(gadget: &Gadget) -> Option<&str> {
    (!gadget.instance.is_empty()).then_some(gadget.instance.as_str())
}

/// Wspólna klatka w miejscach diod, w buforze poprzedniej.
fn shared_frame_into(
    sync: &SyncFrame,
    element: Element,
    shape: &Shape,
    gadget: &Gadget,
    frame: &mut Frame,
) -> bool {
    if !shares(element, gadget, &sync.layout) {
        return false;
    }
    let light = sync.sampler(element, instance(gadget));
    frame.keys.clear();
    frame.zones.clear();
    match shape {
        Shape::Keys { full } => {
            let keys = KEYS.iter().filter(|key| *full || !key.is_numpad());
            frame
                .keys
                .extend(keys.map(|key| (key.hid, light.key(key.x, key.row.into()))));
        }
        lit => frame
            .zones
            .extend(lit.spots().iter().map(|spot| light.point(spot.x, spot.y))),
    }
    true
}

#[cfg(test)]
fn shared_frame(
    sync: &SyncFrame,
    element: Element,
    shape: &Shape,
    gadget: &Gadget,
) -> Option<Frame> {
    let mut frame = Frame::default();
    shared_frame_into(sync, element, shape, gadget, &mut frame).then_some(frame)
}

/// Klatki wszystkich urządzeń jednego wątku.
struct Painter {
    looks: LooksCache,
    batch: Vec<Look>,
    due: Vec<bool>,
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
            batch: Vec::new(),
            due: Vec::new(),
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
        let mut looks = std::mem::take(&mut self.batch);
        Self::collect_looks(&mut looks, &lit, self.looks.current());
        // Po usunięciu ostatniego urządzenia z mapy nie mierzymy dźwięku
        // ani nie śledzimy klawiszy, nawet jeśli synchronizacja jest włączona.
        let sync = self
            .clock
            .get_or_insert_default()
            .frame_when(|layout, _| consumers(&lit, layout));
        self.paint(&mut lit, &looks, sync.as_ref(), now);
        self.batch = looks;
        if let Some(sync) = sync {
            self.clock.get_or_insert_default().recycle(sync);
        }
    }

    fn collect_looks(batch: &mut Vec<Look>, lit: &[Lit], looks: &ngine_core::lights::Looks) {
        batch.clear();
        batch.extend(
            lit.iter()
                .map(|(_, light)| looks.get(&light.key).cloned().unwrap_or_default()),
        );
    }

    fn paint(&mut self, lit: &mut [Lit], looks: &[Look], sync: Option<&SyncFrame>, now: Instant) {
        self.paint_with_clock(lit, looks, sync, now, Instant::now)
    }

    fn paint_with_clock(
        &mut self,
        lit: &mut [Lit],
        looks: &[Look],
        sync: Option<&SyncFrame>,
        now: Instant,
        clock: impl Fn() -> Instant,
    ) {
        self.due.clear();
        self.due
            .extend(lit.iter().map(|(_, light)| light.is_due(now)));
        let is_shared = |(lamp, light): &Lit| {
            sync.is_some_and(|sync| shares(light.element, lamp.gadget(), &sync.layout))
        };
        // Zegar efektów jest wspólny, więc liczą się też urządzenia, które
        // czekają na swój termin.
        let own = lit.iter().zip(looks);
        let own = own.filter(|(one, _)| !is_shared(one));
        self.renderer.step(own.map(|(_, look)| &look.lighting));
        let (channels, outputs) = (channels::current(), outputs::current());
        let all = lit.iter_mut().zip(looks).zip(&self.due);
        for (((lamp, light), look), _) in all.filter(|(_, due)| **due) {
            let (element, gadget) = (light.element, lamp.gadget());
            let mut frame = std::mem::take(&mut light.shown);
            let shared = sync
                .filter(|sync| shared_frame_into(sync, element, &light.shape, gadget, &mut frame));
            let (active, moving) = match shared {
                Some(shared) => {
                    let own = shared.for_device(element, instance(gadget)).profile;
                    (true, own.brightness > 0. && own.animated())
                }
                None => (
                    self.renderer.paint_into_for(
                        element,
                        instance(gadget),
                        &light.shape,
                        look,
                        &mut frame,
                    ),
                    is_moving(&look.lighting),
                ),
            };
            (light.stale, light.moving) = (false, moving);
            if active {
                outputs.mask_native(&light.key, &mut frame.zones);
            }
            let order = channels.mapping(element, &light.key);
            let wire = active.then(|| order.frame(&frame));
            let start = clock();
            // Oddanie świateł urządzeniu nie jest klatką.
            let streaming = wire.is_some().then(trace::streaming);
            let status = lamp.show(wire.as_deref());
            drop(streaming);
            if status == FrameStatus::Sent {
                light.pace.sent(start, clock());
            }
            if status == FrameStatus::NotShown {
                frame.keys.clear();
                frame.zones.clear();
            }
            light.publish(frame);
        }
        let end = clock().max(now);
        for ((_, light), _) in lit.iter_mut().zip(&self.due).filter(|(_, due)| **due) {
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
    panels: panels::Panels,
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
            panels: panels::Panels::default(),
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
                    Ok(Order::Shift(instance, connection, dpi, owner)) => {
                        if let Some((settings, macros)) = latest.take() {
                            self.change(settings, macros);
                        }
                        self.shift(&instance, connection, dpi, owner);
                    }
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
            let mut shifting = false;
            for active in self.active() {
                active.finish_released_shift();
                shifting |= active.shift.is_some();
            }
            let listening = self.mode == Mode::Full && self.listen();
            self.draw();
            self.tell();
            if !listening {
                let now = Instant::now();
                let until = [
                    shifting.then_some(now + LISTEN),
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
            active.finish_shift();
            let _ = active.session.release();
        }
    }

    fn active(&mut self) -> impl Iterator<Item = &mut Active> {
        self.open.iter_mut().flat_map(|open| &mut open.active)
    }

    fn draw(&mut self) {
        let now = Instant::now();
        let fresh = self.painter.checks.is_due(now);
        let revision = watch::resume_revision();
        let mut lit: Vec<Lit> = Vec::new();
        let active = self.open.iter_mut().flat_map(|open| &mut open.active);
        for Active { session, light, .. } in active {
            let Some(light) = light else { continue };
            light.stale |= fresh;
            if light.resumed(revision) {
                session.resume_lights();
                self.painter.quiet = now;
            }
            if session.can_sync() {
                lit.push((session, light));
            } else {
                // Po odmowie następną szansę daje `retry_lights`.
                (light.stale, light.moving) = (false, false);
                light.publish(Frame::default());
            }
        }
        self.panels.draw(&mut lit, fresh, revision);
        self.painter.draw(lit, now);
    }

    fn next_frame(&self, now: Instant) -> Option<Instant> {
        let active = self.open.iter().flat_map(|open| &open.active);
        let lights = active.filter_map(|active| active.light.as_ref());
        let next = lights
            .filter_map(|light| light.next(now))
            .chain(self.panels.next(now))
            .min()?;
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
        self.panels.change(settings, macros);
        for active in self.open.iter_mut().flat_map(|open| &mut open.active) {
            let gadget = &active.session.gadget;
            if (macros_changed || previous.get(&gadget.id) != settings.get(&gadget.id))
                && (!active.session.talk().wireless() || active.session.alive())
            {
                active.apply(settings, macros);
            }
        }
    }

    fn shift(&mut self, instance: &str, connection: u64, dpi: u16, owner: Weak<()>) {
        let mut candidates = self
            .active()
            .filter(|a| a.session.gadget.instance == instance);
        let Some(active) = candidates.next() else {
            return;
        };
        if candidates.next().is_some() || active.session.gadget.connection != connection {
            return;
        }
        active.finish_released_shift();
        if active.aim.is_some() || active.shift.is_some() || !active.wanted.managed {
            return;
        }
        match active
            .session
            .begin_shift(dpi, || owner.strong_count() != 0)
        {
            Ok(Some(shift)) => active.shift = Some((owner, shift)),
            Ok(None) => {}
            Err(error) => active.session.complain("DPI Shift", &error),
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
        active.finish_shift();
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
        // A temporary resolution must never be shown as the saved one.
        active.finish_shift();
        active.session.refresh();
        active.session.refresh_memory().ok()?;
        active.note_copies();
        Some(Reading {
            gadget: active.session.gadget.clone(),
            settings: active.wanted.clone(),
        })
    }

    /// Zauważa podłączone i odłączone urządzenia.
    fn look(&mut self) -> bool {
        self.panels.scan(self.mode, &self.settings, &self.macros);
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
        let mut waited = self.panels.listen(&self.settings, &self.macros, wait);
        for open in &mut self.open {
            let used = open.active.iter().any(|active| active.session.diverts());
            if !used {
                continue;
            }
            let Ok(packets) = open.channel.events(wait) else {
                // Nie zapętlaj odczytów po wypięciu urządzenia z USB.
                for active in &mut open.active {
                    active.finish_shift();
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
            .map(|a| &a.session.gadget)
            .chain(self.panels.gadgets());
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
            shift: None,
        }
    }

    fn finish_released_shift(&mut self) {
        if self
            .shift
            .as_ref()
            .is_some_and(|(owner, _)| owner.strong_count() == 0)
        {
            self.finish_shift();
        }
    }

    fn finish_shift(&mut self) {
        if let Some((_, shift)) = self.shift.take()
            && let Err(error) = self.session.end_shift(shift)
        {
            self.session.complain("DPI Shift restore", &error);
        }
    }

    fn apply(&mut self, settings: &Settings, macros: &[Macro]) {
        self.finish_shift();
        self.wanted = settings
            .get(&self.session.gadget.id)
            .cloned()
            .unwrap_or_default();
        self.session.apply(&self.wanted);
        self.session.gadget.dpi_shift = self.wanted.managed && self.session.supports_dpi_shift();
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
        self.finish_shift();
        if self.session.talk().wireless() && !self.session.alive() {
            return;
        }
        if let Err(error) = self.session.change_dpi(dpi) {
            self.session.gadget.error = Some(ngine_core::t!("life.error.dpi_details"));
        }
    }

    fn onboard(&mut self, order: OnboardOrder) -> Result<()> {
        let copies = self
            .session
            .backup_shape()
            .map(|shape| copies::Copies::for_mouse(&self.session.gadget, shape));
        let what = match &order {
            OnboardOrder::Save(target, _) => format!("save of profile {}", target.number),
            OnboardOrder::Use(target) => format!("switch to profile {}", target.number),
            OnboardOrder::Light(_) => "save of the light".into(),
            OnboardOrder::Restore => "restore of the memory copy".into(),
        };
        // Nagrywanie czeka na koniec całego zapisu razem z cofaniem zmian.
        let _saving = lent::saving(&self.session.gadget.instance)
            .map_err(|_| anyhow!(Error::Recorded.message()))?;
        let result = match order {
            OnboardOrder::Save(target, stored) => {
                self.session
                    .save_profile(target, &stored, &mut |sector, bytes| {
                        copies
                            .as_ref()
                            .ok_or_else(|| anyhow!(ngine_core::t!("life.error.layout_unknown")))?
                            .keep(sector, bytes)
                    })
            }
            OnboardOrder::Use(target) => self.session.use_profile(target),
            OnboardOrder::Light(light) => self.session.store_light(light),
            OnboardOrder::Restore => (|| {
                let copies =
                    copies.ok_or_else(|| anyhow!(ngine_core::t!("life.error.no_backup")))?;
                let sectors = copies.read()?;
                let undo = copies.before_restore()?;
                self.session
                    .restore_with_backup(sectors, &mut |sector, bytes| undo.keep(sector, bytes))
            })(),
        };
        match &result {
            Ok(()) => self.session.note(format_args!("{what} done")),
            Err(error) => self.session.complain(&what, error),
        }
        self.note_copies();
        result
    }

    fn note_copies(&mut self) {
        let copies = self
            .session
            .backup_shape()
            .map(|shape| copies::Copies::for_mouse(&self.session.gadget, shape));
        if let Some(onboard) = &mut self.session.gadget.onboard {
            onboard.backup =
                copies.is_some_and(|set| set.read().is_ok_and(|sectors| !sectors.is_empty()));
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
        last: Option<Frame>,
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
                last: None,
            };
            (fake, light)
        }
    }

    impl Lamp for Fake {
        fn gadget(&self) -> &Gadget {
            &self.gadget
        }

        fn show(&mut self, frame: Option<&Frame>) -> FrameStatus {
            thread::sleep(self.cost);
            self.frames.push(frame.cloned());
            if frame.is_none() || self.refuses {
                self.last = None;
                return FrameStatus::NotShown;
            }
            if self.last.as_ref() == frame {
                return FrameStatus::Unchanged;
            }
            self.last = frame.cloned();
            FrameStatus::Sent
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
            painter.paint_with_clock(&mut lit, &looks, Some(&sync), now, || now);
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
    fn allocation_budget_for_shared_keyboard_and_local_mouse() {
        struct Sink(Gadget, usize);
        impl Lamp for Sink {
            fn gadget(&self) -> &Gadget {
                &self.0
            }
            fn show(&mut self, frame: Option<&Frame>) -> FrameStatus {
                assert!(!std::hint::black_box(frame).unwrap().is_empty());
                self.1 += 1;
                FrameStatus::Sent
            }
        }
        let mut board = Sink(gadget(Kind::Keyboard, "memory:1"), 0);
        board.0.lamps = vec![4, 5];
        let mut mouse = Sink(gadget(Kind::Mouse, "memory:2"), 0);
        let mut shared = Light::new(&board.0).unwrap();
        let mut local = Light::new(&mouse.0).unwrap();
        let mut layout = Layout::default();
        layout.set_visible(Element::Mouse, false);
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Rainbow,
            brightness: 1.0,
            ..Default::default()
        };
        let looks = [(local.key.clone(), look(Effect::Cycle))].into();
        let start = Instant::now();
        let mut painter = Painter::new(start);
        let mut tick = |n: u32| {
            let frame = SyncFrame::new(
                profile,
                layout.clone(),
                vec![],
                (FRAME * n).as_millis() as u64,
            );
            let mut lit: Vec<Lit> = vec![(&mut board, &mut shared), (&mut mouse, &mut local)];
            let now = start + FRAME * n;
            let mut batch = std::mem::take(&mut painter.batch);
            Painter::collect_looks(&mut batch, &lit, &looks);
            painter.paint_with_clock(&mut lit, &batch, Some(&frame), now, || now);
            painter.batch = batch;
        };
        tick(0);
        let (mut calls, mut bytes, mut peak) = (0, 0, 0);
        for n in 1..=100 {
            let (count, size) = crate::memory::measure(|| tick(n));
            calls += count;
            bytes += size;
            peak = peak.max(size);
        }
        eprintln!("Life: 100 turns, {calls} allocations, {bytes} bytes, peak {peak}");
        assert_eq!((board.1, mouse.1), (101, 101));
        assert!(calls <= 256 && bytes <= 32_768 && peak <= 4096);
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
        let mut left = Fake::new(&a.instance, Duration::ZERO);
        let mut right = Fake::new(&b.instance, Duration::ZERO);
        let both: [Lit; 2] = [(&mut left.0, &mut left.1), (&mut right.0, &mut right.1)];
        assert_eq!(consumers(&both, &frame.layout), Some(false));
        assert_eq!(consumers(&both, &Layout::default()), Some(true));
        let mut hidden = frame.layout.clone();
        for slot in slots {
            hidden.set_visible(slot, false);
        }
        assert_eq!(consumers(&both, &hidden), None);
        for (gadget, color) in [(&a, colors[0]), (&b, colors[1])] {
            let (element, shape) = lights::shape(gadget).unwrap();
            let shown = shared_frame(&frame, element, &shape, gadget).unwrap();
            assert_eq!(shown.zones, [color; 2]);
        }
    }

    #[test]
    fn changing_the_resume_revision_retransmits_a_static_frame_only_once() {
        let start = Instant::now();
        let mut painter = Painter::new(start);
        let (mut fake, mut light) = Fake::new("resume:1", Duration::ZERO);
        let revision = light.resume;
        for n in 0..4 {
            if light.resumed(revision + u64::from(n >= 2)) {
                fake.last = None;
            }
            if n == 1 {
                light.stale = true;
            }
            let now = start + FRAME * n;
            painter.paint_with_clock(
                &mut [(&mut fake, &mut light)],
                &[look(Effect::Solid)],
                None,
                now,
                || now,
            );
            assert!(!light.stale);
        }
        assert_eq!(fake.frames.len(), 3);
        assert!(fake.frames.windows(2).all(|pair| pair[0] == pair[1]));
        let stats = ngine_core::pacing::stats();
        let stats = stats
            .iter()
            .find(|one| one.device == "mouse/resume:1")
            .unwrap();
        assert_eq!(stats.frames, 2);
    }

    #[test]
    fn f12_lights_up_at_the_press_even_after_resizing_a_tkl_or_full_keyboard() {
        let board = gadget(Kind::Keyboard, "usb");
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Desk,
            color: Rgb(255, 0, 0),
            brightness: 1.0,
            ..Default::default()
        };
        let f12 = KEYS.iter().find(|key| key.hid == 69).unwrap();
        let mut layout = Layout::default();
        for width in [22.0, 34.0] {
            layout.set_size(Element::Keyboard, width, 5.);
            let press = ngine_core::moment::Spark {
                x: f12.x,
                y: f12.row.into(),
                age: 0.,
                seed: 1,
            };
            let sync = SyncFrame::new(profile, layout.clone(), vec![press], 0);
            let sampler = sync.sampler(Element::Keyboard, Some("usb"));
            for full in [false, true] {
                let frame =
                    shared_frame(&sync, Element::Keyboard, &Shape::Keys { full }, &board).unwrap();
                assert_eq!(frame.key(69), Some(profile.color));
                assert_ne!(frame.key(67), frame.key(69));
                for key in KEYS.iter().filter(|key| full || !key.is_numpad()) {
                    assert_eq!(frame.key(key.hid), Some(sampler.key(key.x, key.row.into())));
                }
            }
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
