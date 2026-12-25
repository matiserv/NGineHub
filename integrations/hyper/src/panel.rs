//! Połączenie wspólnego panelu z właścicielem urządzenia.
//!
//! Panel nie otwiera własnego uchwytu HID. Pyta hub o stan, a rozkazy i zapis
//! do pamięci oddaje wątkowi, który już rozmawia z tą sztuką.

use std::sync::{Arc, OnceLock, mpsc};
use std::thread::sleep;
use std::time::{Duration, Instant};

use async_channel::Sender;
use ngine_core::adapters::HardwareSnapshot;
use ngine_core::device::{Connection, Error, Setting, Settings};
use ngine_ui::device_panel::Device;

use crate::Event;
use crate::controls;
use crate::hub::{Order, View};
use crate::memory::Memory;
use crate::protocol::{Change, Command};
use crate::wire::{Port, Wire};

/// Świeżo podłączone urządzenie hub otwiera przez chwilę.
const ARRIVAL: Duration = Duration::from_secs(3);
/// Tyle czekamy na odpowiedzi na pytania o stan.
const REPLIES: Duration = Duration::from_millis(1500);
/// Pytania idą co 40 ms. Wcześniejszy stan mógłby być sprzed pytania.
const QUESTIONS: Duration = Duration::from_millis(400);
const STEP: Duration = Duration::from_millis(50);

static EVENTS: OnceLock<Sender<Event>> = OnceLock::new();

/// Wspólny panel podaje tylko listę urządzeń, więc drogę do huba zapamiętujemy.
pub fn attach(events: Sender<Event>) {
    let _ = EVENTS.set(events);
}

pub fn connected() -> Vec<Device> {
    crate::connected(&HardwareSnapshot::default())
        .into_iter()
        .filter_map(|device| {
            let instance = device.instance?;
            Some(Device {
                kind: device.kind,
                name: device.name,
                connection: EVENTS
                    .get()
                    .map(|events| OwnedDevice::shared(&instance, events.clone())),
                instance,
            })
        })
        .collect()
}

/// Jedna sztuka, której uchwyty trzyma hub.
struct OwnedDevice {
    instance: String,
    events: Sender<Event>,
}

impl OwnedDevice {
    fn shared(instance: &str, events: Sender<Event>) -> Arc<dyn Connection> {
        Arc::new(Self {
            instance: instance.to_owned(),
            events,
        })
    }

    fn look(&self) -> Option<View> {
        let (reply, view) = mpsc::channel();
        let question = Event::Look(self.instance.clone(), reply);
        self.events.send_blocking(question).ok()?;
        view.recv().ok()
    }

    /// Ostatni widok po spełnieniu warunku albo po upływie czasu.
    fn look_until(&self, patience: Duration, done: impl Fn(&View) -> bool) -> Option<View> {
        let deadline = Instant::now() + patience;
        loop {
            let view = self.look();
            if view.as_ref().is_some_and(&done) || Instant::now() >= deadline {
                return view;
            }
            sleep(STEP);
        }
    }

    fn arrived(&self) -> Result<View, Error> {
        self.look_until(ARRIVAL, |_| true).ok_or(Error::Unavailable)
    }

    fn order(&self, view: &View, order: Order) -> Result<(), Error> {
        self.events
            .send_blocking(Event::Order(view.target.clone(), order))
            .map_err(|_| Error::Unavailable)
    }

    /// Rozmowa odbywa się w wątku urządzenia. Porzucone zlecenie oznacza,
    /// że urządzenie w tym czasie zniknęło.
    fn talk<T: Send + 'static>(
        &self,
        view: &View,
        port: Port,
        talk: impl FnOnce(&mut dyn Wire) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let (reply, result) = mpsc::channel();
        let job = Box::new(move |wire: &mut dyn Wire| {
            let _ = reply.send(talk(wire));
        });
        self.order(view, Order::Run(port, job))?;
        result.recv().unwrap_or(Err(Error::Unavailable))
    }

    /// Stan zgłoszony przez urządzenie razem z zawartością jego pamięci.
    fn settings(&self, view: &View) -> Result<Settings, Error> {
        if !view.awake && view.target.model.answers_only_awake() {
            return Err(Error::Asleep);
        }
        let reported = controls::describe(view);
        let Some(memory) = view.target.model.memory else {
            return Ok(reported);
        };
        let (notes, shown) = (view.notes.clone(), reported.clone());
        let stored = self.talk(view, memory.port(), move |wire| {
            memory.read(wire, &notes, shown)
        });
        match stored {
            // Kontroler diod to osobny układ. Jego brak nie odbiera mikrofonu.
            Err(Error::Unavailable) if memory.port() == Port::Lights => Ok(reported),
            stored => stored,
        }
    }

    /// Czeka, aż urządzenie zgłosi nowe wartości. Zgodność ocenia wspólne
    /// `confirm`, więc upływ czasu nie jest tu błędem.
    fn wait_for(&self, view: &View, settings: &[Setting], wanted: &Settings) -> Result<(), Error> {
        let applied = |view: &View| {
            let mut shown = controls::describe(view);
            controls::accept_rounded_levels(&mut shown, wanted);
            settings
                .iter()
                .all(|setting| shown.value(*setting) == wanted.value(*setting))
        };
        let latest = self
            .look_until(REPLIES, applied)
            .ok_or(Error::Unavailable)?;
        // Część słuchawek przyjmuje odsłuch, ale nigdy nie podaje jego stanu.
        if settings.contains(&Setting::Sidetone)
            && latest.state.sidetone.is_none()
            && let Some(on) = wanted.is_on(Setting::Sidetone)
        {
            let assumed = Event::Change(view.target.clone(), Change::Sidetone(on));
            self.events
                .send_blocking(assumed)
                .map_err(|_| Error::Unavailable)?;
        }
        Ok(())
    }

    fn save_to_memory(
        &self,
        view: &View,
        memory: &'static dyn Memory,
        before: &Settings,
        after: &Settings,
    ) -> Result<(), Error> {
        let (old, new) = (before.clone(), after.clone());
        let notes = self.talk(view, memory.port(), move |wire| {
            memory.write(wire, &old, &new)
        })?;
        if notes.is_empty() {
            return Ok(());
        }
        self.order(view, Order::Note(notes))
    }
}

/// Urządzenie zdążyło podać wszystko, co umie.
fn answered(view: &View) -> bool {
    let ready = view.awake || !view.target.model.answers_only_awake();
    let sound = !view.target.model.has_microphone() || view.state.gain.is_some();
    ready && sound && controls::describe(view).not_reported.is_empty()
}

impl Connection for OwnedDevice {
    fn read(&self) -> Result<Settings, Error> {
        let view = self.arrived()?;
        self.order(&view, Order::Command(Command::Refresh))?;
        sleep(QUESTIONS);
        let view = self
            .look_until(REPLIES, answered)
            .ok_or(Error::Unavailable)?;
        self.settings(&view)
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let view = self.arrived()?;
        let model = view.target.model;
        if !view.awake && model.answers_only_awake() {
            return Err(Error::Asleep);
        }
        let known = controls::describe(&view);
        let (reported, stored): (Vec<_>, Vec<_>) = after
            .changed_from(before)
            .into_iter()
            .partition(|setting| known.value(*setting).is_some());
        if let Some(memory) = model.memory
            && !stored.is_empty()
        {
            self.save_to_memory(&view, memory, before, after)?;
        }
        for order in controls::orders(model, before, after) {
            self.order(&view, order)?;
        }
        self.wait_for(&view, &reported, after)?;
        let mut shown = self.settings(&self.arrived()?)?;
        controls::accept_rounded_levels(&mut shown, after);
        shown.confirm(before, after)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        let view = self.arrived()?;
        let memory = view.target.model.memory.ok_or(Error::Unavailable)?;
        self.talk(&view, memory.port(), move |wire| {
            memory.select_profile(wire, number)
        })?;
        self.settings(&view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::Target;
    use crate::protocol::{Packet, named};
    use crate::state::State;
    use crate::wire::fake::FakeWire;
    use ngine_core::device::Value;
    use std::sync::Mutex;

    /// Hub z testu trzyma jedną sztukę i wykonuje rozkazy tak jak prawdziwy.
    struct Owner {
        view: View,
        wire: FakeWire,
        commands: Vec<Command>,
        /// Urządzenie przyjmuje polecenia, ale niczego nie zmienia.
        stubborn: bool,
    }

    impl Owner {
        fn new(name: &str, wire: FakeWire) -> Self {
            let view = View {
                target: Target::new(named(name), "usb-1", "path-1"),
                awake: true,
                state: State::default(),
                motion: None,
                notes: Default::default(),
            };
            Self {
                view,
                wire,
                commands: vec![],
                stubborn: false,
            }
        }

        fn obey(&mut self, order: Order) {
            match order {
                Order::Command(command) => {
                    self.commands.push(command);
                    if let Command::Sidetone(on) = command
                        && !self.stubborn
                    {
                        self.view.state.sidetone = Some(on);
                    }
                }
                Order::Run(_, job) => job(&mut self.wire),
                Order::Note(notes) => self.view.notes.merge(notes),
                _ => panic!("nieoczekiwany rozkaz"),
            }
        }

        fn run(self) -> (OwnedDevice, Arc<Mutex<Self>>) {
            let (events, inbox) = async_channel::unbounded();
            let owner = Arc::new(Mutex::new(self));
            let shared = owner.clone();
            std::thread::spawn(move || {
                while let Ok(event) = inbox.recv_blocking() {
                    let mut owner = shared.lock().unwrap();
                    match event {
                        Event::Look(instance, reply) if instance == "usb-1" => {
                            let view = View {
                                target: owner.view.target.clone(),
                                notes: owner.view.notes.clone(),
                                ..owner.view
                            };
                            let _ = reply.send(view);
                        }
                        Event::Order(target, order) if target == owner.view.target => {
                            owner.obey(order);
                        }
                        _ => {}
                    }
                }
            });
            let device = OwnedDevice {
                instance: "usb-1".into(),
                events,
            };
            (device, owner)
        }
    }

    fn headset() -> Owner {
        let mut owner = Owner::new("Cloud III S Wireless", FakeWire::new(|_| vec![]));
        owner.view.state = State {
            muted: Some(false),
            sidetone: Some(false),
            auto_off: Some(0),
            voice_prompts: Some(true),
            ..State::default()
        };
        owner
    }

    #[test]
    fn one_save_splits_commands_from_the_stored_equaliser() {
        let (device, owner) = headset().run();
        let before = device.read().unwrap();
        let mut after = before.clone();
        after.set(Setting::Sidetone, Value::Toggle(true));
        after.set(Setting::EqualiserBand(125), Value::Number(20));
        let shown = device.write(&before, &after).unwrap();
        assert_eq!(shown.number(Setting::EqualiserBand(125)), Some(20));
        let owner = owner.lock().unwrap();
        assert_eq!(owner.commands, [Command::Refresh, Command::Sidetone(true)]);
        assert_eq!(owner.wire.sent.len(), 10);
        assert!(matches!(owner.wire.sent[0], Packet::Output(_)));
    }

    #[test]
    fn a_change_the_device_ignored_is_not_reported_as_saved() {
        let mut stubborn = headset();
        stubborn.stubborn = true;
        let (device, _owner) = stubborn.run();
        let before = device.read().unwrap();
        let mut after = before.clone();
        after.set(Setting::Sidetone, Value::Toggle(true));
        assert_eq!(device.write(&before, &after), Err(Error::NotConfirmed));
    }

    #[test]
    fn a_sleeping_headset_receives_nothing() {
        let mut asleep = headset();
        asleep.view.awake = false;
        let (device, owner) = asleep.run();
        assert_eq!(device.read(), Err(Error::Asleep));
        assert!(owner.lock().unwrap().wire.sent.is_empty());
    }
}
