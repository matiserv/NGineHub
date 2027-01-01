//! Wspólny opis ustawień urządzenia. Integracja podaje wartości i zakresy,
//! a nazwy, kolejność i podział na karty są takie same dla każdej marki.

pub mod balance;
pub mod history;
mod names;
pub mod switches;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::config::Rgb;
use crate::gamepad::{Button, Extra, Marks, Motor};
use crate::hid::lent::{self, Saving};
use crate::t;

/// Karta panelu. Kolejność wariantów to kolejność kart na stronie.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Topic {
    Sensitivity,
    Response,
    Sticks,
    /// Nie ma własnych ustawień. Zakładka opisuje też, czemu kalibracji nie ma.
    Calibration,
    Vibration,
    Lighting,
    GameMode,
    Keys,
    FnKeys,
    Macros,
    Buttons,
    Sound,
    Equaliser,
    Screen,
    Power,
}

impl Topic {
    pub fn title(self) -> &'static str {
        match self {
            Self::Sensitivity => t!("device.topic.sensitivity"),
            Self::Response => t!("device.topic.response"),
            Self::Sticks => t!("pad.topic.sticks"),
            Self::Calibration => t!("pad.topic.calibration"),
            Self::Vibration => t!("pad.topic.vibration"),
            Self::Lighting => t!("device.topic.lighting"),
            Self::GameMode => t!("device.topic.game_mode"),
            Self::Keys => t!("device.topic.keys"),
            Self::FnKeys => t!("device.topic.fn_keys"),
            Self::Macros => t!("device.layer.macros"),
            Self::Buttons => t!("device.topic.buttons"),
            Self::Sound => t!("device.topic.sound"),
            Self::Equaliser => t!("device.topic.equaliser"),
            Self::Screen => t!("device.topic.screen"),
            Self::Power => t!("device.topic.power"),
        }
    }
}

/// Dwa przeciwne kierunki ruchu, z których działa ostatnio wciśnięty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SnapPair {
    LeftRight,
    ForwardBack,
}

impl SnapPair {
    pub const ALL: [Self; 2] = [Self::LeftRight, Self::ForwardBack];

    /// Kody HID obu klawiszy, w kolejności z nazwy pary.
    pub fn keys(self) -> [u8; 2] {
        match self {
            Self::LeftRight => [0x04, 0x07],
            Self::ForwardBack => [0x1a, 0x16],
        }
    }
}

/// Independent controls for one magnetic switch. Distances use Unit::Travel.
/// Only fields implemented by a particular firmware are exposed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Magnetic {
    /// Dodatkowe działanie, od którego zależą pola poniżej.
    Function,
    Actuation,
    Rapid,
    Press,
    Release,
    Continuous,
    Top,
    Bottom,
    Secondary,
    Dks(u8, Stroke),
    /// Głębokość, na której klawisz zaczyna się wciskać i kończy puszczać.
    DksStart,
    /// Głębokość pełnego wciśnięcia.
    DksFull,
    HoldKey,
    TapKey,
    HoldTime,
    Output,
    Delay,
    Macro(u8, Step),
    Socd,
    SocdPartner,
    SocdBottom,
}

/// Jedno z czterech działań DKS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Stroke {
    Key,
    /// W której części ruchu klawisz działa.
    Moment,
}

/// Jeden krok makra zapisanego w klawiaturze.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Step {
    Event,
    Pause,
}

/// Pole makra, które ma własny numer i nie należy do jednego klawisza.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MacroPart {
    Repeat,
    Times,
    /// Kroki liczone od 1.
    Step(u8, Step),
}

impl MacroPart {
    pub fn label(self) -> String {
        match self {
            Self::Repeat => t!("device.macro.repeat").into(),
            Self::Times => t!("binding_editor.count").into(),
            Self::Step(number, Step::Event) => t!("device.magnetic.event", number),
            Self::Step(number, Step::Pause) => t!("device.macro.pause", number),
        }
    }
}

impl Magnetic {
    pub fn label(self) -> String {
        match self {
            Self::Function => t!("device.magnetic.function").into(),
            Self::Actuation => t!("device.magnetic.actuation").into(),
            Self::Rapid => Setting::RapidTrigger.label(),
            Self::Press => Setting::RapidTriggerPress.label(),
            Self::Release => Setting::RapidTriggerRelease.label(),
            Self::Continuous => t!("device.magnetic.continuous").into(),
            Self::Top => Setting::TopDeadZone.label(),
            Self::Bottom => Setting::BottomDeadZone.label(),
            Self::Secondary => t!("device.magnetic.secondary").into(),
            Self::Dks(n, Stroke::Key) => t!("device.magnetic.dks_key", n),
            Self::Dks(n, Stroke::Moment) => t!("device.magnetic.dks_moment", n),
            Self::DksStart => t!("device.magnetic.dks_start").into(),
            Self::DksFull => t!("device.magnetic.dks_full").into(),
            Self::HoldKey => t!("device.magnetic.hold").into(),
            Self::TapKey => t!("device.magnetic.tap").into(),
            Self::HoldTime => t!("device.magnetic.hold_time").into(),
            Self::Output => t!("device.magnetic.output").into(),
            Self::Delay => t!("device.magnetic.delay").into(),
            Self::Macro(n, Step::Event) => t!("device.magnetic.event", n),
            Self::Macro(n, Step::Pause) => t!("device.magnetic.pause", n),
            Self::Socd => "SOCD".into(),
            Self::SocdPartner => t!("device.socd.partner").into(),
            Self::SocdBottom => t!("device.socd.bottom").into(),
        }
    }

    /// Physical HID usage, or 256 + matrix index if no physical legend is known.
    pub fn key(id: u16) -> String {
        if let Ok(code) = u8::try_from(id) {
            let name = key_name(code);
            if !name.is_empty() && name != "?" {
                return name.into();
            }
            return format!("HID {code:02X}");
        }
        t!("device.magnetic.matrix", id - 256)
    }
}

/// Przycisk myszy nazwany tak samo w każdej marce.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    Dpi,
    WheelUp,
    WheelDown,
    TiltLeft,
    TiltRight,
    /// Zmienia czułość na czas trzymania.
    Sniper,
    /// Zmienia podświetlenie myszy.
    Light,
    /// Wycisza dźwięk w systemie.
    Mute,
    /// Przycisk bocznego panelu. `panel` to liczba przycisków na płytce.
    Side {
        panel: u8,
        number: u8,
    },
    /// Pozostałe przyciski w kolejności producenta, liczone od 1.
    Extra(u8),
}

impl MouseButton {
    fn label(self) -> String {
        match self {
            Self::Left => t!("device.key.left_click").into(),
            Self::Right => t!("device.key.right_click").into(),
            Self::Middle => t!("device.key.middle_click").into(),
            Self::Back => t!("device.mouse.back").into(),
            Self::Forward => t!("device.mouse.forward").into(),
            Self::Dpi => t!("device.mouse.dpi").into(),
            Self::WheelUp => t!("device.mouse.wheel_up").into(),
            Self::WheelDown => t!("device.mouse.wheel_down").into(),
            Self::TiltLeft => t!("device.mouse.tilt_left").into(),
            Self::TiltRight => t!("device.mouse.tilt_right").into(),
            Self::Sniper => t!("device.mouse.sniper").into(),
            Self::Light => t!("device.mouse.light").into(),
            Self::Mute => t!("device.mouse.mute").into(),
            Self::Side { panel, number } => t!("device.mouse.side", panel, number),
            Self::Extra(number) => t!("device.button", number),
        }
    }
}

/// Źródło dźwięku, które słuchawki dokładają do wyjścia dla streamu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum StreamSource {
    Computer,
    LineInput,
    Microphone,
}

/// Osobno podświetlana część urządzenia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum LightZone {
    Logo,
    Wheel,
    Top,
    Middle,
    Bottom,
    Left,
    Right,
    /// Pozostałe strefy w kolejności producenta, liczone od 1.
    Extra(u8),
}

impl LightZone {
    fn label(self) -> String {
        match self {
            Self::Logo => t!("device.zone.logo").into(),
            Self::Wheel => t!("device.zone.wheel").into(),
            Self::Top => t!("device.zone.top").into(),
            Self::Middle => t!("device.zone.middle").into(),
            Self::Bottom => t!("device.zone.bottom").into(),
            Self::Left => t!("device.zone.left").into(),
            Self::Right => t!("device.zone.right").into(),
            Self::Extra(number) => t!("device.zone.extra", number),
        }
    }
}

/// Jedno ustawienie. Numery poziomów, kolorów i przycisków liczymy od 1,
/// a klawisze wskazuje ich kod HID.
/// Kolejność wariantów to kolejność kontrolek na karcie.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Setting {
    ActiveDpiStage,
    DpiStageCount,
    DpiStage(u8),
    /// Oś pionowa, gdy mysz pozwala ustawić ją osobno.
    DpiStageVertical(u8),
    DpiStageColour(u8),
    LiftOff,
    Landing,
    TrackingDistance,
    GameIndicator,
    RestoreProfile,
    AngleSnapping,
    /// Odczyty czujnika w rytmie zapytań komputera.
    MotionSync,
    /// Wygładzanie drgań przy wysokiej czułości.
    RippleControl,
    SensorAngle,
    PerformanceMode,
    CpiDownshift,
    IndicatorMode(u8),
    SlamClick,
    MotionJitter,
    MaxSensorFps,
    MultiClick,
    ClickFilter(MouseButton),
    PowerSaveMinutes,
    PollingRate,
    /// Gdy urządzenie pamięta osobno kabel i odbiornik 2,4 GHz.
    RadioPollingRate,
    Debounce,
    ActuationPoint,
    RapidTrigger,
    RapidTriggerPress,
    RapidTriggerRelease,
    Magnetic(u16, Magnetic),
    TopDeadZone,
    BottomDeadZone,
    StabilityMode,
    AutoCalibration,
    Effect,
    Brightness,
    IdleBrightness,
    Speed,
    Direction,
    RandomColour,
    Colour(u8),
    ZoneColour(LightZone),
    ZonePower(LightZone),
    ZoneEffect(LightZone),
    ZoneBrightness(LightZone),
    ReactiveColour,
    PowerOnEffect,
    GameMode,
    LockWindowsKey,
    LockAltTab,
    LockAltF4,
    MacLayout,
    SnapTap(SnapPair),
    /// Który klawisz pary działa, gdy oba są wciśnięte.
    SnapTapMode(SnapPair),
    RapidTap,
    Key(u8),
    FnKey(u8),
    LayerKey(u8, u8),
    MatrixKey(u8, u8, u8),
    MatrixColour(u8, u8),
    Encoder(u8, u8, bool),
    KeyColour(u8),
    /// Makro o tym numerze, do którego odsyłają klawisze.
    Macro(u8, MacroPart),
    Button(MouseButton),
    /// Klawisze wciskane razem z klawiszem przypisanym do przycisku.
    ButtonModifiers(MouseButton),
    WheelMode,
    WheelAcceleration,
    SmartWheel,
    FunctionRow,
    ProfileLight(u8),
    SmartDimming,
    AutomaticPairing,
    SwitchGaming,
    LidLogo,
    Haptics,
    HapticsLevel,
    SubwooferLevel,
    Volume,
    HighGain,
    Sidetone,
    NoiseCancelling,
    NoiseCancellingLevel,
    AmbientVolume,
    VolumeLimiter,
    Surround,
    GameChatBalance,
    MicrophoneVolume,
    MicrophoneMute,
    PolarPattern,
    HighPassFilter,
    MicrophoneNoiseReduction,
    MicrophoneGate,
    MicrophoneLevelling,
    LineOutput,
    StreamLevel(StreamSource),
    BluetoothAtStart,
    BluetoothCalls,
    VoicePrompts,
    WearDetection,
    EqualiserPreset,
    /// Środek pasma w hercach.
    EqualiserBand(u16),
    ScreenBrightness,
    ScreenClock,
    WasdBrightness,
    ScreenTimeout,
    MicrophoneLight,
    TransmitterLight,
    RadioMode,
    LightingTimeout,
    SleepTime,
    LowBatteryWarning,
    MediaFirst,
    ToggleFn,
    ResponseLevel,
    /// Pasek świetlny kontrolera.
    LightBar,
    PlayerLights,
    MuteLight,
    VibrationStrength,
    TriggerForce,
    Trigger(Hand, TriggerPart),
    Stick(Hand, StickPart),
    /// Droga spustu, od której i do której liczy się nacisk.
    Travel(Hand, TravelPart),
    StickResolution,
    SwapSticks,
    SwapTriggers,
    SwapStickAndDpad,
    /// Krzyżak przyjmuje tylko cztery kierunki.
    NoDiagonals,
    Motor(Motor),
    /// Czy pad ma własny profil o tym numerze.
    PadProfile(u8),
    PadButton(Button),
    PadExtra(Extra),
}

/// Strona kontrolera, patrząc od użytkownika.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Hand {
    Left,
    Right,
}

/// Efekt spustu z regulowanym oporem. Zakres i siłę ma tylko część efektów.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TriggerPart {
    Effect,
    Start,
    End,
    Strength,
    Frequency,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum StickPart {
    /// Mniejszego wychylenia pad nie zgłasza.
    Start,
    /// Od tego wychylenia pad zgłasza pełne.
    End,
    Curve,
    Shape,
    InvertX,
    InvertY,
}

impl StickPart {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => t!("pad.part.dead_zone"),
            Self::End => t!("pad.part.full"),
            Self::Curve => t!("pad.part.curve"),
            Self::Shape => t!("pad.part.shape"),
            Self::InvertX => t!("pad.part.invert_x"),
            Self::InvertY => t!("pad.part.invert_y"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TravelPart {
    Start,
    End,
    /// Spust puszcza od razu po cofnięciu palca.
    Hair,
}

impl TravelPart {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => t!("pad.part.dead_zone"),
            Self::End => t!("pad.part.full"),
            Self::Hair => t!("pad.part.hair"),
        }
    }
}

impl Hand {
    pub const ALL: [Self; 2] = [Self::Left, Self::Right];

    pub fn stick(self) -> &'static str {
        match self {
            Self::Left => t!("pad.stick.left"),
            Self::Right => t!("pad.stick.right"),
        }
    }

    pub fn trigger(self) -> &'static str {
        match self {
            Self::Left => t!("pad.motor.left_trigger"),
            Self::Right => t!("pad.motor.right_trigger"),
        }
    }
}

impl TriggerPart {
    pub fn label(self) -> &'static str {
        match self {
            Self::Effect => t!("pad.trigger.effect"),
            Self::Start => t!("pad.trigger.start"),
            Self::End => t!("pad.trigger.end"),
            Self::Strength => t!("pad.trigger.strength"),
            Self::Frequency => t!("pad.trigger.frequency"),
        }
    }
}

impl Setting {
    /// Przypisania klawiszy zdradzają, co użytkownik nimi wpisuje.
    fn is_assignment(self) -> bool {
        matches!(
            self,
            Self::Key(_)
                | Self::FnKey(_)
                | Self::LayerKey(..)
                | Self::MatrixKey(..)
                | Self::Encoder(..)
                | Self::Button(_)
                | Self::ButtonModifiers(_)
                | Self::Macro(..)
                | Self::PadButton(_)
                | Self::PadExtra(_)
                | Self::Magnetic(
                    _,
                    Magnetic::Dks(_, Stroke::Key)
                        | Magnetic::SocdPartner
                        | Magnetic::HoldKey
                        | Magnetic::TapKey
                        | Magnetic::Output
                        | Magnetic::Macro(..)
                )
        )
    }

    pub fn topic(self) -> Topic {
        match self {
            Self::ActiveDpiStage
            | Self::DpiStageCount
            | Self::DpiStage(_)
            | Self::DpiStageVertical(_)
            | Self::DpiStageColour(_)
            | Self::LiftOff
            | Self::Landing
            | Self::TrackingDistance
            | Self::AngleSnapping
            | Self::MotionSync
            | Self::RippleControl
            | Self::SensorAngle
            | Self::PerformanceMode
            | Self::CpiDownshift
            | Self::MotionJitter
            | Self::RestoreProfile
            | Self::MaxSensorFps => Topic::Sensitivity,
            Self::SlamClick | Self::MultiClick | Self::ClickFilter(_) => Topic::Buttons,
            Self::PowerSaveMinutes => Topic::Power,
            Self::PollingRate
            | Self::RadioPollingRate
            | Self::ResponseLevel
            | Self::Debounce
            | Self::ActuationPoint
            | Self::RapidTrigger
            | Self::RapidTriggerPress
            | Self::RapidTriggerRelease
            | Self::Magnetic(..)
            | Self::TopDeadZone
            | Self::BottomDeadZone
            | Self::StabilityMode
            | Self::AutoCalibration => Topic::Response,
            Self::ProfileLight(_)
            | Self::IndicatorMode(_)
            | Self::LidLogo
            | Self::SmartDimming
            | Self::Effect
            | Self::Brightness
            | Self::WasdBrightness
            | Self::IdleBrightness
            | Self::Speed
            | Self::Direction
            | Self::RandomColour
            | Self::Colour(_)
            | Self::ZoneColour(_)
            | Self::ZonePower(_)
            | Self::ZoneEffect(_)
            | Self::ZoneBrightness(_)
            | Self::ReactiveColour
            | Self::GameIndicator
            | Self::LightBar
            | Self::PlayerLights
            | Self::MuteLight
            | Self::PowerOnEffect => Topic::Lighting,
            Self::Trigger(..)
            | Self::Stick(..)
            | Self::Travel(..)
            | Self::StickResolution
            | Self::SwapSticks
            | Self::SwapTriggers => Topic::Sticks,
            Self::VibrationStrength | Self::TriggerForce | Self::Motor(_) => Topic::Vibration,
            Self::ToggleFn
            | Self::MediaFirst
            | Self::GameMode
            | Self::LockWindowsKey
            | Self::LockAltTab
            | Self::LockAltF4
            | Self::MacLayout
            | Self::RapidTap
            | Self::SnapTap(_)
            | Self::SnapTapMode(_) => Topic::GameMode,
            Self::Key(_)
            | Self::LayerKey(..)
            | Self::MatrixKey(..)
            | Self::MatrixColour(..)
            | Self::Encoder(..)
            | Self::KeyColour(_) => Topic::Keys,
            Self::FnKey(_) => Topic::FnKeys,
            Self::Macro(..) => Topic::Macros,
            Self::FunctionRow
            | Self::AutomaticPairing
            | Self::SwitchGaming
            | Self::Button(_)
            | Self::ButtonModifiers(_)
            | Self::WheelMode
            | Self::WheelAcceleration
            | Self::SmartWheel
            | Self::SwapStickAndDpad
            | Self::NoDiagonals
            | Self::PadProfile(_)
            | Self::PadButton(_)
            | Self::PadExtra(_) => Topic::Buttons,
            Self::Haptics
            | Self::HapticsLevel
            | Self::SubwooferLevel
            | Self::Volume
            | Self::HighGain
            | Self::Sidetone
            | Self::NoiseCancelling
            | Self::NoiseCancellingLevel
            | Self::AmbientVolume
            | Self::VolumeLimiter
            | Self::Surround
            | Self::GameChatBalance
            | Self::MicrophoneVolume
            | Self::MicrophoneMute
            | Self::PolarPattern
            | Self::HighPassFilter
            | Self::MicrophoneNoiseReduction
            | Self::MicrophoneGate
            | Self::MicrophoneLevelling
            | Self::LineOutput
            | Self::StreamLevel(_)
            | Self::BluetoothAtStart
            | Self::BluetoothCalls
            | Self::VoicePrompts
            | Self::WearDetection => Topic::Sound,
            Self::EqualiserPreset | Self::EqualiserBand(_) => Topic::Equaliser,
            Self::ScreenBrightness | Self::ScreenTimeout | Self::ScreenClock => Topic::Screen,
            Self::MicrophoneLight
            | Self::TransmitterLight
            | Self::RadioMode
            | Self::LightingTimeout
            | Self::SleepTime
            | Self::LowBatteryWarning => Topic::Power,
        }
    }

    /// Zmienia to, czym świeci urządzenie, a nie jego działanie.
    pub(crate) fn is_light(self) -> bool {
        self.topic() == Topic::Lighting
            || matches!(self, Self::KeyColour(_) | Self::MatrixColour(..))
    }

    pub fn label(self) -> String {
        match self {
            Self::LightBar => t!("pad.light_bar").into(),
            Self::PlayerLights => t!("pad.player_lights").into(),
            Self::MuteLight => t!("pad.mute_light").into(),
            Self::VibrationStrength => t!("pad.vibration").into(),
            Self::TriggerForce => t!("pad.trigger_force").into(),
            Self::Trigger(hand, part) => format!("{} · {}", hand.trigger(), part.label()),
            Self::Stick(hand, part) => format!("{} · {}", hand.stick(), part.label()),
            Self::Travel(hand, part) => format!("{} · {}", hand.trigger(), part.label()),
            Self::StickResolution => t!("pad.resolution").into(),
            Self::SwapSticks => t!("pad.swap.sticks").into(),
            Self::SwapTriggers => t!("pad.swap.triggers").into(),
            Self::SwapStickAndDpad => t!("pad.swap.dpad").into(),
            Self::NoDiagonals => t!("pad.no_diagonals").into(),
            Self::Motor(motor) => format!("{} · {}", t!("pad.topic.vibration"), motor.label()),
            Self::PadProfile(number) => t!("pad.own_profile", number),
            Self::PadButton(button) => button.label(Marks::Letters).into(),
            Self::PadExtra(button) => button.label().into(),
            Self::SlamClick => t!("egg.slam").into(),
            Self::MotionJitter => t!("egg.jitter").into(),
            Self::MaxSensorFps => t!("egg.fps").into(),
            Self::MultiClick => t!("egg.multi").into(),
            Self::ClickFilter(button) => t!("egg.filter", button.label()),
            Self::PowerSaveMinutes => t!("egg.power").into(),
            Self::ActiveDpiStage => t!("device.dpi_active").into(),
            Self::DpiStageCount => t!("device.dpi_count").into(),
            Self::DpiStage(number) => t!("device.dpi_stage", number),
            Self::LiftOff => t!("device.lift_off").into(),
            Self::Landing => t!("device.landing").into(),
            Self::TrackingDistance => t!("device.tracking_distance").into(),
            Self::GameIndicator => t!("device.game_indicator").into(),
            Self::RestoreProfile => t!("device.restore_profile").into(),
            Self::PollingRate => t!("device.polling_rate").into(),
            Self::RadioPollingRate => t!("device.polling_rate_radio").into(),
            Self::ToggleFn => t!("device.toggle_fn").into(),
            Self::ResponseLevel => t!("device.response_level").into(),
            Self::Debounce => t!("device.debounce").into(),
            Self::ActuationPoint => t!("device.actuation_point").into(),
            Self::RapidTrigger => "Rapid Trigger".into(),
            Self::RapidTriggerPress => t!("device.rapid_press").into(),
            Self::RapidTriggerRelease => t!("device.rapid_release").into(),
            Self::Magnetic(id, field) => format!("{} · {}", Magnetic::key(id), field.label()),
            Self::TopDeadZone => t!("device.top_dead_zone").into(),
            Self::BottomDeadZone => t!("device.bottom_dead_zone").into(),
            Self::StabilityMode => t!("device.stability_mode").into(),
            Self::AutoCalibration => t!("device.auto_calibration").into(),
            Self::Effect => t!("device.effect").into(),
            Self::Brightness => t!("device.brightness").into(),
            Self::IdleBrightness => t!("device.idle_brightness").into(),
            Self::Speed => t!("device.speed").into(),
            Self::Direction => t!("device.direction").into(),
            Self::RandomColour => t!("device.random_colour").into(),
            Self::Colour(number) => t!("device.colour", number),
            Self::LockWindowsKey => t!("device.lock_windows").into(),
            Self::LockAltTab => t!("device.lock_alt_tab").into(),
            Self::LockAltF4 => t!("device.lock_alt_f4").into(),
            Self::MacLayout => t!("device.mac_layout").into(),
            Self::RapidTap => t!("steel.apex.tap").into(),
            Self::SnapTap(SnapPair::LeftRight) => "Snap Tap A + D".into(),
            Self::SnapTap(SnapPair::ForwardBack) => "Snap Tap W + S".into(),
            Self::SnapTapMode(pair) => {
                format!(
                    "{} · {}",
                    Self::SnapTap(pair).label(),
                    t!("device.snap.mode")
                )
            }
            Self::Key(code) => key_name(code).into(),
            Self::FnKey(code) => format!("Fn + {}", key_name(code)),
            Self::LayerKey(layer, key) => {
                format!("{} · {}", t!("device.layer.index", layer), key_name(key))
            }
            Self::MatrixKey(layer, row, col) => format!(
                "{} · {}",
                t!("device.layer.index", layer),
                t!("device.magnetic.matrix", format!("{row},{col}"))
            ),
            Self::MatrixColour(row, col) => format!(
                "{} · RGB",
                t!("device.magnetic.matrix", format!("{row},{col}"))
            ),
            Self::Encoder(layer, index, clockwise) => format!(
                "{} · {} {}",
                t!("device.layer.index", layer),
                t!("device.layer.encoder", index + 1),
                if clockwise { "↻" } else { "↺" }
            ),
            Self::KeyColour(key) => format!("{} · RGB", key_name(key)),
            Self::Macro(number, part) => format!("{} · {}", macro_name(number), part.label()),
            Self::Button(button) => button.label(),
            Self::ButtonModifiers(button) => t!("device.button_modifiers", button.label()),
            Self::DpiStageVertical(number) => t!("device.dpi_vertical", number),
            Self::DpiStageColour(number) => t!("device.dpi_colour", number),
            Self::AngleSnapping => t!("device.angle_snapping").into(),
            Self::MotionSync => "Motion Sync".into(),
            Self::RippleControl => t!("device.ripple_control").into(),
            Self::SensorAngle => t!("aim.angle").into(),
            Self::PerformanceMode => t!("aim.performance").into(),
            Self::CpiDownshift => t!("aim.downshift").into(),
            Self::IndicatorMode(index) => t!("aim.indicator", index),
            Self::ReactiveColour => t!("device.reactive_colour").into(),
            Self::PowerOnEffect => t!("device.power_on_effect").into(),
            Self::MediaFirst => t!("device.media_first").into(),
            Self::GameMode => t!("device.game_mode").into(),
            Self::WheelMode => t!("device.wheel_mode").into(),
            Self::WheelAcceleration => t!("device.wheel_acceleration").into(),
            Self::SmartWheel => t!("device.smart_wheel").into(),
            Self::FunctionRow => t!("razer.fn_row").into(),
            Self::ProfileLight(number) => format!("{} {number}", t!("razer.profile_led")),
            Self::SmartDimming => t!("razer.smart_dimming").into(),
            Self::AutomaticPairing => t!("razer.auto_pairing").into(),
            Self::SwitchGaming => t!("razer.switch_gaming").into(),
            Self::LidLogo => t!("razer.lid").into(),
            Self::Haptics => t!("razer.haptics").into(),
            Self::HapticsLevel => t!("razer.haptics_level").into(),
            Self::SubwooferLevel => t!("razer.subwoofer").into(),
            Self::Volume => t!("device.volume").into(),
            Self::HighGain => t!("device.high_gain").into(),
            Self::NoiseCancelling => t!("device.noise_cancelling").into(),
            Self::NoiseCancellingLevel => t!("device.noise_cancelling_level").into(),
            Self::AmbientVolume => t!("device.ambient_volume").into(),
            Self::VolumeLimiter => t!("device.volume_limiter").into(),
            Self::Surround => t!("device.surround").into(),
            Self::GameChatBalance => t!("device.game_chat").into(),
            Self::MicrophoneVolume => t!("device.microphone_volume").into(),
            Self::PolarPattern => t!("device.polar_pattern").into(),
            Self::HighPassFilter => t!("device.high_pass").into(),
            Self::MicrophoneNoiseReduction => t!("device.microphone_noise").into(),
            Self::MicrophoneGate => t!("device.microphone_gate").into(),
            Self::MicrophoneLevelling => t!("device.microphone_levelling").into(),
            Self::LineOutput => t!("device.line_output").into(),
            Self::StreamLevel(StreamSource::Computer) => t!("device.stream.computer").into(),
            Self::StreamLevel(StreamSource::LineInput) => t!("device.stream.line_input").into(),
            Self::StreamLevel(StreamSource::Microphone) => t!("device.stream.microphone").into(),
            Self::BluetoothAtStart => t!("device.bluetooth_start").into(),
            Self::BluetoothCalls => t!("device.bluetooth_calls").into(),
            Self::VoicePrompts => t!("device.voice_prompts").into(),
            Self::WearDetection => t!("device.wear_detection").into(),
            Self::EqualiserPreset => t!("device.equaliser_preset").into(),
            Self::ScreenBrightness => t!("device.screen_brightness").into(),
            Self::ScreenClock => t!("life.screen_clock").into(),
            Self::WasdBrightness => t!("life.wasd").into(),
            Self::ScreenTimeout => t!("device.screen_timeout").into(),
            Self::MicrophoneLight => t!("device.microphone_light").into(),
            Self::TransmitterLight => t!("device.transmitter_light").into(),
            Self::RadioMode => t!("device.radio_mode").into(),
            Self::LowBatteryWarning => t!("device.low_battery").into(),
            Self::ZoneColour(zone) => zone.label(),
            Self::ZonePower(zone) => format!("{} · {}", zone.label(), t!("device.topic.lighting")),
            Self::ZoneEffect(zone) => format!("{} · {}", zone.label(), t!("device.effect")),
            Self::ZoneBrightness(zone) => format!("{} · {}", zone.label(), t!("device.brightness")),
            Self::EqualiserBand(hertz) => frequency(hertz),
            Self::Sidetone => t!("device.sidetone").into(),
            Self::MicrophoneMute => t!("device.microphone_mute").into(),
            Self::LightingTimeout => t!("device.lighting_timeout").into(),
            Self::SleepTime => t!("device.sleep_time").into(),
        }
    }
}

fn frequency(hertz: u16) -> String {
    if hertz < 1000 {
        return format!("{hertz} Hz");
    }
    let decimals = usize::from(!hertz.is_multiple_of(1000));
    let kilohertz = crate::i18n::decimal(f32::from(hertz) / 1000., decimals);
    format!("{kilohertz} kHz")
}

/// Klawisze od kodu HID 68, których nie ma na zwykłej klawiaturze.
const EXTRA_FUNCTION_KEYS: [&str; 12] = [
    "F13", "F14", "F15", "F16", "F17", "F18", "F19", "F20", "F21", "F22", "F23", "F24",
];

/// Nazwa klawisza o danym kodzie HID, w bieżącym języku.
pub fn key_name(code: u8) -> &'static str {
    match code {
        0x32 => "# (ISO)",
        0x64 => "\\ (ISO)",
        0x65 => "Menu",
        0x46 => "PrtSc",
        0x47 => "ScrLk",
        0x48 => "Pause",
        0xf0 => "Fn",
        0x68..=0x73 => EXTRA_FUNCTION_KEYS[usize::from(code - 0x68)],
        _ => crate::keys::KEYS
            .iter()
            .find(|key| key.hid == code)
            .map_or("?", |key| crate::i18n::label(key.name)),
    }
}

/// Krok makra: wciśnięcie albo puszczenie klawisza, np. „↓ A”.
pub fn key_event(code: u8, is_press: bool) -> &'static str {
    let arrow = if is_press { '↓' } else { '↑' };
    lasting(format!("{arrow} {}", key_name(code)))
}

/// Nazwa makra na liście działań klawisza, np. „Makro 3”.
pub fn macro_name(number: u8) -> &'static str {
    lasting(t!("binding_editor.number", number))
}

/// Nazwy zależą od języka, a klawiszy i makr jest niewiele, więc każdy napis
/// powstaje raz i zostaje do końca programu.
fn lasting(text: String) -> &'static str {
    static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(name) = names.get(text.as_str()) {
        return name;
    }
    let name: &'static str = text.leak();
    names.insert(name);
    name
}

/// Pozycja na liście wyboru: wartość z protokołu i jej nazwa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: u32,
    pub label: &'static str,
}

impl Choice {
    pub fn caption(&self) -> &'static str {
        crate::i18n::label(self.label)
    }

    pub fn list(items: &[(u32, &'static str)]) -> Arc<[Self]> {
        items
            .iter()
            .map(|&(value, label)| Self { value, label })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Degrees {
        zero: u32,
    },
    Level,
    Dpi,
    Percent,
    Milliseconds,
    /// Zero wyłącza funkcję.
    SecondsOrOff,
    MinutesOrOff,
    /// Kroki po pół decybela. Środek podaje, który krok oznacza 0 dB.
    HalfDecibels {
        zero: u32,
    },
    /// Setne części milimetra.
    Travel,
}

impl Unit {
    pub fn format(self, value: u32) -> String {
        match self {
            Self::Level => value.to_string(),
            Self::Degrees { zero } => format!("{}°", i64::from(value) - i64::from(zero)),
            Self::Dpi => format!("{value} DPI"),
            Self::Percent => format!("{value}%"),
            Self::Milliseconds => format!("{value} ms"),
            Self::SecondsOrOff | Self::MinutesOrOff if value == 0 => t!("device.off").into(),
            Self::SecondsOrOff => format!("{value} s"),
            Self::MinutesOrOff => format!("{value} min"),
            Self::HalfDecibels { zero } => {
                let decibels = (value as f32 - zero as f32) / 2.;
                format!("{} dB", crate::i18n::decimal(decibels, 1))
            }
            Self::Travel => {
                format!("{} mm", crate::i18n::decimal(value as f32 / 100., 2))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Toggle(bool),
    Choice {
        selected: u32,
        /// Jedną listę dzieli wiele klawiszy.
        options: Arc<[Choice]>,
    },
    Range {
        value: u32,
        min: u32,
        max: u32,
        step: u32,
        unit: Unit,
    },
    Colour(Rgb),
}

/// Nowa wartość wybrana przez użytkownika.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Value {
    Toggle(bool),
    Number(u32),
    Colour(Rgb),
}

impl Input {
    /// Wartość spoza zakresu lub kroku trafia na najbliższą dozwoloną.
    pub fn range(value: u32, limits: std::ops::RangeInclusive<u32>, step: u32, unit: Unit) -> Self {
        let (min, max) = limits.into_inner();
        let steps = (value.clamp(min, max) - min + step / 2) / step;
        Self::Range {
            value: (min + steps * step).min(max),
            min,
            max,
            step,
            unit,
        }
    }

    /// Nieznana wartość z urządzenia zostaje na liście, żeby zapis innego
    /// ustawienia nie zmienił jej po cichu.
    pub fn choice(selected: u32, options: &Arc<[Choice]>) -> Self {
        let known = options.iter().any(|option| option.value == selected);
        let options = if known {
            options.clone()
        } else {
            let other = Choice {
                value: selected,
                label: t!("device.other"),
            };
            options.iter().copied().chain([other]).collect()
        };
        Self::Choice { selected, options }
    }

    pub fn value(&self) -> Value {
        match self {
            Self::Toggle(on) => Value::Toggle(*on),
            Self::Choice { selected, .. } => Value::Number(*selected),
            Self::Range { value, .. } => Value::Number(*value),
            Self::Colour(colour) => Value::Colour(*colour),
        }
    }

    /// Przyjmuje tylko wartość, którą urządzenie obsługuje.
    fn accept(&mut self, new: Value) -> bool {
        match (self, new) {
            (Self::Toggle(on), Value::Toggle(new)) => *on = new,
            (Self::Colour(colour), Value::Colour(new)) => *colour = new,
            (Self::Choice { selected, options }, Value::Number(new))
                if options.iter().any(|option| option.value == new) =>
            {
                *selected = new;
            }
            (
                Self::Range {
                    value,
                    min,
                    max,
                    step,
                    ..
                },
                Value::Number(new),
            ) if (*min..=*max).contains(&new) && (new - *min).is_multiple_of(*step) => {
                *value = new;
            }
            _ => return false,
        }
        true
    }
}

/// Gdzie trafia zapis. Od tego zależy opis przycisku i podpowiedź w panelu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    /// Ustawienia zostają w pamięci urządzenia i działają bez programu.
    Device,
    /// Urządzenie nie ma znanej komendy trwałego zapisu.
    UntilReconnected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Wartości odczytane z urządzenia.
    Device,
    /// Protokół nie ma odczytu, ale program sam wcześniej zapisał te wartości.
    Remembered,
    /// Protokół nie ma odczytu, więc panel pokazuje wartości początkowe.
    Assumed,
}

/// Profile w pamięci urządzenia, liczone od 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profiles {
    pub active: u8,
    pub count: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    /// `None`, gdy urządzenie nie mówi, czy się ładuje.
    pub charging: Option<bool>,
}

/// Czyje są ustawienia według samego urządzenia. Za tym samym odbiornikiem może
/// stanąć inna mysz, a nazwa na stronie wtedy się nie zmienia.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Identity {
    /// Numer USB ma tylko jeden model.
    #[default]
    Usb,
    /// Numer modelu, który podało urządzenie. Dla ludzi jest `own_name`.
    Own(String),
    /// Odbiornik obsługuje kilka modeli i nie mówi, który za nim stoi.
    Unknown,
}

/// Komplet ustawień jednego egzemplarza. Kopia robocza panelu ma ten sam typ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub storage: Storage,
    pub origin: Origin,
    /// Model, który znamy dopiero po odczycie, np. mysz za wspólnym odbiornikiem.
    pub own_name: Option<&'static str>,
    pub identity: Identity,
    pub battery_percent: Option<u8>,
    pub charging: Option<bool>,
    pub profiles: Option<Profiles>,
    /// Existing opposing pairs reported by the keyboard. The first key owns the mode control.
    pub socd_pairs: Vec<[u16; 2]>,
    /// Odczyty informacyjne. Nie należą do kontrolek ani do historii zmian.
    pub details: Vec<(String, String)>,
    /// Fizyczny bank, gdy numer na liście jest zmienny albo lista jest ukryta.
    pub physical_profile: Option<u16>,
    /// Wartości zapisane w pamięci, które program nadpisał tylko na czas sesji.
    pub persisted: Vec<(Setting, Value)>,
    /// Położenia fizycznych poziomów DPI w kolejności widocznej w panelu.
    pub dpi_slots: Vec<usize>,
    /// Wspólny suwak obu osi. Historię i potwierdzenie nadal prowadzimy osobno.
    pub linked_axes: Vec<u8>,
    pub can_restore_factory: bool,
    /// Wyjątki od `Storage::Device`: urządzenie może ich nie zapamiętać.
    pub maybe_forgotten: Vec<Setting>,
    /// Wyjątki od `Origin::Device`: urządzenie nie podaje ich wartości.
    pub not_reported: Vec<Setting>,
    /// Ustawienia działają, ale urządzenie mogło ich nie zapisać. Panel pozwala
    /// wtedy zapisać je bez żadnej zmiany.
    pub unsaved: bool,
    /// Uboczny skutek zapisu, o którym trzeba uprzedzić przed kliknięciem.
    pub notice: Option<&'static str>,
    controls: Vec<(Setting, Input)>,
}

impl Settings {
    pub fn new(storage: Storage, origin: Origin) -> Self {
        Self {
            storage,
            origin,
            own_name: None,
            identity: Identity::default(),
            battery_percent: None,
            charging: None,
            profiles: None,
            socd_pairs: Vec::new(),
            details: Vec::new(),
            physical_profile: None,
            persisted: Vec::new(),
            dpi_slots: Vec::new(),
            linked_axes: Vec::new(),
            can_restore_factory: false,
            maybe_forgotten: Vec::new(),
            not_reported: Vec::new(),
            unsaved: false,
            notice: None,
            controls: Vec::new(),
        }
    }

    /// Kontrolki układają się według `Setting`, niezależnie od kolejności dodania.
    pub fn with(mut self, setting: Setting, input: Input) -> Self {
        let place = self.controls.partition_point(|(other, _)| *other < setting);
        assert!(
            self.controls
                .get(place)
                .is_none_or(|(other, _)| *other != setting),
            "{setting:?} opisano dwa razy"
        );
        self.controls.insert(place, (setting, input));
        self
    }

    /// Usuwa kontrolkę, która po zmianie innego ustawienia traci sens.
    pub fn without(mut self, setting: Setting) -> Self {
        self.controls.retain(|(other, _)| *other != setting);
        self
    }

    /// Usuwa kontrolki, które trzeba opisać od nowa, bo zależą od innej.
    pub fn retain(&mut self, keep: impl Fn(Setting) -> bool) {
        self.controls.retain(|(setting, _)| keep(*setting));
    }

    /// Samo podświetlenie na żywo nie ma czego zapisywać.
    pub fn is_empty(&self) -> bool {
        self.controls.is_empty()
    }

    /// Kolejność jak w formularzu, bez osobnej kontrolki sprzężonej osi Y.
    pub fn visible_controls(&self) -> impl Iterator<Item = (Setting, &Input)> {
        self.controls.iter().filter_map(|(setting, input)| {
            if let Setting::DpiStageVertical(stage) = setting
                && self.linked_axes.contains(stage)
                && self.value(Setting::DpiStage(*stage)) == Some(input.value())
            {
                return None;
            }
            Some((*setting, input))
        })
    }

    /// Wszystkie kontrolki, także sprzężone osie.
    pub fn controls(&self) -> impl Iterator<Item = (Setting, &Input)> {
        self.controls
            .iter()
            .map(|(setting, input)| (*setting, input))
    }

    /// Karty z kontrolkami w stałej kolejności.
    pub fn topics(&self) -> Vec<(Topic, Vec<(Setting, &Input)>)> {
        let mut topics: Vec<(Topic, Vec<(Setting, &Input)>)> = Vec::new();
        for (setting, input) in self.visible_controls() {
            let topic = setting.topic();
            match topics.iter_mut().find(|(other, _)| *other == topic) {
                Some((_, controls)) => controls.push((setting, input)),
                None => topics.push((topic, vec![(setting, input)])),
            }
        }
        topics.sort_by_key(|(topic, _)| *topic);
        topics
    }

    pub fn set(&mut self, setting: Setting, value: Value) -> bool {
        if let Setting::DpiStage(stage) = setting
            && self.linked_axes.contains(&stage)
        {
            let other = Setting::DpiStageVertical(stage);
            if self.value(setting) == self.value(other) && !self.set_axis(other, value) {
                return false;
            }
        }
        self.set_axis(setting, value)
    }

    /// Odtwarzanie ma osobną wartość dla każdej osi, także po ich wyrównaniu.
    fn set_axis(&mut self, setting: Setting, value: Value) -> bool {
        let Ok(at) = self.position(setting) else {
            return false;
        };
        self.controls[at].1.accept(value)
    }

    /// The order maintained by with() is also the index for switch groups.
    /// A large keyboard can expose thousands of controls per frame.
    fn position(&self, setting: Setting) -> Result<usize, usize> {
        self.controls
            .binary_search_by_key(&setting, |(key, _)| *key)
    }

    pub fn value(&self, setting: Setting) -> Option<Value> {
        self.input(setting).map(Input::value)
    }

    /// Kontrolki jednego przełącznika razem z ich zakresami.
    pub fn switch(&self, id: u16) -> impl Iterator<Item = (Setting, &Input)> {
        let all = self.controls.iter();
        all.filter(move |(setting, _)| matches!(setting, Setting::Magnetic(key, _) if *key == id))
            .map(|(setting, input)| (*setting, input))
    }

    pub fn input(&self, setting: Setting) -> Option<&Input> {
        Some(&self.controls[self.position(setting).ok()?].1)
    }

    pub fn number(&self, setting: Setting) -> Option<u32> {
        match self.value(setting)? {
            Value::Number(number) => Some(number),
            _ => None,
        }
    }

    pub fn is_on(&self, setting: Setting) -> Option<bool> {
        match self.value(setting)? {
            Value::Toggle(on) => Some(on),
            _ => None,
        }
    }

    pub fn colour(&self, setting: Setting) -> Option<Rgb> {
        match self.value(setting)? {
            Value::Colour(colour) => Some(colour),
            _ => None,
        }
    }

    pub fn same_profile(&self, other: &Self) -> bool {
        if self.physical_profile.is_some() || other.physical_profile.is_some() {
            return self.physical_profile == other.physical_profile;
        }
        self.profiles == other.profiles
    }

    pub fn stored_value(&self, setting: Setting) -> Option<Value> {
        self.persisted
            .iter()
            .find(|(key, _)| *key == setting)
            .map(|(_, value)| *value)
            .or_else(|| self.value(setting))
    }

    /// Integracja wysyła tylko te ustawienia, które użytkownik zmienił.
    pub fn changed_from(&self, before: &Self) -> Vec<Setting> {
        self.controls
            .iter()
            .filter(|(setting, input)| before.value(*setting) != Some(input.value()))
            .map(|(setting, _)| *setting)
            .collect()
    }

    /// Panel pokazuje sam błąd. Do poprawki trzeba wiedzieć, która wartość się
    /// nie zgadza.
    fn report_differences(&self, before: &Self, wanted: &Self) {
        for setting in wanted.changed_from(before) {
            if wanted.value(setting) != self.value(setting) {
                let (asked, found) = (wanted.noted(setting), self.noted(setting));
                let text = format!("{setting:?} not confirmed: asked {asked}, read {found}");
                crate::trace::error("device", text);
            }
        }
    }

    /// Wartość do dziennika, który użytkownik może wysłać w zgłoszeniu.
    pub fn noted(&self, setting: Setting) -> String {
        match self.value(setting) {
            Some(_) if setting.is_assignment() => "hidden".into(),
            Some(value) => format!("{value:?}"),
            None => "nothing".into(),
        }
    }

    /// Porównuje odczyt po zapisie z tym, o co prosił użytkownik.
    pub fn confirm(self, before: &Self, wanted: &Self) -> Result<Self, Error> {
        let applied = wanted
            .changed_from(before)
            .into_iter()
            .all(|setting| self.value(setting) == wanted.value(setting));
        if !applied {
            self.report_differences(before, wanted);
        }
        if applied {
            Ok(self)
        } else {
            Err(Error::NotConfirmed)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Error {
    /// Brak urządzenia albo inny program trzyma jego interfejs.
    Unavailable,
    /// Więcej niż jeden interfejs pasuje do opisu, więc niczego nie wysłano.
    Ambiguous,
    /// Odpowiedź ma inny kształt, niż przewiduje protokół.
    UnexpectedReply,
    /// Po zapisie urządzenie podało inne wartości.
    NotConfirmed,
    /// Uśpione lub wyłączone urządzenie za odbiornikiem nie odpowiada.
    Asleep,
    /// Od odczytu ustawienia zmienił przycisk albo inny program.
    ChangedMeanwhile,
    /// W tym miejscu pamięci urządzenia nie ma profilu.
    EmptyProfile,
    /// Ten sam numer USB ma inny model, a zapis mógłby go popsuć.
    OtherModel,
    /// Z odbiornikiem nie jest sparowane znane urządzenie tego rodzaju.
    NotPaired,
    /// Urządzenie jest właśnie nagrywane, więc niczego nie wysłano.
    Recorded,
    /// Brakuje trwałego punktu przywracania. Polecenia nie wysłano.
    HistoryUnavailable,
    /// Przed zapisem nie udało się oddać świateł ani ustawić bezpiecznego koloru.
    LightingUnavailable,
    /// W pamięci urządzenia nie ma miejsca na nowe dane. Niczego nie wysłano.
    NoRoom,
    /// Żaden przycisk myszy nie zostałby lewym. Niczego nie wysłano.
    LastLeftClick,
    /// Przerwa w zasilaniu w trakcie zapisu mogłaby uszkodzić urządzenie.
    LowBattery,
    /// Urządzenie trzeba najpierw zaktualizować w programie producenta.
    OldFirmware,
}

impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::Unavailable => t!("device.error.unavailable"),
            Self::Ambiguous => t!("device.error.ambiguous"),
            Self::UnexpectedReply => t!("device.error.unexpected"),
            Self::NotConfirmed => t!("device.error.not_confirmed"),
            Self::Asleep => t!("device.error.asleep"),
            Self::ChangedMeanwhile => t!("device.error.changed"),
            Self::EmptyProfile => t!("device.error.empty_profile"),
            Self::OtherModel => t!("device.error.other_model"),
            Self::NotPaired => t!("device.error.not_paired"),
            Self::Recorded => t!("device.error.recorded"),
            Self::HistoryUnavailable => t!("device.error.history"),
            Self::LightingUnavailable => t!("device.error.lighting"),
            Self::NoRoom => t!("device.error.no_room"),
            Self::LastLeftClick => t!("device.error.last_left_click"),
            Self::LowBattery => t!("pad.error.low_battery"),
            Self::OldFirmware => t!("pad.error.old_firmware"),
        }
    }
}

/// Rozmowa z jednym egzemplarzem. Panel wywołuje ją zawsze poza wątkiem okna.
pub trait Connection: Send + Sync + 'static {
    /// Protokół nie zna świateł, więc karta może dołączyć efekty z OpenRGB.
    fn lacks_lighting(&self) -> bool {
        false
    }

    /// Urządzenie przyjmuje kolory bez zapisu, choć na razie może pokazywać
    /// inny efekt. Strona nie pyta wtedy o zgodę na zapisywanie animacji.
    fn paints_live(&self) -> bool {
        false
    }

    /// Położenie klawiszy klawiatury, znane bez rozmowy z urządzeniem. Potrzebne,
    /// gdy program nie steruje jej diodami. Bez potwierdzonego układu zwróć
    /// `None`, a strona pokaże listę.
    fn keyboard_shape(&self) -> Option<crate::lights::Shape> {
        None
    }

    /// Dostępność podglądu sprawdzana bez operacji wejścia i wyjścia.
    fn can_preview_travel(&self) -> bool {
        false
    }

    /// Odczyt tylko wskazanego przełącznika, wyłącznie na żądanie.
    fn preview_travel(&self, _key: u16) -> Result<Box<dyn KeyTravel>, Error> {
        Err(Error::Unavailable)
    }

    fn can_calibrate(&self) -> bool {
        false
    }

    /// Zaczyna kalibrację przełączników. Porzucenie wyniku ją kończy.
    fn calibrate(&self) -> Result<Box<dyn Calibration>, Error> {
        Err(Error::Unavailable)
    }

    /// Podgląd, próba wibracji i kalibracja, jeśli to kontroler do gier.
    fn gamepad(&self) -> Option<&dyn crate::gamepad::Gamepad> {
        None
    }

    /// Odczyt nie zmienia stanu urządzenia.
    fn read(&self) -> Result<Settings, Error>;

    /// Sama bateria, odpytywana w tle co minutę. Podaj własną wersję, jeśli
    /// zwykły odczyt jest długi.
    fn battery(&self) -> Result<Option<Battery>, Error> {
        let settings = self.read()?;
        let charging = settings.charging;
        let percent = settings.battery_percent;
        Ok(percent.map(|percent| Battery { percent, charging }))
    }

    /// Zapisuje różnice i zwraca stan po zapisie.
    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error>;

    /// Dopasowuje kopię roboczą po zmianie, od której zależą inne kontrolki,
    /// np. każdy efekt ma własne kolory i zakres tempa. Działa w wątku okna,
    /// więc nie rozmawia z urządzeniem.
    fn reshape(&self, _changed: Setting, draft: Settings) -> Settings {
        draft
    }

    /// Jak `reshape`, ale zna też ostatni odczyt. Potrzebne, gdy cofnięta
    /// zmiana ma przywrócić kontrolki, które wcześniej zniknęły.
    fn reshape_from(&self, _stored: &Settings, changed: Setting, draft: Settings) -> Settings {
        self.reshape(changed, draft)
    }

    /// Dostępne, gdy `Settings::profiles` podaje więcej niż jeden profil.
    fn select_profile(&self, _number: u8) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }

    /// Odbiornik kilku modeli musi porównać urządzenie z tym oglądanym w panelu.
    fn select_profile_from(&self, _shown: &Settings, number: u8) -> Result<Settings, Error> {
        self.select_profile(number)
    }

    /// Dostępne, gdy `Settings::can_restore_factory` ma wartość `true`.
    fn restore_factory(&self) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }
}

/// Strumień dla jednego klawisza. Brak próbki różni się od zwolnienia.
pub trait KeyTravel: Send {
    fn percent(&mut self) -> Result<Option<u8>, Error>;
}

/// Trwająca kalibracja. Użytkownik wciska do końca każdy klawisz po kolei.
pub trait Calibration: Send {
    /// Klawisze, na które urządzenie jeszcze czeka, według `Magnetic::key`.
    /// Pusta lista oznacza koniec.
    fn remaining(&mut self) -> Result<Vec<u16>, Error>;
}

/// Kto rozmawia teraz z jednym egzemplarzem.
#[derive(Default)]
struct Gate {
    /// Zapisy, które trwają albo czekają na koniec klatki.
    exclusive: usize,
    /// Klatki świateł w drodze. Za jednym odbiornikiem bywają dwa urządzenia.
    frames: usize,
    /// Do kiedy sprzęt może jeszcze odbierać ostatnią klatkę.
    settled: Option<Instant>,
}

static GATES: Mutex<BTreeMap<String, Gate>> = Mutex::new(BTreeMap::new());
static CHANGED: Condvar = Condvar::new();

type Gates = MutexGuard<'static, BTreeMap<String, Gate>>;

/// Czeka, aż warunek przestanie obowiązywać, ale nie w nieskończoność:
/// zawieszone urządzenie nie może zatrzymać zapisu ani zamykania programu.
fn wait_while(instance: &str, patience: Duration, busy: fn(&Gate) -> bool) -> (Gates, bool) {
    let gates = GATES.lock().unwrap_or_else(PoisonError::into_inner);
    let waited = CHANGED.wait_timeout_while(gates, patience, |gates| {
        gates.get(instance).is_some_and(busy)
    });
    let (gates, waited) = waited.unwrap_or_else(PoisonError::into_inner);
    (gates, !waited.timed_out())
}

fn leave(instance: &str, change: fn(&mut Gate)) {
    let mut gates = GATES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(gate) = gates.get_mut(instance) {
        change(gate);
        let is_settled = gate.settled.is_none_or(|at| at <= Instant::now());
        if gate.exclusive == 0 && gate.frames == 0 && is_settled {
            gates.remove(instance);
        }
    }
    CHANGED.notify_all();
}

/// Dopóki istnieje, światła tego egzemplarza nie dostają klatek.
#[must_use]
#[derive(Debug)]
pub struct Exclusive(String, #[allow(dead_code)] Saving);

/// Trzymaj podczas zapisu ustawień albo pamięci urządzenia. Czeka na koniec
/// klatki, która właśnie idzie, więc nie wołaj z wątku okna. Dwa zapisy naraz
/// nie wykluczają się nawzajem, tym zajmują się integracje. Klatki wstrzymuje
/// tylko w jednym procesie: silniki same układają zapisy i klatki po kolei.
/// Nagrywanie czeka na koniec zapisu we wszystkich procesach, a gdy już się
/// zaczyna, dostajesz odmowę.
pub fn exclusive(instance: &str) -> Result<Exclusive, Error> {
    exclusive_for(instance, Duration::from_secs(2))
}

thread_local! {
    /// Urządzenie, któremu ten wątek wysyła właśnie klatkę zwykłym zapisem.
    static OWN_FRAME: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Klatka, która sama jest zapisem ustawień. Część integracji bierze przy nim
/// `exclusive`, a bez tego czekałaby na koniec klatki, którą właśnie wysyła.
pub(crate) fn within_frame<T>(instance: &str, run: impl FnOnce() -> T) -> T {
    struct Reset(Option<String>);
    impl Drop for Reset {
        fn drop(&mut self) {
            OWN_FRAME.set(self.0.take());
        }
    }
    let _reset = Reset(OWN_FRAME.replace(Some(instance.to_lowercase())));
    run()
}

fn exclusive_for(instance: &str, patience: Duration) -> Result<Exclusive, Error> {
    let saving = lent::saving(instance).map_err(|_| Error::Recorded)?;
    // Klucze świateł mają małe litery.
    let instance = instance.to_lowercase();
    let is_own = OWN_FRAME.with_borrow(|own| own.as_ref() == Some(&instance));
    let others: fn(&Gate) -> bool = match is_own {
        true => |gate| gate.frames > 1,
        false => |gate| gate.frames > 0,
    };
    {
        let mut gates = GATES.lock().unwrap_or_else(PoisonError::into_inner);
        gates.entry(instance.clone()).or_default().exclusive += 1;
    }
    // Strażnik zwolni też rezerwację i licznik przy przekroczeniu czasu.
    let turn = Exclusive(instance, saving);
    let deadline = Instant::now() + patience;
    let (gates, clear) = wait_while(&turn.0, patience, others);
    let settled = gates.get(&turn.0).and_then(|gate| gate.settled);
    drop(gates);
    if !clear || settled.is_some_and(|at| at > deadline) {
        return Err(Error::Unavailable);
    }
    if let Some(at) = settled {
        std::thread::sleep(at.saturating_duration_since(Instant::now()));
    }
    Ok(turn)
}

impl Drop for Exclusive {
    fn drop(&mut self) {
        leave(&self.0, |gate| gate.exclusive -= 1);
    }
}

/// Dopóki istnieje, zapis ustawień czeka na koniec klatki.
#[must_use]
pub struct FrameTurn(String);

/// Zgoda na jedną klatkę świateł. `None`, gdy przez cały czas `patience` trwa
/// zapis: klatkę trzeba wtedy pominąć i wysłać później najnowszą.
pub fn frame_turn(instance: &str, patience: Duration) -> Option<FrameTurn> {
    let instance = instance.to_lowercase();
    let (mut gates, is_free) = wait_while(&instance, patience, |gate| gate.exclusive > 0);
    is_free.then(|| {
        gates.entry(instance.clone()).or_default().frames += 1;
        FrameTurn(instance)
    })
}

impl FrameTurn {
    /// Koniec klatki, którą sprzęt odbiera jeszcze przez podany czas, bo wysłał
    /// ją za nas inny program.
    pub fn settle(self, time: Duration) {
        if !time.is_zero() {
            let mut gates = GATES.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(gate) = gates.get_mut(&self.0) {
                gate.settled = gate.settled.max(Some(Instant::now() + time));
            }
        }
    }
}

impl Drop for FrameTurn {
    fn drop(&mut self) {
        leave(&self.0, |gate| gate.frames -= 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    fn mouse() -> Settings {
        Settings::new(Storage::Device, Origin::Device)
            .with(Setting::Colour(1), Input::Colour(Rgb(1, 2, 3)))
            .with(
                Setting::DpiStage(1),
                Input::range(790, 200..=1200, 100, Unit::Dpi),
            )
            .with(
                Setting::PollingRate,
                Input::Choice {
                    selected: 1000,
                    options: [
                        Choice {
                            value: 500,
                            label: "500 Hz",
                        },
                        Choice {
                            value: 1000,
                            label: "1000 Hz",
                        },
                    ]
                    .into(),
                },
            )
    }

    #[test]
    fn a_stalled_frame_refuses_the_save_and_releases_the_reservation() {
        let key = "test-stalled-frame";
        let frame = frame_turn(key, Duration::ZERO).unwrap();
        assert_eq!(
            exclusive_for(key, Duration::from_millis(5)).unwrap_err(),
            Error::Unavailable
        );
        drop(frame);
        let turn = frame_turn(key, Duration::ZERO).unwrap();
        turn.settle(Duration::from_millis(100));
        assert_eq!(
            exclusive_for(key, Duration::ZERO).unwrap_err(),
            Error::Unavailable
        );
        drop(exclusive(key).unwrap());
        assert!(frame_turn(key, Duration::ZERO).is_some());
    }

    #[test]
    fn a_save_waits_until_the_hardware_got_the_last_frame() {
        let late = Duration::from_millis(80);
        let frame = frame_turn("gate/late", Duration::ZERO).unwrap();
        let start = Instant::now();
        frame.settle(late);
        // Światła na to nie czekają, a inne urządzenie nic o tym nie wie.
        assert!(frame_turn("gate/late", Duration::ZERO).is_some());
        drop(exclusive("gate/other").unwrap());
        assert!(start.elapsed() < late);
        drop(exclusive("gate/late").unwrap());
        assert!(start.elapsed() >= late);
        assert!(!GATES.lock().unwrap().contains_key("gate/late"));
    }

    #[test]
    fn frames_are_refused_while_settings_are_saved_and_only_for_that_device() {
        let now = Duration::ZERO;
        let first = exclusive("Gate/A").unwrap();
        let second = exclusive("gate/a").unwrap();
        assert!(frame_turn("gate/a", now).is_none());
        assert!(frame_turn("gate/b", now).is_some());
        drop(first);
        assert!(frame_turn("gate/a", now).is_none());
        drop(second);
        // Mysz i klawiatura za jednym odbiornikiem świecą niezależnie.
        let mouse = frame_turn("gate/a", now);
        assert!(mouse.is_some() && frame_turn("gate/a", now).is_some());
        drop(mouse);
        assert!(!GATES.lock().unwrap().contains_key("gate/a"));
    }

    #[test]
    fn saving_waits_for_the_frame_on_its_way_and_holds_back_the_next_one() {
        let frame = frame_turn("gate/wait", Duration::ZERO).unwrap();
        let saving = thread::spawn(|| {
            let start = Instant::now();
            (exclusive("gate/wait").unwrap(), start.elapsed())
        });
        // Od tej chwili zapis czeka, a następna klatka już nie wejdzie.
        while GATES.lock().unwrap()["gate/wait"].exclusive == 0 {
            thread::yield_now();
        }
        assert!(frame_turn("gate/wait", Duration::ZERO).is_none());
        assert!(!saving.is_finished());
        drop(frame);
        let (guard, waited) = saving.join().unwrap();
        assert!(waited < Duration::from_secs(2));
        let light = thread::spawn(|| frame_turn("gate/wait", Duration::from_secs(20)).is_some());
        drop(guard);
        assert!(light.join().unwrap());
    }

    #[test]
    fn filtering_the_visible_controls_respects_linked_mouse_axes() {
        let vertical = Setting::DpiStageVertical(1);
        let mut settings = mouse().with(vertical, Input::range(790, 200..=1200, 100, Unit::Dpi));
        settings.linked_axes.push(1);
        let visible = |settings: &Settings| settings.visible_controls().any(|(s, _)| s == vertical);
        assert!(!visible(&settings));
        assert!(settings.set(vertical, Value::Number(1200)));
        assert!(visible(&settings));
        assert!(settings.topics()[0].1.iter().any(|(s, _)| *s == vertical));
    }

    #[test]
    fn cards_have_the_same_order_no_matter_how_the_brand_lists_controls() {
        let order: Vec<_> = mouse().topics().iter().map(|(topic, _)| *topic).collect();
        assert_eq!(
            order,
            [Topic::Sensitivity, Topic::Response, Topic::Lighting]
        );
    }

    #[test]
    fn only_supported_values_reach_the_draft() {
        let before = mouse();
        let mut draft = before.clone();
        for dpi in [100, 850, 1300] {
            assert!(!draft.set(Setting::DpiStage(1), Value::Number(dpi)));
        }
        assert!(!draft.set(Setting::PollingRate, Value::Number(8000)));
        assert!(!draft.set(Setting::PollingRate, Value::Toggle(true)));
        assert!(!draft.set(Setting::SleepTime, Value::Number(5)));
        assert_eq!(draft, before);
        assert!(draft.set(Setting::DpiStage(1), Value::Number(1200)));
        assert_eq!(draft.number(Setting::DpiStage(1)), Some(1200));
        assert_eq!(draft.changed_from(&before), [Setting::DpiStage(1)]);
    }

    #[test]
    #[should_panic(expected = "opisano dwa razy")]
    fn describing_a_setting_twice_is_a_programming_error() {
        let _ = mouse().with(Setting::PollingRate, Input::Toggle(true));
    }
}
