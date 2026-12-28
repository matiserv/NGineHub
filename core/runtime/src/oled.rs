//! Ekrany OLED: strony złożone z elementów oraz dane, które pokazują.

pub mod render;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub type Area = (usize, usize);
/// Który ekran OLED.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Panel {
    #[default]
    Station,
    Keyboard,
}

pub const STATION: Area = (128, 64);
pub const KEYBOARD: Area = (128, 40);
/// Pasma widma dźwięku.
pub const SPECTRUM: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Screens {
    pub station: Display,
    pub keyboard: Display,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Display {
    /// Wyłączony ekran należy do urządzenia.
    pub on: bool,
    /// Zgoda na tymczasowe treści z lokalnego SDK. Wymaga włączonego ekranu.
    pub sdk: bool,
    #[serde(default, deserialize_with = "read_pages")]
    pub pages: Vec<Page>,
    /// Co ile sekund zmienia się strona.
    pub rotate: u16,
    pub invert: bool,
    /// Co minutę przesuwa obraz o piksel, żeby nie wypalił się w miejscu.
    pub shift: bool,
    /// Po ilu minutach bez ruchu myszy i klawiatury ekran gaśnie. 0: nigdy.
    pub sleep: u16,
    pub show_dial: bool,
    pub show_mute: bool,
    pub show_battery: bool,
    pub show_track: bool,
    pub transition: Transition,
    /// Co rusza się na ekranie, gdy nikogo nie ma. `None`: ekran gaśnie.
    pub saver: Option<Scene>,
}

/// Przejście między stronami.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transition {
    #[default]
    Cut,
    Slide,
    Rise,
    Wipe,
    Blinds,
    Dissolve,
    Iris,
}

impl Transition {
    pub const ALL: [(Transition, &'static str); 7] = [
        (Transition::Cut, "Od razu"),
        (Transition::Slide, "Przesunięcie"),
        (Transition::Rise, "Wjazd z dołu"),
        (Transition::Wipe, "Zasłona"),
        (Transition::Blinds, "Żaluzje"),
        (Transition::Dissolve, "Rozsypanie"),
        (Transition::Iris, "Koło"),
    ];
}

impl Default for Display {
    fn default() -> Self {
        Self {
            on: false,
            sdk: false,
            pages: Vec::new(),
            rotate: 10,
            invert: false,
            shift: true,
            sleep: 10,
            show_dial: true,
            show_mute: true,
            show_battery: true,
            show_track: false,
            transition: Transition::Cut,
            saver: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    pub name: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub kind: Kind,
    pub x: i16,
    pub y: i16,
    pub w: u16,
    pub h: u16,
    pub font: Font,
    /// Wysokość pisma w pikselach.
    pub size: u8,
    pub align: Align,
    /// Czarne na białym.
    pub invert: bool,
    pub stir: Stir,
}

/// Ruch dodany do dowolnego elementu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stir {
    #[default]
    None,
    Blink,
    Sway,
    Bob,
    /// Faluje jak flaga.
    Wave,
    /// Odsłania się od lewej.
    Reveal,
    Glitch,
    /// Podskakuje na basie.
    Beat,
}

impl Stir {
    pub const ALL: [(Stir, &'static str); 8] = [
        (Stir::None, "Bez ruchu"),
        (Stir::Blink, "Miganie"),
        (Stir::Sway, "Kołysanie"),
        (Stir::Bob, "Unoszenie"),
        (Stir::Wave, "Falowanie"),
        (Stir::Reveal, "Odsłanianie"),
        (Stir::Glitch, "Zakłócenia"),
        (Stir::Beat, "Skok na basie"),
    ];
}

impl Item {
    /// Zmienia się tak szybko, że potrzebuje częstych klatek.
    pub fn is_lively(&self) -> bool {
        self.stir != Stir::None
            || matches!(
                self.kind,
                Kind::Spectrum(_)
                    | Kind::Image { .. }
                    | Kind::Title
                    | Kind::Text(_)
                    | Kind::Caption(_)
                    | Kind::Sample
                    | Kind::Motion(_)
            )
    }

    pub fn needs_sound(&self) -> bool {
        self.stir == Stir::Beat || matches!(self.kind, Kind::Spectrum(_))
    }

    pub fn needs_keys(&self) -> bool {
        self.kind == Kind::Motion(Scene::Cat) || self.kind.source() == Some(Source::Typing)
    }
}

impl Default for Item {
    fn default() -> Self {
        Self {
            kind: Kind::Text(String::new()),
            x: 0,
            y: 0,
            w: 128,
            h: 12,
            font: Font::Pixel,
            size: 10,
            align: Align::Left,
            invert: false,
            stir: Stir::None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Font {
    /// Ostre pismo bitmapowe, najlepsze do małych napisów.
    #[default]
    Pixel,
    PixelBold,
    Segoe,
    Bahnschrift,
    Consolas,
    Impact,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Time {
        seconds: bool,
        twelve: bool,
    },
    Analog {
        seconds: bool,
    },
    /// Zegar binarny: kolumny cyfr godziny, minuty i sekundy.
    Binary,
    /// Ruchomy obrazek rysowany przez program.
    Motion(Scene),
    Date(DateStyle),
    Text(String),
    /// Built-in text is resolved by both renderers at draw time. Once the user
    /// edits it the inspector replaces the caption with literal Text.
    Caption(Source),
    Sample,
    Title,
    Artist,
    TrackBar,
    TrackTime,
    Value {
        source: Source,
        label: bool,
    },
    Bar(Source),
    Ring(Source),
    /// Łuk ze wskazówką.
    Gauge(Source),
    /// Pionowy słup z podziałką.
    Column(Source),
    /// Rząd segmentów.
    Cells(Source),
    Graph(Source),
    Battery,
    Spectrum(SpectrumStyle),
    Image {
        path: PathBuf,
        tone: Tone,
    },
    Symbol(Symbol),
    Frame,
    Line,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scene {
    /// Kot, który stuka łapkami razem z Tobą.
    Cat,
    Eyes,
    Matrix,
    Stars,
    Snow,
    Rain,
    Fire,
    Plasma,
    Waves,
    Tunnel,
    Cube,
    Life,
    Fireworks,
    Aquarium,
    Pong,
    Cardiogram,
    /// Godzina odbijająca się od krawędzi.
    Bounce,
}

impl Scene {
    pub const ALL: [(Scene, &'static str); 17] = [
        (Scene::Cat, "Kot przy klawiaturze"),
        (Scene::Eyes, "Oczy"),
        (Scene::Matrix, "Matrix"),
        (Scene::Stars, "Lot przez gwiazdy"),
        (Scene::Snow, "Śnieg"),
        (Scene::Rain, "Deszcz"),
        (Scene::Fire, "Ogień"),
        (Scene::Plasma, "Plazma"),
        (Scene::Waves, "Fale"),
        (Scene::Tunnel, "Tunel"),
        (Scene::Cube, "Kostka"),
        (Scene::Life, "Gra w życie"),
        (Scene::Fireworks, "Fajerwerki"),
        (Scene::Aquarium, "Akwarium"),
        (Scene::Pong, "Pong"),
        (Scene::Cardiogram, "Kardiogram"),
        (Scene::Bounce, "Skaczący zegar"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateStyle {
    /// pt. 25 grudnia
    Long,
    /// 25.12
    Short,
    /// piątek
    Weekday,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Cpu,
    Gpu,
    GpuTemp,
    GpuMemory,
    Memory,
    Download,
    Upload,
    Game,
    Chat,
    Mic,
    Battery,
    Spare,
    /// Naciśnięcia klawiszy na minutę.
    Typing,
    /// Ile minęło z minuty, dnia i roku.
    Minute,
    Day,
    Year,
}

impl Source {
    pub const ALL: [Source; 16] = [
        Source::Cpu,
        Source::Gpu,
        Source::GpuTemp,
        Source::GpuMemory,
        Source::Memory,
        Source::Download,
        Source::Upload,
        Source::Game,
        Source::Chat,
        Source::Mic,
        Source::Battery,
        Source::Spare,
        Source::Typing,
        Source::Minute,
        Source::Day,
        Source::Year,
    ];

    /// Podpis na ekranie, więc musi być krótki.
    pub fn label(self) -> &'static str {
        match self {
            Source::Cpu => "CPU",
            Source::Gpu => "GPU",
            Source::GpuTemp => "GPU",
            Source::GpuMemory => "VRAM",
            Source::Memory => "RAM",
            Source::Download => "↓",
            Source::Upload => "↑",
            Source::Game => ngine_core::t!("oled.label.game"),
            Source::Chat => ngine_core::t!("oled.label.chat"),
            Source::Mic => ngine_core::t!("oled.label.mic"),
            Source::Battery => ngine_core::t!("oled.label.battery"),
            Source::Spare => ngine_core::t!("oled.label.spare"),
            Source::Typing => ngine_core::t!("oled.label.typing"),
            Source::Minute => ngine_core::t!("oled.label.minute"),
            Source::Day => ngine_core::t!("oled.label.day"),
            Source::Year => ngine_core::t!("oled.label.year"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Source::Cpu => ngine_core::t!("oled.source.cpu"),
            Source::Gpu => ngine_core::t!("oled.source.gpu"),
            Source::GpuTemp => ngine_core::t!("oled.source.gpu_temp"),
            Source::GpuMemory => ngine_core::t!("oled.source.gpu_memory"),
            Source::Memory => ngine_core::t!("oled.source.ram"),
            Source::Download => ngine_core::t!("oled.source.download"),
            Source::Upload => ngine_core::t!("oled.source.upload"),
            Source::Game => ngine_core::t!("oled.source.game"),
            Source::Chat => ngine_core::t!("oled.source.chat"),
            Source::Mic => ngine_core::t!("oled.source.mic"),
            Source::Battery => ngine_core::t!("oled.source.battery"),
            Source::Spare => ngine_core::t!("oled.source.spare"),
            Source::Typing => ngine_core::t!("oled.source.typing"),
            Source::Minute => ngine_core::t!("oled.source.minute"),
            Source::Day => ngine_core::t!("oled.source.day"),
            Source::Year => ngine_core::t!("oled.source.year"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpectrumStyle {
    Bars,
    /// Słupki z kreską, która powoli opada.
    Peaks,
    /// Od środka w górę i w dół.
    Mirror,
    Line,
    Dots,
    /// Linia z cieniem pod spodem.
    Area,
    Blocks,
    /// Promienie wokół koła.
    Circle,
}

impl SpectrumStyle {
    pub const ALL: [(SpectrumStyle, &'static str); 8] = [
        (SpectrumStyle::Bars, "Słupki"),
        (SpectrumStyle::Peaks, "Ze szczytami"),
        (SpectrumStyle::Mirror, "Lustro"),
        (SpectrumStyle::Line, "Linia"),
        (SpectrumStyle::Area, "Góry"),
        (SpectrumStyle::Dots, "Kropki"),
        (SpectrumStyle::Blocks, "Klocki"),
        (SpectrumStyle::Circle, "Słońce"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// Odcienie z kropek: dobre do zdjęć.
    Dither,
    /// Tylko czerń i biel: dobre do logo i grafik pikselowych.
    Sharp,
    /// Same kontury.
    Edges,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Symbol {
    Headphones,
    Mic,
    Note,
    Gamepad,
    Chat,
    Heart,
    Bolt,
    Skull,
}

impl Symbol {
    pub const ALL: [(Symbol, &'static str); 8] = [
        (Symbol::Headphones, "Słuchawki"),
        (Symbol::Mic, "Mikrofon"),
        (Symbol::Note, "Nuta"),
        (Symbol::Gamepad, "Pad"),
        (Symbol::Chat, "Dymek"),
        (Symbol::Heart, "Serce"),
        (Symbol::Bolt, "Błyskawica"),
        (Symbol::Skull, "Czaszka"),
    ];
}

/// Wszystko, co strony mogą pokazać. Silnik wysyła to też panelowi, żeby
/// podgląd był taki sam jak na urządzeniu.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Live {
    pub time: Time,
    pub track: Option<Track>,
    pub stats: Stats,
    /// Pokrętło: Gra i Czat, 0–100.
    pub mix: (u8, u8),
    /// 0–8, `None` bez słuchawek.
    pub battery: Option<u8>,
    pub charging: bool,
    pub spare: Option<u8>,
    pub mic_muted: bool,
    /// 0.0–1.0.
    pub mic_level: f32,
    /// Pasma widma, 0–255. Puste, gdy nikt go nie potrzebuje.
    pub spectrum: Vec<u8>,
    /// Naciśnięcia klawiszy: ile dotąd i ile na minutę.
    #[serde(default)]
    pub keys: u32,
    #[serde(default)]
    pub pace: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub title: String,
    pub artist: String,
    /// Sekundy.
    pub position: f32,
    pub length: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    /// Ułamki 0.0–1.0.
    pub cpu: f32,
    pub memory: f32,
    pub gpu: Option<Gpu>,
    /// Bajty na sekundę.
    pub download: f32,
    pub upload: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gpu {
    pub load: f32,
    pub memory: f32,
    pub temperature: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Time {
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub day: u16,
    pub month: u16,
    /// 0 to niedziela.
    pub weekday: u16,
}

impl Time {
    pub fn date(&self, style: DateStyle) -> String {
        const DAYS: [(&str, &str); 7] = [
            ("nd.", "niedziela"),
            ("pon.", "poniedziałek"),
            ("wt.", "wtorek"),
            ("śr.", "środa"),
            ("czw.", "czwartek"),
            ("pt.", "piątek"),
            ("sob.", "sobota"),
        ];
        const MONTHS: [&str; 12] = [
            "stycznia",
            "lutego",
            "marca",
            "kwietnia",
            "maja",
            "czerwca",
            "lipca",
            "sierpnia",
            "września",
            "października",
            "listopada",
            "grudnia",
        ];
        let day = DAYS[self.weekday as usize % 7];
        let month = ngine_core::i18n::label(MONTHS[(self.month.max(1) - 1) as usize % 12]);
        match style {
            DateStyle::Long => {
                ngine_core::t!("oled.date.long", ngine_core::i18n::label(day.0), self.day)
            }
            DateStyle::Short => ngine_core::t!("oled.date.short", self.day, self.month),
            DateStyle::Weekday => ngine_core::i18n::label(day.1).into(),
        }
    }

    /// Dzień roku od zera, licząc luty zawsze jako 28 dni.
    fn day_of_year(&self) -> u16 {
        const BEFORE: [u16; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
        BEFORE[(self.month.max(1) - 1) as usize % 12] + self.day.max(1) - 1
    }

    pub fn clock(&self, seconds: bool, twelve: bool) -> String {
        let hour = if twelve {
            (self.hour + 11) % 12 + 1
        } else {
            self.hour
        };
        let mut text = if twelve {
            format!("{hour}:{:02}", self.minute)
        } else {
            format!("{hour:02}:{:02}", self.minute)
        };
        if seconds {
            text += &format!(":{:02}", self.second);
        }
        text
    }
}

impl Live {
    /// Wartość 0.0–1.0 dla pasków, pierścieni i wykresów.
    pub fn level(&self, source: Source) -> f32 {
        let gpu = self.stats.gpu;
        // Skala logarytmiczna: od 10 kB/s do 100 MB/s.
        let speed = |bytes: f32| ((bytes.max(1.0) / 1e4).log10() / 4.0).clamp(0.0, 1.0);
        let battery = |level: Option<u8>| level.unwrap_or(0) as f32 / 8.0;
        let time = &self.time;
        let day = (time.hour as f32 * 60.0 + time.minute as f32) / 1440.0;
        match source {
            Source::Typing => self.pace as f32 / 600.0,
            Source::Minute => time.second as f32 / 59.0,
            Source::Day => day,
            Source::Year => (time.day_of_year() as f32 + day) / 365.0,
            Source::Cpu => self.stats.cpu,
            Source::Gpu => gpu.map_or(0.0, |g| g.load),
            Source::GpuTemp => gpu.map_or(0.0, |g| g.temperature as f32 / 100.0),
            Source::GpuMemory => gpu.map_or(0.0, |g| g.memory),
            Source::Memory => self.stats.memory,
            Source::Download => speed(self.stats.download),
            Source::Upload => speed(self.stats.upload),
            Source::Game => self.mix.0 as f32 / 100.0,
            Source::Chat => self.mix.1 as f32 / 100.0,
            Source::Mic if self.mic_muted => 0.0,
            Source::Mic => self.mic_level,
            Source::Battery => battery(self.battery),
            Source::Spare => battery(self.spare),
        }
        .clamp(0.0, 1.0)
    }

    pub fn text(&self, source: Source) -> String {
        let percent = |level: f32| format!("{:.0}%", level * 100.0);
        match source {
            Source::Gpu | Source::GpuMemory | Source::GpuTemp if self.stats.gpu.is_none() => {
                "–".into()
            }
            Source::GpuTemp => format!("{}°", self.stats.gpu.map_or(0, |g| g.temperature)),
            Source::Download => speed(self.stats.download),
            Source::Upload => speed(self.stats.upload),
            Source::Battery if self.battery.is_none() => "–".into(),
            Source::Spare if self.spare.is_none() => "–".into(),
            Source::Mic if self.mic_muted => ngine_core::t!("oled.label.muted").into(),
            Source::Typing => self.pace.to_string(),
            Source::Minute => format!("{:02}s", self.time.second),
            source => percent(self.level(source)),
        }
    }

    /// Dane do podglądu szablonów, zanim przyjdą prawdziwe.
    pub fn example() -> Self {
        let wave = |n: usize| {
            let x = n as f32 / SPECTRUM as f32;
            let y = (x * 9.0).sin().abs() * 0.5 + (1.0 - x) * 0.5;
            (y * 230.0) as u8
        };
        Self {
            time: Time {
                hour: 21,
                minute: 37,
                second: 42,
                day: 25,
                month: 12,
                weekday: 5,
            },
            track: Some(Track {
                title: ngine_core::t!("oled.track.title").into(),
                artist: ngine_core::t!("oled.track.artist").into(),
                position: 83.0,
                length: 214.0,
            }),
            stats: Stats {
                cpu: 0.34,
                memory: 0.51,
                gpu: Some(Gpu {
                    load: 0.78,
                    memory: 0.42,
                    temperature: 61,
                }),
                download: 4.2e6,
                upload: 3.1e5,
            },
            mix: (100, 60),
            battery: Some(7),
            charging: false,
            spare: Some(6),
            mic_muted: false,
            mic_level: 0.6,
            spectrum: (0..SPECTRUM).map(wave).collect(),
            keys: 0,
            pace: 240,
        }
    }
}

fn speed(bytes: f32) -> String {
    let (value, unit) = match bytes {
        b if b >= 1e6 => (b / 1e6, "MB"),
        b => (b / 1e3, "kB"),
    };
    if value < 10.0 && unit == "MB" {
        format!("{}{unit}", crate::i18n::decimal(value, 1))
    } else {
        format!("{value:.0}{unit}")
    }
}

fn read_pages<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Page>, D::Error> {
    let mut pages = Vec::<Page>::deserialize(deserializer)?;
    for page in &mut pages {
        page.restore_captions();
    }
    Ok(pages)
}

impl Page {
    // Older versions saved translated labels as plain text. Limit recognition to
    // the original page, matching meter and exact default caption in its language.
    fn restore_captions(&mut self) {
        use ngine_i18n::translations;
        if self.items.len() == 1
            && let Kind::Text(text) = &self.items[0].kind
            && translations!("oled.template.text")
                .iter()
                .zip(translations!("oled.template.sample"))
                .any(|(name, sample)| self.name == *name && text == sample)
        {
            self.items[0].kind = Kind::Sample;
            return;
        }
        if self.items.len() != 9 {
            return;
        }
        let chat = self.name == "ChatMix";
        let time = translations!("oled.template.time").contains(&self.name.as_str());
        if !chat && !time {
            return;
        }
        for row in self.items.as_chunks_mut::<3>().0 {
            let (
                Kind::Text(text),
                Kind::Bar(source),
                Kind::Value {
                    source: data,
                    label: false,
                },
            ) = (&row[0].kind, &row[1].kind, &row[2].kind)
            else {
                continue;
            };
            if source != data {
                continue;
            }
            let labels = match source {
                Source::Game if chat => translations!("oled.label.game"),
                Source::Chat if chat => translations!("oled.label.chat"),
                Source::Minute if time => translations!("oled.label.minute"),
                Source::Day if time => translations!("oled.label.day"),
                Source::Year if time => translations!("oled.label.year"),
                _ => continue,
            };
            if labels.contains(&text.as_str()) {
                row[0].kind = Kind::Caption(*source);
            }
        }
    }

    pub fn uses(&self, wanted: impl Fn(&Item) -> bool) -> bool {
        self.items.iter().any(wanted)
    }
}

impl Kind {
    pub fn caption(&self) -> Option<&str> {
        match self {
            Kind::Text(text) => Some(text),
            Kind::Caption(source) => Some(source.label()),
            Kind::Sample => Some(ngine_core::t!("oled.template.sample")),
            _ => None,
        }
    }

    pub fn needs_music(&self) -> bool {
        matches!(
            self,
            Kind::Title | Kind::Artist | Kind::TrackBar | Kind::TrackTime
        )
    }

    pub fn source(&self) -> Option<Source> {
        match self {
            Kind::Value { source, .. } => Some(*source),
            Kind::Bar(source)
            | Kind::Ring(source)
            | Kind::Gauge(source)
            | Kind::Column(source)
            | Kind::Cells(source)
            | Kind::Graph(source) => Some(*source),
            _ => None,
        }
    }

    /// Odczyt karty graficznej wymaga dużej biblioteki sterownika.
    pub fn needs_gpu(&self) -> bool {
        matches!(
            self.source(),
            Some(Source::Gpu | Source::GpuTemp | Source::GpuMemory)
        )
    }

    pub fn needs_stats(&self) -> bool {
        self.source().is_some_and(|source| {
            !matches!(
                source,
                Source::Game
                    | Source::Chat
                    | Source::Mic
                    | Source::Battery
                    | Source::Spare
                    | Source::Typing
                    | Source::Minute
                    | Source::Day
                    | Source::Year
            )
        })
    }

    pub fn is_text(&self) -> bool {
        matches!(
            self,
            Kind::Time { .. }
                | Kind::Date(_)
                | Kind::Text(_)
                | Kind::Caption(_)
                | Kind::Sample
                | Kind::Title
                | Kind::Artist
                | Kind::TrackTime
                | Kind::Value { .. }
        )
    }
}

fn item(kind: Kind, (x, y, w, h): (i16, i16, u16, u16)) -> Item {
    Item {
        kind,
        x,
        y,
        w,
        h,
        ..Default::default()
    }
}

fn styled(kind: Kind, at: (i16, i16, u16, u16), font: Font, size: u8, align: Align) -> Item {
    Item {
        font,
        size,
        align,
        ..item(kind, at)
    }
}

fn pick<T>(tall: bool, on_station: T, on_keyboard: T) -> T {
    if tall { on_station } else { on_keyboard }
}

/// Gotowe strony dopasowane do wysokości ekranu.
pub fn templates((_, height): Area) -> Vec<Page> {
    use Align::*;
    use Font::*;
    let tall = height >= 60;
    let time = Kind::Time {
        seconds: false,
        twelve: false,
    };
    let page = |name: &str, items: Vec<Item>| Page {
        name: name.into(),
        items,
    };
    let meter = |row: i16, source: Source| {
        let step = if tall { 22 } else { 14 };
        let y = row * step;
        let bar = if tall { 14 } else { 10 };
        vec![
            item(Kind::Caption(source), (0, y + 1, 30, 11)),
            item(Kind::Bar(source), (32, y, 60, bar)),
            styled(
                Kind::Value {
                    source,
                    label: false,
                },
                (94, y + 1, 34, 11),
                Pixel,
                10,
                Right,
            ),
        ]
    };
    let rows = |sources: [Source; 3]| -> Vec<Item> {
        sources
            .into_iter()
            .enumerate()
            .flat_map(|(n, source)| meter(n as i16, source))
            .collect()
    };
    let ring = |n: i16, source: Source| {
        let side = if tall { 40 } else { 28 };
        let x = n * 43 + if tall { 1 } else { 7 };
        vec![
            item(Kind::Ring(source), (x, 0, side, side)),
            styled(
                Kind::Caption(source),
                (n * 43, pick(tall, 46, 30), 42, 10),
                Pixel,
                10,
                Center,
            ),
        ]
    };
    vec![
        page(
            ngine_core::t!("oled.template.clock"),
            vec![
                styled(
                    time.clone(),
                    pick(tall, (0, 0, 128, 44), (0, 0, 128, 28)),
                    Bahnschrift,
                    pick(tall, 46, 30),
                    Center,
                ),
                styled(
                    Kind::Date(DateStyle::Long),
                    pick(tall, (0, 49, 128, 13), (0, 29, 128, 10)),
                    Pixel,
                    pick(tall, 13, 10),
                    Center,
                ),
            ],
        ),
        page(
            ngine_core::t!("oled.template.seconds"),
            vec![
                styled(
                    Kind::Time {
                        seconds: true,
                        twelve: false,
                    },
                    pick(tall, (0, 8, 128, 32), (0, 2, 128, 26)),
                    Bahnschrift,
                    pick(tall, 30, 26),
                    Center,
                ),
                item(
                    Kind::Graph(Source::Cpu),
                    pick(tall, (0, 46, 128, 18), (0, 31, 128, 9)),
                ),
            ],
        ),
        page(
            ngine_core::t!("oled.template.hands"),
            vec![
                item(
                    Kind::Analog { seconds: true },
                    pick(tall, (0, 0, 64, 64), (0, 0, 40, 40)),
                ),
                styled(
                    Kind::Date(DateStyle::Weekday),
                    pick(tall, (64, 14, 64, 11), (44, 4, 84, 11)),
                    Pixel,
                    10,
                    Center,
                ),
                styled(
                    Kind::Date(DateStyle::Short),
                    pick(tall, (64, 28, 64, 20), (44, 17, 84, 20)),
                    Bahnschrift,
                    20,
                    Center,
                ),
            ],
        ),
        page(
            "ChatMix",
            [Source::Game, Source::Chat]
                .into_iter()
                .enumerate()
                .flat_map(|(n, source)| meter(n as i16, source))
                .chain([
                    item(Kind::Battery, pick(tall, (0, 51, 30, 12), (0, 29, 28, 11))),
                    item(
                        Kind::Value {
                            source: Source::Battery,
                            label: false,
                        },
                        pick(tall, (34, 52, 40, 11), (32, 30, 40, 10)),
                    ),
                    styled(
                        time.clone(),
                        pick(tall, (88, 52, 40, 11), (88, 30, 40, 10)),
                        Pixel,
                        10,
                        Right,
                    ),
                ])
                .collect(),
        ),
        page(
            ngine_core::t!("oled.template.music"),
            vec![
                styled(
                    Kind::Title,
                    pick(tall, (0, 2, 128, 20), (0, 0, 128, 15)),
                    Segoe,
                    pick(tall, 19, 15),
                    Left,
                ),
                item(Kind::Artist, pick(tall, (0, 25, 128, 11), (0, 17, 128, 10))),
                item(Kind::TrackBar, pick(tall, (0, 42, 128, 8), (0, 31, 90, 8))),
                styled(
                    Kind::TrackTime,
                    pick(tall, (0, 53, 128, 11), (94, 30, 34, 10)),
                    Pixel,
                    10,
                    Right,
                ),
            ],
        ),
        page(
            ngine_core::t!("oled.template.music_spectrum"),
            vec![
                item(
                    Kind::Spectrum(SpectrumStyle::Peaks),
                    pick(tall, (0, 0, 128, 42), (0, 0, 128, 26)),
                ),
                styled(
                    Kind::Title,
                    pick(tall, (0, 48, 128, 14), (0, 29, 128, 11)),
                    PixelBold,
                    pick(tall, 13, 10),
                    Center,
                ),
            ],
        ),
        page(
            ngine_core::t!("oled.template.spectrum"),
            vec![item(
                Kind::Spectrum(SpectrumStyle::Mirror),
                (0, 0, 128, height as u16),
            )],
        ),
        page(
            ngine_core::t!("oled.template.computer"),
            rows([Source::Cpu, Source::Gpu, Source::Memory]),
        ),
        page(
            ngine_core::t!("oled.template.rings"),
            [Source::Cpu, Source::Gpu, Source::Memory]
                .into_iter()
                .enumerate()
                .flat_map(|(n, source)| ring(n as i16, source))
                .collect(),
        ),
        page(
            ngine_core::t!("oled.template.network"),
            vec![
                item(
                    Kind::Value {
                        source: Source::Download,
                        label: true,
                    },
                    (0, 0, 62, 11),
                ),
                styled(
                    Kind::Value {
                        source: Source::Upload,
                        label: true,
                    },
                    (66, 0, 62, 11),
                    Pixel,
                    10,
                    Right,
                ),
                item(
                    Kind::Graph(Source::Download),
                    (0, 13, 128, height as u16 - 13),
                ),
            ],
        ),
        page(
            ngine_core::t!("oled.template.text"),
            vec![styled(
                Kind::Sample,
                (0, height as i16 / 2 - 14, 128, 28),
                Segoe,
                24,
                Center,
            )],
        ),
        page(
            ngine_core::t!("oled.template.image"),
            vec![item(
                Kind::Image {
                    path: PathBuf::new(),
                    tone: Tone::Dither,
                },
                (0, 0, 128, height as u16),
            )],
        ),
        page(
            ngine_core::t!("oled.scene.cat"),
            vec![
                item(
                    Kind::Motion(Scene::Cat),
                    pick(tall, (0, 0, 128, 52), (0, 0, 92, 40)),
                ),
                styled(
                    Kind::Value {
                        source: Source::Typing,
                        label: tall,
                    },
                    pick(tall, (0, 53, 128, 11), (92, 24, 36, 12)),
                    Pixel,
                    10,
                    Center,
                ),
            ],
        ),
        page(
            ngine_core::t!("oled.template.snow"),
            vec![
                scene(Scene::Snow, height),
                styled(
                    time.clone(),
                    pick(tall, (0, 10, 128, 44), (0, 5, 128, 30)),
                    Bahnschrift,
                    pick(tall, 42, 30),
                    Center,
                ),
            ],
        ),
        page(
            ngine_core::t!("oled.template.cube"),
            vec![
                item(
                    Kind::Motion(Scene::Cube),
                    pick(tall, (0, 4, 56, 56), (0, 0, 40, 40)),
                ),
                styled(
                    time.clone(),
                    pick(tall, (56, 14, 72, 26), (42, 4, 86, 24)),
                    Bahnschrift,
                    24,
                    Center,
                ),
                styled(
                    Kind::Date(DateStyle::Short),
                    pick(tall, (56, 42, 72, 11), (42, 28, 86, 11)),
                    Pixel,
                    10,
                    Center,
                ),
            ],
        ),
        page(
            ngine_core::t!("oled.template.binary"),
            vec![
                item(Kind::Binary, pick(tall, (14, 0, 100, 48), (14, 0, 100, 28))),
                styled(
                    time.clone(),
                    pick(tall, (0, 52, 128, 11), (0, 30, 128, 10)),
                    Pixel,
                    10,
                    Center,
                ),
            ],
        ),
        page(
            ngine_core::t!("oled.template.time"),
            rows([Source::Minute, Source::Day, Source::Year]),
        ),
        page(
            ngine_core::t!("oled.template.sun"),
            vec![item(
                Kind::Spectrum(SpectrumStyle::Circle),
                (0, 0, 128, height as u16),
            )],
        ),
        page(
            ngine_core::t!("oled.scene.eyes"),
            vec![scene(Scene::Eyes, height)],
        ),
        page("Matrix", vec![scene(Scene::Matrix, height)]),
        page(
            ngine_core::t!("oled.scene.stars"),
            vec![scene(Scene::Stars, height)],
        ),
        page(
            ngine_core::t!("oled.scene.fire"),
            vec![scene(Scene::Fire, height)],
        ),
        page(
            ngine_core::t!("oled.scene.aquarium"),
            vec![scene(Scene::Aquarium, height)],
        ),
        page(
            ngine_core::t!("oled.scene.fireworks"),
            vec![scene(Scene::Fireworks, height)],
        ),
        page(
            ngine_core::t!("oled.scene.life"),
            vec![scene(Scene::Life, height)],
        ),
        page("Pong", vec![scene(Scene::Pong, height)]),
    ]
}

/// Animacja na całym ekranie.
pub fn scene(scene: Scene, height: usize) -> Item {
    item(Kind::Motion(scene), (0, 0, 128, height as u16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_meter_captions_follow_the_locale_but_keep_custom_text() {
        for area in [KEYBOARD, STATION] {
            let mut display = Display {
                pages: templates(area),
                ..Default::default()
            };
            let chat = display
                .pages
                .iter_mut()
                .find(|p| p.name == "ChatMix")
                .unwrap();
            chat.items[0].kind = Kind::Text("Gra".into());
            chat.items[3].kind = Kind::Text("My channel".into());
            let time = display
                .pages
                .iter_mut()
                .find(|p| p.name == crate::t!("oled.template.time"))
                .unwrap();
            time.name = "Czas mija".into();
            for (i, text) in [(0, "Min"), (3, "Doba"), (6, "Rok")] {
                time.items[i].kind = Kind::Text(text.into());
            }
            let sample = display
                .pages
                .iter_mut()
                .find(|p| p.name == crate::t!("oled.template.text"))
                .unwrap();
            sample.name = "Napis".into();
            sample.items[0].kind = Kind::Text("Twój napis".into());
            let custom = Page {
                name: "Custom".into(),
                items: sample.items.clone(),
            };
            display.pages.push(custom);
            let saved = serde_json::to_string(&display).unwrap();
            let restored: Display = serde_json::from_str(&saved).unwrap();
            let find = |name: &str| restored.pages.iter().find(|p| p.name == name).unwrap();
            assert_eq!(find("ChatMix").items[0].kind, Kind::Caption(Source::Game));
            assert_eq!(
                find("ChatMix").items[3].kind,
                Kind::Text("My channel".into())
            );
            assert_eq!(
                find("Czas mija").items[3].kind.caption(),
                Some(Source::Day.label())
            );
            assert_eq!(
                find("Czas mija").items[6].kind.caption(),
                Some(Source::Year.label())
            );
            assert_eq!(find("Napis").items[0].kind, Kind::Sample);
            assert_eq!(
                find("Custom").items[0].kind,
                Kind::Text("Twój napis".into())
            );
            let round_trip: Display =
                serde_json::from_str(&serde_json::to_string(&restored).unwrap()).unwrap();
            assert_eq!(round_trip, restored);
        }
    }

    #[test]
    fn templates_fit_their_screens() {
        for area in [STATION, KEYBOARD] {
            for page in templates(area) {
                for item in &page.items {
                    let right = item.x + item.w as i16;
                    let bottom = item.y + item.h as i16;
                    let inside = item.x >= 0
                        && item.y >= 0
                        && right <= area.0 as i16
                        && bottom <= area.1 as i16;
                    assert!(inside, "{} {:?} {item:?}", page.name, area);
                }
            }
        }
    }

    #[test]
    fn values_read_naturally() {
        let live = Live::example();
        let (speed, date) = [
            ("4,2MB", "pt. 25 grudnia"),
            ("4.2MB", "Fri 25 December"),
            ("4,2MB", "Fr. 25. Dezember"),
            ("4,2MB", "ven. 25 décembre"),
        ][crate::i18n::language() as usize];
        assert_eq!(live.text(Source::Download), speed);
        assert_eq!(live.text(Source::Upload), "310kB");
        assert_eq!(live.text(Source::GpuTemp), "61°");
        assert_eq!(live.text(Source::Battery), "88%");
        assert_eq!(Live::default().text(Source::Battery), "–");
        assert_eq!(live.time.clock(true, true), "9:37:42");
        assert_eq!(live.time.date(DateStyle::Long), date);
        assert_eq!(
            (live.text(Source::Typing), live.text(Source::Minute)),
            ("240".into(), "42s".into())
        );
        assert_eq!(
            (live.text(Source::Day), live.text(Source::Year)),
            ("90%".into(), "98%".into())
        );
        let midnight = Time::default();
        assert_eq!(midnight.clock(false, true), "12:00");
    }
}
