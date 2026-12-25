//! Podłączone urządzenia i ich stan, widziane przez panel i zasobnik.

use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use gpui::{Context, Task};
use ngine_core::desk::SyncProfile;
use ngine_core::layout::Layout;

use crate::Event;
use crate::audio::{self, Level, Side};
use crate::config::{self, Saved, Settings};
use crate::devices::{Charge, Kind, Model, Noise, Polar};
use crate::hid;
use crate::lighting::{self, Lighting, Scene};
use crate::models::MODELS;
use crate::protocol::{Change, Command, Motion};

pub struct Device {
    pub model: &'static Model,
    pub target: hid::Target,
    pub key: String,
    pub connected: bool,
    /// Połączone przez odbiornik radiowy.
    wireless: bool,
    /// Wyłączone słuchawki i uśpiona mysz nie odpowiadają.
    pub awake: bool,
    pub polar: Option<Polar>,
    pub high_pass: bool,
    pub gain: Option<Level>,
    pub volume: Option<Level>,
    pub battery: Option<u8>,
    pub charge: Charge,
    pub sidetone: bool,
    /// Minuty bezczynności, po których słuchawki się wyłączą.
    pub auto_off: Option<u16>,
    pub noise: Option<Noise>,
    pub settings: Settings,
    /// Wyciszenie w samym urządzeniu.
    muted: bool,
    leds: Option<Sender<Scene>>,
}

impl Device {
    fn new(model: &'static Model, settings: Settings) -> Self {
        Self::from_target(hid::Target::new(model, "", ""), model.name.into(), settings)
    }

    fn from_target(target: hid::Target, key: String, settings: Settings) -> Self {
        Self {
            model: target.model,
            target,
            key,
            connected: false,
            wireless: false,
            awake: false,
            polar: None,
            high_pass: false,
            gain: None,
            volume: None,
            battery: None,
            charge: Charge::None,
            sidetone: false,
            auto_off: None,
            noise: None,
            settings,
            muted: false,
            leds: None,
        }
    }

    /// Urządzenie jest podłączone i odpowiada.
    pub fn ready(&self) -> bool {
        self.connected && self.awake && self.target.alive()
    }

    /// Mikrofon milczy, jeśli wyciszono go w urządzeniu albo w Windows.
    pub fn muted(&self) -> bool {
        self.muted || self.gain.is_some_and(|gain| gain.muted)
    }

    /// Wyciszono ręcznie urządzenie, którego program nie umie włączyć.
    pub fn muted_by_hand(&self) -> bool {
        self.muted && self.model.muted_by_windows()
    }

    /// Raporty okresowe często powtarzają poprzedni stan.
    fn change(&mut self, change: Change) -> bool {
        fn update<T: PartialEq>(current: &mut T, next: T) -> bool {
            std::mem::replace(current, next) != *current
        }

        match change {
            // Na kablu urządzenie działa zawsze.
            Change::Awake(awake) if self.wireless => {
                let changed = update(&mut self.awake, awake);
                if !awake {
                    // Po włączeniu słuchawki mogą zgłosić co innego.
                    let had_battery = self.battery.take().is_some();
                    let charging = update(&mut self.charge, Charge::None);
                    return changed || had_battery || charging;
                }
                changed
            }
            Change::Awake(_) => false,
            Change::Muted(muted) => update(&mut self.muted, muted),
            Change::Polar(polar) => update(&mut self.polar, Some(polar)),
            Change::HighPass(on) => update(&mut self.high_pass, on),
            Change::Battery(percent) => update(&mut self.battery, Some(percent)),
            Change::Charge(charge) => update(&mut self.charge, charge),
            Change::Sidetone(on) => update(&mut self.sidetone, on),
            Change::AutoOff(minutes) => update(&mut self.auto_off, Some(minutes)),
            Change::Noise(noise) => update(&mut self.noise, Some(noise)),
            Change::Gain(level) => update(&mut self.gain, level),
            Change::Volume(level) => update(&mut self.volume, level),
        }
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
    /// Podłączone urządzenia, a gdy nie ma żadnego, to ostatnio używane.
    pub devices: Vec<Device>,
    /// Urządzenie pokazane w oknie.
    pub selected: usize,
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
        let saved = config::load();
        let name = saved.last.split('@').next().unwrap_or_default();
        let last = MODELS.iter().find(|model| name == model.name);
        let model = last.unwrap_or(&MODELS[0]);
        let key = last.map_or_else(|| model.name.into(), |_| saved.last.clone());
        let mut previous = Device::new(model, saved.profile(model, &key));
        previous.key = key;
        Self {
            devices: vec![previous],
            selected: 0,
            autostart: config::autostart(),
            sync: SyncProfile::default(),
            layout: Arc::default(),
            saved,
            hid: hid::spawn(events.clone()),
            audio: audio::spawn(events),
            pending_save: None,
        }
    }

    pub fn shown(&self) -> &Device {
        &self.devices[self.selected]
    }

    pub fn shown_mut(&mut self) -> &mut Device {
        &mut self.devices[self.selected]
    }

    pub fn shared_rgb(&self) -> bool {
        let device = self.shown();
        device.ready() && device.shared_profile(self.sync, &self.layout).is_some()
    }

    pub fn connected(&self) -> bool {
        self.devices.iter().any(|device| device.connected)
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
    pub fn apply(&mut self, event: Event) -> bool {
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
                return self.apply(Event::Change(device.target.clone(), change));
            }
            Event::Change(target, change) => {
                let known = self.devices.iter_mut().find(|d| d.target == target);
                let Some(device) = known.filter(|d| d.connected && target.alive()) else {
                    return false;
                };
                let before = (device.awake, device.muted());
                if !device.change(change) {
                    return false;
                }
                let after = (device.awake, device.muted());
                if before != after {
                    device.update_leds(self.sync, &self.layout);
                }
                if after.0 && !before.0 {
                    self.send_motion(&target);
                }
            }
            Event::ToggleMute => {
                if let Some(model) = self.microphone().map(|device| device.model) {
                    self.toggle_mute(model);
                }
                return false;
            }
            Event::Show | Event::Quit => return false,
        }
        true
    }

    fn attach(&mut self, target: hid::Target, wireless: bool) {
        self.flush_pending();
        let shown = self.shown().key.clone();
        let model = target.model;
        let key = config::profile_key(model, &target.instance);
        // Urządzenie, którego już nie ma, trzymaliśmy tylko po to, żeby okno
        // nie było puste.
        self.devices.retain(|d| d.connected && d.key != key);
        let settings = self.saved.profile(model, &key);
        let mut device = Device::from_target(target.clone(), key, settings);
        (device.connected, device.wireless, device.awake) = (true, wireless, !wireless);
        device.update_leds(self.sync, &self.layout);
        self.devices.push(device);
        let order = |model: &Model| MODELS.iter().position(|m| m.name == model.name);
        self.devices
            .sort_by(|a, b| order(a.model).cmp(&order(b.model)).then(a.key.cmp(&b.key)));
        self.show(&shown);

        if !model.audio.is_empty() {
            let _ = self.audio.send(audio::Command::Attach(model));
        }
        if !wireless {
            self.send_motion(&target);
        }
    }

    fn detach(&mut self, target: hid::Target) {
        if !self.devices.iter().any(|d| d.target == target) {
            return;
        }
        self.flush_pending();
        if !target.model.audio.is_empty() {
            let _ = self.audio.send(audio::Command::Detach(target.model));
        }
        let shown = self.shown().key.clone();
        if self.devices.len() > 1 {
            self.devices.retain(|device| device.target != target);
        } else if let Some(device) = self.devices.first_mut() {
            *device = Device::from_target(target, shown.clone(), device.settings);
        }
        self.show(&shown);
    }

    /// Pokazuje urządzenie, które użytkownik wybrał ostatnio, a jeśli go nie
    /// ma, to zostaje przy podanym.
    fn show(&mut self, name: &str) {
        let place = |key: &str| self.devices.iter().position(|d| d.key == key);
        self.selected = place(&self.saved.last).or_else(|| place(name)).unwrap_or(0);
    }

    pub fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.devices.len() {
            return;
        }
        self.selected = index;
        self.saved.last = self.shown().key.clone();
        self.save_later(cx);
    }

    fn send(&self, command: Command) {
        let message = hid::Message::Send(self.shown().target.clone(), command);
        let _ = self.hid.send(message);
    }

    pub fn toggle_mute(&mut self, model: &'static Model) {
        let Some(device) = self.devices.iter().find(|d| d.model == model) else {
            return;
        };
        // Ikona w zasobniku musi respektować blokadę sprzętową tak jak panel.
        if !device.ready() || device.muted_by_hand() || !model.has_microphone() {
            return;
        }
        let mute = !device.muted();
        if !mute || model.muted_by_windows() {
            let _ = self.audio.send(audio::Command::Mute(model, mute));
        }
        let _ = self.hid.send(hid::Message::Send(
            device.target.clone(),
            Command::Mute(mute),
        ));
    }

    pub fn set_polar(&self, polar: Polar) {
        self.send(Command::Polar(polar));
    }

    pub fn toggle_high_pass(&self) {
        self.send(Command::HighPass(!self.shown().high_pass));
    }

    pub fn toggle_sidetone(&mut self) {
        let on = !self.shown().sidetone;
        // Część słuchawek nie odpowiada na pytanie o odsłuch.
        self.shown_mut().sidetone = on;
        self.send(Command::Sidetone(on));
    }

    pub fn set_auto_off(&mut self, minutes: u16) {
        self.shown_mut().auto_off = Some(minutes);
        self.send(Command::AutoOff(minutes));
    }

    pub fn set_noise(&mut self, noise: Noise) {
        self.shown_mut().noise = Some(noise);
        self.send(Command::Noise(noise));
    }

    pub fn set_level(&mut self, side: Side, value: f32) {
        let device = self.shown_mut();
        let level = match side {
            Side::Gain => &mut device.gain,
            Side::Volume => &mut device.volume,
        };
        if let Some(level) = level {
            level.value = value;
            let model = device.model;
            let _ = self.audio.send(audio::Command::Set(model, side, value));
        }
    }

    pub fn set_lighting(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Lighting)) {
        self.edit_lights(cx, |settings| change(&mut settings.lighting));
    }

    pub fn edit_lights(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        let device = &mut self.devices[self.selected];
        change(&mut device.settings);
        device.update_leds(self.sync, &self.layout);
        self.save_later(cx);
    }

    pub fn set_motion(&mut self, cx: &mut Context<Self>, motion: Option<Motion>) {
        self.shown_mut().settings.motion = motion;
        self.save_later(cx);
    }

    /// Wysyła do myszy zapisaną rozdzielczość, jeśli użytkownik ją ustawił.
    fn send_motion(&self, target: &hid::Target) {
        let device = self
            .devices
            .iter()
            .find(|d| d.target == *target && d.ready());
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
            let (model, settings) = (device.model, device.settings);
            if self.saved.profile(model, &device.key).motion != settings.motion {
                self.send_motion(&device.target);
            }
            self.saved.set(&device.key, settings);
        }
        if self.saved.last.is_empty() {
            self.saved.last = self.shown().key.clone();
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
    use std::sync::mpsc::channel;

    #[test]
    fn hiding_one_mouse_restores_its_local_animation_without_changing_the_profile() {
        let model = named("Pulsefire Haste 2");
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "a", "Mysz 1");
        layout.assign(Element::Mouse, "b", "Mysz 2");
        let first = layout.slots(Element::Mouse).next().unwrap();
        let fake = |id| {
            let target = hid::Target::new(model, id, "fake");
            let key = config::profile_key(model, id);
            let mut device = Device::from_target(target, key, Settings::default());
            device.connected = true;
            device.awake = true;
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
        let mut hub = Hub {
            devices: vec![a, b],
            selected: 0,
            autostart: false,
            sync: SyncProfile::default(),
            layout: Arc::default(),
            saved: Saved::default(),
            hid: channel().0,
            audio: channel().0,
            pending_save: None,
        };
        hub.apply(Event::Sync(profile, Arc::new(layout.clone())));
        assert_eq!(first_leds.try_recv().unwrap().shared, Some(profile));
        assert_eq!(second_leds.try_recv().unwrap().shared, Some(profile));
        assert!(hub.shared_rgb());
        layout.set_visible(first, false);
        hub.apply(Event::Sync(profile, Arc::new(layout.clone())));
        assert!(!hub.shared_rgb());
        let restored = first_leds.try_recv().unwrap();
        assert_eq!(restored.shared, None);
        assert_eq!(restored.lighting.mode, lighting::Mode::Breathe);
        assert_eq!(restored.lighting.background, [0, 0, 70]);
        assert!(second_leds.try_recv().is_err());
        layout.set_visible(first, true);
        hub.apply(Event::Sync(profile, Arc::new(layout)));
        assert!(hub.shared_rgb());
        assert_eq!(first_leds.try_recv().unwrap().shared, Some(profile));
        assert!(second_leds.try_recv().is_err());
    }

    #[test]
    fn identical_mice_have_distinct_commands_events_and_led_workers() {
        let (hid, commands) = channel();
        let (audio, _) = channel();
        let model = named("Pulsefire Haste 2");
        let a = hid::Target::new(model, "a", "path-a");
        let b = hid::Target::new(model, "b", "path-b");
        let mut hub = Hub {
            devices: vec![Device::new(model, Settings::default())],
            selected: 0,
            autostart: false,
            sync: SyncProfile::default(),
            layout: Arc::default(),
            saved: Saved::default(),
            hid,
            audio,
            pending_save: None,
        };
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
        assert_eq!(hub.shown().target, b);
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
        hub.apply(Event::Sync(sync, Arc::default()));
        assert_eq!(rx_a.try_recv().unwrap().lighting.color, [255, 0, 0]);
        assert_eq!(rx_b.try_recv().unwrap().lighting.color, [0, 255, 0]);
        hub.apply(Event::Sync(SyncProfile::default(), Arc::default()));
        assert!(hub.apply(Event::Change(b.clone(), Change::Battery(42))));
        assert_eq!(hub.devices[0].battery, None);
        assert_eq!(hub.devices[1].battery, Some(42));
        hub.detach(b.clone());
        assert_eq!(hub.shown().target, a);
        let replacement = hid::Target::new(model, "b", "path-b");
        hub.attach(replacement.clone(), false);
        assert!(!hub.apply(Event::Change(b.clone(), Change::Battery(99))));
        hub.detach(b);
        assert_eq!(hub.devices.len(), 2);
        assert_eq!(hub.devices[1].target, replacement);
        assert_eq!(hub.devices[1].battery, None);
    }

    #[test]
    fn sync_uses_one_worker_and_returns_to_latest_local_effect_then_releases_it() {
        let mut device = Device::new(named("Pulsefire Dart"), Settings::default());
        device.awake = true;
        device.connected = true;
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
        let mut device = Device::new(named("QuadCast 2"), Settings::default());
        device.awake = true;
        device.connected = true;
        let own = device.settings.lighting;
        let mut profile = SyncProfile::default();
        let mut layout = Layout::default();
        layout.set_visible(ngine_core::layout::Element::Microphone, true);
        assert!(!device.scene(profile, &layout).unwrap().active());
        profile.enabled = true;
        let synced = device.scene(profile, &layout).unwrap();
        assert!(synced.active() && synced.shared == Some(profile));
        device.muted = true;
        assert!(device.scene(profile, &layout).unwrap().dark);
        profile.enabled = false;
        assert!(!device.scene(profile, &layout).unwrap().active());
        assert_eq!(device.settings.lighting, own);
    }

    #[test]
    fn repeated_status_does_not_invalidate_ui_and_sleep_clears_the_battery() {
        let mut device = Device::new(named("Cloud III Wireless"), Settings::default());
        device.wireless = true;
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
        assert_eq!((device.battery, device.charge), (None, Charge::None));
    }

    #[test]
    fn tray_cannot_unmute_a_physically_muted_mic_or_target_a_sleeping_headset() {
        let (hid, hid_rx) = channel();
        let (audio, audio_rx) = channel();
        let mic = named("QuadCast S");
        let headset = named("Cloud III Wireless");
        let mut hub = Hub {
            devices: vec![Device::new(mic, Settings::default())],
            selected: 0,
            autostart: false,
            sync: SyncProfile::default(),
            layout: Arc::default(),
            saved: Saved::default(),
            hid,
            audio,
            pending_save: None,
        };
        hub.attach(hid::Target::new(headset, "headset", ""), true);
        assert!(hub.microphone().is_none());
        let target = hid::Target::new(mic, "mic", "");
        hub.attach(target.clone(), false);
        assert!(hub.shown().leds.is_none());
        assert!(hub.apply(Event::Change(target, Change::Muted(true))));
        audio_rx.try_iter().for_each(drop);
        hub.apply(Event::ToggleMute);
        assert!(audio_rx.try_recv().is_err());
        assert!(hid_rx.try_recv().is_err());
        drop(hub);
        assert!(matches!(hid_rx.try_recv(), Ok(hid::Message::Shutdown)));
        assert!(matches!(audio_rx.try_recv(), Ok(audio::Command::Shutdown)));
    }
}
