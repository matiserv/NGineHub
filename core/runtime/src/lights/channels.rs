//! Kolejność kanałów na wyjściu sterownika. Obraz w edytorze, pliki
//! efektów i klatka podglądu zawsze używają logicznych wartości RGB.
use crate::{config::Rgb, layout::Element, live::Frame};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::HashMap,
    fs::File,
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

const FILE: &str = "rgb-channels.json";
const MAX_BYTES: u64 = 4096;
const REFRESH: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Order {
    #[default]
    Rgb,
    Rbg,
    Grb,
    Gbr,
    Brg,
    Bgr,
}

impl Order {
    pub const ALL: [Self; 6] = [
        Self::Rgb,
        Self::Rbg,
        Self::Grb,
        Self::Gbr,
        Self::Brg,
        Self::Bgr,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Rgb => "RGB",
            Self::Rbg => "RBG",
            Self::Grb => "GRB",
            Self::Gbr => "GBR",
            Self::Brg => "BRG",
            Self::Bgr => "BGR",
        }
    }

    pub const fn arrange(self, Rgb(r, g, b): Rgb) -> [u8; 3] {
        match self {
            Self::Rgb => [r, g, b],
            Self::Rbg => [r, b, g],
            Self::Grb => [g, r, b],
            Self::Gbr => [g, b, r],
            Self::Brg => [b, r, g],
            Self::Bgr => [b, g, r],
        }
    }

    pub const fn color(self, rgb: Rgb) -> Rgb {
        let [r, g, b] = self.arrange(rgb);
        Rgb(r, g, b)
    }

    pub fn zones(self, input: &[Rgb]) -> Cow<'_, [Rgb]> {
        if self == Self::Rgb {
            return Cow::Borrowed(input);
        }
        Cow::Owned(input.iter().map(|&rgb| self.color(rgb)).collect())
    }

    /// Domyślne RGB nie kopiuje klatki ani nie przechodzi po diodach.
    pub fn frame(self, input: &Frame) -> Cow<'_, Frame> {
        if self == Self::Rgb {
            return Cow::Borrowed(input);
        }
        Cow::Owned(Frame {
            keys: input
                .keys
                .iter()
                .map(|&(hid, rgb)| (hid, self.color(rgb)))
                .collect(),
            zones: self.zones(&input.zones).into_owned(),
        })
    }
}

/// Na dysku zapisujemy nazwy, w pętli animacji używamy tablicy bez alokacji.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileSettings {
    global: Order,
    #[serde(default)]
    overrides: HashMap<Element, Order>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub global: Order,
    overrides: [Option<Order>; Element::ALL.len()],
}

impl Settings {
    pub fn override_for(&self, part: Element) -> Option<Order> {
        self.overrides[part as usize]
    }

    pub fn set_override(&mut self, part: Element, order: Option<Order>) {
        self.overrides[part as usize] = order;
    }

    pub fn clear_overrides(&mut self) {
        self.overrides.fill(None);
    }

    pub fn order(&self, part: Element) -> Order {
        self.override_for(part).unwrap_or(self.global)
    }

    fn path() -> io::Result<PathBuf> {
        Ok(ngine_platform::data_dir()?.join(FILE))
    }

    pub fn load() -> io::Result<Self> {
        Self::read(&Self::path()?)
    }

    fn read(path: &Path) -> io::Result<Self> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(ErrorKind::InvalidData.into());
        }
        let data: FileSettings = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
        let mut out = Self {
            global: data.global,
            ..Self::default()
        };
        for (part, order) in data.overrides {
            out.set_override(part, Some(order));
        }
        Ok(out)
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&Self::path()?)?;
        // Lokalny sterownik widzi zmianę od następnej klatki, oddzielne
        // procesy odświeżają tę samą konfigurację co sekundę.
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        cache.value = *self;
        cache.checked = Some(Instant::now());
        Ok(())
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        let dir = path.parent().ok_or(ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(dir)?;
        let data = FileSettings {
            global: self.global,
            overrides: Element::ALL
                .into_iter()
                .filter_map(|part| self.override_for(part).map(|order| (part, order)))
                .collect(),
        };
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(&serde_json::to_vec_pretty(&data)?)?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}

#[derive(Default)]
struct Cache {
    value: Settings,
    checked: Option<Instant>,
}

impl Cache {
    fn at(&mut self, now: Instant, read: impl FnOnce() -> io::Result<Settings>) -> Settings {
        if self
            .checked
            .is_none_or(|last| now.saturating_duration_since(last) >= REFRESH)
        {
            self.checked = Some(now);
            if let Ok(value) = read() {
                self.value = value;
            }
        }
        self.value
    }
}

static CACHE: std::sync::LazyLock<Mutex<Cache>> = std::sync::LazyLock::new(Mutex::default);

/// Odczytać raz dla całej klatki, nie dla każdej diody.
pub fn current() -> Settings {
    CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .at(Instant::now(), Settings::load)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Element::{Keyboard, Mouse, Strip};

    #[test]
    fn all_orders_rearrange_both_keys_and_zones_without_changing_the_preview() {
        let original = Frame {
            keys: vec![(42, Rgb(1, 2, 3))],
            zones: vec![Rgb(10, 20, 30)],
        };
        assert!(matches!(Order::Rgb.frame(&original), Cow::Borrowed(_)));
        for (order, expected) in Order::ALL.into_iter().zip([
            [1, 2, 3],
            [1, 3, 2],
            [2, 1, 3],
            [2, 3, 1],
            [3, 1, 2],
            [3, 2, 1],
        ]) {
            assert_eq!(
                order.label().as_bytes(),
                order.arrange(Rgb(b'R', b'G', b'B'))
            );
            let [r, g, b] = expected;
            let frame = order.frame(&original);
            assert_eq!(frame.keys, [(42, Rgb(r, g, b))]);
            assert_eq!(frame.zones, [Rgb(r * 10, g * 10, b * 10)]);
            assert_eq!(original.zones, [Rgb(10, 20, 30)]);
        }
    }

    #[test]
    fn overrides_can_force_rgb_or_follow_the_global_setting_and_survive_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        let mut settings = Settings::read(&file).unwrap();
        assert_eq!(settings.order(Mouse), Order::Rgb);
        settings.global = Order::Grb;
        settings.set_override(Keyboard, Some(Order::Rgb));
        settings.set_override(Strip, Some(Order::Brg));
        settings.save_to(&file).unwrap();
        let mut saved = Settings::read(&file).unwrap();
        assert_eq!(saved, settings);
        assert_eq!(saved.order(Mouse), Order::Grb);
        assert_eq!(saved.order(Keyboard), Order::Rgb);
        assert_eq!(saved.order(Strip), Order::Brg);
        saved.set_override(Keyboard, None);
        assert_eq!(saved.order(Keyboard), Order::Grb);
        saved.clear_overrides();
        assert!(
            Element::ALL
                .into_iter()
                .all(|part| saved.order(part) == Order::Grb)
        );
        std::fs::write(&file, br#"{"global":"RRG"}"#).unwrap();
        assert_eq!(
            Settings::read(&file).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }

    #[test]
    fn cache_bounds_io_and_keeps_good_data_after_a_read_error() {
        let mut cache = Cache::default();
        let now = Instant::now();
        let value = Settings {
            global: Order::Bgr,
            ..Settings::default()
        };
        assert_eq!(cache.at(now, || Ok(value)), value);
        for n in 1..1000 {
            assert_eq!(cache.at(now + Duration::from_millis(n), || panic!()), value);
        }
        assert_eq!(
            cache.at(now + REFRESH, || Err(ErrorKind::InvalidData.into())),
            value
        );
        assert_eq!(
            cache.at(now + REFRESH * 2, || Ok(Settings::default())),
            Settings::default()
        );
    }
}
