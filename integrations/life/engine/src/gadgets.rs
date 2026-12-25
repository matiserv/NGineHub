//! Wątek myszy, klawiatur, słuchawek i reszty urządzeń z HID++.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::Result;
use lifengine_core::config::{Action, Macro, Profile, Rgb};
use lifengine_core::gadget::{Dpi, Gadget, GadgetSettings, Kind};
use lifengine_core::{OnboardOrder, Reading, Update};
use lifengine_device::gadget::{Session, Talk};
use lifengine_device::hidpp::{Channel, Line, Port, ports};
use ngine_core::desk::{SyncClock, SyncFrame};
use ngine_core::layout::{Element, Layout};

use crate::app::Event;
use crate::copies;
use crate::input::{Input, Presses};

/// Jak często sprawdzamy, co jest podłączone do USB.
const LOOK: Duration = Duration::from_secs(2);
/// Jak często pytamy, czy urządzenia bezprzewodowe się obudziły albo zasnęły.
const PING: Duration = Duration::from_secs(5);
const BATTERY: Duration = Duration::from_secs(60);
const FRAME: Duration = Duration::from_millis(40);
const PROFILE_CHECK: Duration = Duration::from_millis(250);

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
    controls: Option<(Input, Presses)>,
    /// Ustawienia tego urządzenia i przypisania z wybranego zestawu.
    wanted: GadgetSettings,
    profile: Profile,
    held: u32,
    /// Przycisk trzymający czułość i ta sprzed jego wciśnięcia.
    aim: Option<(u32, u16)>,
}

/// Ten sam identyfikator co w skanie huba, łącznie z numerem urządzenia
/// za odbiornikiem. Dwie myszy tego samego modelu mogą mieć różne ustawienia.
fn target<'a>(gadget: &'a Gadget, layout: &Layout) -> Option<(Element, Option<&'a str>)> {
    let element = match gadget.kind {
        Kind::Keyboard => Element::Keyboard,
        Kind::Mouse => Element::Mouse,
        Kind::Headset => Element::Headset,
        Kind::Speaker => Element::Speakers,
        _ => return None,
    };
    let id = (!gadget.instance.is_empty()).then_some(gadget.instance.as_str());
    layout.includes(element, id).then_some((element, id))
}

#[derive(Default)]
struct Lighting {
    /// Brak koloru oddaje sterowanie efektowi urządzenia lub kolorom klawiszy.
    color: Option<Rgb>,
    shared: bool,
    animated: bool,
}

fn lighting(
    gadget: &Gadget,
    settings: &GadgetSettings,
    frame: Option<&SyncFrame>,
    elapsed: Duration,
) -> Lighting {
    if let Some(frame) = frame
        && let Some((element, id)) = target(gadget, &frame.layout)
    {
        return Lighting {
            color: Some(frame.instance_color(element, id, 0.5)),
            shared: true,
            animated: frame.profile.animated() && frame.profile.brightness > 0.0,
        };
    }
    let color = settings.local_frame(elapsed);
    Lighting {
        color,
        shared: false,
        animated: color.is_some(),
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
        }
    }

    fn run(&mut self, orders: &Receiver<Order>) {
        let (mut looked, mut pinged, mut measured) = (None, Instant::now(), Instant::now());
        let mut clock = None;
        let started = Instant::now();
        let mut next_frame = started;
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
                let interval = self.sync_lights(&mut clock, started.elapsed());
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
        let mode = self.mode;
        for active in self.active() {
            if mode == Mode::Lights {
                active.session.sync_color(None);
            } else {
                let _ = active.session.release();
            }
        }
    }

    fn active(&mut self) -> impl Iterator<Item = &mut Active> {
        self.open.iter_mut().flat_map(|open| &mut open.active)
    }

    /// Odczyt i zapis korzystają z istniejącego wątku HID++, bez tworzenia
    /// drugiego właściciela kanału. Bez zgodnych urządzeń nie czytamy profilu.
    fn sync_lights(&mut self, clock: &mut Option<SyncClock>, elapsed: Duration) -> Duration {
        if !self.active().any(|a| a.session.can_sync()) {
            // Błąd innej funkcji urządzenia mógł wyłączyć synchronizację
            // w trakcie animacji. Nie zostawiamy wtedy jej ostatniej klatki.
            if clock.is_some() {
                for active in self.active() {
                    active.session.sync_color(None);
                    active.session.gadget.shared_active = false;
                }
            }
            *clock = None;
            return LOOK;
        }
        // Po usunięciu ostatniego urządzenia z mapy nie mierzymy dźwięku
        // ani nie śledzimy klawiszy, nawet jeśli synchronizacja jest włączona.
        let frame = clock.get_or_insert_default().frame_if(|layout| {
            self.active()
                .any(|a| a.session.can_sync() && target(&a.session.gadget, layout).is_some())
        });
        let mut animated = false;
        for active in self.active() {
            let session = &mut active.session;
            let output = if session.can_sync() {
                lighting(&session.gadget, &active.wanted, frame.as_ref(), elapsed)
            } else {
                Lighting::default()
            };
            if !output.shared && output.color.is_some() {
                session.sync_local(&active.wanted, elapsed);
            } else {
                session.sync_color(output.color);
            }
            session.gadget.shared_active = output.shared && session.gadget.error.is_none();
            animated |= output.animated;
        }
        if animated { FRAME } else { PROFILE_CHECK }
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
            let Some(next) = self.wanted.step(now, *dpi) else {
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
    use lifengine_core::gadget::{Effect, Light};
    use ngine_core::desk::{SyncMode, SyncProfile};

    #[test]
    fn only_visible_mice_share_rgb_and_each_recovers_its_own_background() {
        let mouse = |id: &str| Gadget {
            name: "G502".into(),
            instance: id.into(),
            kind: Kind::Mouse,
            ..Default::default()
        };
        let left = mouse("receiver:1");
        let right = mouse("receiver:2");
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
        let local = GadgetSettings {
            managed: true,
            background: Rgb(64, 24, 8),
            light: Some(Light {
                effect: Effect::Breathe,
                ..Default::default()
            }),
            ..Default::default()
        };
        let off = GadgetSettings::default();
        let visible = lighting(&left, &off, Some(&frame), Duration::ZERO);
        assert_eq!(visible.color, Some(profile.color));
        assert!(visible.shared && !visible.animated);
        let hidden = lighting(&right, &local, Some(&frame), Duration::ZERO);
        assert_eq!(hidden.color, Some(local.background));
        assert!(!hidden.shared && hidden.animated);
        assert_eq!(
            lighting(&mouse("new"), &off, Some(&frame), Duration::ZERO).color,
            None
        );

        frame.layout.set_visible(slots[0], false);
        frame.layout.set_visible(slots[1], true);
        assert_eq!(
            lighting(&left, &off, Some(&frame), Duration::ZERO).color,
            None
        );
        assert!(lighting(&right, &local, Some(&frame), Duration::ZERO).shared);
        let restored = lighting(&right, &local, None, Duration::ZERO);
        assert!(!restored.shared);
        assert_eq!(restored.color, Some(local.background));
    }
}
