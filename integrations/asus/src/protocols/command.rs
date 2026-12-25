//! Pełna lista poleceń, które integracja potrafi wysłać. Urządzenia ASUS znają
//! też kasowanie profili, kalibrację, parowanie i restart. Celowo ich tu nie ma,
//! a surowych bajtów nie da się wysłać z żadnego innego miejsca.
//!
//! Znaczenie bajtów i źródła są w docs/review-asus.md.

/// Bajty polecenia bez numeru raportu. Tworzy je tylko ten moduł.
pub type Bytes = Vec<u8>;

/// Pytanie. Nie zmienia stanu urządzenia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    /// Urządzenia sparowane z odbiornikiem.
    PairedDevices,
    Identity,

    MousePerformance,
    MouseSplitDpi,
    MouseStageColours,
    MouseLiftOff,
    MouseButtons(ButtonGroup),
    MouseLight {
        zone: u8,
    },
    MousePower,

    KeyboardPower,
    KeyboardLayout,
    KeyboardPolling,
    KeyboardEffect {
        effect: u8,
        part: u8,
    },
    KeyBinding {
        key: u16,
    },
    KeyboardScreenBrightness,
    RapidTrigger,
    ActuationPoint,
    DeadZones,

    Headset(HeadsetQuestion),
    NewerHeadset(NewerHeadsetQuestion),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonGroup {
    Main = 0,
    Side = 1,
}

/// Słuchawki pierwszej generacji.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadsetQuestion {
    IsConnected,
    Power,
    LightSwitch,
    Light,
    Equaliser,
    SidetoneSwitch,
    SidetoneLevel,
    NoiseReduction,
    VoicePrompts,
}

/// Słuchawki drugiej generacji. Te same bajty znaczą w nich co innego.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewerHeadsetQuestion {
    IsConnected,
    Power,
    Battery,
    VoicePrompts,
    NoiseReduction,
    SidetoneSwitch,
    SidetoneLevel,
    LightSwitch,
    Light { effect: u8 },
    GameChatBalance,
}

impl Question {
    pub fn bytes(self) -> Bytes {
        match self {
            Self::PairedDevices => vec![0xa0, 0x00],
            Self::Identity => vec![0x12, 0x00],
            Self::MousePerformance => vec![0x12, 0x04],
            Self::MouseSplitDpi => vec![0x12, 0x04, 0x02],
            Self::MouseStageColours => vec![0x12, 0x04, 0x03],
            Self::MouseLiftOff => vec![0x12, 0x06],
            Self::MouseButtons(group) => vec![0x12, 0x05, group as u8],
            Self::MouseLight { zone } => vec![0x12, 0x03, zone],
            Self::MousePower => vec![0x12, 0x07],
            Self::KeyboardPower => vec![0x12, 0x01],
            Self::KeyboardLayout => vec![0x12, 0x12],
            Self::KeyboardPolling => vec![0x12, 0x15],
            Self::KeyboardEffect { effect, part } => vec![0x25, 0x0e, effect, part],
            Self::KeyBinding { key } => {
                let [low, high] = key.to_le_bytes();
                vec![0x25, 0x0d, 0, 0, low, high]
            }
            Self::KeyboardScreenBrightness => vec![0x23, 0x03],
            Self::RapidTrigger => vec![0x25, 0x00],
            Self::ActuationPoint => vec![0x25, 0x05],
            Self::DeadZones => vec![0x25, 0x0a],
            Self::Headset(question) => question.bytes(),
            Self::NewerHeadset(question) => question.bytes(),
        }
    }

    /// Tyle początkowych bajtów odpowiedź powtarza po pytaniu. Lista
    /// sparowanych urządzeń wpisuje na trzecie miejsce ich liczbę.
    pub fn echoed(self) -> usize {
        match self {
            Self::PairedDevices => 2,
            _ => 4,
        }
    }
}

impl HeadsetQuestion {
    fn bytes(self) -> Bytes {
        match self {
            Self::IsConnected => vec![0x12, 0x00, 0x00, 0x01],
            Self::Power => vec![0x12, 0x07],
            Self::LightSwitch => vec![0x12, 0x13],
            Self::Light => vec![0x12, 0x03],
            Self::Equaliser => vec![0x12, 0x21],
            Self::SidetoneSwitch => vec![0x12, 0x24],
            Self::SidetoneLevel => vec![0x12, 0x19],
            Self::NoiseReduction => vec![0x41, 0x20],
            Self::VoicePrompts => vec![0x12, 0x28],
        }
    }
}

impl NewerHeadsetQuestion {
    fn bytes(self) -> Bytes {
        match self {
            Self::IsConnected => vec![0x12, 0x01],
            Self::Power => vec![0x12, 0x10],
            Self::Battery => vec![0x12, 0x12],
            Self::VoicePrompts => vec![0x12, 0x20],
            Self::NoiseReduction => vec![0x12, 0x21],
            Self::SidetoneSwitch => vec![0x12, 0x22],
            Self::SidetoneLevel => vec![0x12, 0x23],
            Self::LightSwitch => vec![0x12, 0x30],
            Self::Light { effect } => vec![0x12, 0x31, 0, 0, effect],
            Self::GameChatBalance => vec![0x12, 0x80],
        }
    }
}

/// Zmiana ustawienia. Poza zapisem profilu działa tylko do odłączenia zasilania.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    SelectMouseProfile(u8),
    /// Zapis aktywnego profilu myszy w jej pamięci.
    SaveMouse,
    DpiStage {
        stage: u8,
        value: u16,
        colour: [u8; 3],
    },
    SplitDpiStage {
        stage: u8,
        horizontal: u16,
        vertical: u16,
        colour: [u8; 3],
    },
    ActiveDpiStage(u8),
    DpiStageCount(u8),
    /// Pole za poziomami DPI. Mysz z dwoma poziomami ma je o dwa miejsca bliżej.
    MouseField {
        stages: StageLayout,
        field: MouseField,
        value: u8,
    },
    MouseLight {
        zone: u8,
        light: MouseLight,
    },
    /// Wysokość podniesienia w myszach bez wyboru podkładki.
    SimpleLiftOff(bool),
    /// Wysokość podniesienia, gdy w myszy nie wybrano podkładki.
    LiftOffWithoutSurface(bool),
    MousePower(MousePower),
    MouseButton {
        button: u16,
        action: u16,
    },

    /// Zapis aktywnego profilu klawiatury w jej pamięci.
    SaveKeyboard,
    SelectKeyboardProfile(u8),
    KeyboardSleep(u8),
    KeyboardBatteryWarning(u8),
    KeyboardPolling(u8),
    KeyboardEffect {
        effect: u8,
        part: u8,
        data: [u8; EFFECT_PART],
    },
    KeyBinding {
        key: u16,
        action: u16,
    },
    KeyboardScreenBrightness(u8),
    RapidTrigger(bool),
    ActuationPoint(u16),
    DeadZones {
        bottom: u8,
        top: u8,
    },

    Headset(HeadsetChange),
    NewerHeadset(NewerHeadsetChange),
}

/// Tyle bajtów opisu mieści jedna część efektu klawiatury.
pub const EFFECT_PART: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageLayout {
    Two,
    Four,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseField {
    PollingRate,
    Debounce,
    AngleSnapping,
}

impl StageLayout {
    fn number(self, field: MouseField) -> u8 {
        let first = match self {
            Self::Two => 2,
            Self::Four => 4,
        };
        first
            + match field {
                MouseField::PollingRate => 0,
                MouseField::Debounce => 1,
                MouseField::AngleSnapping => 2,
            }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseLight {
    pub effect: u8,
    pub brightness: u8,
    pub colour: [u8; 3],
    pub direction: u8,
    pub random: u8,
    pub speed: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MousePower {
    pub sleep: u8,
    pub warning: u8,
    /// Rodzaj baterii i światła ładowania. Wracają do myszy bez zmian.
    pub untouched: [u8; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadsetChange {
    Power([u8; 3]),
    LightSwitch(bool),
    Light(HeadsetLight),
    EqualiserSwitch(bool),
    Equaliser([u8; 10]),
    SidetoneSwitch(bool),
    SidetoneLevel(u8),
    NoiseReduction(bool),
    VoicePrompts(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewerHeadsetChange {
    Power([u8; 3]),
    /// Soundbar zna sam czas uśpienia.
    Sleep(u8),
    VoicePrompts(u8),
    NoiseReduction(bool),
    SidetoneSwitch(bool),
    SidetoneLevel(u8),
    LightSwitch(bool),
    Light(HeadsetLight),
    GameChatBalance(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeadsetLight {
    pub effect: u8,
    pub brightness: u8,
    pub colour: [u8; 3],
}

impl HeadsetLight {
    fn bytes(self) -> [u8; 5] {
        let [red, green, blue] = self.colour;
        [self.effect, self.brightness, red, green, blue]
    }
}

/// Polecenie, dwa bajty indeksu i dane.
fn indexed(command: [u8; 2], index: u16, data: &[u8]) -> Bytes {
    let index = index.to_le_bytes();
    [&command[..], &index, data].concat()
}

fn plain(command: [u8; 2], data: &[u8]) -> Bytes {
    indexed(command, 0, data)
}

/// Pole z grupy DPI, odpytywania i pracy przycisków.
fn performance(field: u8, data: &[u8]) -> Bytes {
    indexed([0x51, 0x31], field.into(), data)
}

impl Change {
    pub fn bytes(self) -> Bytes {
        match self {
            Self::SelectMouseProfile(profile) => indexed([0x50, 0x02], profile.into(), &[]),
            Self::SaveMouse => plain([0x50, 0x03], &[]),
            Self::DpiStage {
                stage,
                value,
                colour,
            } => performance(stage & 3, &[&value.to_le_bytes()[..], &colour].concat()),
            Self::SplitDpiStage {
                stage,
                horizontal,
                vertical,
                colour,
            } => {
                let (x, y) = (horizontal.to_le_bytes(), vertical.to_le_bytes());
                performance(0x0c + (stage & 3), &[&x[..], &y, &colour].concat())
            }
            Self::ActiveDpiStage(stage) => performance(0x09, &[stage, 0]),
            Self::DpiStageCount(count) => performance(0x0a, &[count]),
            Self::MouseField {
                stages,
                field,
                value,
            } => performance(stages.number(field), &[value, 0]),
            Self::MouseLight { zone, light } => {
                let [red, green, blue] = light.colour;
                let data = [
                    light.effect,
                    light.brightness,
                    red,
                    green,
                    blue,
                    light.direction,
                    light.random,
                    light.speed,
                ];
                indexed([0x51, 0x28], zone.into(), &data)
            }
            Self::SimpleLiftOff(high) => plain([0x51, 0x35], &[high.into()]),
            Self::LiftOffWithoutSurface(high) => {
                indexed([0x51, 0x35], 0xff, &[0xff, high.into(), 0, 0, 0, 0])
            }
            Self::MousePower(power) => {
                let head = [power.sleep, 0, power.warning];
                plain([0x51, 0x37], &[&head[..], &power.untouched].concat())
            }
            Self::MouseButton { button, action } => {
                let data = [button.to_le_bytes(), action.to_le_bytes()].concat();
                plain([0x51, 0x21], &data)
            }

            Self::SaveKeyboard => plain([0x50, 0x55], &[]),
            Self::SelectKeyboardProfile(profile) => plain([0x51, 0x00], &[profile]),
            Self::KeyboardSleep(code) => plain([0x51, 0x38], &[code]),
            Self::KeyboardBatteryWarning(percent) => plain([0x51, 0x3a], &[percent]),
            Self::KeyboardPolling(code) => plain([0x51, 0x31], &[code]),
            Self::KeyboardEffect { effect, part, data } => {
                indexed([0x51, 0x2c], u16::from_le_bytes([effect, part]), &data)
            }
            Self::KeyBinding { key, action } => indexed([0x51, 0x20], key, &action.to_le_bytes()),
            Self::KeyboardScreenBrightness(percent) => plain([0x68, 0x00], &[percent]),
            Self::RapidTrigger(on) => plain([0x51, 0x5c], &[on.into()]),
            Self::ActuationPoint(travel) => plain([0x51, 0x50], &travel.to_le_bytes()),
            Self::DeadZones { bottom, top } => plain([0x51, 0x58], &[bottom, top]),

            Self::Headset(change) => change.bytes(),
            Self::NewerHeadset(change) => change.bytes(),
        }
    }
}

impl HeadsetChange {
    fn bytes(self) -> Bytes {
        match self {
            Self::Power(data) => plain([0x51, 0x37], &data),
            Self::LightSwitch(on) => plain([0x51, 0x10], &[on.into()]),
            Self::Light(light) => plain([0x51, 0x28], &light.bytes()),
            Self::EqualiserSwitch(on) => plain([0x41, 0x03], &[on.into()]),
            Self::Equaliser(gains) => plain([0x41, 0x04], &gains),
            Self::SidetoneSwitch(on) => plain([0x41, 0x11], &[on.into()]),
            Self::SidetoneLevel(level) => plain([0x61, 0x11], &[level]),
            Self::NoiseReduction(on) => plain([0x41, 0x02], &[on.into()]),
            Self::VoicePrompts(code) => plain([0x41, 0x0a], &[code]),
        }
    }
}

impl NewerHeadsetChange {
    fn bytes(self) -> Bytes {
        match self {
            Self::Power(data) => plain([0x51, 0x10], &data),
            Self::Sleep(minutes) => plain([0x51, 0x10], &[minutes]),
            Self::VoicePrompts(code) => plain([0x51, 0x20], &[code]),
            Self::NoiseReduction(on) => plain([0x51, 0x21], &[on.into()]),
            Self::SidetoneSwitch(on) => plain([0x51, 0x22], &[on.into()]),
            Self::SidetoneLevel(level) => plain([0x51, 0x23], &[level]),
            Self::LightSwitch(on) => plain([0x51, 0x30], &[on.into()]),
            Self::Light(light) => plain([0x51, 0x31], &light.bytes()),
            Self::GameChatBalance(balance) => plain([0x51, 0x80], &[balance]),
        }
    }
}

/// Polecenia, które kasują ustawienia, kalibrują, parują albo restartują.
#[cfg(test)]
pub fn is_forbidden(bytes: &[u8]) -> bool {
    let at = |index: usize| bytes.get(index).copied().unwrap_or(0);
    match (at(0), at(1)) {
        (0x50, key) => !matches!(key, 0x02 | 0x03 | 0x55),
        (0x51, 0x35) => !matches!(at(2), 0x00 | 0xff),
        (0x51, 0x41 | 0x42 | 0x51..=0x53 | 0x56 | 0x72..=0x76) => true,
        // Poziom odsłuchu własnego głosu dzieli pierwszy bajt z obrazami OLED.
        (0x61, 0x11) => false,
        (0x52 | 0x60..=0x63 | 0x73 | 0x74 | 0x80 | 0xa2 | 0xb0 | 0xe0, _) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Każda zmiana z podanym bajtem we wszystkich polach.
    fn changes(byte: u8) -> Vec<Change> {
        let wide = u16::from_le_bytes([byte, byte]);
        let colour = [byte; 3];
        let light = HeadsetLight {
            effect: byte,
            brightness: byte,
            colour,
        };
        let on = byte % 2 == 1;
        let mut changes = vec![
            Change::SelectMouseProfile(byte),
            Change::SaveMouse,
            Change::DpiStage {
                stage: byte,
                value: wide,
                colour,
            },
            Change::SplitDpiStage {
                stage: byte,
                horizontal: wide,
                vertical: wide,
                colour,
            },
            Change::ActiveDpiStage(byte),
            Change::DpiStageCount(byte),
            Change::MouseLight {
                zone: byte,
                light: MouseLight {
                    effect: byte,
                    brightness: byte,
                    colour,
                    direction: byte,
                    random: byte,
                    speed: byte,
                },
            },
            Change::SimpleLiftOff(on),
            Change::LiftOffWithoutSurface(on),
            Change::MousePower(MousePower {
                sleep: byte,
                warning: byte,
                untouched: [byte; 4],
            }),
            Change::MouseButton {
                button: wide,
                action: wide,
            },
            Change::SaveKeyboard,
            Change::SelectKeyboardProfile(byte),
            Change::KeyboardSleep(byte),
            Change::KeyboardBatteryWarning(byte),
            Change::KeyboardPolling(byte),
            Change::KeyboardEffect {
                effect: byte,
                part: byte,
                data: [byte; EFFECT_PART],
            },
            Change::KeyBinding {
                key: wide,
                action: wide,
            },
            Change::KeyboardScreenBrightness(byte),
            Change::RapidTrigger(on),
            Change::ActuationPoint(wide),
            Change::DeadZones {
                bottom: byte,
                top: byte,
            },
        ];
        for stages in [StageLayout::Two, StageLayout::Four] {
            for field in [
                MouseField::PollingRate,
                MouseField::Debounce,
                MouseField::AngleSnapping,
            ] {
                changes.push(Change::MouseField {
                    stages,
                    field,
                    value: byte,
                });
            }
        }
        changes.extend(
            [
                HeadsetChange::Power(colour),
                HeadsetChange::LightSwitch(on),
                HeadsetChange::Light(light),
                HeadsetChange::EqualiserSwitch(on),
                HeadsetChange::Equaliser([byte; 10]),
                HeadsetChange::SidetoneSwitch(on),
                HeadsetChange::SidetoneLevel(byte),
                HeadsetChange::NoiseReduction(on),
                HeadsetChange::VoicePrompts(byte),
            ]
            .map(Change::Headset),
        );
        changes.extend(
            [
                NewerHeadsetChange::Power(colour),
                NewerHeadsetChange::Sleep(byte),
                NewerHeadsetChange::VoicePrompts(byte),
                NewerHeadsetChange::NoiseReduction(on),
                NewerHeadsetChange::SidetoneSwitch(on),
                NewerHeadsetChange::SidetoneLevel(byte),
                NewerHeadsetChange::LightSwitch(on),
                NewerHeadsetChange::Light(light),
                NewerHeadsetChange::GameChatBalance(byte),
            ]
            .map(Change::NewerHeadset),
        );
        changes
    }

    #[test]
    fn dangerous_commands_are_recognised_by_the_check_itself() {
        let dangerous: [&[u8]; 14] = [
            &[0x50, 0x40],
            &[0x50, 0x60],
            &[0x50, 0x61],
            &[0x50, 0x62],
            &[0x52, 0x02],
            &[0x52, 0x03],
            &[0xb0, 0x00, 0, 0, b'r', b'e', b's', b'e', b't'],
            &[0xa2, 0x00],
            &[0xa2, 0x01],
            &[0x80, 0x26],
            &[0x51, 0x35, 0x01],
            &[0x51, 0x51],
            &[0x51, 0x52],
            &[0x51, 0x41, 0, 0, 1],
        ];
        for bytes in dangerous {
            assert!(is_forbidden(bytes), "{bytes:02x?}");
        }
    }

    #[test]
    fn no_change_can_reset_calibrate_or_pair_whatever_its_values() {
        for byte in 0..=u8::MAX {
            for change in changes(byte) {
                let bytes = change.bytes();
                assert!(!is_forbidden(&bytes), "{change:?} {bytes:02x?}");
                assert!(bytes.len() >= 4 && bytes.len() < 64);
            }
        }
    }

    #[test]
    fn questions_only_use_reading_commands() {
        for byte in 0..=u8::MAX {
            let questions = [
                Question::MouseLight { zone: byte },
                Question::KeyboardEffect {
                    effect: byte,
                    part: byte,
                },
                Question::KeyBinding {
                    key: u16::from_le_bytes([byte, byte]),
                },
                Question::NewerHeadset(NewerHeadsetQuestion::Light { effect: byte }),
            ];
            for question in questions {
                assert!(matches!(question.bytes()[0], 0x12 | 0x25));
            }
        }
        assert_eq!(Question::PairedDevices.bytes(), [0xa0, 0x00]);
        let noise = Question::Headset(HeadsetQuestion::NoiseReduction);
        assert_eq!(noise.bytes(), [0x41, 0x20]);
    }

    #[test]
    fn two_stage_mice_have_their_fields_two_places_earlier() {
        let bytes = |stages, field| {
            Change::MouseField {
                stages,
                field,
                value: 3,
            }
            .bytes()
        };
        let four = bytes(StageLayout::Four, MouseField::PollingRate);
        assert_eq!(four, [0x51, 0x31, 4, 0, 3, 0]);
        let two = bytes(StageLayout::Two, MouseField::AngleSnapping);
        assert_eq!(two, [0x51, 0x31, 4, 0, 3, 0]);
    }
}
