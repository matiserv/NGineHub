//! Podłączone urządzenia i ich stan, widziane przez panel i zasobnik.

use std::sync::mpsc::Sender;
use std::time::Duration;

use gpui::{Context, Task};

use crate::Event;
use crate::audio::{self, Level, Side};
use crate::config::{self, Saved, Settings};
use crate::devices::{Charge, Kind, Model, Noise, Polar};
use crate::hid;
use crate::lighting::{self, Lighting, Mode, Scene};
use crate::models::MODELS;
use crate::protocol::{Change, Command, Motion};

pub struct Device {
    pub model: &'static Model,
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
        Self {
            model,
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
        self.connected && self.awake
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

    fn scene(&self) -> Option<Scene> {
        let lights = self.model.lights.as_ref()?;
        let paths = match (lights.paths, self.wireless) {
            ([], true) => self.model.dongle,
            ([], false) => self.model.control,
            (paths, _) => paths,
        };
        Some(Scene {
            kind: self.model.kind,
            lighting: self.settings.lighting,
            lights,
            paths,
            awake: self.awake,
            dark: self.model.kind == Kind::Microphone && self.muted(),
        })
    }

    fn update_leds(&mut self) {
        let Some(scene) = self
            .scene()
            .filter(|s| self.ready() && s.lighting.mode != Mode::Device)
        else {
            self.leds = None;
            return;
        };
        match &self.leds {
            Some(leds) => {
                let _ = leds.send(scene);
            }
            None => self.leds = Some(lighting::spawn(scene)),
        }
    }
}

pub struct Hub {
    /// Podłączone urządzenia, a gdy nie ma żadnego, to ostatnio używane.
    pub devices: Vec<Device>,
    /// Urządzenie pokazane w oknie.
    pub selected: usize,
    pub autostart: bool,
    saved: Saved,
    hid: Sender<hid::Message>,
    audio: Sender<audio::Command>,
    pending_save: Option<Task<()>>,
}

impl Hub {
    pub fn new(events: async_channel::Sender<Event>) -> Self {
        let saved = config::load();
        let last = MODELS.iter().find(|model| saved.last == model.name);
        let model = last.unwrap_or(&MODELS[0]);
        Self {
            devices: vec![Device::new(model, saved.get(model))],
            selected: 0,
            autostart: config::autostart(),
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
            Event::Connected { model, wireless } => self.attach(model, wireless),
            Event::Disconnected(model) => self.detach(model),
            Event::Change(model, change) => {
                let known = self.devices.iter_mut().find(|d| d.model == model);
                let Some(device) = known.filter(|d| d.connected) else {
                    return false;
                };
                let before = (device.awake, device.muted());
                if !device.change(change) {
                    return false;
                }
                let after = (device.awake, device.muted());
                if before != after {
                    device.update_leds();
                }
                if after.0 && !before.0 {
                    self.send_motion(model);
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

    fn attach(&mut self, model: &'static Model, wireless: bool) {
        self.flush_pending();
        let shown = self.shown().model.name;
        // Urządzenie, którego już nie ma, trzymaliśmy tylko po to, żeby okno
        // nie było puste.
        self.devices.retain(|d| d.connected && d.model != model);
        let mut device = Device::new(model, self.saved.get(model));
        (device.connected, device.wireless, device.awake) = (true, wireless, !wireless);
        device.update_leds();
        self.devices.push(device);
        let order = |model: &Model| MODELS.iter().position(|m| m == model);
        self.devices.sort_by_key(|device| order(device.model));
        self.show(shown);

        if !model.audio.is_empty() {
            let _ = self.audio.send(audio::Command::Attach(model));
        }
        if !wireless {
            self.send_motion(model);
        }
    }

    fn detach(&mut self, model: &'static Model) {
        self.flush_pending();
        let _ = self.audio.send(audio::Command::Detach(model));
        let shown = self.shown().model.name;
        if self.devices.len() > 1 {
            self.devices.retain(|device| device.model != model);
        } else if let Some(device) = self.devices.first_mut().filter(|d| d.model == model) {
            *device = Device::new(model, device.settings);
        }
        self.show(shown);
    }

    /// Pokazuje urządzenie, które użytkownik wybrał ostatnio, a jeśli go nie
    /// ma, to zostaje przy podanym.
    fn show(&mut self, name: &str) {
        let place = |name: &str| self.devices.iter().position(|d| d.model.name == name);
        self.selected = place(&self.saved.last).or_else(|| place(name)).unwrap_or(0);
    }

    pub fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = index.min(self.devices.len() - 1);
        self.saved.last = self.shown().model.name.into();
        self.save_later(cx);
    }

    fn send(&self, command: Command) {
        let message = hid::Message::Send(self.shown().model, command);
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
        let _ = self
            .hid
            .send(hid::Message::Send(model, Command::Mute(mute)));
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
        let device = self.shown_mut();
        change(&mut device.settings.lighting);
        device.update_leds();
        self.save_later(cx);
    }

    pub fn set_motion(&mut self, cx: &mut Context<Self>, motion: Option<Motion>) {
        self.shown_mut().settings.motion = motion;
        self.save_later(cx);
    }

    /// Wysyła do myszy zapisaną rozdzielczość, jeśli użytkownik ją ustawił.
    fn send_motion(&self, model: &'static Model) {
        let device = self.devices.iter().find(|d| d.model == model);
        if let Some(motion) = device.and_then(|device| device.settings.motion) {
            let command = Command::Motion(motion);
            let _ = self.hid.send(hid::Message::Send(model, command));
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
            if self.saved.get(model).motion != settings.motion {
                self.send_motion(model);
            }
            self.saved.set(model, settings);
        }
        if self.saved.last.is_empty() {
            self.saved.last = self.shown().model.name.into();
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
    use std::sync::mpsc::channel;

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
            saved: Saved::default(),
            hid,
            audio,
            pending_save: None,
        };
        hub.attach(headset, true);
        assert!(hub.microphone().is_none());
        hub.attach(mic, false);
        assert!(hub.shown().leds.is_none());
        assert!(hub.apply(Event::Change(mic, Change::Muted(true))));
        audio_rx.try_iter().for_each(drop);
        hub.apply(Event::ToggleMute);
        assert!(audio_rx.try_recv().is_err());
        assert!(hid_rx.try_recv().is_err());
        drop(hub);
        assert!(matches!(hid_rx.try_recv(), Ok(hid::Message::Shutdown)));
        assert!(matches!(audio_rx.try_recv(), Ok(audio::Command::Shutdown)));
    }
}
