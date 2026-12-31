//! Wątek kierownicy: łączy się z nią, ustawia ją i czyta.
//!
//! W trakcie gry wysyła tylko zakres i diody. Siłą steruje wtedy gra.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::Result;
use lifengine_core::config::{Axis, Curves, LINEAR, LedOutput, Leds, Profile, pressed};
use lifengine_core::report::{BUTTONS, Report};
use lifengine_core::{Connection, Engine, Live, command};
use lifengine_device::axes::Axes;
use lifengine_device::filter::Filter;
use lifengine_device::{ps4, wheel};
use ngine_core::osd_sources::{Engine as OsdEngine, Publisher};
use ngine_core::trace;

use crate::app::Event;
use crate::input::Presses;

const AREA: &str = "logingine wheel";
const RETRY: Duration = Duration::from_millis(500);
/// Kierownica po przełączeniu zgłasza się po około 1,5 s.
const SWITCHING: Duration = Duration::from_secs(4);
const SWITCH_ATTEMPTS: u32 = 3;
/// Jak często najwyżej pytamy o ukryte przyciski.
const ASK_EVERY: Duration = Duration::from_millis(8);
const SHOW_EVERY: Duration = Duration::from_millis(16);
const FLASH: Duration = Duration::from_millis(60);
/// Tyle stopni od środka wystarczy, żeby przy najmniejszym zakresie kierownica
/// stała już na końcu osi.
const ENOUGH: f32 = command::MIN_RANGE as f32 / 2.0 + 3.0;
/// Tak blisko końca odczyt uznajemy za koniec osi.
const NEAR_END: u16 = 300;

pub enum Order {
    Apply {
        profile: Box<Profile>,
        /// Działa gra, do której należy ten profil.
        game: Option<(String, String)>,
        /// Któryś profil, niekoniecznie ten, zmienia czułość kierownicy.
        bends: bool,
    },
    /// Wysyła wszystkie ustawienia od nowa.
    Refresh,
    Viewing(bool),
    TestLeds,
    StopForces,
}

/// Bieżące obroty z telemetrii.
pub type Revs = Arc<Mutex<Option<Engine>>>;

pub struct Wheel {
    orders: Option<Sender<Order>>,
    thread: Option<JoinHandle<()>>,
}

impl Wheel {
    pub fn new(
        events: Sender<Event>,
        presses: Presses,
        shift: Arc<AtomicBool>,
        revs: Revs,
    ) -> Self {
        let (orders, inbox) = channel();
        let thread = thread::spawn(move || {
            let mut worker = Worker {
                events,
                presses,
                shift,
                revs,
                profile: Profile::default(),
                game: None,
                osd: if lifengine_core::ipc::is_apart() {
                    Publisher::default()
                } else {
                    Publisher::new(OsdEngine::Wheel)
                },
                applied: false,
                bends: false,
                viewing: false,
                shown: None,
                connection: None,
                switched: None,
                leds_test: None,
            };
            worker.run(&inbox);
        });
        Self {
            orders: Some(orders),
            thread: Some(thread),
        }
    }

    pub fn order(&self, order: Order) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(order);
        }
    }
}

impl Drop for Wheel {
    fn drop(&mut self) {
        self.orders = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Worker {
    events: Sender<Event>,
    presses: Presses,
    shift: Arc<AtomicBool>,
    revs: Revs,
    profile: Profile,
    game: Option<(String, String)>,
    osd: Publisher,
    applied: bool,
    bends: bool,
    viewing: bool,
    shown: Option<(Live, Instant)>,
    connection: Option<Connection>,
    /// Kiedy wysłaliśmy komendę przełączenia i ile razy pod rząd.
    switched: Option<(Instant, u32)>,
    leds_test: Option<Instant>,
}

/// Połączona kierownica i to, co jej ostatnio wysłaliśmy.
struct Link {
    device: wheel::Wheel,
    /// Bez filtra przyciski działają, tylko gra też je widzi.
    filter: Option<Filter>,
    /// Bez sterownika osi zostają linie proste.
    axes: Option<Axes>,
    range: Option<u16>,
    spring: Option<u8>,
    damping: Option<u8>,
    /// Krzywe i połączone pedały.
    curves: Option<(Curves, bool)>,
    /// Czy sterownik osi widział już lewy i prawy koniec kierownicy.
    ends: [bool; 2],
    /// Kiedy ostatnio pokazywaliśmy mu koniec.
    shown_end: Option<Instant>,
    leds: Option<u8>,
    hidden: u32,
    report: Report,
    /// Przyszedł raport, a nie zapytaliśmy jeszcze o ukryte przyciski.
    stale: bool,
    asked: Instant,
}

impl Worker {
    fn run(&mut self, orders: &Receiver<Order>) {
        let mut link: Option<Link> = None;
        let mut tried: Option<Instant> = None;
        loop {
            loop {
                match orders.try_recv() {
                    Ok(order) => {
                        if let Some(current) = &mut link
                            && current.obey(&order).is_err()
                        {
                            current.release();
                            link = None;
                            self.disconnect();
                        }
                        self.obey(order);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if let Some(link) = &mut link {
                            link.release();
                        }
                        return;
                    }
                }
            }
            if let Some(current) = link.take_if(|link| link.device.is_leaving()).as_mut() {
                current.release();
                self.disconnect();
            }
            let result = match &mut link {
                Some(link) => self.turn(link),
                None => {
                    if tried.is_none_or(|at| at.elapsed() > RETRY) {
                        tried = Some(Instant::now());
                        link = self.connect();
                    }
                    if link.is_none() {
                        // Bez kierownicy śpimy do kolejnej próby albo nowego polecenia.
                        let wait = tried.map_or(RETRY, |at| RETRY.saturating_sub(at.elapsed()));
                        if let Ok(order) = orders.recv_timeout(wait) {
                            self.obey(order);
                        }
                    }
                    continue;
                }
            };
            if let Err(error) = result {
                trace::error(AREA, format_args!("connection lost: {error:#}"));
                if let Some(mut current) = link.take() {
                    current.release();
                }
                self.disconnect();
            }
        }
    }

    fn disconnect(&mut self) {
        self.osd.profile(None);
        self.applied = false;
        self.presses.send(0);
        self.shown = None;
        self.say(Connection::Absent);
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Apply {
                profile,
                game,
                bends,
            } => {
                (self.profile, self.game, self.bends) = (*profile, game, bends);
                self.applied = false;
            }
            Order::Viewing(on) => {
                self.viewing = on;
                self.shown = None;
            }
            Order::TestLeds => self.leds_test = Some(Instant::now()),
            Order::Refresh | Order::StopForces => {}
        }
    }

    fn say(&mut self, connection: Connection) {
        if self.connection.as_ref() != Some(&connection) {
            if let Connection::Failed(why) = &connection {
                trace::error(AREA, why);
            }
            self.connection = Some(connection.clone());
            let _ = self.events.send(Event::Wheel(connection));
        }
    }

    fn connect(&mut self) -> Option<Link> {
        if wheel::find().is_some() {
            return match Link::open() {
                Ok(link) => {
                    self.switched = None;
                    self.say(Connection::Ready {
                        name: link.device.model.name.into(),
                        live: link.device.model.report,
                    });
                    Some(link)
                }
                Err(error) => {
                    self.say(Connection::Failed(format!("{error:#}")));
                    None
                }
            };
        }
        let waiting = self
            .switched
            .is_some_and(|(at, _)| at.elapsed() < SWITCHING);
        match ps4::find() {
            Some(_) if waiting => {}
            Some(wheel) => {
                let attempts = self.switched.map_or(0, |(_, count)| count);
                if attempts >= SWITCH_ATTEMPTS {
                    self.say(Connection::Failed(ngine_core::t!("life.error.ps4").into()));
                    return None;
                }
                self.switched = Some((Instant::now(), attempts + 1));
                match ps4::switch(&wheel) {
                    Ok(()) => {
                        // WinUSB omija dziennik HID.
                        let attempt = attempts + 1;
                        trace::note(AREA, format_args!("native mode requested, try {attempt}"));
                        self.say(Connection::Switching);
                    }
                    Err(error) => self.say(Connection::Failed(format!("{error:#}"))),
                }
            }
            // W trakcie przełączania kierownica na chwilę znika.
            None if waiting => {}
            None => {
                self.switched = None;
                self.say(Connection::Absent);
            }
        }
        None
    }

    /// Jeden obrót pętli: ustawienia, odczyt, diody, podgląd.
    fn turn(&mut self, link: &mut Link) -> Result<()> {
        // Poznanie końców osi na chwilę przestawia odczyt, więc nie w grze.
        if self.bends && self.game.is_none() {
            link.show_the_end(self.profile.range)?;
        }
        link.set(&self.profile, self.game.is_some())?;
        if link.read()? {
            self.presses.send(pressed(&link.report));
        }
        let engine = *self.revs.lock().unwrap();
        let leds = self.leds(engine);
        {
            let _frame = trace::streaming();
            link.light(leds)?;
        }
        // Publish the selected profile only after this wheel accepted it.
        if !self.applied {
            self.osd.profile(self.game.as_ref().map(|(exe, title)| {
                (
                    exe.as_str(),
                    "LogiNGine",
                    if title.is_empty() {
                        exe.as_str()
                    } else {
                        title.as_str()
                    },
                )
            }));
            self.applied = true;
        } else {
            self.osd.refresh();
        }
        if self.viewing {
            self.show(Live {
                report: link.device.model.report.then_some(link.report),
                shift: self.shift.load(Relaxed),
                leds,
                turn_wheel: self.bends && link.waits_for_a_turn(),
                engine,
            });
        }
        Ok(())
    }

    fn leds(&mut self, engine: Option<Engine>) -> u8 {
        if let Some(start) = self.leds_test {
            const STEPS: [u8; 10] = [0x01, 0x03, 0x07, 0x0f, 0x1f, 0, 0x1f, 0, 0x1f, 0];
            let step = start.elapsed().as_millis() / 250;
            match STEPS.get(step as usize) {
                Some(mask) => return *mask,
                None => self.leds_test = None,
            }
        }
        let revs = engine.filter(|e| e.limit > 0.0).map(|e| e.rpm / e.limit);
        let lit = phase(FLASH);
        match self.profile.leds {
            Leds::Off => 0,
            leds => leds.mask(revs, lit),
        }
    }

    fn show(&mut self, live: Live) {
        let due = self
            .shown
            .as_ref()
            .is_none_or(|(last, at)| *last != live && at.elapsed() >= SHOW_EVERY);
        if due {
            let _ = self.events.send(Event::Live(live.clone()));
            self.shown = Some((live, Instant::now()));
        }
    }
}

/// Na przemian prawda i fałsz, zmienia się co `every`.
fn phase(every: Duration) -> bool {
    let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
    (now.as_millis() / every.as_millis()).is_multiple_of(2)
}

impl Link {
    fn open() -> Result<Self> {
        let device = wheel::Wheel::open()?;
        let live = device.model.report;
        let report = if live {
            device.ask()?
        } else {
            Report::default()
        };
        // Bez raportu nie ma czego ukrywać, bo przyciski nie dostają akcji.
        let filter = Filter::open().ok().filter(|_| live);
        // Przerwany program mógł zostawić ukryte przyciski.
        if let Some(filter) = &filter {
            for button in 0..BUTTONS.len() as u8 {
                filter.hide(button, false)?;
            }
        }
        let axes = device.model.axes.and_then(|model| Axes::open(model).ok());
        Ok(Self {
            device,
            filter,
            axes,
            range: None,
            spring: None,
            damping: None,
            curves: None,
            // Bez raportu nie wiemy, gdzie stoi kierownica. Sterownik poznaje
            // wtedy końce sam, w miarę kręcenia.
            ends: [!live; 2],
            shown_end: None,
            leds: None,
            hidden: 0,
            report,
            stale: false,
            asked: Instant::now(),
        })
    }

    fn obey(&mut self, order: &Order) -> Result<()> {
        match order {
            Order::Refresh => {
                (self.range, self.spring) = (None, None);
                (self.damping, self.leds) = (None, None);
            }
            Order::StopForces => {
                self.device.send(command::STOP_FORCES)?;
                (self.spring, self.damping) = (None, None);
            }
            _ => {}
        }
        Ok(())
    }

    fn set(&mut self, profile: &Profile, playing: bool) -> Result<()> {
        if self.range != Some(profile.range) {
            self.device.send(command::range(profile.range))?;
            self.range = Some(profile.range);
        }
        if self.spring != Some(profile.spring) {
            for step in command::spring(f32::from(profile.spring) / 100.0) {
                self.device.send(step)?;
            }
            self.spring = Some(profile.spring);
        }
        // Miejsca na siły należą w grze tylko do niej.
        let damping = if playing { 0 } else { profile.damping };
        if self.damping != Some(damping) {
            // Zero na początek też nic by nie dało, a w grze mogłoby przerwać
            // jej siłę.
            if damping != 0 || self.damping.is_some_and(|old| old != 0) {
                self.device
                    .send(command::damper(f32::from(damping) / 100.0))?;
            }
            self.damping = Some(damping);
        }
        // Bez krzywych kierownica i tak działa.
        if let Err(error) = self.curve(profile) {
            trace::error(AREA, format_args!("axis curves are off: {error:#}"));
            self.axes = None;
        }
        self.hide(profile.hidden(BUTTONS.len()))
    }

    fn waits_for_a_turn(&self) -> bool {
        self.axes.is_some() && self.ends != [true; 2]
    }

    fn curve(&mut self, profile: &Profile) -> Result<()> {
        let Some(axes) = &self.axes else {
            return Ok(());
        };
        let mut curves = profile.curves;
        if self.ends != [true; 2] {
            curves.wheel = LINEAR;
        }
        let wanted = (curves, profile.combined_pedals);
        if self.curves == Some(wanted) {
            return Ok(());
        }
        for (axis, _) in Axis::ALL {
            axes.set_curve(axis, curves.of(axis))?;
        }
        // Przerwany program mógł zostawić pedały połączone.
        let combined = match self.curves {
            Some((_, combined)) => combined,
            None => axes.combined_pedals()?,
        };
        if combined != wanted.1 {
            axes.combine_pedals(wanted.1)?;
        }
        self.curves = Some(wanted);
        Ok(())
    }

    /// Najmniejszy zakres na chwilę stawia skręconą kierownicę na końcu osi,
    /// więc sterownik poznaje go bez kręcenia do oporu.
    fn show_the_end(&mut self, range: u16) -> Result<()> {
        let angle = self.report.angle(range);
        let side = usize::from(angle > 0.0);
        let recent = self
            .shown_end
            .is_some_and(|at| at.elapsed() < Duration::from_secs(1));
        if !self.waits_for_a_turn() || angle.abs() < ENOUGH || self.ends[side] || recent {
            return Ok(());
        }
        self.shown_end = Some(Instant::now());
        self.device.send(command::range(command::MIN_RANGE))?;
        let start = Instant::now();
        while !self.ends[side] && start.elapsed() < Duration::from_millis(80) {
            if let Some(report) = self.device.read(Duration::from_millis(10))? {
                self.see(report.wheel);
            }
        }
        self.device.send(command::range(range))?;
        Ok(())
    }

    fn see(&mut self, wheel: u16) {
        self.ends[0] |= wheel <= NEAR_END;
        self.ends[1] |= wheel >= u16::MAX - NEAR_END;
    }

    /// Czy zwykły odczyt pokazuje coś innego, niż robi kierownica.
    fn altered(&self) -> bool {
        self.hidden != 0
            || self
                .curves
                .is_some_and(|(curves, combined)| combined || curves.wheel != LINEAR)
    }

    fn hide(&mut self, wanted: u32) -> Result<()> {
        let Some(filter) = self.filter.as_ref().filter(|_| wanted != self.hidden) else {
            return Ok(());
        };
        for button in 0..BUTTONS.len() as u8 {
            let bit = 1 << button;
            if (wanted ^ self.hidden) & bit != 0 {
                filter.hide(button, wanted & bit != 0)?;
                // Po błędzie kolejnego ukrycia wciąż pamiętamy, co oddać.
                self.hidden ^= bit;
            }
        }
        self.hidden = wanted;
        Ok(())
    }

    /// Czeka chwilę na raport. `true`, gdy zmieniło się położenie albo
    /// przyciski.
    fn read(&mut self) -> Result<bool> {
        let before = self.report;
        let mut wait = Duration::from_millis(8);
        while let Some(report) = self.device.read(wait)? {
            wait = Duration::ZERO;
            // Raport przychodzi też po naciśnięciu ukrytego przycisku, tylko
            // bez niego.
            self.stale = self.altered();
            if self.stale {
                // Pedały pokazujemy po krzywej, tak jak widzi je gra.
                let Report {
                    gas, brake, clutch, ..
                } = report;
                self.report = Report {
                    gas,
                    brake,
                    clutch,
                    ..self.report
                };
                continue;
            }
            self.report = report;
            self.see(report.wheel);
            if report.buttons != before.buttons {
                // Krótkie naciśnięcie nie może zginąć między raportami.
                break;
            }
        }
        if self.stale && self.asked.elapsed() >= ASK_EVERY {
            let asked = self.device.ask()?;
            self.see(asked.wheel);
            let combined = self.curves.is_some_and(|(_, combined)| combined);
            let Report {
                gas, brake, clutch, ..
            } = if combined { asked } else { self.report };
            self.report = Report {
                gas,
                brake,
                clutch,
                ..asked
            };
            self.stale = false;
            self.asked = Instant::now();
        }
        Ok(self.report != before)
    }

    fn light(&mut self, mask: u8) -> Result<()> {
        if self.device.model.leds && self.leds != Some(mask) {
            self.device.send(command::leds(mask))?;
            self.leds = Some(mask);
        }
        Ok(())
    }

    /// Zostawia kierownicę w porządku na czas, gdy silnik nie działa.
    fn release(&mut self) {
        let _ = self.hide(0);
        let _ = self.light(0);
        let usual = Profile {
            hide: false,
            ..Profile::default()
        };
        // Sprężyna i zakres zostają, jak ustawił użytkownik.
        let _ = self.curve(&usual);
        if self.damping.is_some_and(|damping| damping != 0) {
            let _ = self.device.send(command::damper(0.0));
        }
    }
}
