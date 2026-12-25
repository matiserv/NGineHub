//! Wątek myszy, klawiatur, słuchawek i reszty urządzeń z HID++.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::Result;
use lifengine_core::OnboardOrder;
use lifengine_core::config::{Action, Macro, Profile};
use lifengine_core::gadget::{Dpi, Gadget, GadgetSettings};
use lifengine_device::gadget::Session;
use lifengine_device::hidpp::{Channel, Line, Port, ports};

use crate::app::Event;
use crate::copies;
use crate::input::{Input, Presses};

/// Jak często sprawdzamy, co jest podłączone do USB.
const LOOK: Duration = Duration::from_secs(2);
/// Jak często pytamy, czy urządzenia bezprzewodowe się obudziły albo zasnęły.
const PING: Duration = Duration::from_secs(5);
const BATTERY: Duration = Duration::from_secs(60);

type Settings = BTreeMap<String, GadgetSettings>;

enum Order {
    Set(Settings, Vec<Macro>),
    Onboard(String, OnboardOrder),
}

pub struct Gadgets {
    orders: Option<Sender<Order>>,
    thread: Option<JoinHandle<()>>,
}

impl Gadgets {
    pub fn new(events: Sender<Event>) -> Self {
        let (orders, inbox) = channel();
        let thread = thread::spawn(move || Worker::new(events).run(&inbox));
        Self {
            orders: Some(orders),
            thread: Some(thread),
        }
    }

    pub fn set(&self, settings: Settings, macros: Vec<Macro>) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(Order::Set(settings, macros));
        }
    }

    pub fn onboard(&self, gadget: String, order: OnboardOrder) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(Order::Onboard(gadget, order));
        }
    }
}

impl Drop for Gadgets {
    fn drop(&mut self) {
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
}

struct Active {
    session: Session<Line>,
    input: Input,
    presses: Presses,
    /// Ustawienia tego urządzenia i przypisania z wybranego zestawu.
    wanted: GadgetSettings,
    profile: Profile,
    held: u32,
    /// Przycisk trzymający czułość i ta sprzed jego wciśnięcia.
    aim: Option<(u32, u16)>,
}

struct Worker {
    events: Sender<Event>,
    settings: Settings,
    macros: Vec<Macro>,
    /// Wszystko, co widać na USB, także to bez HID++.
    seen: Vec<Port>,
    open: Vec<Open>,
    told: Vec<Gadget>,
}

impl Worker {
    fn new(events: Sender<Event>) -> Self {
        Self {
            events,
            settings: Settings::new(),
            macros: Vec::new(),
            seen: Vec::new(),
            open: Vec::new(),
            told: Vec::new(),
        }
    }

    fn run(&mut self, orders: &Receiver<Order>) {
        let (mut looked, mut pinged, mut measured) = (None, Instant::now(), Instant::now());
        let mut pending = None;
        loop {
            // Podczas przeciągania suwaka liczy się tylko ostatnia zmiana.
            let mut latest = None;
            let quit = loop {
                match pending.take().map_or_else(|| orders.try_recv(), Ok) {
                    Ok(Order::Set(settings, macros)) => latest = Some((settings, macros)),
                    Ok(Order::Onboard(gadget, order)) => {
                        // Przed zapisem pamięci obowiązuje już ostatnia zmiana trybu.
                        if let Some((settings, macros)) = latest.take() {
                            self.change(settings, macros);
                        }
                        self.onboard(&gadget, order);
                    }
                    Err(error) => break error == TryRecvError::Disconnected,
                }
            };
            if quit {
                break;
            }
            if let Some((settings, macros)) = latest {
                self.change(settings, macros);
            }
            if looked.is_none_or(|at: Instant| at.elapsed() >= LOOK) {
                if self.look() {
                    pinged = Instant::now();
                }
                looked = Some(Instant::now());
            }
            if pinged.elapsed() >= PING {
                self.ping();
                pinged = Instant::now();
            }
            if measured.elapsed() >= BATTERY {
                for active in self.active() {
                    if let Ok(battery) = active.session.battery() {
                        active.session.gadget.battery = battery;
                    }
                }
                measured = Instant::now();
            }
            let listening = self.listen();
            self.tell();
            if !listening {
                let wait = looked
                    .map_or(LOOK, |at| LOOK.saturating_sub(at.elapsed()))
                    .min(PING.saturating_sub(pinged.elapsed()))
                    .min(BATTERY.saturating_sub(measured.elapsed()));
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

    fn change(&mut self, settings: Settings, macros: Vec<Macro>) {
        if self.settings == settings
            && self.macros == macros
            && self
                .active()
                .all(|active| active.session.gadget.error.is_none())
        {
            return;
        }
        (self.settings, self.macros) = (settings, macros);
        let (settings, macros) = (&self.settings, &self.macros);
        for active in self.open.iter_mut().flat_map(|open| &mut open.active) {
            active.apply(settings, macros);
        }
    }

    /// Zmienia pamięć urządzenia, a potem wraca do ustawień z programu.
    fn onboard(&mut self, gadget: &str, order: OnboardOrder) {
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
        let result = active.onboard(order);
        active.apply(settings, macros);
        if let Err(error) = result {
            active.session.gadget.error = Some(format!("{error:#}"));
        }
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
            open.active.retain(|active| active.session.alive());
            for line in &open.lines {
                let mut known = open.active.iter();
                if known.any(|active| active.session.talk().device == line.device) {
                    continue;
                }
                if let Ok(session) = Session::open(line.clone(), open.port.product) {
                    let mut active = Active::new(session);
                    active.apply(&self.settings, &self.macros);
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
        let input = Input::new();
        let presses = input.presses();
        let mut active = Self {
            session,
            input,
            presses,
            wanted: GadgetSettings::default(),
            profile: Profile::default(),
            held: 0,
            aim: None,
        };
        active.note_copies();
        active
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
        self.input.set(self.profile.clone(), macros.to_vec());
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
        self.presses.send(pressed);
        if let Some((_, dpi)) = self.aim.filter(|(button, _)| pressed & button == 0) {
            self.aim = None;
            self.change_dpi(dpi);
        }
        let shifted = self.input.shift().load(Relaxed);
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
