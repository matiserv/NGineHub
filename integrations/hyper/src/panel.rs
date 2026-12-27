//! Połączenie wspólnego panelu z właścicielem urządzenia.
//!
//! Panel nie otwiera własnego uchwytu HID. Pyta hub o stan, a rozkazy i zapis
//! do pamięci oddaje wątkowi, który już rozmawia z tą sztuką.

use std::sync::{Arc, OnceLock, mpsc};
use std::thread::sleep;
use std::time::{Duration, Instant};

use async_channel::Sender;
use ngine_core::adapters::HardwareSnapshot;
use ngine_core::device::{Battery, Connection, Error, Setting, Settings};
use ngine_core::t;
use ngine_ui::device_panel::{Device, Lights};

use crate::Event;
use crate::controls;
use crate::devices::{Charge, Kind};
use crate::hub::{self, Order, View};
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

/// Podłączony sprzęt. Stan w opisie pochodzi od huba, który już go zna.
pub fn connected(hub: Option<&hub::Hub>) -> Vec<Device> {
    let usb = HardwareSnapshot::default().usb().to_vec();
    crate::identify(usb)
        .into_iter()
        .map(|(model, instance)| {
            let owned = hub.and_then(|hub| hub.instance(&instance));
            let live = model.has_microphone() || !model.dongle.is_empty();
            Device {
                kind: model.kind.into(),
                name: model.name.to_owned(),
                lights: model.lights.as_ref().map(lights),
                note: if live { note(owned) } else { String::new() },
                connection: EVENTS
                    .get()
                    .map(|events| OwnedDevice::shared(&instance, events.clone())),
                instance,
            }
        })
        .collect()
}

/// Hub zna stan na bieżąco, więc nie trzeba o niego pytać sprzętu.
pub fn batteries(hub: &hub::Hub) -> Vec<ngine_ui::Reading> {
    hub.devices
        .iter()
        .filter(|device| device.ready())
        .filter_map(|device| {
            Some(ngine_ui::Reading {
                kind: device.model.kind.into(),
                name: device.model.name.to_owned(),
                instance: device.target.instance.to_string(),
                battery: Battery {
                    percent: device.state.battery?,
                    charging: Some(device.state.charge == Charge::Charging),
                },
            })
        })
        .collect()
}

fn lights(lights: &crate::devices::Lights) -> Lights {
    Lights {
        shape: lights.shape(),
        single_colour: !lights.color,
        still: false,
    }
}

/// To, czego nie pokażą wspólne karty: zasięg, ładowanie, wyciszenie
/// i pokrętło. Panel odświeża tylko niepusty opis, a hub poznaje urządzenie
/// chwilę po starcie, więc zawsze coś tu jest.
fn note(device: Option<&hub::Device>) -> String {
    let Some(device) = device else {
        return t!("hyper.connected").into();
    };
    if !device.awake {
        return match device.model.kind {
            Kind::Headset => t!("hyper.range"),
            Kind::Keyboard => t!("hyper.sleep_key"),
            _ => t!("hyper.sleep_mouse"),
        }
        .into();
    }
    let state = &device.state;
    let charge = match (state.battery, state.charge) {
        (_, Charge::Full) => Some(t!("hyper.full").to_owned()),
        (Some(percent), Charge::Charging) => Some(t!("hyper.charging")),
        _ => None,
    };
    let mute = if device.muted_by_hand() {
        Some(t!("hyper.hardware_mute").to_owned())
    } else {
        let muted = device.model.has_microphone() && device.muted();
        muted.then(|| t!("hyper.muted_note").to_owned())
    };
    let dial = state.polar.filter(|_| device.model.polar_by_hand());
    let dial = dial.map(|polar| t!("hyper.dial", polar.label()));
    let parts: Vec<_> = [charge, mute, dial].into_iter().flatten().collect();
    if parts.is_empty() {
        return t!("hyper.connected").into();
    }
    parts.join(" ")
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
            let value = talk(wire);
            let accepted = value.is_ok();
            reply.send(value).is_ok() && accepted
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
        let _local = ngine_core::device::balance::writing(&self.instance, before, after);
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

    /// Program przestaje wysyłać rozdzielczość, a mysz po ponownym
    /// podłączeniu wraca do własnych ustawień.
    fn restore_factory(&self) -> Result<Settings, Error> {
        let view = self.arrived()?;
        self.order(&view, Order::Motion(None))?;
        self.settings(&self.arrived()?)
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

/// Reuse the single owner of the station. A reported setting is not a knob event.
pub fn chatmix(instance: &str) -> Option<i16> {
    let owner = OwnedDevice {
        instance: instance.into(),
        events: EVENTS.get()?.clone(),
    };
    let view = owner.look()?;
    if view.target.model.name != "Cloud Alpha 2 Wireless" || !view.awake {
        return None;
    }
    let memory = view.target.model.memory?;
    if memory.port() != Port::Control {
        return None;
    }
    let shown = controls::describe(&view);
    let notes = view.notes.clone();
    let position = owner
        .talk(&view, Port::Mix, move |wire| {
            memory.read(wire, &notes, shown)
        })
        .ok()?
        .number(Setting::GameChatBalance)?;
    (position <= 10).then(|| (position as i16 - 5) * 20)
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
                Order::Run(_, job) => {
                    job(&mut self.wire);
                }
                Order::Note(notes) => self.view.notes.merge(notes),
                Order::Motion(motion) => self.view.motion = motion,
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

    #[test]
    fn a_mouse_driven_by_the_app_can_be_released_from_the_shared_panel() {
        let mut mouse = Owner::new("Pulsefire Haste 2", FakeWire::new(|_| vec![]));
        mouse.view.motion = Some(crate::protocol::Motion {
            dpi: 1600,
            rate: 500,
        });
        let (device, owner) = mouse.run();
        let shown = device.read().unwrap();
        assert!(shown.can_restore_factory && shown.notice.is_some());
        let released = device.restore_factory().unwrap();
        assert!(!released.can_restore_factory && released.notice.is_none());
        assert!(released.not_reported.contains(&Setting::DpiStage(1)));
        assert_eq!(owner.lock().unwrap().view.motion, None);
    }

    #[test]
    fn lights_describe_named_zones_and_red_only_microphones() {
        use ngine_core::device::LightZone;
        use ngine_core::lights::Shape;
        let described = |name| {
            let lights = super::lights(named(name).lights.as_ref().unwrap());
            let Shape::Zones(spots) = lights.shape else {
                panic!()
            };
            let zones: Vec<_> = spots.iter().map(|spot| spot.name).collect();
            (zones, lights.single_colour)
        };
        let (top, bottom) = (Some(LightZone::Top), Some(LightZone::Bottom));
        assert_eq!(described("QuadCast 2"), (vec![bottom, top], true));
        assert_eq!(described("DuoCast"), (vec![top, bottom], false));
        let dart = [LightZone::Logo, LightZone::Wheel].map(Some);
        assert_eq!(described("Pulsefire Dart"), (dart.to_vec(), false));
    }

    #[test]
    fn the_note_follows_live_state_and_is_never_empty() {
        use crate::devices::Polar;
        let target = Target::new(named("QuadCast S"), "a", "");
        let mut mic = hub::Device::new(target, false, Default::default());
        assert_eq!(note(None), t!("hyper.connected"));
        assert_eq!(note(Some(&mic)), t!("hyper.connected"));
        mic.state.muted = Some(true);
        mic.state.polar = Some(Polar::Omni);
        let text = note(Some(&mic));
        assert!(text.starts_with(t!("hyper.hardware_mute")));
        assert!(text.contains(Polar::Omni.label()));
        let target = Target::new(named("Cloud III Wireless"), "b", "");
        let mut headset = hub::Device::new(target, true, Default::default());
        headset.state.charge = Charge::Full;
        assert_eq!(note(Some(&headset)), t!("hyper.range"));
        headset.awake = true;
        assert_eq!(note(Some(&headset)), t!("hyper.full"));
    }
}
