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
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const FILE: &str = "rgb-channels.json";
const MAX_BYTES: u64 = 4 * 1024 * 1024;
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

/// Dawne ustawienia są wartością początkową dla użytkowników 0.3.5.
/// Nowe zapisy dotyczą jednego egzemplarza i jego fizycznych wyjść.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Device {
    order: Option<Order>,
    zones: HashMap<String, Order>,
}

/// Jeden odczyt na klatkę. Porównanie obejmuje też wyjątki dla stref,
/// więc zmiana samego złącza odświeża również nieruchomy efekt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mapping {
    pub base: Order,
    device: Option<Arc<Device>>,
}

impl From<Order> for Mapping {
    fn from(base: Order) -> Self {
        Self { base, device: None }
    }
}

impl Mapping {
    pub fn zone(&self, id: &str) -> Option<Order> {
        self.device.as_ref()?.zones.get(id).copied()
    }

    fn exceptions(&self) -> Option<&HashMap<String, Order>> {
        self.device
            .as_ref()
            .map(|d| &d.zones)
            .filter(|z| !z.is_empty())
    }

    // Każdy wyjątek liczymy z oryginalnego RGB, nigdy z już przestawionych kanałów.
    pub fn zones<'a>(&self, colors: &'a [Rgb]) -> Cow<'a, [Rgb]> {
        let mut wire = self.base.zones(colors);
        if let Some(exceptions) = self.exceptions() {
            for (i, order) in leds(exceptions) {
                if let Some(&rgb) = colors.get(i) {
                    wire.to_mut()[i] = order.color(rgb);
                }
            }
        }
        wire
    }

    pub fn frame<'a>(&self, frame: &'a Frame) -> Cow<'a, Frame> {
        self.for_ports(frame, std::iter::empty())
    }

    /// Nazwy złączy OpenRGB są stałe, ich zakresy zależą od bieżącego skanu.
    pub fn for_ports<'a, 'p>(
        &self,
        frame: &'a Frame,
        ports: impl Iterator<Item = (&'p str, usize, usize)>,
    ) -> Cow<'a, Frame> {
        let mut wire = Frame::default();
        if self.arrange(frame, ports, &mut wire) {
            Cow::Owned(wire)
        } else {
            Cow::Borrowed(frame)
        }
    }

    /// To samo w buforze poprzedniej klatki. Zwykłe RGB oddaje wejście
    /// i niczego nie kopiuje.
    pub fn for_ports_in<'a, 'p>(
        &self,
        frame: &'a Frame,
        ports: impl Iterator<Item = (&'p str, usize, usize)>,
        wire: &'a mut Frame,
    ) -> &'a Frame {
        if self.arrange(frame, ports, wire) {
            wire
        } else {
            frame
        }
    }

    /// `false`, gdy klatka może iść bez zmian. Bufor zostaje wtedy nietknięty.
    fn arrange<'p>(
        &self,
        frame: &Frame,
        ports: impl Iterator<Item = (&'p str, usize, usize)>,
        wire: &mut Frame,
    ) -> bool {
        let exceptions = self.exceptions();
        if self.base == Order::Rgb && exceptions.is_none() {
            return false;
        }
        let keys = frame.keys.iter();
        wire.keys.clear();
        wire.keys
            .extend(keys.map(|&(key, rgb)| (key, self.base.color(rgb))));
        let zones = frame.zones.iter();
        wire.zones.clear();
        wire.zones.extend(zones.map(|&rgb| self.base.color(rgb)));
        let Some(exceptions) = exceptions else {
            return true;
        };
        for (i, order) in leds(exceptions) {
            if let Some(&rgb) = frame.zones.get(i) {
                wire.zones[i] = order.color(rgb);
            }
        }
        for (id, start, count) in ports {
            if let Some(order) = exceptions.get(id)
                && super::argb::is_port(id)
                && let Some(end) = start.checked_add(count)
                && let Some(colors) = frame.zones.get(start..end)
            {
                for (dst, src) in wire.zones[start..end].iter_mut().zip(colors) {
                    *dst = order.color(*src);
                }
            }
        }
        true
    }
}

/// Wyjątki dla pojedynczych diod.
fn leds(exceptions: &HashMap<String, Order>) -> impl Iterator<Item = (usize, Order)> {
    exceptions.iter().filter_map(|(id, order)| {
        let number = id.strip_prefix("led/")?.parse().ok()?;
        Some((number, *order))
    })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileSettings {
    global: Order,
    #[serde(default)]
    overrides: HashMap<Element, Order>,
    #[serde(default)]
    devices: HashMap<String, Device>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    devices: Arc<HashMap<String, Arc<Device>>>,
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

    pub fn mapping(&self, part: Element, key: &str) -> Mapping {
        let device = self.devices.get(key).cloned();
        Mapping {
            base: device
                .as_ref()
                .and_then(|d| d.order)
                .unwrap_or_else(|| self.order(part)),
            device,
        }
    }

    pub fn set(&mut self, key: &str, port: Option<&str>, order: Option<Order>) {
        let devices = Arc::make_mut(&mut self.devices);
        let device = Arc::make_mut(devices.entry(key.to_owned()).or_default());
        match (port, order) {
            (None, order) => device.order = order,
            (Some(port), Some(order)) => {
                device.zones.insert(port.to_owned(), order);
            }
            (Some(port), None) => {
                device.zones.remove(port);
            }
        }
        if device.order.is_none() && device.zones.is_empty() {
            devices.remove(key);
        }
    }

    pub fn update(key: &str, port: Option<&str>, order: Option<Order>) -> io::Result<Self> {
        let path = Self::path()?;
        std::fs::create_dir_all(path.parent().ok_or(ErrorKind::InvalidInput)?)?;
        let _guard = super::lock(&path)?;
        let mut settings = Self::read(&path)?;
        settings.set(key, port, order);
        settings.save()?;
        Ok(settings)
    }

    /// One compare-and-set for an entire phone draft. A concurrent change
    /// elsewhere in the mapping file is preserved under the same lock.
    #[cfg(windows)]
    pub fn update_if_current(
        part: Element,
        key: &str,
        expected: &Mapping,
        edits: &[(Option<String>, Option<Order>)],
    ) -> io::Result<bool> {
        let path = Self::path()?;
        std::fs::create_dir_all(path.parent().ok_or(ErrorKind::InvalidInput)?)?;
        let _guard = super::lock(&path)?;
        let mut settings = Self::read(&path)?;
        if settings.mapping(part, key) != *expected {
            return Ok(false);
        }
        for (port, order) in edits {
            settings.set(key, port.as_deref(), *order);
        }
        settings.save()?;
        Ok(true)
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
            devices: Arc::new(
                data.devices
                    .into_iter()
                    .map(|(key, device)| (key, Arc::new(device)))
                    .collect(),
            ),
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
        cache.value = self.clone();
        cache.checked = Some(Instant::now());
        drop(cache);
        super::watch::changed();
        Ok(())
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        let dir = path.parent().ok_or(ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(dir)?;
        let data = FileSettings {
            global: self.global,
            devices: self
                .devices
                .iter()
                .map(|(key, device)| (key.clone(), (**device).clone()))
                .collect(),
            overrides: Element::ALL
                .into_iter()
                .filter_map(|part| self.override_for(part).map(|order| (part, order)))
                .collect(),
        };
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        let bytes = serde_json::to_vec_pretty(&data)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(ErrorKind::InvalidData.into());
        }
        file.write_all(&bytes)?;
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
        self.value.clone()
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
    fn two_identical_devices_and_named_ports_follow_their_own_order_after_resize() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        std::fs::write(&file, br#"{"global":"GRB","overrides":{"strip":"BRG"}}"#).unwrap();
        let mut settings = Settings::read(&file).unwrap();
        let fallback = settings.mapping(Strip, "strip/two");
        settings.set("strip/one", None, Some(Order::Bgr));
        settings.set("strip/one", Some("output/Strip 2"), Some(Order::Rgb));
        settings.save_to(&file).unwrap();
        let mut saved = Settings::read(&file).unwrap();
        let first = saved.mapping(Strip, "strip/one");
        assert_eq!(fallback.base, Order::Brg);
        assert_eq!(saved.mapping(Strip, "strip/two"), fallback);
        for n in [0, 1, 65] {
            let frame = Frame {
                keys: vec![],
                zones: vec![Rgb(1, 2, 3); n + 2],
            };
            let wire = first.for_ports(
                &frame,
                [("output/Strip 1", 0, n), ("output/Strip 2", n, 2)].into_iter(),
            );
            assert!(wire.zones[..n].iter().all(|c| *c == Rgb(3, 2, 1)));
            assert_eq!(wire.zones[n..], [Rgb(1, 2, 3); 2]);
            assert_eq!(frame.zones[0], Rgb(1, 2, 3));
        }
        saved.set("strip/one", Some("output/Strip 2"), None);
        assert_ne!(saved.mapping(Strip, "strip/one"), first);
        assert_eq!(saved.mapping(Strip, "strip/one").base, Order::Bgr);
        saved.set("strip/one", None, None);
        assert_eq!(saved.mapping(Strip, "strip/one"), fallback);
    }

    #[test]
    fn all_three_wireless_argb_outputs_have_independent_channel_order() {
        let mut settings = Settings::default();
        for (port, order) in [
            ("argb/1", Order::Grb),
            ("argb/2", Order::Bgr),
            ("argb/3", Order::Brg),
        ] {
            settings.set("strip/wireless", Some(port), Some(order));
        }
        let map = settings.mapping(Strip, "strip/wireless");
        let frame = Frame {
            keys: vec![],
            zones: vec![Rgb(1, 2, 3); 3],
        };
        let wire = map.for_ports(
            &frame,
            [("argb/1", 0, 1), ("argb/2", 1, 1), ("argb/3", 2, 1)].into_iter(),
        );
        assert_eq!(wire.zones, [Rgb(2, 1, 3), Rgb(3, 2, 1), Rgb(3, 1, 2)]);
    }

    #[test]
    fn a_reused_buffer_gives_the_same_wire_and_plain_rgb_copies_nothing() {
        let mut settings = Settings::default();
        settings.set("strip", None, Some(Order::Grb));
        settings.set("strip", Some("led/0"), Some(Order::Bgr));
        settings.set("strip", Some("output/A"), Some(Order::Rgb));
        let mapping = settings.mapping(Strip, "strip");
        let mut wire = Frame::default();
        for count in [5, 2, 9] {
            let frame = Frame {
                keys: vec![(4, Rgb(7, 8, 9)); count],
                zones: vec![Rgb(1, 2, 3); count],
            };
            let ports = || [("output/A", 1, 1), ("output/A", count, 3)].into_iter();
            let expected = mapping.for_ports(&frame, ports()).into_owned();
            assert_eq!(expected.zones[..2], [Rgb(3, 2, 1), Rgb(1, 2, 3)]);
            assert_eq!(*mapping.for_ports_in(&frame, ports(), &mut wire), expected);
            let plain = Mapping::default();
            let same = plain.for_ports_in(&frame, ports(), &mut wire);
            assert!(std::ptr::eq(same, &frame));
        }
    }

    #[test]
    fn native_zone_overrides_apply_once_and_leave_keyboard_keys_on_device_order() {
        let mut settings = Settings::default();
        settings.set("kbd", None, Some(Order::Brg));
        settings.set("kbd", Some("led/1"), Some(Order::Grb));
        let input = Frame {
            keys: vec![(3, Rgb(1, 2, 3))],
            zones: vec![Rgb(4, 5, 6); 2],
        };
        let wire = settings.mapping(Keyboard, "kbd").frame(&input);
        assert_eq!(wire.keys, [(3, Rgb(3, 1, 2))]);
        assert_eq!(wire.zones, [Rgb(6, 4, 5), Rgb(5, 4, 6)]);
        assert!(matches!(
            settings.mapping(Keyboard, "other").frame(&input),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn cache_bounds_io_and_keeps_good_data_after_a_read_error() {
        let mut cache = Cache::default();
        let now = Instant::now();
        let value = Settings {
            global: Order::Bgr,
            ..Settings::default()
        };
        assert_eq!(cache.at(now, || Ok(value.clone())), value);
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
