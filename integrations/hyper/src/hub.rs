//! Podłączone urządzenia i ich stan. Tu spotykają się panel, zasobnik,
//! podświetlenie i wątki, które rozmawiają ze sprzętem.

use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use gpui::{Context, Task};
use ngine_core::desk::SyncProfile;
use ngine_core::layout::Layout;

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
    fn new(target: hid::Target, wireless: bool, settings: Settings) -> Self {
        let model = target.model;
        Self {
            model,
            key: config::profile_key(model, &target.instance),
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
            self.state.charge = Charge::None;
        }
        before != (self.awake, self.state)
    }

    fn shared_profile(&self, profile: SyncProfile, layout: &Layout) -> Option<SyncProfile> {
        let element = ngine_ui::DeviceKind::from(self.model.kind).art();
        (profile.enabled
            && self.model.lights.is_some()
            && layout.includes(element, Some(&self.target.instance)))
        .then_some(profile)
    }

    fn scene(&self, profile: SyncProfile, layout: &Layout) -> Option<Scene> {
        let lights = self.model.lights.as_ref()?;
        Some(Scene {
            kind: self.model.kind,
            lighting: self.settings.lighting,
            zones: self.settings.zones,
            shared: self.shared_profile(profile, layout),
            lights,
            awake: self.awake,
            dark: self.model.kind == Kind::Microphone && self.muted(),
        })
    }

    fn update_leds(&mut self, profile: SyncProfile, layout: &Layout) {
        let Some(scene) = self
            .scene(profile, layout)
            .filter(|s| self.ready() && s.active())
        else {
            self.leds = None;
            return;
        };
        if self
            .leds
            .as_ref()
            .is_some_and(|leds| leds.send(scene).is_ok())
        {
            return;
        }
        self.leds = Some(lighting::spawn(self.target.clone(), scene));
    }
}

pub struct Hub {
    pub devices: Vec<Device>,
    pub autostart: bool,
    sync: SyncProfile,
    layout: Arc<Layout>,
    saved: Saved,
    hid: Sender<hid::Message>,
    audio: Sender<audio::Command>,
    pending_save: Option<Task<()>>,
}

impl Hub {
    pub fn new(events: async_channel::Sender<Event>) -> Self {
        Self {
            devices: vec![],
            autostart: config::autostart(),
            sync: SyncProfile::default(),
            layout: Arc::default(),
            saved: config::load(),
            hid: hid::spawn(events.clone()),
            audio: audio::spawn(events),
            pending_save: None,
        }
    }

    pub fn device(&self, target: &hid::Target) -> Option<&Device> {
        self.devices.iter().find(|device| device.target == *target)
    }

    fn device_mut(&mut self, target: &hid::Target) -> Option<&mut Device> {
        self.devices
            .iter_mut()
            .find(|device| device.target == *target)
    }

    pub fn shared_rgb(&self, device: &Device) -> bool {
        device.ready() && device.shared_profile(self.sync, &self.layout).is_some()
    }

    /// Mikrofon, którym steruje zasobnik.
    pub fn microphone(&self) -> Option<&Device> {
        let having = |kind| {
            let mut devices = self.devices.iter();
            devices.find(move |device| device.ready() && device.model.kind == kind)
        };
        having(Kind::Microphone).or_else(|| having(Kind::Headset))
    }

    /// Zwraca true tylko wtedy, gdy okno i ikony wymagają odświeżenia.
    pub fn apply(&mut self, event: Event, cx: &mut Context<Self>) -> bool {
        match event {
            Event::Order(target, order) => {
                if self.obey(&target, order) {
                    self.save_later(cx);
                }
                true
            }
            event => self.observe(event),
        }
    }

    fn observe(&mut self, event: Event) -> bool {
        match event {
            Event::Sync(profile, layout) => {
                let moved_gradient = profile.mode
                    == ngine_core::desk::SyncMode::Effect(ngine_core::config::Effect::Gradient)
                    && self.layout != layout;
                for device in &mut self.devices {
                    let next = device.shared_profile(profile, &layout);
                    if next != device.shared_profile(self.sync, &self.layout)
                        || (moved_gradient && next.is_some())
                    {
                        device.update_leds(profile, &layout);
                    }
                }
                self.sync = profile;
                self.layout = layout;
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
            Event::Order(..) | Event::Show | Event::Quit => return false,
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
        let device = self
            .devices
            .iter()
            .find(|device| &*device.target.instance == instance && device.target.alive())?;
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

    pub fn edit_lights(
        &mut self,
        target: &hid::Target,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Settings),
    ) {
        let (sync, layout) = (self.sync, self.layout.clone());
        // Nie kieruj kliknięcia do sprzętu odłączonego pomiędzy narysowaniem
        // kontrolki a odebraniem zdarzenia.
        let Some(device) = self.device_mut(target) else {
            return;
        };
        change(&mut device.settings);
        device.update_leds(sync, &layout);
        self.save_later(cx);
    }

    /// Wysyła do myszy zapisaną rozdzielczość, jeśli użytkownik ją ustawił.
    fn send_motion(&self, target: &hid::Target) {
        let device = self.device(target).filter(|device| device.ready());
        if let Some(motion) = device.and_then(|device| device.settings.motion) {
            let command = Command::Motion(motion);
            let _ = self.hid.send(hid::Message::Send(target.clone(), command));
        }
    }

    /// Przeciąganie suwaka zapisuje plik raz, po puszczeniu.
    fn save_later(&mut self, cx: &mut Context<Self>) {
        self.pending_save = Some(cx.spawn(async move |hub, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = hub.update(cx, |hub, _| hub.flush_pending());
        }));
    }

    /// Odpięcie urządzenia albo zamknięcie panelu może wyprzedzić timer.
    fn flush_pending(&mut self) {
        if self.pending_save.take().is_none() {
            return;
        }
        for device in &self.devices {
            self.saved.set(&device.key, device.settings);
        }
        config::save(&self.saved);
    }

    pub fn shutdown(&mut self) {
        self.flush_pending();
        for device in &mut self.devices {
            device.leds = None;
        }
        let _ = self.hid.send(hid::Message::Shutdown);
        let _ = self.audio.send(audio::Command::Shutdown);
    }

    pub fn toggle_autostart(&mut self) {
        config::set_autostart(!self.autostart);
        self.autostart = config::autostart();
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
    use ngine_core::layout::Element;
    use std::sync::mpsc::{Receiver, channel};

    fn wired(name: &str, instance: &str) -> Device {
        let target = hid::Target::new(named(name), instance, "fake");
        Device::new(target, false, Settings::default())
    }

    /// Hub bez wątków. Polecenia dla HID i Windows trafiają do kanałów testu.
    fn hub(devices: Vec<Device>) -> (Hub, Receiver<hid::Message>, Receiver<audio::Command>) {
        let (hid, commands) = channel();
        let (audio, levels) = channel();
        let hub = Hub {
            devices,
            autostart: false,
            sync: SyncProfile::default(),
            layout: Arc::default(),
            saved: Saved::default(),
            hid,
            audio,
            pending_save: None,
        };
        (hub, commands, levels)
    }

    #[test]
    fn hiding_one_mouse_restores_its_local_animation_without_changing_the_profile() {
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "a", "Mysz 1");
        layout.assign(Element::Mouse, "b", "Mysz 2");
        let first = layout.slots(Element::Mouse).next().unwrap();
        let fake = |id| {
            let mut device = wired("Pulsefire Haste 2", id);
            device.settings.lighting.mode = lighting::Mode::Breathe;
            device.settings.lighting.background = [0, 0, 70];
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
        assert!(hub.shared_rgb(&hub.devices[0]));
        layout.set_visible(first, false);
        hub.observe(Event::Sync(profile, Arc::new(layout.clone())));
        assert!(!hub.shared_rgb(&hub.devices[0]));
        let restored = first_leds.try_recv().unwrap();
        assert_eq!(restored.shared, None);
        assert_eq!(restored.lighting.mode, lighting::Mode::Breathe);
        assert_eq!(restored.lighting.background, [0, 0, 70]);
        assert!(second_leds.try_recv().is_err());
        layout.set_visible(first, true);
        hub.observe(Event::Sync(profile, Arc::new(layout)));
        assert!(hub.shared_rgb(&hub.devices[0]));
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
                    ..Default::default()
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
        hub.devices[0].settings.lighting.color = [255, 0, 0];
        hub.devices[1].settings.lighting.color = [0, 255, 0];
        let sync = SyncProfile {
            enabled: true,
            ..Default::default()
        };
        hub.observe(Event::Sync(sync, Arc::default()));
        assert_eq!(rx_a.try_recv().unwrap().lighting.color, [255, 0, 0]);
        assert_eq!(rx_b.try_recv().unwrap().lighting.color, [0, 255, 0]);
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
        device.settings.lighting.mode = lighting::Mode::Solid;
        profile.enabled = false;
        device.update_leds(profile, &layout);
        let restored = rx.try_recv().unwrap();
        assert!(restored.shared.is_none());
        assert_eq!(restored.lighting, device.settings.lighting);
        device.settings.lighting.mode = lighting::Mode::Device;
        device.update_leds(profile, &layout);
        assert!(device.leds.is_none());
        assert!(matches!(
            rx.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn sync_activates_factory_lights_and_restores_the_original_settings() {
        let mut device = wired("QuadCast 2", "a");
        let own = device.settings.lighting;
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
        assert_eq!(device.settings.lighting, own);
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
        assert!(commands.try_recv().is_err());
    }
}
