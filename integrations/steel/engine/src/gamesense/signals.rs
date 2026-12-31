//! Decode only explicit gameplay conventions. A keyboard effect, icon or
//! zero health reading is never evidence of a kill, death or assist.
use super::{Report, Value, number};
use ngine_core::game::Trigger;
use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Kill,
    Death,
    Assist,
}

impl Action {
    fn topic(self) -> &'static str {
        match self {
            Self::Kill => Trigger::KILL,
            Self::Death => Trigger::DEATH,
            Self::Assist => Trigger::ASSIST,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Representation {
    action: Action,
    player_prefix: bool,
    counter: bool,
}

impl Representation {
    fn parse(name: &str) -> Option<Self> {
        let player = name.strip_prefix("PLAYER_");
        let (action, counter) = match player.unwrap_or(name) {
            "KILL" => (Action::Kill, false),
            "KILLS" => (Action::Kill, true),
            "DEATH" => (Action::Death, false),
            "DEATHS" => (Action::Death, true),
            "ASSIST" => (Action::Assist, false),
            "ASSISTS" => (Action::Assist, true),
            _ => return None,
        };
        Some(Self {
            action,
            player_prefix: player.is_some(),
            counter,
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Signal {
    selected: Option<Representation>,
    baseline: Option<u64>,
    clip_session: Option<u64>,
}

/// Each topic gets an independent baseline and a single representation per
/// live lease. Stage a copy while validating the entire incoming batch.
#[derive(Clone, Copy, Default)]
pub(super) struct Signals([Signal; 3]);

impl Signals {
    pub fn forget(&mut self, topic: &str) {
        if let Some(key) = Representation::parse(&normalized(topic)) {
            let signal = &mut self.0[key.action as usize];
            if signal.selected == Some(key) {
                *signal = Signal::default();
            }
        }
    }

    pub fn observe(
        &mut self,
        topic: &str,
        data: &Value,
        clip_session: Option<u64>,
        clips: &mut Counter,
    ) -> Option<Report> {
        // A bitmap can have a descriptive name such as DEATH and be sent
        // many times a second. Only an explicit frame.ngine can tag it.
        if data["frame"].get("bitmap").is_some() {
            return None;
        }
        let key = Representation::parse(&normalized(topic))?;
        let signal = &mut self.0[key.action as usize];
        if signal.selected.is_some_and(|v| v != key) {
            return None;
        }
        let pulse = if key.counter {
            let before = signal.baseline;
            signal.baseline = data["value"].as_u64();
            let continuous = clip_session.is_some() && signal.clip_session == clip_session;
            signal.clip_session = clip_session;
            let value = signal.baseline?;
            let advanced = before.is_some_and(|v| v.checked_add(1) == Some(value));
            if key.player_prefix && clip_session.is_some() {
                *clips = if advanced && continuous {
                    Counter::Advanced
                } else {
                    Counter::Baseline
                };
            }
            advanced
        } else {
            if let Some(value) = data.get("value")
                && number(value).is_none_or(|n| !n.is_finite() || n <= 0.)
            {
                return None;
            }
            true
        };
        signal.selected = Some(key);
        pulse.then(|| Report::Pulse {
            topic: key.action.topic().into(),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Counter {
    None,
    Baseline,
    Advanced,
}

fn normalized(name: &str) -> Cow<'_, str> {
    if name.bytes().any(|b| b.is_ascii_lowercase() || b == b'-') {
        Cow::Owned(name.to_ascii_uppercase().replace('-', "_"))
    } else {
        Cow::Borrowed(name)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Meter {
    #[default]
    Generic,
    /// The GameRGB client puts a numeric LEVEL and optional RGB data
    /// into one event. The bitmap must not hide that level, including zero.
    Level,
    Health,
    Auxiliary,
    Action,
}

impl Meter {
    pub fn for_name(name: &str) -> Self {
        let name = normalized(name);
        if Representation::parse(&name).is_some() {
            return Self::Action;
        }
        let key = name.strip_prefix("EVENT_").unwrap_or(&name);
        let key = key.strip_prefix("PLAYER_").unwrap_or(key);
        match key {
            "LEVEL" => Self::Level,
            "HP" | "HEALTH" | "HEALTH_PERCENT" | "HEALTHPERCENT" | "LIFE" | "LIFE_PERCENT"
            | "LIFEPERCENT" => Self::Health,
            // These are independent resources, even when the game omits HP.
            "MANA" | "MANA_PERCENT" | "MANAPERCENT" | "BREATH" | "BREATH_PERCENT"
            | "BREATHPERCENT" => Self::Auxiliary,
            _ => Self::Generic,
        }
    }

    pub fn register(&mut self, name: &str, icon: Option<u64>) {
        // The GameSense icon table identifies two health icons. They are
        // useful for a custom meter name, never for recognizing an action.
        *self = Self::for_name(name);
        if matches!(self, Self::Generic | Self::Level) && matches!(icon, Some(1 | 38)) {
            *self = Self::Health;
        }
    }
}
