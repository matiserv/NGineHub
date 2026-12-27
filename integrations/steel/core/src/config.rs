//! Ustawienia programu: to, czego chce użytkownik. Panel edytuje całość
//! i odsyła silnikowi, a silnik sam ustala, co się zmieniło.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::keyboards::{self, APEX_7_TKL};
use crate::mice::{self, RIVAL_5};
use crate::oled::Screens;
use crate::settings::{self, Values};
use crate::{ConnectedMouse, headsets};
use ngine_core::config::Tint;
use ngine_core::device::Setting;
use ngine_core::layout::Element;
use ngine_core::lights::Look;

pub const BANDS: usize = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Niezależne od analizy widma na potrzeby podświetlenia i ekranów.
    pub audio_enabled: bool,
    /// Set only on fresh hardware-only installations. Their placeholder audio
    /// defaults must not suppress endpoint selection on first AudioNGine use.
    pub hardware_only: bool,
    pub channels: Channels,
    pub mic: Mic,
    pub mouse: Mouse,
    /// Egzemplarz aktualnie edytowany w panelu. Brak w starszych plikach.
    pub mouse_instance: Option<String>,
    /// Światła klawiatury, podkładki i słuchawek ze starszych plików. Znikają stąd, gdy
    /// `hand_over_lights` przeniesie je do wspólnego zapisu.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<Keyboard>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lamp: Option<Lamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headset_lamp: Option<Lamp>,
    /// Tylko do odczytu starszych plików. Nowe zapisy trafiają do `saved`.
    pub headset: Headset,
    pub others: Others,
    /// Co zapisaliśmy w urządzeniach, które nie podają swoich ustawień.
    /// Kluczem jest identyfikator USB egzemplarza.
    pub saved: BTreeMap<String, Values>,
    /// To samo dla klawiatur, które mają w pamięci kilka profili. Każdy numer
    /// profilu ma swoje wartości, bo profil można zmienić na samej klawiaturze.
    pub saved_profiles: BTreeMap<String, BTreeMap<u8, Values>>,
    /// Po ilu minutach bez ruchu gasną światła. 0: nigdy.
    pub lights_sleep: u16,
    pub screens: Screens,
    pub macros: Vec<Macro>,
    pub shortcuts: Vec<Shortcut>,
    /// Korektory zapisane przez użytkownika.
    pub presets: Vec<Equalizer>,
    pub profiles: Vec<GameProfile>,
    pub gamesense: bool,
    /// Zgoda na sterowanie każdym modelem od razu po podłączeniu.
    pub trust_models: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            // Starsze pliki nie zawierają przełącznika. Nowa instalacja
            // rozpoczyna z wyłączonymi efektami w first_config().
            audio_enabled: true,
            hardware_only: false,
            channels: Channels::default(),
            mic: Mic::default(),
            mouse: Mouse::default(),
            mouse_instance: None,
            keyboard: None,
            lamp: None,
            headset_lamp: None,
            headset: Headset::default(),
            others: Others::default(),
            saved: BTreeMap::new(),
            saved_profiles: BTreeMap::new(),
            lights_sleep: 0,
            screens: Screens::default(),
            macros: Vec::new(),
            shortcuts: Vec::new(),
            presets: Vec::new(),
            profiles: Vec::new(),
            gamesense: false,
            trust_models: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatMixSource {
    #[default]
    Dial,
    Slider,
}

/// Dźwięk, który trafia na wybrane wyjście Windows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channels {
    /// Identyfikator wyjścia, na którym słuchasz.
    pub output: Option<String>,
    pub follow_default: bool,
    pub mix_source: ChatMixSource,
    /// Od -100 (tylko Gra) do 100 (tylko Czat), przed zastosowaniem dial_floor.
    pub balance: i16,
    pub game: Channel,
    pub chat: Channel,
    /// Only explicitly assigned applications participate in direct mixing.
    pub game_apps: Vec<String>,
    /// Programy do rozmów, bez rozszerzenia.
    pub chat_apps: Vec<String>,
    /// Głośność poszczególnych programów, gdy grają prosto w słuchawki.
    pub volumes: BTreeMap<String, f32>,
    /// Poniżej tej części pokrętło nie ścisza kanału. 0.0: aż do ciszy.
    pub dial_floor: f32,
    /// Ściszaj Grę, gdy ktoś mówi na Czacie.
    pub duck: bool,
    /// Położenie głośności Gry na czas rozmowy, 0.0–1.0.
    pub duck_level: f32,
    /// Czy Gra i Czat mają być domyślnymi urządzeniami Windows.
    pub take_defaults: bool,
}

impl Default for Channels {
    fn default() -> Self {
        Self {
            output: None,
            follow_default: false,
            mix_source: ChatMixSource::default(),
            balance: 0,
            game: Channel::default(),
            chat: Channel::default(),
            game_apps: Vec::new(),
            chat_apps: [
                "discord",
                "discordptb",
                "discordcanary",
                "vesktop",
                "teamspeak",
                "ts3client_win64",
                "mumble",
                "ms-teams",
                "zoom",
                "skype",
                "slack",
                "signal",
            ]
            .map(String::from)
            .to_vec(),
            volumes: BTreeMap::new(),
            dial_floor: 0.0,
            duck: false,
            duck_level: 0.5,
            take_defaults: false,
        }
    }
}

/// Nazwa programu bez rozszerzenia, małymi literami.
pub fn program_key(exe: &str) -> String {
    let exe = exe.to_lowercase();
    exe.strip_suffix(".exe").unwrap_or(&exe).to_string()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channel {
    /// Wirtualne wyjście, z którego silnik zbiera dźwięk.
    pub device: Option<String>,
    /// Położenie suwaka 0.0–1.0.
    pub volume: f32,
    pub muted: bool,
    pub eq: Equalizer,
    /// Czyszczenie głosu rozmówców.
    pub clean: bool,
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            device: None,
            volume: 1.0,
            muted: false,
            eq: Equalizer::default(),
            clean: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BandKind {
    Peak,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    Notch,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Band {
    pub on: bool,
    pub kind: BandKind,
    pub freq: f32,
    pub gain: f32,
    pub q: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Equalizer {
    pub name: String,
    pub on: bool,
    /// Wzmocnienie całego kanału w dB.
    pub gain: f32,
    pub bands: [Band; BANDS],
}

impl Default for Equalizer {
    fn default() -> Self {
        const FREQS: [f32; BANDS] = [
            31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
        ];
        Self {
            name: ngine_core::t!("steel.eq.flat").into(),
            on: true,
            gain: 0.0,
            bands: FREQS.map(|freq| Band {
                on: true,
                kind: BandKind::Peak,
                freq,
                gain: 0.0,
                q: std::f32::consts::FRAC_1_SQRT_2,
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Denoiser {
    Off,
    DeepFilter,
    Nvidia,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mic {
    /// Prawdziwy mikrofon.
    pub input: Option<String>,
    /// Wirtualne wyjście, które Discord widzi jako mikrofon.
    pub output: Option<String>,
    /// Czy drugi koniec tego kabla ma być domyślnym mikrofonem Windows.
    pub take_default: bool,
    pub muted: bool,
    pub denoiser: Denoiser,
    /// 0.0–1.0: ile szumu wolno usunąć.
    pub strength: f32,
    pub high_pass: bool,
    pub gate: bool,
    pub gate_db: f32,
    pub stabilizer: bool,
    /// 0.0–1.0.
    pub stabilizer_amount: f32,
    pub eq: Equalizer,
    /// Odsłuch siebie w słuchawkach, 0.0 wyłącza.
    pub monitor: f32,
    /// Folder z NVIDIA Audio Effects SDK.
    pub nvidia_path: Option<String>,
}

impl Default for Mic {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
            take_default: false,
            muted: false,
            denoiser: Denoiser::DeepFilter,
            strength: 1.0,
            high_pass: true,
            gate: true,
            gate_db: -45.0,
            stabilizer: true,
            stabilizer_amount: 0.5,
            eq: Equalizer::default(),
            monitor: 0.0,
            nvidia_path: None,
        }
    }
}

pub use ngine_core::config::{Axis, Effect, Lighting, Palette, Rgb};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mouse {
    /// Numer USB modelu, którego dotyczą te ustawienia.
    pub model: u16,
    /// Pola ze starszych plików: mysz bez zapisu w pamięci dostawała ustawienia
    /// po każdym podłączeniu. Trwa to do pierwszego zapisu z panelu.
    pub managed: bool,
    pub untouched: bool,
    /// Czułość z tego pliku jest też w pamięci myszy, więc po grze wiemy,
    /// do czego wrócić.
    pub dpi_saved: bool,
    /// Ustawienia, które program sam zapisał w tej myszy.
    pub stored: BTreeSet<Setting>,
    pub dpi: Vec<u16>,
    pub hz: u16,
    pub buttons: Vec<MouseButton>,
    /// Po ilu minutach mysz bezprzewodowa zasypia. `None`: jak ustawiono w niej.
    pub sleep: Option<u16>,
    /// Po ilu sekundach przygasza światła.
    pub dim: Option<u16>,
    /// Światła ze starszego pliku, jak w `Config::keyboard`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lighting: Option<Lighting>,
}

impl Default for Mouse {
    fn default() -> Self {
        use MouseButton::*;
        Self {
            model: RIVAL_5,
            managed: false,
            untouched: false,
            dpi_saved: false,
            stored: BTreeSet::new(),
            dpi: vec![800, 1600],
            hz: 1000,
            sleep: None,
            dim: None,
            buttons: vec![
                Button(1),
                Button(2),
                Button(3),
                Button(4),
                Button(5),
                Disabled,
                Disabled,
                Disabled,
                Dpi,
            ],
            lighting: None,
        }
    }
}

impl Mouse {
    /// Czy mysz trzeba ustawiać od nowa po każdym podłączeniu.
    pub fn needs_reminding(&self) -> bool {
        self.managed && !self.untouched
    }

    /// Dopiero wtedy wiemy, do jakiej czułości wrócić po grze.
    pub fn has_known_dpi(&self) -> bool {
        self.dpi_saved || self.needs_reminding()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Disabled,
    Button(u8),
    Dpi,
    ScrollUp,
    ScrollDown,
    /// Kod HID klawisza.
    Key(u8),
    /// Kod HID klawisza multimedialnego.
    Media(u8),
}

/// Światła klawiatury z plików sprzed wspólnego zapisu.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keyboard {
    /// Numer USB modelu, którego dotyczą te ustawienia.
    pub model: u16,
    pub lighting: Lighting,
    /// Kolory pojedynczych klawiszy (kod HID → kolor), ponad efektem.
    pub keys: BTreeMap<u8, Rgb>,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            model: APEX_7_TKL,
            lighting: Lighting::default(),
            keys: BTreeMap::new(),
        }
    }
}

/// Światła podkładki albo słuchawek z plików sprzed wspólnego zapisu.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lamp {
    pub model: u16,
    pub lighting: Lighting,
}

/// Ustawienia słuchawek z czasów, gdy pamiętaliśmy je dla modelu, a nie
/// egzemplarza.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Headset {
    pub model: u16,
    /// Dawna nazwa ustawienia → wartość.
    pub values: BTreeMap<String, u8>,
}

/// Ustawienia modeli, które nie są teraz podłączone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Others {
    pub mice: BTreeMap<u16, Mouse>,
    pub mouse_instances: BTreeMap<String, Mouse>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub keyboards: BTreeMap<u16, Keyboard>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub lamps: BTreeMap<u16, Lamp>,
    pub headsets: BTreeMap<u16, Headset>,
}

/// Wartości, których urządzenie samo nie poda.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    pub values: Values,
    /// Te z nich, które program na pewno zapisał w urządzeniu.
    pub stored: Vec<Setting>,
}

/// Klawisz albo kombinacja, która działa w każdym programie.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub action: Action,
    /// Kod wirtualny Windows, 0: nie wybrano.
    pub key: u16,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    MuteMic,
    /// Mikrofon działa tylko, gdy klawisz jest wciśnięty.
    PushToTalk,
    MuteGame,
    MuteChat,
    ToggleCleaning,
    NextPage,
}

impl Action {
    pub const ALL: [(Action, &'static str); 6] = [
        (Action::MuteMic, "Wycisz mikrofon"),
        (Action::PushToTalk, "Mów, gdy trzymasz"),
        (Action::MuteGame, "Wycisz Grę"),
        (Action::MuteChat, "Wycisz Czat"),
        (Action::ToggleCleaning, "Włącz lub wyłącz oczyszczanie"),
        (Action::NextPage, "Następna strona na ekranach"),
    ];

    pub fn name(self) -> &'static str {
        let mut all = Self::ALL.iter();
        all.find(|(action, _)| *action == self).map_or("", |a| a.1)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Macro {
    #[serde(default)]
    pub id: u32,
    #[serde(default)]
    pub modifiers: [bool; 3],
    pub name: String,
    pub on: bool,
    /// Kod wirtualny Windows klawisza, który uruchamia makro.
    pub trigger: u16,
    pub steps: Vec<Step>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Down(u16),
    Up(u16),
    WaitMs(u32),
}

/// Zmiany, które obowiązują, gdy na wierzchu jest dana gra.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameProfile {
    /// Nazwa pliku, na przykład `cs2.exe`.
    pub exe: String,
    pub on: bool,
    pub game_eq: Option<Equalizer>,
    pub lighting: Option<Lighting>,
    pub dpi: Option<Vec<u16>>,
    pub other_dpi: BTreeMap<String, Vec<u16>>,
    pub macros_off: bool,
}

impl Config {
    /// Położenie ChatMix wspólne dla sesji Windows, kabli i ekranów.
    pub fn chatmix(&self, dial: (u8, u8)) -> (u8, u8) {
        if !self.audio_enabled {
            return (100, 100);
        }
        match self.channels.mix_source {
            ChatMixSource::Dial => (dial.0.min(100), dial.1.min(100)),
            ChatMixSource::Slider => {
                let position = self.channels.balance.clamp(-100, 100);
                ((100 - position.max(0)) as u8, (100 + position.min(0)) as u8)
            }
        }
    }

    pub fn mouse_for(&self, id: &str) -> Option<&Mouse> {
        if self.mouse_instance.as_deref() == Some(id) {
            Some(&self.mouse)
        } else {
            self.others.mouse_instances.get(id)
        }
    }

    /// Wiążemy dawny profil modelu z egzemplarzem tylko przy jednoznacznym
    /// dopasowaniu. Druga mysz z tym samym PID zaczyna bez zmian sprzętowych.
    pub fn attach_mice(&mut self, devices: &[ConnectedMouse]) -> bool {
        let mut changed = false;
        for device in devices {
            let id = &device.instance;
            if self.mouse_for(id).is_some() {
                continue;
            }
            let Some(profile) = mice::find(device.pid) else {
                continue;
            };
            let model = mice::family(device.pid);
            let unique = devices
                .iter()
                .filter(|d| mice::family(d.pid) == model)
                .count()
                == 1;
            if unique && self.mouse_instance.is_none() && self.mouse.model == model {
                self.mouse_instance = Some(id.clone());
            } else {
                let old = if unique {
                    self.others.mice.remove(&model)
                } else {
                    None
                };
                let mouse = old.unwrap_or_else(|| profile.defaults(model));
                self.others.mouse_instances.insert(id.clone(), mouse);
            }
            changed = true;
        }
        if self.mouse_instance.is_none()
            && let Some(first) = devices.first()
        {
            self.select_mouse(&first.instance);
        }
        changed
    }

    /// Panel pokazuje jeden profil, silnik nadal korzysta ze wszystkich.
    pub fn select_mouse(&mut self, id: &str) -> bool {
        let Some(next) = self.others.mouse_instances.remove(id) else {
            return false;
        };
        let previous = self.mouse_instance.replace(id.to_owned());
        let old = std::mem::replace(&mut self.mouse, next);
        if let Some(previous) = &previous {
            self.others.mouse_instances.insert(previous.clone(), old);
        } else {
            self.others.mice.insert(old.model, old);
        }
        for profile in &mut self.profiles {
            if let Some(previous) = &previous
                && let Some(dpi) = profile.dpi.take()
            {
                profile.other_dpi.insert(previous.clone(), dpi);
            }
            profile.dpi = profile.other_dpi.remove(id);
        }
        true
    }

    /// Ustawienia przysłane z okna. To, co jest w urządzeniach, zmienia tylko
    /// udany zapis, więc spóźniona wiadomość nie może tego cofnąć.
    pub fn replace(&mut self, new: Config) {
        let before = std::mem::replace(self, new);
        self.mouse = before.mouse;
        self.keyboard = before.keyboard;
        self.lamp = before.lamp;
        self.headset_lamp = before.headset_lamp;
        self.headset = before.headset;
        self.others = before.others;
        self.saved = before.saved;
        self.saved_profiles = before.saved_profiles;
    }

    fn mouse_for_mut(&mut self, id: &str) -> Option<&mut Mouse> {
        if self.mouse_instance.as_deref() == Some(id) {
            Some(&mut self.mouse)
        } else {
            self.others.mouse_instances.get_mut(id)
        }
    }

    /// Co wiemy o ustawieniach, których urządzenie samo nie poda. `profile` to
    /// numer profilu, który klawiatura ma teraz włączony.
    pub fn remembered(&self, instance: &str, pid: u16, profile: Option<u8>) -> Memory {
        if let (Some(model), Some(mouse)) = (mice::find(pid), self.mouse_for(instance)) {
            return Memory {
                values: model.values(mouse),
                stored: model.stored(mouse),
            };
        }
        let saved = if has_profiles(pid) {
            // Wartości bez numeru mogły należeć do innego profilu.
            let numbered = self.saved_profiles.get(instance);
            numbered.zip(profile).and_then(|(all, n)| all.get(&n))
        } else {
            self.saved.get(instance)
        };
        let other = self.others.headsets.get(&pid);
        let old = other.or(Some(&self.headset).filter(|headset| headset.model == pid));
        let mut values = old.map_or_else(Values::default, |old| {
            headsets::old_values(pid, &old.values)
        });
        let Some(saved) = saved else {
            return Memory {
                values,
                ..Default::default()
            };
        };
        values.merge(saved);
        Memory {
            values,
            stored: saved.iter().map(|(setting, _)| setting).collect(),
        }
    }

    /// Zapamiętuje to, co urządzenie właśnie przyjęło.
    pub fn remember(
        &mut self,
        instance: &str,
        pid: u16,
        profile: Option<u8>,
        wanted: &Values,
        changed: &[Setting],
    ) {
        let Some((_, model)) = settings::find(pid) else {
            return;
        };
        let accepted = wanted.only(&model.written(wanted, changed));
        if let (Some(model), Some(mouse)) = (mice::find(pid), self.mouse_for_mut(instance)) {
            model.store(&accepted, mouse);
            // Mysz przypominana po każdym podłączeniu dostała teraz komplet.
            mouse.managed = false;
            mouse.stored.extend(accepted.iter().map(|(own, _)| own));
            mouse.dpi_saved |= changed.iter().any(mice::is_dpi);
            return;
        }
        let saved = if model.has_profiles() {
            // Bez numeru nie wiadomo, który profil pokazać z tymi wartościami.
            let Some(number) = profile else { return };
            self.saved.remove(instance);
            let numbered = self.saved_profiles.entry(instance.to_owned());
            numbered.or_default().entry(number).or_default()
        } else {
            self.saved.entry(instance.to_owned()).or_default()
        };
        saved.merge(&accepted);
    }

    /// Przenosi światła podłączonego urządzenia ze starszego pliku. Gdy
    /// `save` się nie uda, zostają tu i czekają na następne podłączenie. Wynik mówi, czy ten plik się zmienił.
    pub fn hand_over_lights(
        &mut self,
        element: Element,
        pid: u16,
        instance: &str,
        save: impl FnOnce(&Look) -> io::Result<()>,
    ) -> bool {
        let family = keyboards::family(pid);
        let old = match element {
            Element::Keyboard => {
                let current = self.keyboard.as_ref().filter(|old| old.model == family);
                let old = current.or_else(|| self.others.keyboards.get(&family));
                old.map(|old| (old.lighting.clone(), old.keys.clone()))
            }
            Element::Mouse => {
                let mouse = self.mouse_for(instance);
                mouse.and_then(|mouse| Some((mouse.lighting.clone()?, BTreeMap::new())))
            }
            Element::Mousepad | Element::Headset => {
                // Najstarsze pliki miały jedno pole dla obu rodzajów.
                let mut current = self.headset_lamp.iter().chain(&self.lamp);
                let old = current.find(|old| old.model == pid);
                let old = old.or_else(|| self.others.lamps.get(&pid));
                old.map(|old| (old.lighting.clone(), BTreeMap::new()))
            }
            _ => None,
        };
        let Some((mut lighting, keys)) = old else {
            return false;
        };
        if element == Element::Headset {
            // Panel nieruchomych świateł nie ma tej opcji, więc nie dałoby
            // się jej już wyłączyć.
            lighting.tint = Tint::Original;
        }
        let look = Look {
            lighting,
            keys,
            ..Default::default()
        };
        if look != Look::default() && save(&look).is_err() {
            return false;
        }
        match element {
            Element::Keyboard => {
                self.keyboard.take_if(|old| old.model == family);
                self.others.keyboards.remove(&family);
            }
            Element::Mouse => {
                if let Some(mouse) = self.mouse_for_mut(instance) {
                    mouse.lighting = None;
                }
            }
            _ => {
                self.lamp.take_if(|old| old.model == pid);
                self.headset_lamp.take_if(|old| old.model == pid);
                self.others.lamps.remove(&pid);
            }
        }
        true
    }

    /// Ustawienia leżą obok programu.
    pub fn path() -> PathBuf {
        std::env::current_exe()
            .unwrap_or_default()
            .with_file_name("steelngine.json")
    }

    pub fn audio_path() -> PathBuf {
        Self::path().with_file_name("audiongine.json")
    }

    /// First audio launch imports these fields once. Keep hardware bindings,
    /// macros and per-device settings in the original file.
    pub fn audio_only(self) -> Self {
        let profiles = self
            .profiles
            .into_iter()
            .filter(|p| p.game_eq.is_some())
            .map(|p| GameProfile {
                exe: p.exe,
                on: p.on,
                game_eq: p.game_eq,
                ..Default::default()
            })
            .collect();
        Self {
            audio_enabled: self.audio_enabled,
            channels: self.channels,
            mic: self.mic,
            presets: self.presets,
            profiles,
            shortcuts: self
                .shortcuts
                .into_iter()
                .filter(|s| s.action != Action::NextPage)
                .collect(),
            ..Default::default()
        }
    }

    pub fn previous_audio() -> Option<Self> {
        let path = Self::path();
        Self::load(&path)
            .or_else(|| Self::legacy(&path))
            .filter(|c| !c.hardware_only)
            .map(Self::audio_only)
    }

    pub fn audio_requested() -> bool {
        let path = Self::audio_path();
        if path.exists() {
            return Self::load(&path).is_some_and(|c| c.audio_enabled);
        }
        Self::previous_audio().is_some_and(|c| c.audio_enabled)
    }

    pub fn load(path: &Path) -> Option<Self> {
        serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
    }

    /// Starsze wydania SteelNGine i LogiNGine używały tej samej nazwy.
    /// Serde uzupełnia brakujące pola, więc wymagamy rozpoznawalnej sekcji.
    pub fn legacy(path: &Path) -> Option<Self> {
        let bytes = fs::read(path.with_file_name("ustawienia.json")).ok()?;
        let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        if !json["channels"].is_object() || !json["mic"].is_object() {
            return None;
        }
        serde_json::from_value(json).ok()
    }

    /// Zapis przez plik tymczasowy, żeby przerwany nie zostawił połowy ustawień.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let temp = path.with_extension("json.tmp");
        fs::write(&temp, serde_json::to_string_pretty(self)?)?;
        fs::rename(&temp, path)?;
        Ok(())
    }

    pub fn has_push_to_talk(&self) -> bool {
        let mut shortcuts = self.shortcuts.iter();
        shortcuts.any(|s| s.action == Action::PushToTalk && s.key != 0)
    }

    fn profile_for(&self, exe: Option<&str>) -> Option<&GameProfile> {
        let exe = exe?;
        let mut profiles = self.profiles.iter();
        profiles.find(|p| p.on && p.exe.eq_ignore_ascii_case(exe))
    }

    /// Efekt klawiatury na czas gry, zamiast wybranego we wspólnym panelu.
    pub fn game_lighting(&self, exe: Option<&str>) -> Option<&Lighting> {
        self.profile_for(exe)?.lighting.as_ref()
    }

    /// Ustawienia po nałożeniu profilu gry.
    pub fn for_game(&self, exe: Option<&str>) -> Self {
        let mut config = self.clone();
        if let Some(profile) = self.profile_for(exe) {
            if let Some(eq) = &profile.game_eq {
                config.channels.game.eq = eq.clone();
            }
            if let Some(dpi) = &profile.dpi
                && config.mouse.has_known_dpi()
            {
                config.mouse.dpi.clone_from(dpi);
            }
            for (id, dpi) in &profile.other_dpi {
                let mouse = config.others.mouse_instances.get_mut(id);
                if let Some(mouse) = mouse.filter(|mouse| mouse.has_known_dpi()) {
                    mouse.dpi.clone_from(dpi);
                }
            }
            if profile.macros_off {
                config.macros.clear();
            }
        }
        config
    }
}

fn has_profiles(pid: u16) -> bool {
    settings::find(pid).is_some_and(|(_, model)| model.has_profiles())
}

/// Położenie suwaka na wzmocnienie. Krzywa zbliżona do suwaka Windows:
/// połowa to około -10 dB.
pub fn taper(volume: f32) -> f32 {
    volume.clamp(0.0, 1.0).powf(1.75)
}

pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub fn gain_to_db(gain: f32) -> f32 {
    20.0 * gain.max(1e-6).log10()
}

/// Położenie pokrętła na wzmocnienie, z dolną granicą.
pub fn dial_gain(dial: u8, floor: f32) -> f32 {
    // Fade the minimum itself toward the hard stop. Smoothstep has zero
    // slope at both joins. Larger minimums need more travel for the fade.
    let f = floor.clamp(0.0, 0.9);
    let x = dial.min(100) as f32 / 100.0;
    let t = (x / (0.12 + 0.32 * f)).min(1.0);
    taper(x + (1.0 - x) * f * t * t * (3.0 - 2.0 * t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;

    #[test]
    fn old_lamps_go_to_the_headset_or_pad_they_belonged_to() {
        let lamp = |model, red| {
            let mut lamp = Lamp {
                model,
                ..Default::default()
            };
            lamp.lighting.color = Rgb(red, 0, 0);
            lamp.lighting.tint = Tint::Gradient;
            lamp
        };
        // Pole `lamp` z najstarszych plików mogło należeć do słuchawek.
        let mut config = Config {
            lamp: Some(lamp(0x1250, 1)),
            headset_lamp: Some(lamp(0x12ec, 2)),
            ..Default::default()
        };
        config.others.lamps.insert(0x150a, lamp(0x150a, 3));
        let mut moved = Vec::new();
        for (element, pid) in [
            (Element::Headset, 0x1250),
            (Element::Headset, 0x12ec),
            (Element::Mousepad, 0x150a),
            (Element::Headset, 0x1250),
        ] {
            config.hand_over_lights(element, pid, "a", |look| {
                moved.push((look.lighting.color.0, look.lighting.tint));
                Ok(())
            });
        }
        let still = Tint::Original;
        assert_eq!(moved, [(1, still), (2, still), (3, Tint::Gradient)]);
        assert!(config.lamp.is_none() && config.headset_lamp.is_none());
        assert!(config.others.lamps.is_empty());
    }

    #[test]
    fn old_lights_are_handed_over_once_and_only_after_a_successful_save() {
        let old = r#"{"mouse":{"lighting":{"effect":"wave"}},"mouse_instance":"a",
            "keyboard":{"lighting":{"effect":"solid"},"keys":{"4":[1,2,3]}},
            "lamp":{"model":5386,"lighting":{"effect":"device"}},
            "others":{"keyboards":{"5658":{"model":5658,"lighting":{"effect":"fire"}}}}}"#;
        let mut config: Config = serde_json::from_str(old).unwrap();
        let mut hand_over = |element, pid, works| {
            let mut moved = None;
            let changed = config.hand_over_lights(element, pid, "a", |look| {
                moved = Some(look.clone());
                let busy = io::ErrorKind::PermissionDenied;
                if works { Ok(()) } else { Err(busy.into()) }
            });
            (changed, moved)
        };
        let (changed, look) = hand_over(Element::Keyboard, APEX_7_TKL, false);
        assert!(!changed, "nieudany zapis nie może zgubić świateł");
        let look = look.unwrap();
        assert_eq!(look.lighting.effect, Effect::Solid);
        assert_eq!(look.keys[&4], Rgb(1, 2, 3));
        let again = hand_over(Element::Keyboard, APEX_7_TKL, true);
        assert_eq!(again, (true, Some(look)));
        assert_eq!(
            hand_over(Element::Keyboard, APEX_7_TKL, true),
            (false, None)
        );
        let (_, other) = hand_over(Element::Keyboard, 0x161a, true);
        assert_eq!(other.unwrap().lighting.effect, Effect::Fire);
        let (_, mouse) = hand_over(Element::Mouse, RIVAL_5, true);
        assert_eq!(mouse.unwrap().lighting.effect, Effect::Wave);
        // Nietkniętych świateł nie ma po co zapisywać.
        assert_eq!(hand_over(Element::Mousepad, 0x150a, true), (true, None));
        let saved = serde_json::to_value(&config).unwrap();
        let others = &saved["others"];
        assert!(saved.get("keyboard").is_none() && saved.get("lamp").is_none());
        assert!(others.get("keyboards").is_none());
        assert!(config.mouse.lighting.is_none());
    }

    #[test]
    fn existing_settings_keep_the_dial_and_slider_ignores_hardware() {
        let mut config: Config = serde_json::from_str(r#"{"channels":{}}"#).unwrap();
        assert_eq!(config.chatmix((76, 100)), (76, 100));
        config.channels.mix_source = ChatMixSource::Slider;
        for (balance, mix) in [
            (i16::MIN, (100, 0)),
            (-35, (100, 65)),
            (0, (100, 100)),
            (85, (15, 100)),
            (i16::MAX, (0, 100)),
        ] {
            config.channels.balance = balance;
            assert_eq!(config.chatmix((76, 100)), mix);
            assert_eq!(config.chatmix((100, 0)), mix);
        }
    }

    #[test]
    fn audio_migration_keeps_only_mixer_controls_and_audio_profiles() {
        let mut old = Config::default();
        old.audio_enabled = false;
        old.channels.output = Some("Headphones".into());
        old.mic.input = Some("Mic".into());
        old.mic.muted = true;
        old.mouse_instance = Some("hardware".into());
        old.profiles = vec![
            GameProfile {
                exe: "game.exe".into(),
                on: true,
                game_eq: Some(Equalizer::default()),
                dpi: Some(vec![800]),
                macros_off: true,
                ..Default::default()
            },
            GameProfile {
                exe: "keys.exe".into(),
                on: true,
                ..Default::default()
            },
        ];
        old.shortcuts = [Action::MuteMic, Action::NextPage]
            .into_iter()
            .map(|action| Shortcut {
                action,
                key: 42,
                ctrl: true,
                shift: false,
                alt: false,
            })
            .collect();
        let data = serde_json::to_string(&old).unwrap();
        let restored: Config = serde_json::from_str(&data).unwrap();
        let audio = restored.audio_only();
        assert_eq!(audio.channels, old.channels);
        assert_eq!(audio.mic, old.mic);
        assert_eq!(audio.shortcuts, &old.shortcuts[..1]);
        assert!(!audio.audio_enabled && audio.mouse_instance.is_none());
        assert_eq!(audio.profiles.len(), 1);
        assert_eq!(audio.profiles[0].game_eq, old.profiles[0].game_eq);
        assert!(audio.profiles[0].dpi.is_none() && !audio.profiles[0].macros_off);
        assert_eq!(Config::audio_path().file_name().unwrap(), "audiongine.json");
        assert_ne!(Config::audio_path(), Config::path());
    }

    #[test]
    fn disabling_audio_preserves_the_mix_across_restarts() {
        let mut config = Config::default();
        config.channels.mix_source = ChatMixSource::Slider;
        config.channels.balance = 45;
        config.channels.output = Some("USB".into());
        config.audio_enabled = false;
        let data = serde_json::to_string(&config).unwrap();
        let mut restored: Config = serde_json::from_str(&data).unwrap();
        assert_eq!(restored.chatmix((100, 0)), (100, 100));
        restored.audio_enabled = true;
        assert_eq!(restored.channels.output.as_deref(), Some("USB"));
        assert_eq!(restored.chatmix((100, 0)), (55, 100));
    }

    #[test]
    fn migration_distinguishes_steel_settings_from_other_integrations() {
        let dir = std::env::temp_dir().join(format!("steelngine-migration-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let old = dir.join("ustawienia.json");
        let new = dir.join("steelngine.json");
        fs::write(&old, r#"{"wheel":{},"macros":[]}"#).unwrap();
        assert!(Config::legacy(&new).is_none());
        fs::write(&old, r#"{"channels":{},"mic":{"muted":true}}"#).unwrap();
        let imported = Config::legacy(&new).unwrap();
        assert!(imported.mic.muted);
        imported.save(&new).unwrap();
        assert!(Config::load(&new).unwrap().mic.muted);
        fs::remove_file(old).unwrap();
        fs::remove_file(new).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn config_survives_a_round_trip() {
        let mut config = Config::default();
        config.mouse.stored.insert(Setting::PollingRate);
        config.macros.push(Macro {
            name: "test".into(),
            on: true,
            modifiers: [true, false, true],
            id: 7,
            trigger: 0x70,
            steps: vec![Step::Down(65), Step::WaitMs(20), Step::Up(65)],
        });
        config.mouse.buttons[5] = MouseButton::Key(58);
        let text = serde_json::to_string(&config).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), config);
    }

    #[test]
    fn missing_fields_take_defaults() {
        let config: Config = serde_json::from_str(r#"{"mic":{"gate_db":-30.0}}"#).unwrap();
        assert_eq!(config.mic.gate_db, -30.0);
        assert_eq!(config.mic.strength, 1.0);
        assert_eq!(config.channels, Channels::default());
    }

    #[test]
    fn two_rivals_keep_separate_profiles_after_game_switch_and_reconnection() {
        let mouse = |id: &str, session| crate::ConnectedMouse {
            pid: RIVAL_5,
            instance: id.to_owned(),
            session,
            battery: None,
        };
        let mut config = Config::default();
        config.mouse.dpi_saved = true;
        config.mouse.dpi = vec![900];
        config.profiles.push(GameProfile {
            exe: "game.exe".into(),
            on: true,
            dpi: Some(vec![1100]),
            ..Default::default()
        });
        assert!(config.attach_mice(&[mouse("a", 1)]));
        assert!(config.attach_mice(&[mouse("b", 2), mouse("a", 1)]));
        assert_eq!(config.mouse_instance.as_deref(), Some("a"));
        assert!(config.select_mouse("b"));
        assert!(!config.mouse.has_known_dpi());
        assert!(config.profiles[0].dpi.is_none());
        config.mouse.dpi_saved = true;
        config.mouse.dpi = vec![1600];
        config.mouse.hz = 500;
        config.profiles[0].dpi = Some(vec![2000]);
        let text = serde_json::to_string(&config).unwrap();
        let mut loaded: Config = serde_json::from_str(&text).unwrap();
        assert!(!loaded.attach_mice(&[mouse("a", 3), mouse("b", 4)]));
        assert!(loaded.select_mouse("a"));
        assert_eq!(loaded.mouse.dpi, [900]);
        assert_eq!(loaded.mouse_for("b").unwrap().hz, 500);
        assert_eq!(loaded.mouse_for("b").unwrap().dpi, [1600]);
        let game = loaded.for_game(Some("game.exe"));
        assert_eq!(game.mouse_for("a").unwrap().dpi, [1100]);
        assert_eq!(game.mouse_for("b").unwrap().dpi, [2000]);
        assert!(!loaded.select_mouse("missing"));
        assert_eq!(loaded.mouse_instance.as_deref(), Some("a"));
    }

    #[test]
    fn ambiguous_legacy_profile_does_not_activate_either_copy() {
        let first = crate::ConnectedMouse {
            pid: RIVAL_5,
            instance: "a".into(),
            session: 1,
            battery: None,
        };
        let second = crate::ConnectedMouse {
            instance: "b".into(),
            session: 2,
            ..first.clone()
        };
        let mut config = Config::default();
        config.mouse.managed = true;
        config.mouse.dpi = vec![3200];
        config.attach_mice(&[first, second]);
        assert!(!config.mouse_for("a").unwrap().managed);
        assert!(!config.mouse_for("b").unwrap().managed);
        assert_eq!(config.others.mice[&RIVAL_5].dpi, [3200]);
    }

    #[test]
    fn game_profile_changes_only_what_it_names() {
        let mut config = Config::default();
        config.mouse.dpi = vec![5000];
        config.mouse.dpi_saved = true;
        config.profiles.push(GameProfile {
            exe: "cs2.exe".into(),
            on: true,
            dpi: Some(vec![800]),
            ..Default::default()
        });
        assert_eq!(config.for_game(Some("CS2.EXE")).mouse.dpi, [800]);
        assert_eq!(config.for_game(Some("inna.exe")), config);
        assert_eq!(config.for_game(None), config);
        // Bez zapisu z panelu nie wiemy, do czego wrócić po grze.
        config.mouse.dpi_saved = false;
        assert_eq!(config.for_game(Some("cs2.exe")).mouse.dpi, [5000]);
    }

    #[test]
    fn dial_floor_keeps_the_quiet_channel_audible() {
        assert_eq!((dial_gain(0, 0.0), dial_gain(100, 0.0)), (0.0, 1.0));
        assert_eq!(dial_gain(100, 0.5), 1.0);
        assert_eq!(dial_gain(0, 0.5), 0.0);
        for minimum in 0..=90 {
            let floor = minimum as f32 / 100.0;
            assert_eq!(dial_gain(0, floor), 0.);
            assert_eq!(dial_gain(100, floor), 1.);
            assert!(dial_gain(1, floor) < 0.001);
            for position in 1..=100 {
                let step = dial_gain(position, floor) - dial_gain(position - 1, floor);
                assert!(
                    (0.0..0.05).contains(&step),
                    "floor={floor}, position={position}, step={step}"
                );
            }
        }
    }

    #[test]
    fn taper_is_monotonic_and_bounded() {
        assert_eq!(taper(0.0), 0.0);
        assert_eq!(taper(1.0), 1.0);
        assert!((gain_to_db(taper(0.5)) + 10.5).abs() < 0.2);
        assert!((0..100).all(|i| taper(i as f32 / 100.0) < taper((i + 1) as f32 / 100.0)));
    }

    #[test]
    fn a_late_window_message_cannot_undo_a_save() {
        let mut config = Config {
            mouse_instance: Some("a".into()),
            ..Default::default()
        };
        let mut window = config.clone();
        window.lights_sleep = 5;
        let wanted: Values = vec![(Setting::PollingRate, Value::Number(500))].into();
        config.remember("a", RIVAL_5, None, &wanted, &[Setting::PollingRate]);
        config.remember("pad", 0x150a, None, &wanted, &[]);
        config.replace(window);
        // Zapis częstotliwości nie mówi, jaką czułość ma mysz.
        assert_eq!((config.mouse.hz, config.mouse.dpi_saved), (500, false));
        assert_eq!(config.lights_sleep, 5);
        assert!(config.saved.contains_key("pad"));
    }

    #[test]
    fn settings_are_remembered_for_each_copy_and_not_for_the_model() {
        let mut config = Config::default();
        let wanted: Values = vec![
            (Setting::Sidetone, Value::Number(2)),
            (Setting::VolumeLimiter, Value::Toggle(true)),
        ]
        .into();
        config.remember("a", 0x2202, None, &wanted, &[Setting::Sidetone]);
        let first = config.remembered("a", 0x2202, None);
        assert_eq!(first.values.number(Setting::Sidetone), Some(2));
        assert_eq!(first.values.is_on(Setting::VolumeLimiter), None);
        assert_eq!(first.stored, [Setting::Sidetone]);
        assert_eq!(config.remembered("b", 0x2202, None), Memory::default());
        let text = serde_json::to_string(&config).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), config);
    }

    #[test]
    fn each_profile_of_a_keyboard_has_its_own_memory() {
        let mut config = Config::default();
        let idle = |seconds| -> Values {
            vec![
                (Setting::LightingTimeout, Value::Number(seconds)),
                (Setting::IdleBrightness, Value::Number(10)),
            ]
            .into()
        };
        // Starszy plik nie mówi, do którego profilu należą wartości.
        config.saved.insert("a".into(), idle(5));
        let at = |config: &Config, profile| config.remembered("a", APEX_7_TKL, profile);
        assert_eq!(at(&config, Some(1)), Memory::default());
        let changed = [Setting::LightingTimeout];
        config.remember("a", APEX_7_TKL, Some(1), &idle(60), &changed);
        config.remember("a", APEX_7_TKL, Some(2), &idle(300), &changed);
        let first = at(&config, Some(1));
        assert_eq!(first.values.number(Setting::LightingTimeout), Some(60));
        assert_eq!(first.stored, changed);
        let second = at(&config, Some(2)).values;
        assert_eq!(second.number(Setting::LightingTimeout), Some(300));
        // Profil przełączony na klawiaturze albo bez odpowiedzi: nic nie wiemy.
        for unknown in [Some(3), None] {
            assert_eq!(at(&config, unknown), Memory::default());
        }
        config.remember("a", APEX_7_TKL, None, &idle(900), &changed);
        assert_eq!(at(&config, Some(1)), first);
        let text = serde_json::to_string(&config).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), config);
    }

    #[test]
    fn a_mouse_is_remembered_only_after_a_save_or_when_it_is_reminded() {
        let mut config = Config {
            mouse_instance: Some("a".into()),
            ..Default::default()
        };
        let stored = |config: &Config| config.remembered("a", RIVAL_5, None).stored;
        assert!(
            stored(&config).is_empty(),
            "fabryczne wartości to nie zapis"
        );
        config.mouse.managed = true;
        let everything = stored(&config);
        assert!(everything.contains(&Setting::PollingRate));
        config.mouse.managed = false;
        config.mouse.dpi_saved = true;
        assert!(stored(&config).iter().all(mice::is_dpi));
        config.mouse.dpi_saved = false;

        let wanted = config.remembered("a", RIVAL_5, None).values;
        config.remember("a", RIVAL_5, None, &wanted, &[Setting::DpiStage(1)]);
        let levels = stored(&config);
        assert!(levels.contains(&Setting::DpiStage(2)), "to jeden pakiet");
        assert!(levels.iter().all(mice::is_dpi));
        let all: Vec<_> = wanted.iter().map(|(setting, _)| setting).collect();
        config.remember("a", RIVAL_5, None, &wanted, &all);
        assert_eq!(stored(&config), everything);
    }

    #[test]
    fn headset_values_from_old_files_are_only_a_suggestion() {
        let old = r#"{"headset":{"model":8706,"managed":true,
            "values":{"sidetone":3,"limiter":1,"off":30,"gone":1}}}"#;
        let mut config: Config = serde_json::from_str(old).unwrap();
        let memory = config.remembered("a", 0x2202, None);
        assert_eq!(memory.values.number(Setting::Sidetone), Some(3));
        assert_eq!(memory.values.is_on(Setting::VolumeLimiter), Some(true));
        assert_eq!(memory.values.number(Setting::SleepTime), Some(30));
        assert_eq!(memory.values.iter().count(), 3);
        assert!(memory.stored.is_empty());
        assert_eq!(config.remembered("a", 0x2206, None), Memory::default());
        let wanted: Values = vec![(Setting::Sidetone, Value::Number(1))].into();
        config.remember("a", 0x2202, None, &wanted, &[Setting::Sidetone]);
        let memory = config.remembered("a", 0x2202, None);
        assert_eq!(memory.values.number(Setting::Sidetone), Some(1));
        assert_eq!(memory.values.number(Setting::SleepTime), Some(30));
        assert_eq!(memory.stored, [Setting::Sidetone]);
    }

    #[test]
    fn a_mouse_from_an_old_file_is_reminded_until_the_first_save() {
        let old = r#"{"mouse":{"managed":true},"mouse_instance":"a"}"#;
        let mut config: Config = serde_json::from_str(old).unwrap();
        assert!(config.mouse.needs_reminding());
        let changed = [Setting::DpiStageCount];
        config.remember("a", RIVAL_5, None, &Values::default(), &changed);
        assert!(!config.mouse.needs_reminding() && config.mouse.has_known_dpi());
    }

    #[test]
    fn settings_from_before_other_models_still_load() {
        let old = r#"{"mouse":{"managed":true,"dpi":[800],"hz":1000,"buttons":[{"button":1},
            {"button":2},{"button":3},{"button":4},{"button":5},{"key":104},"disabled",
            "disabled","dpi"]},"keyboard":{"keys":{"4":[1,2,3]}}}"#;
        let config: Config = serde_json::from_str(old).unwrap();
        assert_eq!(
            (config.mouse.model, config.keyboard.unwrap().model),
            (0x183c, 0x1618)
        );
        assert_eq!(config.mouse.buttons[5], MouseButton::Key(104));
        assert_eq!(config.mouse.buttons.len(), 9);
    }
}
