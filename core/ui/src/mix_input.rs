//! Windows input sources for the existing AudioNGine slider. No mixer writes
//! or global key hooks here. SteelSeries Dial remains owned by its engine.
use crate::{host::Navigation, widgets::*};
use gpui::{Context, ParentElement, SharedString};
use ngine_core::{
    adapters,
    bindings::Raw,
    chatmix::{Request, Source, call},
    lights::watch,
    t,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    sync::{LazyLock, Mutex, OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

/// A physical button stream is independent of the playback endpoint.
/// None disconnects the reader. Some(None) means no new edge.
pub type ButtonReader = Box<dyn FnMut() -> Option<Option<i16>>>;
pub struct ButtonProvider {
    pub id: &'static str,
    pub sources: fn() -> Vec<(String, String)>,
    pub open: fn(&str) -> Option<ButtonReader>,
}
static BUTTONS: OnceLock<&'static [ButtonProvider]> = OnceLock::new();
pub fn buttons(list: &'static [ButtonProvider]) {
    let _ = BUTTONS.set(list);
}

pub struct Provider {
    pub id: &'static str,
    pub sources: fn() -> Vec<(String, String)>,
    pub open: fn(&str) -> Option<ngine_core::device::balance::Reader>,
}
static PROVIDERS: OnceLock<&'static [Provider]> = OnceLock::new();
pub fn register(list: &'static [Provider]) {
    let _ = PROVIDERS.set(list);
}
fn providers() -> &'static [Provider] {
    PROVIDERS.get().copied().unwrap_or_default()
}

#[derive(Default, Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
enum Input {
    #[default]
    Slider,
    Keys,
    Media,
    Usb(String),
    Device(String, String),
    Buttons(String, String),
}
#[derive(Default, Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(default)]
struct Config {
    source: Input,
    secondary: Input,
    relative: bool,
    reverse: bool,
}
impl Input {
    fn present(&self, list: &[(Input, String)]) -> bool {
        !matches!(self, Self::Device(..) | Self::Buttons(..) | Self::Usb(_))
            || list.iter().any(|(i, _)| i == self)
    }
    fn independent(&self, other: &Self) -> bool {
        use Input::*;
        match (self, other) {
            (_, Slider) => true,
            (Slider, _) => false,
            (Keys | Media, Keys | Media) => false,
            (Usb(a) | Device(_, a) | Buttons(_, a), Usb(b) | Device(_, b) | Buttons(_, b)) => {
                !a.eq_ignore_ascii_case(b)
            }
            _ => true,
        }
    }
    fn absolute(&self) -> bool {
        matches!(self, Self::Device(..))
    }
}

#[derive(Default, Clone, Copy)]
enum Status {
    #[default]
    Idle,
    Waiting,
    Lost,
    Blocked,
    Unknown,
    Report(i16),
}
#[derive(Default)]
struct Model {
    config: Config,
    devices: Vec<(Input, String)>,
    seen: Option<Instant>,
    status: [Status; 2],
    failed: bool,
}
static UI: LazyLock<Mutex<Model>> = LazyLock::new(Default::default);
fn state() -> std::sync::MutexGuard<'static, Model> {
    UI.lock().unwrap_or_else(|e| e.into_inner())
}
fn store(path: &Path, c: &Config) -> io::Result<()> {
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    tmp.write_all(&serde_json::to_vec(c)?)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
fn edit(change: impl FnOnce(&mut Config)) {
    let mut ui = state();
    let mut config = ui.config.clone();
    change(&mut config);
    if !config.source.independent(&config.secondary) {
        config.secondary = Input::Slider;
    }
    ui.failed = ngine_platform::data_dir()
        .and_then(|d| store(&d.join("chatmix-input.json"), &config))
        .is_err();
    if !ui.failed {
        ui.config = config;
        ui.status = [Status::Waiting; 2];
    }
}
pub fn picker<P: WidgetHost>(panel: &P, cx: &mut Context<P>) -> gpui::Div {
    let (config, status, failed, devices) = {
        let mut ui = state();
        ui.seen = Some(Instant::now());
        (ui.config.clone(), ui.status, ui.failed, ui.devices.clone())
    };
    let mut choices = vec![
        (Input::Slider, t!("mixinput.idle").into()),
        (Input::Keys, t!("mixinput.keys").into()),
        (Input::Media, t!("mixinput.media").into()),
    ];
    for (input, label) in devices {
        let text = if matches!(input, Input::Usb(_)) {
            format!("{} · {label}", t!("mixinput.usb"))
        } else {
            label
        };
        choices.push((input, text));
    }
    let index = choices.iter().position(|(id, _)| id == &config.source);
    let current = index.map_or_else(|| t!("mixinput.lost").into(), |i| choices[i].1.clone());
    let options = choices
        .iter()
        .map(|(_, label)| SharedString::from(label.clone()))
        .collect();
    let mut other: Vec<_> = choices
        .iter()
        .filter(|(source, _)| config.source.independent(source))
        .cloned()
        .collect();
    other[0].1 = t!("mixinput.none").into();
    let mut view = column().child(select_marked(
        "mix-input",
        t!("mixinput.label"),
        (current.into(), index),
        options,
        panel,
        cx,
        move |_, i, cx| {
            if let Some((source, _)) = choices.get(i) {
                edit(|c| c.source = source.clone());
                cx.notify();
            }
        },
    ));
    if failed {
        view = view.child(hint(t!("mixinput.failed")));
    }
    if config.source == Input::Slider {
        return view;
    }
    let index = other.iter().position(|(id, _)| id == &config.secondary);
    let current = index.map_or_else(|| t!("mixinput.lost").into(), |i| other[i].1.clone());
    let options = other
        .iter()
        .map(|(_, label)| SharedString::from(label.clone()))
        .collect();
    view = view.child(select_marked(
        "second-input",
        t!("mixinput.add"),
        (current.into(), index),
        options,
        panel,
        cx,
        move |_, i, cx| {
            if let Some((source, _)) = other.get(i) {
                edit(|c| c.secondary = source.clone());
                cx.notify();
            }
        },
    ));
    if config.source.absolute() || config.secondary.absolute() {
        view = view
            .child(switch(
                "mix-relative",
                t!("mixinput.relative"),
                if config.relative {
                    t!("mixinput.position")
                } else {
                    t!("mixinput.absolute")
                },
                config.relative,
                cx,
                |_, cx| {
                    edit(|c| c.relative = !c.relative);
                    cx.notify();
                },
            ))
            .child(hint(t!("mixinput.help")));
    }
    if !config.source.absolute()
        || (config.secondary != Input::Slider && !config.secondary.absolute())
    {
        view = view.child(hint(t!("mixinput.steps")));
        if config.source == Input::Media || config.secondary == Input::Media {
            view = view.child(hint(t!("mixinput.volume")));
        }
    }
    let describe = |status| match status {
        Status::Idle | Status::Waiting => t!("mixinput.pending").to_owned(),
        Status::Blocked => t!("mixinput.blocked").to_owned(),
        Status::Unknown => t!("mixinput.unknown").to_owned(),
        Status::Lost => t!("mixinput.lost").to_owned(),
        Status::Report(n) => t!("mixinput.ready", n),
    };
    let text = if config.secondary == Input::Slider {
        describe(status[0])
    } else {
        format!("1 · {}   2 · {}", describe(status[0]), describe(status[1]))
    };
    view.child(switch(
        "mix-reverse",
        t!("mixinput.flip"),
        text,
        config.reverse,
        cx,
        |_, cx| {
            edit(|c| c.reverse = !c.reverse);
            cx.notify();
        },
    ))
}

fn discover() -> Vec<(Input, String)> {
    let mut list = Vec::new();
    for p in providers() {
        if !crate::login::allows(p.id) {
            continue;
        }
        for (id, name) in (p.sources)() {
            if !id.is_empty() {
                let label = format!("{} · {}", name, t!("mixinput.experimental"));
                list.push((Input::Device(p.id.into(), id), label));
            }
        }
    }
    for provider in BUTTONS.get().copied().unwrap_or_default() {
        if crate::login::allows(provider.id) {
            for (id, name) in (provider.sources)() {
                if !id.is_empty() {
                    list.push((Input::Buttons(provider.id.into(), id), name));
                }
            }
        }
    }
    for d in adapters::usb_descriptions() {
        if !d.usb.id.is_empty() && !d.product.trim().is_empty() {
            list.push((Input::Usb(d.usb.id), d.product));
        }
    }
    // A short identifier stays stable when another identical controller is unplugged.
    for (input, label) in &mut list {
        if let Input::Usb(id) | Input::Device(_, id) | Input::Buttons(_, id) = input {
            *label = format!(
                "{} · {:06x}",
                label,
                ngine_core::chatmix::route_key(id) & 0xffffff
            );
        }
    }
    list.sort_by(|a, b| a.1.cmp(&b.1));
    list.dedup();
    list
}

enum Listener {
    Keys(i32),
    Usb(Raw, mpsc::Receiver<i16>),
}
impl Drop for Listener {
    fn drop(&mut self) {
        if let Self::Keys(n) = self {
            // SAFETY: only release hotkeys successfully acquired on this thread.
            unsafe {
                for i in 1..=*n {
                    let _ = UnregisterHotKey(None, i);
                }
                while PeekMessageW(&mut MSG::default(), None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE)
                    .as_bool()
                {}
            }
        }
    }
}
impl Listener {
    fn open(source: &Input) -> Option<Self> {
        if let Input::Usb(instance) = source {
            let id = instance.clone();
            let (send, recv) = mpsc::sync_channel(32);
            let raw = Raw::start(false, move |physical, key, down| {
                if down && physical.eq_ignore_ascii_case(&id) && (0x7c..=0x7e).contains(&key) {
                    let _ = send.try_send(key as i16 - 0x7d);
                }
            })
            .ok()?;
            return Some(Self::Usb(raw, recv));
        }
        let (flags, keys) = match source {
            Input::Keys => (
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                [VK_F9, VK_F10, VK_F11],
            ),
            Input::Media => (MOD_NOREPEAT, [VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP]),
            _ => return None,
        };
        let mut guard = Self::Keys(0);
        for (i, key) in keys.iter().enumerate() {
            // SAFETY: bind to the worker queue only. Drop rolls back partial acquisition.
            let index = i as i32 + 1;
            unsafe { RegisterHotKey(None, index, flags, u32::from(key.0)) }.ok()?;
            if let Self::Keys(n) = &mut guard {
                *n = index;
            }
        }
        Some(guard)
    }
    fn next(&self) -> Option<i16> {
        match self {
            Self::Usb(_subscription, recv) => recv.try_recv().ok(),
            Self::Keys(_) => {
                let mut msg = MSG::default();
                // SAFETY: a dedicated thread only handles its registered WM_HOTKEY events.
                if unsafe { PeekMessageW(&mut msg, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) }
                    .as_bool()
                    && (1..=3).contains(&msg.wParam.0)
                {
                    Some(msg.wParam.0 as i16 - 2)
                } else {
                    None
                }
            }
        }
    }
}

fn movement(
    last: &mut Option<i16>,
    sample: Option<i16>,
    config: &Config,
    route: u64,
) -> Option<Request> {
    let sample = sample.filter(|v| (-100..=100).contains(v));
    let before = std::mem::replace(last, sample)?;
    let now = sample?;
    if before == now {
        return None;
    }
    let relative = config.relative && !matches!(now, -100 | 0 | 100);
    let value = if relative { now - before } else { now };
    Some(Request::Follow {
        route,
        relative,
        value: if config.reverse { -value } else { value },
    })
}
fn step(direction: i16, reverse: bool) -> Request {
    if direction == 0 {
        Request::Center {}
    } else {
        Request::Step {
            delta: direction * if reverse { -5 } else { 5 },
        }
    }
}
// This dock enumerates its own sound card on a different physical USB node.
// Exclude every matching audio interface if there are duplicate docks.
// No position read is allowed until we can rule out a second mix.
fn independent_output<T: Eq>(
    controller: Option<T>,
    output: Option<T>,
    companions: impl Iterator<Item = Option<T>>,
) -> Status {
    let (Some(a), Some(b)) = (controller, output) else {
        return Status::Unknown;
    };
    if a == b {
        return Status::Blocked;
    }
    for related in companions {
        match related {
            Some(id) if id == b => return Status::Blocked,
            None => return Status::Unknown,
            _ => {}
        }
    }
    Status::Waiting
}
#[derive(Default)]
struct Worker {
    previous: Option<i16>,
    reader: Option<ngine_core::device::balance::Reader>,
    revision: Option<u64>,
    listener: Option<Listener>,
    buttons: Option<ButtonReader>,
    route: Option<u64>,
    permission: Option<(Instant, Status)>,
    owner_started: bool,
    missed: u8,
}
impl Worker {
    fn timeout(&mut self) {
        self.previous = None;
        self.missed = self.missed.saturating_add(1);
        if self.missed >= 3 {
            *self = Self::default();
        }
    }
    fn tick(
        &mut self,
        nav: &Navigation,
        config: &Config,
        source: &Input,
        present: bool,
        reply: &ngine_core::chatmix::Reply,
    ) -> Status {
        if source == &Input::Slider {
            return Status::Idle;
        }
        if !reply.ok && present {
            self.timeout();
            return Status::Lost;
        }
        self.missed = 0;
        if !reply
            .state
            .is_some_and(|s| s.audio_enabled && s.source == Source::Slider)
            || !present
        {
            *self = Self::default();
            return Status::Lost;
        }
        if self.route != reply.route {
            *self = Self {
                route: reply.route,
                ..Default::default()
            };
        }
        if let Input::Buttons(brand, id) = source {
            if self.buttons.is_none() {
                self.buttons = BUTTONS
                    .get()
                    .copied()
                    .unwrap_or_default()
                    .iter()
                    .find(|p| p.id == brand && crate::login::allows(p.id))
                    .and_then(|p| (p.open)(id));
            }
            return if self.buttons.is_some() {
                Status::Waiting
            } else {
                Status::Lost
            };
        }
        let Input::Device(brand, id) = source else {
            if self.listener.is_none() {
                self.listener = Listener::open(source);
            }
            return if self.listener.is_some() {
                Status::Waiting
            } else {
                Status::Lost
            };
        };
        let Some(p) = providers().iter().find(|p| p.id == brand) else {
            return Status::Lost;
        };
        let Some(route) = reply.route else {
            return Status::Unknown;
        };
        if self
            .permission
            .is_none_or(|(t, _)| t.elapsed() >= Duration::from_secs(1))
        {
            let snapshot = adapters::HardwareSnapshot::default();
            let companions = (p.id == "hyperngine")
                .then(|| snapshot.usb())
                .into_iter()
                .flatten()
                .filter(|device| (device.vid, device.pid) == (0x03f0, 0x0abe))
                .map(|device| adapters::container_id(&device.id));
            let status = independent_output(
                adapters::container_id(id),
                ngine_core::audio::endpoints::output_container(route),
                companions,
            );
            self.permission = Some((Instant::now(), status));
        }
        if let Some((_, status @ (Status::Blocked | Status::Unknown))) = self.permission {
            self.reader = None;
            self.previous = None;
            return status;
        }
        if p.id == "hyperngine" && !self.owner_started {
            nav.start(p.id);
            self.owner_started = true;
        }
        use ngine_core::device::balance;
        let version = balance::revision(id);
        if version.is_none() || ngine_core::hid::lent::is_leaving(id) {
            self.reader = None;
            self.previous = None;
            return Status::Waiting;
        }
        if self.reader.is_none() {
            self.reader = (p.open)(id);
        }
        let value = self.reader.as_mut().and_then(|read| read());
        if value.is_none() {
            self.reader = None;
        }
        let after = balance::revision(id);
        if after != version {
            self.previous = None;
            return Status::Waiting;
        }
        if self.revision != after {
            self.revision = after;
            self.previous = None;
        }
        if let Some(command) = movement(&mut self.previous, value, config, route)
            && (state().config != *config || !call(command).ok)
        {
            self.previous = None;
        }
        self.previous.map_or(Status::Lost, Status::Report)
    }
}

pub(crate) fn start(nav: Navigation) {
    let Ok(dir) = ngine_platform::data_dir() else {
        return;
    };
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("chatmix-input.json");
    let _ = thread::Builder::new()
        .name("ChatMix input".into())
        .spawn(move || {
            let Ok(lock) = fs::File::options()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(dir.join("chatmix-input.lock"))
            else {
                return;
            };
            let mut owned = false;
            let mut workers: [Worker; 2] = Default::default();
            let mut config = Config::default();
            let mut next = Instant::now();
            let mut scan = next;
            let mut resume = watch::resume_revision();
            loop {
                let now = Instant::now();
                let revision = watch::resume_revision();
                if revision != resume
                    || now.saturating_duration_since(next) > Duration::from_secs(2)
                {
                    workers = Default::default();
                    next = now;
                    scan = now;
                    resume = revision;
                }
                let visible = state()
                    .seen
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(6));
                if now >= scan && (visible || config.source != Input::Slider) {
                    let list = discover();
                    let mut ui = state();
                    ui.devices = list;
                    scan = now + Duration::from_secs(5);
                }
                if now >= next {
                    if !owned {
                        owned = lock.try_lock().is_ok();
                    }
                    let (saved, present) = {
                        let mut ui = state();
                        let mut saved: Config = fs::read(&path)
                            .ok()
                            .and_then(|s| serde_json::from_slice(&s).ok())
                            .unwrap_or_default();
                        if !saved.source.independent(&saved.secondary) {
                            saved.secondary = Input::Slider;
                        }
                        ui.config = saved.clone();
                        let present = [
                            saved.source.present(&ui.devices),
                            saved.secondary.present(&ui.devices),
                        ];
                        (saved, present)
                    };
                    if config != saved {
                        config = saved;
                        workers = Default::default();
                    }
                    if owned && config.source != Input::Slider {
                        let reply = call(Request::Route {});
                        let mut status = [Status::Idle; 2];
                        for (i, source) in
                            [&config.source, &config.secondary].into_iter().enumerate()
                        {
                            status[i] = workers[i].tick(&nav, &config, source, present[i], &reply);
                        }
                        state().status = status;
                    }
                    next = Instant::now()
                        + Duration::from_millis(if config.source == Input::Slider {
                            if visible { 350 } else { 5000 }
                        } else {
                            350
                        });
                }
                let mut active = false;
                for worker in &mut workers {
                    let direction = if let Some(reader) = &mut worker.buttons {
                        active = true;
                        let Some(event) = reader() else {
                            *worker = Worker::default();
                            continue;
                        };
                        event.filter(|v| (-1..=1).contains(v))
                    } else if let Some(listener) = &worker.listener {
                        active = true;
                        listener.next()
                    } else {
                        None
                    };
                    if let Some(direction) = direction
                        && state().config == config
                        && !call(step(direction, config.reverse)).ok
                    {
                        worker.timeout();
                    }
                }
                thread::sleep(Duration::from_millis(if active { 12 } else { 100 }));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keep_a_shortcut_across_transient_timeouts() {
        let mut worker = Worker {
            route: Some(9),
            ..Default::default()
        };
        worker.timeout();
        worker.timeout();
        assert_eq!(worker.route, Some(9));
        worker.timeout();
        assert_eq!(worker.route, None);
    }
    #[test]
    fn separate_dock_sound_card_never_receives_the_same_mix_twice() {
        for output in [1, 2, 3] {
            assert!(matches!(
                independent_output(Some(1), Some(output), [Some(2), Some(3)].into_iter()),
                Status::Blocked
            ));
        }
        assert!(matches!(
            independent_output(Some(1), Some(4), [None].into_iter()),
            Status::Unknown
        ));
        assert!(matches!(
            independent_output(Some(1), Some(4), [Some(2)].into_iter()),
            Status::Waiting
        ));
    }
    #[test]
    fn reconnect_and_repeated_positions_never_replace_a_slider_change() {
        let mut last = None;
        let c = Config::default();
        for n in [Some(-20), Some(-20), None, Some(40), Some(120), Some(50)] {
            assert_eq!(movement(&mut last, n, &c, 2), None);
        }
        assert_eq!(
            movement(&mut last, Some(60), &c, 2),
            Some(Request::Follow {
                route: 2,
                relative: false,
                value: 60
            })
        );
    }
    #[test]
    fn two_independent_inputs_never_consume_the_same_event() {
        let keys = Input::Buttons("brand".into(), "id".into());
        assert!(!keys.absolute());
        assert!(!keys.independent(&Input::Usb("ID".into())));
        assert!(!keys.independent(&Input::Device("other".into(), "id".into())));
        assert!(!Input::Keys.independent(&Input::Media));
        assert!(!Input::Usb("id".into()).independent(&Input::Device("dock".into(), "ID".into())));
        assert!(Input::Media.independent(&Input::Device("dock".into(), "id".into())));
        let mut a = Some(20);
        let mut b = Some(15);
        let c = Config {
            relative: true,
            ..Default::default()
        };
        assert_eq!(
            movement(&mut a, Some(25), &c, 1),
            Some(Request::Follow {
                route: 1,
                relative: true,
                value: 5
            })
        );
        assert_eq!(movement(&mut b, Some(15), &c, 1), None);
        assert_eq!(movement(&mut a, Some(25), &c, 1), None);
    }
    #[test]
    fn reverse_relative_center_and_buttons() {
        let c = Config {
            reverse: true,
            relative: true,
            ..Default::default()
        };
        let mut last = Some(-100);
        assert_eq!(
            movement(&mut last, Some(100), &c, 7),
            Some(Request::Follow {
                route: 7,
                relative: false,
                value: -100
            })
        );
        assert_eq!(
            movement(&mut last, Some(0), &c, 7),
            Some(Request::Follow {
                route: 7,
                relative: false,
                value: 0
            })
        );
        assert_eq!(
            movement(&mut last, Some(12), &c, 7),
            Some(Request::Follow {
                route: 7,
                relative: true,
                value: -12
            })
        );
        assert_eq!(step(0, true), Request::Center {});
        assert_eq!(step(1, true), Request::Step { delta: -5 });
    }
    #[test]
    fn choice_roundtrip_preserves_instance_and_never_steals_volume_by_default() {
        assert_eq!(Config::default().source, Input::Slider);
        let c = Config {
            source: Input::Usb("second".into()),
            ..Default::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input");
        store(&path, &c).unwrap();
        assert_eq!(
            serde_json::from_slice::<Config>(&fs::read(&path).unwrap()).unwrap(),
            c
        );
    }
}
