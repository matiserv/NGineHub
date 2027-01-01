//! Podłączone urządzenia i ich stan. Tu spotykają się panel, zasobnik,
//! podświetlenie i wątki, które rozmawiają ze sprzętem.

use std::sync::Arc;
use std::sync::mpsc::Sender;

use ngine_core::desk::SyncProfile;
use ngine_core::layout::Layout;
use ngine_core::lights::{self, Look, Looks, LooksCache};
use ngine_ui::service::Update;

use crate::Event;
use crate::audio::{self, Side};
use crate::config::{self, Saved, Settings};
use crate::devices::{Charge, Kind, Model};
use crate::hid;
use crate::lighting::{self, Scene};
use crate::memory::Notes;
use crate::models::MODELS;
use crate::protocol::{Change, Command, Motion};
use crate::state::State;
use crate::wire::{Job, Port};

pub struct Device {
    pub model: &'static Model,
    pub target: hid::Target,
    pub key: String,
    /// Połączone przez odbiornik radiowy.
    wireless: bool,
    /// Wyłączone słuchawki i uśpiona mysz nie odpowiadają.
    pub awake: bool,
    pub state: State,
    pub settings: Settings,
    /// Wygląd świateł zapisany w panelu i jego klucz.
    look: Look,
    look_key: String,
    leds: Option<Sender<Scene>>,
}

/// To, co wspólny panel wie o jednej sztuce.
pub struct View {
    pub target: hid::Target,
    pub awake: bool,
    pub state: State,
    /// Ruch, który program wysyła po każdym podłączeniu myszy.
    pub motion: Option<Motion>,
    pub notes: Notes,
}

/// Rozkaz dla właściciela urządzenia.
pub enum Order {
    Command(Command),
    Mute(bool),
    /// Poziom w procentach, ustawiany w Windows.
    Level(Side, u32),
    /// `None`: mysz wraca do własnych ustawień po ponownym podłączeniu.
    Motion(Option<Motion>),
    Run(Port, Job),
    Note(Notes),
}

impl Device {
    pub fn new(target: hid::Target, wireless: bool, settings: Settings) -> Self {
        let model = target.model;
        Self {
            model,
            key: config::profile_key(model, &target.instance),
            look: Look::default(),
            look_key: lighting::look_key(model.kind, &target.instance),
            target,
            wireless,
            awake: !wireless,
            state: State::default(),
            settings,
            leds: None,
        }
    }

    /// Urządzenie jest podłączone i odpowiada.
    pub fn ready(&self) -> bool {
        self.awake && self.target.alive()
    }

    pub fn muted(&self) -> bool {
        self.state.silent()
    }

    /// Wyciszono ręcznie urządzenie, którego program nie umie włączyć.
    pub fn muted_by_hand(&self) -> bool {
        self.state.muted == Some(true) && self.model.muted_by_windows()
    }

    /// Raporty okresowe często powtarzają poprzedni stan.
    fn change(&mut self, change: Change) -> bool {
        let Change::Awake(awake) = change else {
            return self.state.update(change);
        };
        // Na kablu urządzenie działa zawsze.
        if !self.wireless {
            return false;
        }
        let before = (self.awake, self.state);
        self.awake = awake;
        if !awake {
            // Po włączeniu słuchawki mogą zgłosić co innego.
            self.state.battery = None;
            self.state.muted = None;
            self.state.charge = Charge::None;
        }
        before != (self.awake, self.state)
    }

    fn shared_profile(&self, profile: SyncProfile, layout: &Layout) -> Option<SyncProfile> {
        let element = lighting::element(self.model.kind);
        (profile.enabled
            && self.model.lights.is_some()
            && layout.includes(element, Some(&self.target.instance)))
        .then_some(profile)
    }

    fn group(&self, layout: &Layout) -> Option<SyncProfile> {
        layout
            .effect_for(
                lighting::element(self.model.kind),
                Some(&self.target.instance),
            )
            .copied()
    }

    fn scene(&self, profile: SyncProfile, layout: &Layout) -> Option<Scene> {
        let lights = self.model.lights.as_ref()?;
        let shared = self.shared_profile(profile, layout);
        Some(Scene {
            kind: self.model.kind,
            look: self.look.clone(),
            shared,
            group: shared.and_then(|_| self.group(layout)),
            lights,
            awake: self.awake,
            dark: self.model.kind == Kind::Microphone && self.muted(),
        })
    }

    /// Wątek rusza dopiero, gdy jest co wysyłać. Potem żyje do odłączenia
    /// i sam oddaje światła, więc dwa wątki nigdy nie piszą na zmianę.
    fn update_leds(&mut self, profile: SyncProfile, layout: &Layout) {
        let Some(scene) = self.scene(profile, layout) else {
            return;
        };
        let leds = self.leds.as_ref();
        if leds.is_some_and(|leds| leds.send(scene.clone()).is_ok()) {
            return;
        }
        let needed = self.ready() && scene.active();
        self.leds = needed.then(|| lighting::spawn(self.target.clone(), scene));
    }
}

pub struct Hub {
    pub devices: Vec<Device>,
    osd: ngine_core::osd_sources::Publisher,
    sync: SyncProfile,
    layout: Arc<Layout>,
    looks: Looks,
    saved: Saved,
    hid: Sender<hid::Message>,
    audio: Sender<audio::Command>,
    pending_save: bool,
}

impl Hub {
    pub fn new(events: async_channel::Sender<Event>) -> Self {
        Self {
            devices: vec![],
            osd: ngine_core::osd_sources::Publisher::new(
                ngine_core::osd_sources::Engine::Microphone,
            ),
            sync: SyncProfile::default(),
            layout: Arc::default(),
            looks: LooksCache::default().current().clone(),
            saved: config::load(),
            hid: hid::spawn(events.clone()),
            audio: audio::spawn(events),
            pending_save: false,
        }
    }

    pub fn device(&self, target: &hid::Target) -> Option<&Device> {
        self.devices.iter().find(|device| device.target == *target)
    }

    /// Podłączona sztuka o podanym identyfikatorze USB.
    pub fn instance(&self, instance: &str) -> Option<&Device> {
        let mut devices = self.devices.iter();
        devices.find(|device| &*device.target.instance == instance && device.target.alive())
    }

    fn device_mut(&mut self, target: &hid::Target) -> Option<&mut Device> {
        self.devices
            .iter_mut()
            .find(|device| device.target == *target)
    }

    /// Mikrofon, którym steruje zasobnik.
    pub fn microphone(&self) -> Option<&Device> {
        let having = |kind| {
            let mut devices = self.devices.iter();
            devices.find(move |device| device.ready() && device.model.kind == kind)
        };
        having(Kind::Microphone).or_else(|| having(Kind::Headset))
    }

    pub fn apply(&mut self, event: Event) -> Update {
        let update = match event {
            Event::Order(target, order) => {
                if self.obey(&target, order) {
                    self.pending_save = true;
                    Update::Save
                } else {
                    Update::Changed
                }
            }
            event => {
                if self.observe(event) {
                    Update::Changed
                } else {
                    Update::Unchanged
                }
            }
        };
        if update != Update::Unchanged {
            // Report the physical flag only. A silent Windows capture
            // endpoint does not tell us whether the button is engaged.
            self.osd.microphones(
                "hyperngine",
                self.devices
                    .iter()
                    .filter(|device| device.ready() && device.model.has_microphone())
                    .map(|device| {
                        (
                            device.target.instance.as_ref(),
                            device.model.name,
                            device.state.muted,
                        )
                    }),
            );
        }
        update
    }

    fn observe(&mut self, event: Event) -> bool {
        match event {
            Event::Sync(profile, layout) => {
                let moved = self.layout != layout;
                for device in &mut self.devices {
                    let next = device.shared_profile(profile, &layout);
                    // Zmiana efektu grupy nie zmienia głównego profilu. Budzimy
                    // również wątek, który czekał na podtrzymanie stałego koloru.
                    let repaint = moved && next.is_some() && {
                        let group = device.group(&layout);
                        group != device.group(&self.layout)
                            || group.unwrap_or(profile).mode
                                == ngine_core::desk::SyncMode::Effect(
                                    ngine_core::config::Effect::Gradient,
                                )
                    };
                    if next != device.shared_profile(self.sync, &self.layout) || repaint {
                        device.update_leds(profile, &layout);
                    }
                }
                self.sync = profile;
                self.layout = layout;
            }
            Event::Looks(looks) => {
                for device in &mut self.devices {
                    let look = looks.get(&device.look_key).cloned().unwrap_or_default();
                    if device.look != look {
                        device.look = look;
                        device.update_leds(self.sync, &self.layout);
                    }
                }
                self.looks = looks;
                return false;
            }
            Event::Connected { target, wireless } => {
                if !target.alive() {
                    return false;
                }
                self.attach(target, wireless)
            }
            Event::Disconnected(target) => self.detach(target),
            Event::Audio(model, change) => {
                let Some(device) = self.devices.iter().find(|d| d.model == model) else {
                    return false;
                };
                return self.observe(Event::Change(device.target.clone(), change));
            }
            Event::Change(target, change) => return self.change(&target, change),
            Event::ToggleMute => {
                let microphone = self.microphone().filter(|device| !device.muted_by_hand());
                if let Some(device) = microphone {
                    self.mute(device, !device.muted());
                }
                return false;
            }
            Event::Look(instance, reply) => {
                if let Some(view) = self.view(&instance) {
                    let _ = reply.send(view);
                }
                return false;
            }
            Event::Order(..) => return false,
        }
        true
    }

    fn change(&mut self, target: &hid::Target, change: Change) -> bool {
        let (sync, layout) = (self.sync, self.layout.clone());
        let Some(device) = self.device_mut(target).filter(|_| target.alive()) else {
            return false;
        };
        let before = (device.awake, device.muted());
        if !device.change(change) {
            return false;
        }
        let after = (device.awake, device.muted());
        if before != after {
            device.update_leds(sync, &layout);
        }
        if after.0 && !before.0 {
            self.send_motion(target);
        }
        true
    }

    fn view(&self, instance: &str) -> Option<View> {
        let device = self.instance(instance)?;
        Some(View {
            target: device.target.clone(),
            awake: device.awake,
            state: device.state,
            motion: device.settings.motion,
            notes: self.saved.notes(&device.key),
        })
    }

    /// Zwraca true, gdy rozkaz zmienia plik ustawień.
    fn obey(&mut self, target: &hid::Target, order: Order) -> bool {
        let Some(device) = self.device(target).filter(|_| target.alive()) else {
            return false;
        };
        let model = device.model;
        match order {
            Order::Command(command) => {
                let _ = self.hid.send(hid::Message::Send(target.clone(), command));
            }
            Order::Run(port, job) => {
                let _ = self.hid.send(hid::Message::Run(target.clone(), port, job));
            }
            Order::Mute(on) => self.mute(device, on),
            Order::Level(side, percent) => {
                let value = percent.min(100) as f32 / 100.;
                let _ = self.audio.send(audio::Command::Set(model, side, value));
            }
            Order::Note(notes) => {
                let key = device.key.clone();
                self.saved.note(&key, notes);
                return true;
            }
            Order::Motion(motion) => {
                if let Some(device) = self.device_mut(target) {
                    device.settings.motion = motion;
                }
                if motion.is_none() {
                    let _ = self.hid.send(hid::Message::ForgetMotion(target.clone()));
                }
                self.send_motion(target);
                return true;
            }
        }
        false
    }

    fn attach(&mut self, target: hid::Target, wireless: bool) {
        self.flush_pending();
        let model = target.model;
        let key = config::profile_key(model, &target.instance);
        self.devices.retain(|d| d.key != key);
        let mut device = Device::new(target.clone(), wireless, self.saved.profile(model, &key));
        if self.adopt_old_look(&mut device, |key, look| lights::adopt(key, look).is_ok()) {
            config::save(&self.saved);
        }
        device.update_leds(self.sync, &self.layout);
        self.devices.push(device);
        let order = |model: &Model| MODELS.iter().position(|m| m.name == model.name);
        self.devices
            .sort_by(|a, b| order(a.model).cmp(&order(b.model)).then(a.key.cmp(&b.key)));

        if !model.audio.is_empty() {
            let _ = self.audio.send(audio::Command::Attach(model));
        }
        if !wireless {
            self.send_motion(&target);
        }
    }

    /// Wczytuje wygląd sztuki. Gdy panel jeszcze go nie zna, przenosi światła
    /// zapisane przez starszą wersję. Zwraca true po przeniesieniu.
    fn adopt_old_look(
        &mut self,
        device: &mut Device,
        store: impl FnOnce(&str, &Look) -> bool,
    ) -> bool {
        if let Some(look) = self.looks.get(&device.look_key) {
            device.look = look.clone();
            return false;
        }
        let Some(look) = self.saved.old_look(device.model, &device.key) else {
            return false;
        };
        let stored = store(&device.look_key, &look);
        if stored {
            self.saved.forget_old_look(&device.key);
            self.looks.insert(device.look_key.clone(), look.clone());
        }
        device.look = look;
        stored
    }

    fn detach(&mut self, target: hid::Target) {
        if self.device(&target).is_none() {
            return;
        }
        self.flush_pending();
        if !target.model.audio.is_empty() {
            let _ = self.audio.send(audio::Command::Detach(target.model));
        }
        self.devices.retain(|device| device.target != target);
    }

    /// Mikrofon może być wyciszony w dwóch miejscach. Włączenie zdejmuje oba.
    fn mute(&self, device: &Device, on: bool) {
        let model = device.model;
        if !on || model.muted_by_windows() {
            let _ = self.audio.send(audio::Command::Mute(model, on));
        }
        let command = Command::Mute(on);
        let _ = self
            .hid
            .send(hid::Message::Send(device.target.clone(), command));
    }

    /// Wysyła do myszy zapisaną rozdzielczość, jeśli użytkownik ją ustawił.
    fn send_motion(&self, target: &hid::Target) {
        let device = self.device(target).filter(|device| device.ready());
        if let Some(motion) = device.and_then(|device| device.settings.motion) {
            let command = Command::Motion(motion);
            let _ = self.hid.send(hid::Message::Send(target.clone(), command));
        }
    }

    /// Odpięcie urządzenia albo zamknięcie panelu może wyprzedzić timer.
    pub(crate) fn flush_pending(&mut self) {
        if !std::mem::take(&mut self.pending_save) {
            return;
        }
        for device in &self.devices {
            self.saved.set(&device.key, device.settings);
        }
        config::save(&self.saved);
    }

    pub fn shutdown(&mut self) {
        self.osd = Default::default();
        self.flush_pending();
        for device in &mut self.devices {
            device.leds = None;
        }
        let _ = self.hid.send(hid::Message::Shutdown);
        let _ = self.audio.send(audio::Command::Shutdown);
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::named;
    use ngine_core::config::{Effect, Lighting, Rgb};
    use ngine_core::layout::Element;
    use std::sync::mpsc::{Receiver, channel};

    fn wired(name: &str, instance: &str) -> Device {
        let target = hid::Target::new(named(name), instance, "fake");
        Device::new(target, false, Settings::default())
    }

    fn look(effect: Effect) -> Look {
        Look {
            lighting: Lighting {
                effect,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// Hub bez wątków. Polecenia dla HID i Windows trafiają do kanałów testu.
    fn hub(devices: Vec<Device>) -> (Hub, Receiver<hid::Message>, Receiver<audio::Command>) {
        let (hid, commands) = channel();
        let (audio, levels) = channel();
        let hub = Hub {
            devices,
            osd: Default::default(),
            sync: SyncProfile::default(),
            layout: Arc::default(),
            looks: Looks::new(),
            saved: Saved::default(),
            hid,
            audio,
            pending_save: false,
        };
        (hub, commands, levels)
    }

    #[test]
    fn service_status_keeps_zero_battery_and_the_hardware_mute_lock() {
        use ngine_ui::service::DeviceService;
        let mut mic = wired("QuadCast S", "microphone");
        mic.state.muted = Some(true);
        let mut mouse = wired("Pulsefire Dart", "mouse");
        mouse.state.battery = Some(0);
        let (mut hub, commands, _) = hub(vec![mic, mouse]);
        let status = hub.status();
        assert_eq!(status.battery, Some((0, false)));
        assert_eq!(status.muted, Some(true));
        assert!(!status.can_toggle);
        assert!(matches!(hub.handle(Hub::toggle_mute()), Update::Unchanged));
        assert!(commands.try_recv().is_err());
        let battery = hub.batteries();
        assert_eq!(battery[0].instance, "mouse");
        assert_eq!(battery[0].battery.percent, 0);
        assert!(!hub.pending_save);
    }

    #[test]
    fn changing_just_the_group_effect_wakes_the_worker_with_the_base_profile() {
        use ngine_core::desk::{SyncMode, studio::Library};
        let mut device = wired("Pulsefire Dart", "a");
        let (tx, rx) = channel();
        device.leds = Some(tx);
        let (mut hub, _commands, _levels) = hub(vec![device]);
        let base = SyncProfile {
            enabled: true,
            mode: SyncMode::Solid,
            ..Default::default()
        };
        let mut library = Library::new(base, Layout::default());
        let id = library.add_group("Mouse").unwrap();
        assert!(library.toggle_group(id));
        assert!(library.toggle_member(id, Element::Mouse.into()));
        hub.observe(Event::Sync(base, Arc::new(library.effective_layout())));
        assert_eq!(rx.try_recv().unwrap().group, None);
        let group = SyncProfile {
            mode: SyncMode::Desk,
            ..base
        };
        library.active_mut().effects.insert(id, group);
        hub.observe(Event::Sync(base, Arc::new(library.effective_layout())));
        let scene = rx.try_recv().unwrap();
        assert_eq!(scene.shared, Some(base));
        assert_eq!(scene.group, Some(group));
        library.active_mut().effects.clear();
        hub.observe(Event::Sync(base, Arc::new(library.effective_layout())));
        assert_eq!(rx.try_recv().unwrap().group, None);
    }

    #[test]
    fn hiding_one_mouse_restores_its_local_animation_without_changing_the_profile() {
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "a", "Mysz 1");
        layout.assign(Element::Mouse, "b", "Mysz 2");
        let first = layout.slots(Element::Mouse).next().unwrap();
        let fake = |id| {
            let mut device = wired("Pulsefire Haste 2", id);
            device.look = look(Effect::Breathe);
            let (tx, rx) = channel();
            device.leds = Some(tx);
            (device, rx)
        };
        let (a, first_leds) = fake("a");
        let (b, second_leds) = fake("b");
        let profile = SyncProfile {
            enabled: true,
            ..Default::default()
        };
        assert!(
            fake("not-on-map")
                .0
                .shared_profile(profile, &layout)
                .is_none()
        );
        let (mut hub, _commands, _levels) = hub(vec![a, b]);
        hub.observe(Event::Sync(profile, Arc::new(layout.clone())));
        assert_eq!(first_leds.try_recv().unwrap().shared, Some(profile));
        assert_eq!(second_leds.try_recv().unwrap().shared, Some(profile));
        layout.set_visible(first, false);
        hub.observe(Event::Sync(profile, Arc::new(layout.clone())));
        let restored = first_leds.try_recv().unwrap();
        assert_eq!(restored.shared, None);
        assert_eq!(restored.look, look(Effect::Breathe));
        assert!(second_leds.try_recv().is_err());
        layout.set_visible(first, true);
        hub.observe(Event::Sync(profile, Arc::new(layout)));
        assert_eq!(first_leds.try_recv().unwrap().shared, Some(profile));
        assert!(second_leds.try_recv().is_err());
    }

    #[test]
    fn identical_mice_have_distinct_commands_events_and_led_workers() {
        let (mut hub, commands, _levels) = hub(vec![]);
        let model = named("Pulsefire Haste 2");
        let a = hid::Target::new(model, "a", "path-a");
        let b = hid::Target::new(model, "b", "path-b");
        let dpi = |dpi| Motion { dpi, rate: 1000 };
        for (target, resolution) in [(&b, 800), (&a, 1600)] {
            let key = config::profile_key(model, &target.instance);
            hub.saved.set(
                &key,
                Settings {
                    motion: Some(dpi(resolution)),
                },
            );
            hub.attach(target.clone(), false);
            assert!(
                matches!(commands.try_recv(), Ok(hid::Message::Send(to, Command::Motion(motion)))
                if to == *target && motion == dpi(resolution))
            );
        }
        assert_eq!(hub.devices.len(), 2);
        assert_eq!(hub.view("b").unwrap().target, b);
        assert!(hub.view("elsewhere").is_none());
        let (led_a, rx_a) = channel();
        let (led_b, rx_b) = channel();
        hub.devices[0].leds = Some(led_a);
        hub.devices[1].leds = Some(led_b);
        hub.devices[0].look = look(Effect::Fire);
        hub.devices[1].look = look(Effect::Rain);
        let sync = SyncProfile {
            enabled: true,
            ..Default::default()
        };
        hub.observe(Event::Sync(sync, Arc::default()));
        assert_eq!(rx_a.try_recv().unwrap().look, look(Effect::Fire));
        assert_eq!(rx_b.try_recv().unwrap().look, look(Effect::Rain));
        hub.observe(Event::Sync(SyncProfile::default(), Arc::default()));
        assert!(hub.observe(Event::Change(b.clone(), Change::Battery(42))));
        assert_eq!(hub.devices[0].state.battery, None);
        assert_eq!(hub.devices[1].state.battery, Some(42));
        hub.detach(b.clone());
        assert_eq!(hub.devices.len(), 1);
        assert_eq!(hub.devices[0].target, a);
        let replacement = hid::Target::new(model, "b", "path-b");
        hub.attach(replacement.clone(), false);
        assert!(!hub.observe(Event::Change(b.clone(), Change::Battery(99))));
        hub.detach(b);
        assert_eq!(hub.devices.len(), 2);
        assert_eq!(hub.devices[1].target, replacement);
        assert_eq!(hub.devices[1].state.battery, None);
    }

    #[test]
    fn old_lights_move_once_and_a_failed_save_keeps_them_in_the_file() {
        let (mut hub, _commands, _levels) = hub(vec![]);
        hub.saved = config::parse("[QuadCast 2]\nmode=breathe\n");
        let mut mic = wired("QuadCast 2", "a");
        assert!(!hub.adopt_old_look(&mut mic, |_, _| false));
        assert_eq!(mic.look.lighting.effect, Effect::Breathe);
        assert!(hub.adopt_old_look(&mut mic, |key, look| {
            assert_eq!(key, "microphone/a");
            assert_eq!(look.lighting.color, Rgb(255, 0, 0));
            true
        }));
        assert!(hub.saved.old_look(mic.model, &mic.key).is_none());
        // Od teraz liczy się tylko wygląd z panelu.
        hub.looks.insert(mic.look_key.clone(), look(Effect::Fire));
        assert!(!hub.adopt_old_look(&mut mic, |_, _| panic!("drugie przeniesienie")));
        assert_eq!(mic.look, look(Effect::Fire));
    }

    #[test]
    fn a_saved_look_reaches_only_its_own_device() {
        let fake = |id| {
            let mut device = wired("Pulsefire Haste 2", id);
            let (tx, rx) = channel();
            device.leds = Some(tx);
            (device, rx)
        };
        let ((a, first), (b, second)) = (fake("a"), fake("b"));
        let key = b.look_key.clone();
        let (mut hub, _commands, _levels) = hub(vec![a, b]);
        let looks = Looks::from([(key, look(Effect::Aurora))]);
        assert!(!hub.observe(Event::Looks(looks.clone())));
        assert!(first.try_recv().is_err());
        assert_eq!(second.try_recv().unwrap().look, look(Effect::Aurora));
        hub.observe(Event::Looks(looks));
        assert!(second.try_recv().is_err());
        hub.observe(Event::Looks(Looks::new()));
        assert!(!second.try_recv().unwrap().active());
    }

    #[test]
    fn sync_uses_one_worker_and_returns_to_latest_local_effect_then_releases_it() {
        let mut device = wired("Pulsefire Dart", "a");
        let (tx, rx) = channel();
        device.leds = Some(tx);
        let mut profile = SyncProfile {
            enabled: true,
            ..Default::default()
        };
        let layout = Layout::default();
        device.update_leds(profile, &layout);
        assert_eq!(rx.try_recv().unwrap().shared, Some(profile));
        device.look = look(Effect::Solid);
        profile.enabled = false;
        device.update_leds(profile, &layout);
        let restored = rx.try_recv().unwrap();
        assert!(restored.shared.is_none());
        assert_eq!(restored.look, device.look);
        device.look = Look::default();
        device.update_leds(profile, &layout);
        // Ten sam wątek dostaje polecenie oddania świateł.
        assert!(!rx.try_recv().unwrap().active());
        device.leds = None;
        device.update_leds(profile, &layout);
        assert!(device.leds.is_none());
    }

    #[test]
    fn sync_activates_factory_lights_and_restores_the_original_settings() {
        let mut device = wired("QuadCast 2", "a");
        let mut profile = SyncProfile::default();
        let mut layout = Layout::default();
        layout.set_visible(ngine_core::layout::Element::Microphone, true);
        assert!(!device.scene(profile, &layout).unwrap().active());
        profile.enabled = true;
        let synced = device.scene(profile, &layout).unwrap();
        assert!(synced.active() && synced.shared == Some(profile));
        device.state.muted = Some(true);
        assert!(device.scene(profile, &layout).unwrap().dark);
        profile.enabled = false;
        assert!(!device.scene(profile, &layout).unwrap().active());
        assert_eq!(device.look, Look::default());
    }

    #[test]
    fn repeated_status_does_not_invalidate_ui_and_sleep_clears_the_battery() {
        let target = hid::Target::new(named("Cloud III Wireless"), "a", "");
        let mut device = Device::new(target, true, Settings::default());
        for change in [
            Change::Awake(true),
            Change::Muted(true),
            Change::Battery(82),
            Change::Charge(Charge::Charging),
            Change::Awake(false),
        ] {
            assert!(device.change(change));
            assert!(!device.change(change));
        }
        assert_eq!(
            (device.state.battery, device.state.charge),
            (None, Charge::None)
        );
    }

    #[test]
    fn tray_cannot_unmute_a_physically_muted_mic_or_target_a_sleeping_headset() {
        let (mut hub, hid_rx, audio_rx) = hub(vec![]);
        let mic = named("QuadCast S");
        let headset = named("Cloud III Wireless");
        hub.attach(hid::Target::new(headset, "headset", ""), true);
        assert!(hub.microphone().is_none());
        let target = hid::Target::new(mic, "mic", "");
        hub.attach(target.clone(), false);
        assert!(hub.device(&target).unwrap().leds.is_none());
        assert!(hub.observe(Event::Change(target, Change::Muted(true))));
        audio_rx.try_iter().for_each(drop);
        hub.observe(Event::ToggleMute);
        assert!(audio_rx.try_recv().is_err());
        assert!(hid_rx.try_recv().is_err());
        drop(hub);
        assert!(matches!(hid_rx.try_recv(), Ok(hid::Message::Shutdown)));
        assert!(matches!(audio_rx.try_recv(), Ok(audio::Command::Shutdown)));
    }

    #[test]
    fn panel_orders_reach_only_their_own_device_and_mute_uses_the_right_path() {
        let solo = wired("SoloCast", "solo");
        let quad = wired("QuadCast S", "quad");
        let (solo_target, quad_target) = (solo.target.clone(), quad.target.clone());
        let (mut hub, commands, levels) = hub(vec![solo, quad]);
        assert!(!hub.obey(&solo_target, Order::Mute(true)));
        assert!(matches!(
            commands.try_recv(),
            Ok(hid::Message::Send(to, Command::Mute(true))) if to == solo_target
        ));
        assert!(levels.try_recv().is_err());
        hub.obey(&quad_target, Order::Mute(true));
        assert!(matches!(
            levels.try_recv(),
            Ok(audio::Command::Mute(model, true)) if model.name == "QuadCast S"
        ));
        hub.obey(&quad_target, Order::Level(Side::Gain, 40));
        assert!(matches!(
            levels.try_recv(),
            Ok(audio::Command::Set(_, Side::Gain, value)) if value == 0.4
        ));
    }

    #[test]
    fn temporary_resolution_is_kept_for_reconnection_until_released() {
        let mouse = wired("Pulsefire Haste 2", "a");
        let target = mouse.target.clone();
        let (mut hub, commands, _levels) = hub(vec![mouse]);
        let motion = Motion {
            dpi: 1600,
            rate: 500,
        };
        assert!(hub.obey(&target, Order::Motion(Some(motion))));
        assert!(matches!(
            commands.try_recv(),
            Ok(hid::Message::Send(_, Command::Motion(sent))) if sent == motion
        ));
        assert_eq!(hub.view("a").unwrap().motion, Some(motion));
        assert!(hub.obey(&target, Order::Motion(None)));
        assert_eq!(hub.view("a").unwrap().motion, None);
        assert!(matches!(commands.try_recv(), Ok(hid::Message::ForgetMotion(to)) if to == target));
        assert!(commands.try_recv().is_err());
    }
}
