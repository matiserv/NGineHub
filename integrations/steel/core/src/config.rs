//! Ustawienia programu: to, czego chce użytkownik. Panel edytuje całość
//! i odsyła silnikowi, a silnik sam ustala, co się zmieniło.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::keyboards::{self, APEX_7_TKL};
use crate::mice::{self, RIVAL_5};
use crate::oled::Screens;
use crate::settings::Values;
use crate::{ConnectedMouse, headsets};
use ngine_core::device::Setting;

pub const BANDS: usize = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Niezależne od analizy widma na potrzeby podświetlenia i ekranów.
    pub audio_enabled: bool,
    pub channels: Channels,
    pub mic: Mic,
    pub mouse: Mouse,
    /// Egzemplarz aktualnie edytowany w panelu. Brak w starszych plikach.
    pub mouse_instance: Option<String>,
    pub keyboard: Keyboard,
    /// Pole z dawnych profili. Teraz zarezerwowane dla podkładki.
    pub lamp: Lamp,
    pub headset_lamp: Lamp,
    /// Tylko do odczytu starszych plików. Nowe zapisy trafiają do `saved`.
    pub headset: Headset,
    pub others: Others,
    /// Co zapisaliśmy w urządzeniach, które nie podają swoich ustawień.
    /// Kluczem jest identyfikator USB egzemplarza.
    pub saved: BTreeMap<String, Values>,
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
            channels: Channels::default(),
            mic: Mic::default(),
            mouse: Mouse::default(),
            mouse_instance: None,
            keyboard: Keyboard::default(),
            lamp: Lamp::default(),
            headset_lamp: Lamp::default(),
            headset: Headset::default(),
            others: Others::default(),
            saved: BTreeMap::new(),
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
    pub mix_source: ChatMixSource,
    /// Od -100 (tylko Gra) do 100 (tylko Czat), przed zastosowaniem dial_floor.
    pub balance: i16,
    pub game: Channel,
    pub chat: Channel,
    /// Programy do rozmów, bez rozszerzenia. Cała reszta to Gra.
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
            mix_source: ChatMixSource::default(),
            balance: 0,
            game: Channel::default(),
            chat: Channel::default(),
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
    pub dpi: Vec<u16>,
    pub hz: u16,
    pub buttons: Vec<MouseButton>,
    /// Po ilu minutach mysz bezprzewodowa zasypia. `None`: jak ustawiono w niej.
    pub sleep: Option<u16>,
    /// Po ilu sekundach przygasza światła.
    pub dim: Option<u16>,
    pub lighting: Lighting,
}

impl Default for Mouse {
    fn default() -> Self {
        use MouseButton::*;
        Self {
            model: RIVAL_5,
            managed: false,
            untouched: false,
            dpi_saved: false,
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
            lighting: Lighting::default(),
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

/// Podkładka albo światła słuchawek.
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
    pub keyboards: BTreeMap<u16, Keyboard>,
    pub lamps: BTreeMap<u16, Lamp>,
    pub headsets: BTreeMap<u16, Headset>,
}

/// Odkłada ustawienia poprzedniego modelu i wyjmuje ustawienia nowego.
fn swap<T>(
    current: &mut T,
    stored: &mut BTreeMap<u16, T>,
    (from, to): (u16, u16),
    fresh: impl FnOnce() -> T,
) -> bool {
    if from == to {
        return false;
    }
    let next = stored.remove(&to).unwrap_or_else(fresh);
    let previous = std::mem::replace(current, next);
    if from != 0 {
        stored.insert(from, previous);
    }
    true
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Macro {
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
        self.mouse = Mouse {
            lighting: std::mem::take(&mut self.mouse.lighting),
            ..before.mouse
        };
        self.saved = before.saved;
        self.headset = before.headset;
        self.others.headsets = before.others.headsets;
    }

    fn mouse_for_mut(&mut self, id: &str) -> Option<&mut Mouse> {
        if self.mouse_instance.as_deref() == Some(id) {
            Some(&mut self.mouse)
        } else {
            self.others.mouse_instances.get_mut(id)
        }
    }

    /// Co wiemy o ustawieniach, których urządzenie samo nie poda.
    pub fn remembered(&self, instance: &str, pid: u16) -> Values {
        if let (Some(profile), Some(mouse)) = (mice::find(pid), self.mouse_for(instance)) {
            return profile.values(mouse);
        }
        if let Some(values) = self.saved.get(instance) {
            return values.clone();
        }
        let stored = self.others.headsets.get(&pid);
        let old = stored.or(Some(&self.headset).filter(|headset| headset.model == pid));
        old.map_or_else(Values::default, |old| {
            headsets::old_values(pid, &old.values)
        })
    }

    /// Zapamiętuje to, co urządzenie właśnie przyjęło.
    pub fn remember(&mut self, instance: &str, pid: u16, wanted: &Values, changed: &[Setting]) {
        let accepted = wanted.only(changed);
        if let (Some(profile), Some(mouse)) = (mice::find(pid), self.mouse_for_mut(instance)) {
            profile.store(&accepted, mouse);
            mouse.managed = false;
            let is_dpi = |s: &Setting| matches!(s, Setting::DpiStage(_) | Setting::DpiStageCount);
            mouse.dpi_saved |= changed.iter().any(is_dpi);
            return;
        }
        let mut values = self.remembered(instance, pid);
        values.merge(&accepted);
        self.saved.insert(instance.to_owned(), values);
    }

    /// Inny profil w pamięci urządzenia ma inne ustawienia, których nie znamy.
    pub fn forget(&mut self, instance: &str) {
        self.saved.remove(instance);
    }

    pub fn adopt_keyboard(&mut self, pid: u16) -> bool {
        let to = keyboards::family(pid);
        let models = (self.keyboard.model, to);
        swap(
            &mut self.keyboard,
            &mut self.others.keyboards,
            models,
            || Keyboard {
                model: to,
                ..Default::default()
            },
        )
    }

    pub fn adopt_lamp(&mut self, pid: u16) -> bool {
        let Some(model) = crate::lamps::find(pid) else {
            return false;
        };
        // Dawne profile używały jednego aktywnego pola dla obu rodzajów.
        // Przenieś słuchawki przed wyborem urządzenia, niezależnie od
        // kolejności, w której zgłoszą się oba wątki HID.
        let migrate = self.headset_lamp.model == 0
            && crate::lamps::find(self.lamp.model).is_some_and(|m| m.is_headset());
        if migrate {
            self.headset_lamp = std::mem::take(&mut self.lamp);
        }
        let current = if model.is_headset() {
            &mut self.headset_lamp
        } else {
            &mut self.lamp
        };
        let models = (current.model, pid);
        swap(current, &mut self.others.lamps, models, || Lamp {
            model: pid,
            ..Default::default()
        }) || migrate
    }

    /// Ustawienia leżą obok programu.
    pub fn path() -> PathBuf {
        std::env::current_exe()
            .unwrap_or_default()
            .with_file_name("steelngine.json")
    }

    pub fn load(path: &Path) -> Option<Self> {
        serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
    }

    /// Starsze wydania SteelNgine i LifeNgine używały tej samej nazwy.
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

    /// Ustawienia po nałożeniu profilu gry.
    pub fn for_game(&self, exe: Option<&str>) -> Self {
        let mut config = self.clone();
        let profile = exe.and_then(|exe| {
            self.profiles
                .iter()
                .find(|p| p.on && p.exe.eq_ignore_ascii_case(exe))
        });
        if let Some(profile) = profile {
            if let Some(eq) = &profile.game_eq {
                config.channels.game.eq = eq.clone();
            }
            if let Some(lighting) = &profile.lighting {
                config.keyboard.lighting = lighting.clone();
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
    let floor = floor.clamp(0.0, 1.0);
    taper(floor + (1.0 - floor) * dial.min(100) as f32 / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;

    #[test]
    fn old_lamp_profiles_split_in_either_connection_order() {
        for order in [[0x150a, 0x1250], [0x1250, 0x150a]] {
            let mut config: Config = serde_json::from_str(r#"{"lamp":{"model":4688}}"#).unwrap();
            config.lamp.lighting.color = Rgb(1, 2, 3);
            let mut pad = Lamp {
                model: 0x150a,
                ..Default::default()
            };
            pad.lighting.color = Rgb(4, 5, 6);
            config.others.lamps.insert(pad.model, pad.clone());
            assert!(config.adopt_lamp(order[0]));
            // Gdy pierwsza była podkładka, migracja przeniosła już słuchawki.
            // Drugi meldunek tego samego modelu nie wymaga zapisu konfiguracji.
            assert_eq!(config.adopt_lamp(order[1]), order[1] == pad.model);
            assert_eq!(config.lamp, pad);
            assert_eq!(config.headset_lamp.model, 0x1250);
            assert_eq!(config.headset_lamp.lighting.color, Rgb(1, 2, 3));
            assert!(!config.adopt_lamp(0x1250));
            assert!(config.adopt_lamp(0x12ec));
            assert!(config.adopt_lamp(0x1250));
            assert_eq!(config.headset_lamp.lighting.color, Rgb(1, 2, 3));
            assert_eq!(config.lamp, pad);
        }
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
        config.keyboard.keys.insert(26, Rgb(1, 2, 3));
        config.macros.push(Macro {
            name: "test".into(),
            on: true,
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
        assert_eq!(dial_gain(0, 0.5), taper(0.5));
    }

    #[test]
    fn taper_is_monotonic_and_bounded() {
        assert_eq!(taper(0.0), 0.0);
        assert_eq!(taper(1.0), 1.0);
        assert!((gain_to_db(taper(0.5)) + 10.5).abs() < 0.2);
        assert!((0..100).all(|i| taper(i as f32 / 100.0) < taper((i + 1) as f32 / 100.0)));
    }

    #[test]
    fn every_keyboard_keeps_its_own_colours() {
        let mut config = Config::default();
        config.keyboard.keys.insert(4, Rgb(1, 2, 3));
        assert!(config.adopt_keyboard(0x161a) && config.keyboard.keys.is_empty());
        assert!(config.adopt_keyboard(0x1618) && config.keyboard.keys.len() == 1);
    }

    #[test]
    fn a_late_window_message_cannot_undo_a_save() {
        let mut config = Config {
            mouse_instance: Some("a".into()),
            ..Default::default()
        };
        let mut window = config.clone();
        window.mouse.lighting.effect = Effect::Wave;
        window.lights_sleep = 5;
        let wanted: Values = vec![(Setting::PollingRate, Value::Number(500))].into();
        config.remember("a", RIVAL_5, &wanted, &[Setting::PollingRate]);
        config.remember("pad", 0x150a, &wanted, &[]);
        config.replace(window);
        // Zapis częstotliwości nie mówi, jaką czułość ma mysz.
        assert_eq!((config.mouse.hz, config.mouse.dpi_saved), (500, false));
        assert_eq!(config.mouse.lighting.effect, Effect::Wave);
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
        config.remember("a", 0x2202, &wanted, &[Setting::Sidetone]);
        let first = config.remembered("a", 0x2202);
        assert_eq!(first.number(Setting::Sidetone), Some(2));
        assert_eq!(first.is_on(Setting::VolumeLimiter), None);
        assert!(config.remembered("b", 0x2202).is_empty());
        let text = serde_json::to_string(&config).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), config);
        config.forget("a");
        assert!(config.remembered("a", 0x2202).is_empty());
    }

    #[test]
    fn headset_values_from_old_files_are_shown_until_the_first_save() {
        let old = r#"{"headset":{"model":8706,"managed":true,
            "values":{"sidetone":3,"limiter":1,"off":30,"gone":1}}}"#;
        let config: Config = serde_json::from_str(old).unwrap();
        let values = config.remembered("a", 0x2202);
        assert_eq!(values.number(Setting::Sidetone), Some(3));
        assert_eq!(values.is_on(Setting::VolumeLimiter), Some(true));
        assert_eq!(values.number(Setting::SleepTime), Some(30));
        assert_eq!(values.iter().count(), 3);
        assert!(config.remembered("a", 0x2206).is_empty());
    }

    #[test]
    fn a_mouse_from_an_old_file_is_reminded_until_the_first_save() {
        let old = r#"{"mouse":{"managed":true},"mouse_instance":"a"}"#;
        let mut config: Config = serde_json::from_str(old).unwrap();
        assert!(config.mouse.needs_reminding());
        config.remember("a", RIVAL_5, &Values::default(), &[Setting::DpiStageCount]);
        assert!(!config.mouse.needs_reminding() && config.mouse.has_known_dpi());
    }

    #[test]
    fn settings_from_before_other_models_still_load() {
        let old = r#"{"mouse":{"managed":true,"dpi":[800],"hz":1000,"buttons":[{"button":1},
            {"button":2},{"button":3},{"button":4},{"button":5},{"key":104},"disabled",
            "disabled","dpi"]},"keyboard":{"keys":{"4":[1,2,3]}}}"#;
        let config: Config = serde_json::from_str(old).unwrap();
        assert_eq!(
            (config.mouse.model, config.keyboard.model),
            (0x183c, 0x1618)
        );
        assert_eq!(config.mouse.buttons[5], MouseButton::Key(104));
        assert_eq!(config.mouse.buttons.len(), 9);
    }
}
