//! Dane panelu kierownicy, profili i przypisań. Dostawca zachowuje
//! protokół, migawki nieedytowanych pól i sprawdzanie tożsamości sesji.
use crate::{DeviceKind, Integration, device_panel::Device, link::Message};
use ngine_core::{device::MouseButton, driving::*, lights::Shape};
use std::collections::BTreeMap;

pub trait Provider: Sized + 'static {
    type Reply: 'static;
    fn open() -> (Self, async_channel::Receiver<Message<Self::Reply>>);
    fn update(&mut self, reply: Self::Reply) -> Option<Update>;
    fn send(&self, command: Command);
    fn source() -> Source;
}

/// Nazwy własne funkcji sprzętu i zależności sterowników opisuje dostawca.
/// Tłumaczenie wybierane jest dopiero w bieżącym języku.
#[derive(Clone, Copy)]
pub enum Advice {
    ShiftLayer,
    ShiftHint,
    ForceLibrary,
    MissingLibrary,
    ForceLimits,
    AssignableKeys,
    KeyOwnership,
    Managed,
    Backup,
    Onboard,
    NoProfiles,
    LockedFormat,
    Conflict,
    StartupConflict,
    FirmwareUpdates,
    Startup,
    WheelStartup,
    Drivers,
    Switching,
    Calibrate,
}

pub struct Source {
    pub notice: fn(Advice) -> &'static str,
    pub plugin_notice: fn(&str) -> String,
    pub games: &'static [(&'static str, &'static str)],
    pub max_profile_name: usize,
    pub led_groups: &'static [fn() -> &'static str],
    pub integration: &'static Integration,
    pub software: &'static str,
    pub modifier: &'static str,
    pub start: fn(),
    pub has_wheel: fn() -> bool,
    pub connected: fn() -> Vec<Device>,
    pub known: fn() -> Vec<Gadget>,
    pub range: Rotation,
    pub force_limits: (u8, u8),
    pub led_order: &'static [u8],
    pub button_count: u8,
    pub button_name: fn(u8) -> &'static str,
    pub special: &'static [(u8, &'static str)],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rotation {
    pub low: u16,
    pub high: u16,
    pub step: u16,
}

impl Rotation {
    pub fn from_ratio(self, ratio: f32) -> u16 {
        let width = f32::from(self.high.saturating_sub(self.low));
        let step = f32::from(self.step.max(1));
        let offset = ((ratio.clamp(0., 1.) * width / step).round() * step).min(width) as u16;
        self.low.saturating_add(offset)
    }

    pub fn ratio(self, degrees: u16) -> f32 {
        let span = self.high.saturating_sub(self.low).max(1);
        f32::from(degrees.saturating_sub(self.low).min(span)) / f32::from(span)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wheel {
    pub axes: bool,
    pub leds: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    pub wheel: u16,
    pub gas: u8,
    pub brake: u8,
    pub clutch: u8,
    /// Maska gotowa do użycia, łącznie z kierunkami krzyżaka.
    pub buttons: u32,
}

impl Report {
    pub fn angle(self, range: u16) -> f32 {
        (f32::from(self.wheel) / f32::from(u16::MAX) - 0.5) * f32::from(range)
    }
}

#[derive(Default)]
pub struct Live {
    pub report: Option<Report>,
    pub leds: u8,
    pub turn_wheel: bool,
    pub engine: Option<Engine>,
}

#[derive(Default)]
pub struct State {
    pub wheel: Connection,
    pub capabilities: Option<Wheel>,
    pub force_library: bool,
    pub hub_running: bool,
    pub hub_autostart: Option<bool>,
    pub trucks: Vec<Truck>,
    pub game: Option<usize>,
    pub recent: Vec<String>,
    pub telemetry: Option<String>,
    pub gadgets: Vec<Gadget>,
    pub error: Option<String>,
    pub wheel_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub number: u8,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gadget {
    pub id: String,
    pub instance: String,
    pub connection: u64,
    pub name: String,
    pub kind: DeviceKind,
    pub dpi: bool,
    pub rotation: Option<(Rotation, u16)>,
    pub buttons: Vec<Button>,
    pub banks: u8,
    pub onboard: Option<Onboard>,
    pub shape: Option<Shape>,
    pub error: Option<String>,
    pub refuses_colors: bool,
}

#[cfg(test)]
impl Default for Gadget {
    fn default() -> Self {
        Self {
            id: String::new(),
            instance: String::new(),
            connection: 0,
            name: String::new(),
            kind: DeviceKind::Mouse,
            dpi: false,
            rotation: None,
            buttons: Vec::new(),
            banks: 0,
            onboard: None,
            shape: None,
            error: None,
            refuses_colors: false,
        }
    }
}

#[derive(Clone, Default)]
pub struct Config {
    pub profile: Profile,
    pub games: Vec<Game>,
    pub macros: Vec<Macro>,
    pub gadgets: BTreeMap<String, GadgetSettings>,
}

impl Config {
    pub fn profile(&self, game: Option<usize>) -> &Profile {
        game.and_then(|n| self.games.get(n))
            .map_or(&self.profile, |g| &g.profile)
    }
    pub fn profile_mut(&mut self, game: Option<usize>) -> &mut Profile {
        game.and_then(|n| self.games.get_mut(n))
            .map_or(&mut self.profile, |g| &mut g.profile)
    }
    pub fn remove_macro(&mut self, id: u32) {
        self.macros.retain(|item| item.id != id);
        let profiles = self
            .games
            .iter_mut()
            .map(|g| &mut g.profile)
            .chain([&mut self.profile]);
        let banks = self.gadgets.values_mut().flat_map(|g| &mut g.banks);
        for bindings in banks.chain(profiles.map(|p| &mut p.bindings)) {
            bindings.retain(|binding| binding.action != Action::Macro(id));
        }
    }

    #[cfg(test)]
    pub fn new_macro(&mut self) -> u32 {
        let id = self.macros.len() as u32 + 1;
        self.macros.push(Macro {
            id,
            name: "Test".into(),
            repeat: Repeat::Once,
            steps: Vec::new(),
        });
        id
    }
}

#[derive(Clone, Default)]
pub struct GadgetSettings {
    pub managed: bool,
    pub rotation: Option<u16>,
    pub banks: [Vec<Binding>; 3],
}
impl GadgetSettings {
    pub fn bank(&self, bank: u8) -> &[Binding] {
        self.banks.get(usize::from(bank)).map_or(&[], Vec::as_slice)
    }
    pub fn bind(&mut self, bank: u8, button: u8, shifted: bool, action: Option<Action>) {
        let Some(keys) = self.banks.get_mut(usize::from(bank)) else {
            return;
        };
        keys.retain(|b| (b.button, b.shifted) != (button, shifted));
        keys.extend(action.map(|action| Binding {
            button,
            shifted,
            action,
        }));
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Onboard {
    pub profiles: Vec<Stored>,
    pub sectors: Vec<u16>,
    pub active: u8,
    pub shift: bool,
    pub backup: bool,
    pub names: Vec<MouseButton>,
    pub lock: Option<Lock>,
}

impl Onboard {
    pub fn target(&self, number: u8) -> Option<ProfileTarget> {
        if self.profiles.get(usize::from(number))?.unreadable {
            return None;
        }
        let sector = |n: u8| {
            self.profiles
                .get(usize::from(n))
                .and_then(|_| self.sectors.get(usize::from(n)))
                .copied()
        };
        Some(ProfileTarget {
            number,
            sector: sector(number)?,
            active: sector(self.active)?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lock {
    Format,
    Empty,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stored {
    pub unreadable: bool,
    pub on: bool,
    pub name: String,
    pub rate: u16,
    pub wired: Option<u16>,
    pub dpi: [u16; 5],
    pub usual: u8,
    pub shift: u8,
    pub buttons: Vec<Press>,
    pub shifted: Vec<Press>,
}

impl Stored {
    pub fn trouble(&self) -> Option<&'static str> {
        profile_error(
            &self.dpi,
            self.usual,
            self.shift,
            self.buttons.contains(&Press::Mouse(1)),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Mouse(u8),
    Key {
        modifiers: u8,
        usage: u8,
    },
    Media(u16),
    Special(u8),
    Nothing,
    /// Tylko do odczytu. Oryginał zostaje po stronie integracji.
    Other,
}

pub enum OnboardOrder {
    Save(ProfileTarget, Box<Stored>),
    Restore,
}

pub enum Command {
    Config {
        profile: Profile,
        games: Vec<Game>,
        macros: Vec<Macro>,
    },
    Gadget(String, u64, Box<GadgetSettings>),
    HubAutostart(bool),
    TruckPlugin(bool),
    Viewing(bool),
    Force(ForceTest, u8),
    StopForce,
    TestLeds,
    Onboard(String, u64, OnboardOrder),
    Quit,
}

pub enum Update {
    Config(Box<Config>),
    State(Box<State>),
    Live(Live),
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_range_controls_respect_the_declared_step_and_bounds() {
        for span in [
            Rotation {
                low: 40,
                high: 900,
                step: 10,
            },
            Rotation {
                low: 125,
                high: 1025,
                step: 25,
            },
            Rotation {
                low: 270,
                high: 270,
                step: 0,
            },
        ] {
            assert_eq!(span.from_ratio(-1.), span.low);
            assert_eq!(span.from_ratio(2.), span.high);
            assert!(span.ratio(span.low).is_finite());
            for n in 0..=100 {
                let value = span.from_ratio(n as f32 / 100.);
                assert_eq!((value - span.low) % span.step.max(1), 0);
                assert_eq!(span.from_ratio(span.ratio(value)), value);
            }
        }
    }
}
