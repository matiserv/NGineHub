//! Profile wejścia w hubie i samodzielnych panelach. Numery klawiszy w pliku
//! to VK. Klucze urządzeń ani stan włączenia nie trafiają do eksportu profilu.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub mod general;
#[cfg(any(test, windows))]
mod playback;
mod store;
pub use store::Device;
#[cfg(windows)]
mod service;
#[cfg(windows)]
pub(crate) mod windows;
#[cfg(windows)]
pub use windows::app_focused as windows_focused;
#[cfg(windows)]
pub use windows::{Raw, RecordingPause, begin_recording, recording};

/// Existing integration engines store press and release events instead of
/// Tap. Translate a single click without changing the saved wire format.
pub fn expand_steps<T>(
    steps: &[Step],
    down: fn(u16) -> T,
    up: fn(u16) -> T,
    wait: fn(u32) -> T,
) -> Vec<T> {
    let mut expanded = Vec::with_capacity(steps.len());
    for &step in steps {
        match step {
            Step::Tap(k) => {
                expanded.push(down(k));
                expanded.push(up(k));
            }
            Step::Down(k) => expanded.push(down(k)),
            Step::Up(k) => expanded.push(up(k)),
            Step::Delay(ms) => expanded.push(wait(ms)),
        }
    }
    expanded
}

pub fn compact_steps(steps: impl IntoIterator<Item = Step>) -> Vec<Step> {
    let mut out = Vec::new();
    for step in steps {
        if let Step::Up(k) = step
            && out.last() == Some(&Step::Down(k))
        {
            out.pop();
            out.push(Step::Tap(k));
        } else {
            out.push(step);
        }
    }
    out
}

#[cfg(windows)]
pub fn send_mouse_step(key: u16, down: bool) -> bool {
    mouse_key(key) && windows::send(key, down)
}

#[test]
fn legacy_mouse_click_and_wheel_steps_preserve_delays() {
    let steps = [
        Step::Down(0xa2),
        Step::Tap(5),
        Step::Delay(25),
        Step::Tap(WHEEL_UP),
        Step::Up(0xa2),
        Step::Down(1),
        Step::Delay(4),
        Step::Up(1),
    ];
    let events = expand_steps(&steps, Step::Down, Step::Up, Step::Delay);
    assert_eq!(events[1..3], [Step::Down(5), Step::Up(5)]);
    assert_eq!(compact_steps(events), steps);
}
#[cfg(windows)]
pub use service::Service;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Active(usize),
    Paused,
    Unavailable,
}

/// Edycja plików profilu nie wymaga globalnego nasłuchu klawiszy.
/// Bez systemowego zaplecza usługi nie można jej uruchomić.
#[cfg(not(windows))]
pub enum Service {}

#[cfg(not(windows))]
impl Service {
    pub fn start(_: Vec<(Device, Deck)>) -> std::io::Result<Self> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub fn status(&self, _: &Device) -> Option<Status> {
        match *self {}
    }

    pub fn matches(&self, _: &[(Device, Deck)]) -> bool {
        match *self {}
    }
}

impl Service {
    /// Każda aktywna mysz lub klawiatura wymaga unikalnego rodzica USB
    /// w swojej klasie. Tryb globalny zastępuje przyciski całej klasy.
    pub fn conflicts(targets: &[(Device, Deck)], mouse: bool) -> bool {
        let mut ids = HashSet::new();
        let mut replace = false;
        for (device, deck) in targets {
            if device.mouse != mouse || !deck.enabled {
                continue;
            }
            replace |= deck.replace;
            if !ids.insert(device.instance.as_str()) || (replace && ids.len() > 1) {
                return true;
            }
        }
        false
    }
}

pub const WHEEL_UP: u16 = 256;
pub const WHEEL_DOWN: u16 = 257;
pub const MAX_PROFILES: usize = 32;
pub const MAX_BINDINGS: usize = 256;
pub const MAX_MACROS: usize = 32;
pub const MAX_STEPS: usize = 128;
pub const PAUSE_KEY: u16 = 0x7b; // F12 pozostaje zawsze dostępny.

pub fn mouse_key(key: u16) -> bool {
    matches!(key, 1 | 2 | 4..=6 | WHEEL_UP | WHEEL_DOWN)
}

const LEFT_CLICK: u16 = 1;

/// Bez lewego przycisku. Wolno go przypisać tylko w profilu myszy, bo tam
/// `Profile::validate` pilnuje, żeby coś nadal nim klikało.
pub fn valid_source(key: u16) -> bool {
    key != LEFT_CLICK && valid_output(key)
}

/// Panel boczny myszy może mieć własny interfejs klawiatury HID.
/// Te klawisze obsługujemy wyłącznie po dopasowaniu urządzenia USB.
pub fn device_source(mouse: bool, key: u16) -> bool {
    valid_output(key) && (mouse || !mouse_key(key))
}

pub fn valid_output(key: u16) -> bool {
    key != PAUSE_KEY
        && (mouse_key(key)
            || matches!(key,
                8 | 9 | 13 | 0x13 | 0x14 | 0x1b | 0x20..=0x28 | 0x2c..=0x2e |
                0x30..=0x39 | 0x41..=0x5d | 0x60..=0x6b | 0x6d..=0x87 | 0x90 | 0x91 |
                0xa0..=0xb7 | 0xba..=0xc0 | 0xdb..=0xdf | 0xe2
            ))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chord {
    pub key: u16,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
}

#[cfg(any(windows, test))]
impl Chord {
    fn keys(self) -> impl Iterator<Item = u16> {
        [
            (self.ctrl, 0xa2),
            (self.shift, 0xa0),
            (self.alt, 0xa4),
            (self.win, 0x5b),
        ]
        .into_iter()
        .filter_map(move |(on, vk)| (on && vk != self.key).then_some(vk))
        .chain(std::iter::once(self.key))
    }
}

/// One optional shortcut per direction, clockwise from up. The threshold is
/// in device counts, independent of Windows pointer speed and screen edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gesture {
    pub distance: u16,
    pub outputs: [Option<Chord>; 4],
}

impl Default for Gesture {
    fn default() -> Self {
        Self {
            distance: 120,
            outputs: [0x26, 0x27, 0x28, 0x25].map(|key| {
                Some(Chord {
                    key,
                    ..Default::default()
                })
            }),
        }
    }
}

impl Gesture {
    pub const MIN: u16 = 10;
    pub const MAX: u16 = 2000;

    fn valid(self) -> bool {
        (Self::MIN..=Self::MAX).contains(&self.distance)
            && self.outputs.iter().any(Option::is_some)
            && self.outputs.iter().flatten().all(|c| valid_output(c.key))
    }

    /// Resolve only on release. Returning to the starting area or leaving
    /// the mouse on an ambiguous diagonal cancels the gesture.
    #[cfg(any(windows, test))]
    fn resolve(self, x: i32, y: i32) -> Option<Chord> {
        let ax = u64::from(x.unsigned_abs());
        let ay = u64::from(y.unsigned_abs());
        if ax.max(ay) < u64::from(self.distance) || ax.max(ay) * 2 < ax.min(ay) * 3 {
            return None;
        }
        let direction = match (ax > ay, x > 0, y > 0) {
            (true, true, _) => 1,
            (true, false, _) => 3,
            (false, _, true) => 2,
            (false, _, false) => 0,
        };
        self.outputs[direction]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Key(Chord),
    Macro(u32),
    Disabled,
    Layer,
    ToggleLayer,
    Gesture(Gesture),
    DpiShift(u16),
    NextProfile,
    PreviousProfile,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub source: u16,
    pub shifted: bool,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Playback {
    Once,
    Repeat(u16),
    WhileHeld,
    Toggle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Tap(u16),
    Down(u16),
    Up(u16),
    Delay(u32),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Macro {
    pub id: u32,
    pub name: String,
    pub playback: Playback,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    pub app: String,
    pub bindings: Vec<Binding>,
    pub macros: Vec<Macro>,
    /// Odrębne od cyfrowych przypisań. Stare profile nie włączają kontrolera.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axes: Option<crate::analog::Mapping>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    pub enabled: bool,
    /// Domyślnie przypisanie uzupełnia naciśnięcie tylko z wybranego urządzenia.
    pub replace: bool,
    pub selected: usize,
    pub profiles: Vec<Profile>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Invalid {
    Name,
    App,
    Assignment,
    Layer,
    PhysicalMouse,
    Block,
    /// Żaden przycisk nie byłby już lewym przyciskiem myszy.
    LeftClick,
    Sequence,
    Limit,
}

fn name_ok(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 60 && !name.contains(char::is_control)
}

impl Macro {
    pub fn valid(&self) -> bool {
        if self.id == 0
            || !name_ok(&self.name)
            || self.steps.is_empty()
            || self.steps.len() > MAX_STEPS
            || matches!(self.playback, Playback::Repeat(n) if !(1..=100).contains(&n))
        {
            return false;
        }
        let mut held = HashSet::new();
        let mut has_key = false;
        for &step in &self.steps {
            let ok = match step {
                Step::Delay(ms) => (1..=60_000).contains(&ms),
                Step::Tap(k) => valid_output(k) && !held.contains(&k),
                Step::Down(k) => valid_output(k) && k < WHEEL_UP && held.insert(k),
                Step::Up(k) => held.remove(&k),
            };
            if !ok {
                return false;
            }
            has_key |= !matches!(step, Step::Delay(_));
        }
        has_key && held.is_empty()
    }
}

impl Profile {
    /// Exported profiles omit capture policy. Retain the existing replacement
    /// safety checks unless an action explicitly needs an identified mouse.
    pub fn validate_portable(&self, mouse: bool) -> Result<(), Invalid> {
        let physical = self.bindings.iter().any(|b| {
            matches!(b.action, Action::Gesture(_) | Action::DpiShift(_)) && mouse_key(b.source)
        });
        self.validate(mouse, !physical)
    }

    pub fn next_macro_id(&self) -> u32 {
        (1..)
            .find(|&id| self.macros.iter().all(|m| m.id != id))
            .unwrap()
    }

    pub fn validate(&self, mouse: bool, replace: bool) -> Result<(), Invalid> {
        if !name_ok(&self.name) {
            return Err(Invalid::Name);
        }
        if !self.app.is_empty()
            && (self.app.len() > 255
                || self.app.len() <= 4
                || self
                    .app
                    .contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
                || self.app.contains(char::is_control)
                || !self.app.to_ascii_lowercase().ends_with(".exe"))
        {
            return Err(Invalid::App);
        }
        if self.bindings.len() > MAX_BINDINGS || self.macros.len() > MAX_MACROS {
            return Err(Invalid::Limit);
        }
        if self.axes.is_some_and(|axes| mouse || !axes.valid()) {
            return Err(Invalid::Assignment);
        }
        let mut ids = HashSet::new();
        for m in &self.macros {
            if !m.valid() || !ids.insert(m.id) {
                return Err(Invalid::Sequence);
            }
        }
        let mut sources = HashSet::new();
        let mut layer = false;
        for b in &self.bindings {
            if !device_source(mouse, b.source) || !sources.insert((b.source, b.shifted)) {
                return Err(Invalid::Assignment);
            }
            match b.action {
                Action::Macro(id) => {
                    let m = self
                        .macros
                        .iter()
                        .find(|m| m.id == id)
                        .ok_or(Invalid::Assignment)?;
                    if b.source >= WHEEL_UP && m.playback == Playback::WhileHeld {
                        return Err(Invalid::Assignment);
                    }
                }
                Action::Key(c) if !valid_output(c.key) => return Err(Invalid::Assignment),
                Action::Layer | Action::ToggleLayer => {
                    if b.shifted || b.source >= WHEEL_UP {
                        return Err(Invalid::Layer);
                    }
                    layer = true;
                }
                Action::Gesture(g) if !g.valid() => return Err(Invalid::Assignment),
                Action::DpiShift(0) => return Err(Invalid::Assignment),
                Action::Gesture(_) | Action::DpiShift(_) => {
                    // The Windows replacement hook cannot identify its mouse.
                    // A mouse keypad uses per-device Raw Input in both modes.
                    if !mouse || b.source >= WHEEL_UP || (replace && mouse_key(b.source)) {
                        return Err(Invalid::PhysicalMouse);
                    }
                }
                Action::Disabled if mouse && !mouse_key(b.source) => {
                    return Err(Invalid::Assignment);
                }
                Action::Disabled if !replace => return Err(Invalid::Block),
                _ => {}
            }
        }
        if !layer && self.bindings.iter().any(|b| b.shifted) {
            return Err(Invalid::Layer);
        }
        let latched = self
            .bindings
            .iter()
            .any(|b| b.action == Action::ToggleLayer);
        // Do not let a shifted override hide the way back.
        if latched
            && self
                .bindings
                .iter()
                .any(|b| b.action == Action::ToggleLayer && sources.contains(&(b.source, true)))
        {
            return Err(Invalid::Layer);
        }
        // Poza trybem zastępowania przycisk zachowuje też swoją funkcję.
        if replace
            && (!self.can_click(false, &sources) || latched && !self.can_click(true, &sources))
        {
            return Err(Invalid::LeftClick);
        }
        Ok(())
    }

    /// A latched layer can remain active after all buttons are released.
    fn can_click(&self, shifted: bool, sources: &HashSet<(u16, bool)>) -> bool {
        let active = || {
            self.bindings.iter().filter(|b| {
                b.shifted == shifted || (shifted && !sources.contains(&(b.source, true)))
            })
        };
        let click = Action::Key(Chord {
            key: LEFT_CLICK,
            ..Default::default()
        });
        active().all(|b| b.source != LEFT_CLICK) || active().any(|b| b.action == click)
    }
}

impl Default for Deck {
    fn default() -> Self {
        Self {
            enabled: false,
            replace: false,
            selected: 0,
            profiles: vec![Profile {
                name: crate::t!("profiles.initial").into(),
                ..Default::default()
            }],
        }
    }
}

impl Deck {
    pub fn validate(&self, mouse: bool) -> Result<(), Invalid> {
        if self.selected >= self.profiles.len() || self.profiles.len() > MAX_PROFILES {
            return Err(Invalid::Limit);
        }
        let mut names = HashSet::new();
        let mut apps = HashSet::new();
        for profile in &self.profiles {
            profile.validate(mouse, self.replace)?;
            if !names.insert(profile.name.trim().to_lowercase()) {
                return Err(Invalid::Name);
            }
            if !profile.app.is_empty() && !apps.insert(profile.app.to_lowercase()) {
                return Err(Invalid::App);
            }
        }
        Ok(())
    }

    #[cfg(any(windows, test))]
    fn automatic(&self, exe: &str) -> usize {
        self.profiles
            .iter()
            .position(|p| !p.app.is_empty() && p.app.to_lowercase() == exe.to_lowercase())
            .unwrap_or(self.selected)
    }

    pub fn unique_name(&self, name: &str) -> String {
        let exists = |s: &str| {
            self.profiles
                .iter()
                .any(|p| p.name.trim().to_lowercase() == s.trim().to_lowercase())
        };
        if !exists(name) {
            return name.to_owned();
        }
        let short: String = name.chars().take(54).collect();
        (2..)
            .map(|i| format!("{short} ({i})"))
            .find(|s| !exists(s))
            .unwrap()
    }
}

#[cfg(test)]
mod tests;
