//! Geometria wspólna dla edytora i silników integracji. Jednostką jest
//! szerokość klawisza. Początek układu leży w lewym górnym rogu biurka.

use crate::desk::Point;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

pub const WIDTH: f32 = 64.0;
pub const HEIGHT: f32 = 36.0;
const KEYBOARD_WIDTH: f32 = 22.0;
const KEYBOARD_HEIGHT: f32 = 5.0;
const VERSION: u8 = 1;
const MAX_FILE_SIZE: u64 = 64 * 1024;
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Element {
    Keyboard,
    Mouse,
    Mousepad,
    Headset,
    Microphone,
    Monitor,
    Case,
    Motherboard,
    Gpu,
    Ram,
    Fan,
    Strip,
    Speakers,
    Wheel,
}

impl Element {
    pub const ALL: [Self; 14] = [
        Self::Keyboard,
        Self::Mouse,
        Self::Mousepad,
        Self::Headset,
        Self::Microphone,
        Self::Monitor,
        Self::Case,
        Self::Motherboard,
        Self::Gpu,
        Self::Ram,
        Self::Fan,
        Self::Strip,
        Self::Speakers,
        Self::Wheel,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Keyboard => crate::t!("layout.keyboard"),
            Self::Mouse => crate::t!("layout.mouse"),
            Self::Mousepad => crate::t!("layout.mousepad"),
            Self::Headset => crate::t!("layout.headset"),
            Self::Microphone => crate::t!("layout.microphone"),
            Self::Monitor => crate::t!("layout.monitor"),
            Self::Case => crate::t!("layout.case"),
            Self::Motherboard => crate::t!("layout.motherboard"),
            Self::Gpu => crate::t!("layout.gpu"),
            Self::Ram => crate::t!("layout.ram"),
            Self::Fan => crate::t!("layout.fan"),
            Self::Strip => crate::t!("layout.strip"),
            Self::Speakers => crate::t!("layout.speakers"),
            Self::Wheel => crate::t!("layout.wheel"),
        }
    }

    fn initial(self) -> Placement {
        let (x, y, width, height, visible) = match self {
            Self::Keyboard => (30.0, 25.0, KEYBOARD_WIDTH, KEYBOARD_HEIGHT, true),
            Self::Mouse => (45.0, 25.0, 3.0, 5.0, true),
            Self::Mousepad => (33.0, 25.0, 34.0, 10.0, false),
            Self::Headset => (11.0, 13.0, 6.0, 7.0, true),
            Self::Microphone => (13.0, 24.0, 3.0, 6.0, false),
            Self::Monitor => (30.0, 11.0, 20.0, 10.0, true),
            Self::Case => (56.0, 15.0, 12.0, 22.0, true),
            Self::Motherboard => (56.0, 11.0, 8.0, 8.0, true),
            Self::Gpu => (56.0, 20.0, 9.0, 3.0, true),
            Self::Ram => (59.0, 11.0, 1.5, 6.0, false),
            Self::Fan => (56.0, 24.0, 3.0, 3.0, false),
            Self::Strip => (30.0, 2.5, 24.0, 1.0, false),
            Self::Speakers => (43.0, 12.0, 4.0, 6.0, false),
            Self::Wheel => (7.0, 25.0, 8.0, 8.0, false),
        };
        Placement {
            x,
            y,
            width,
            height,
            visible,
        }
    }
}

/// x i y określają środek prostokąta. Ukrycie w edytorze zachowuje geometrię.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub visible: bool,
}

impl Placement {
    fn move_to(&mut self, x: f32, y: f32) {
        self.x = x.clamp(self.width / 2.0, WIDTH - self.width / 2.0);
        self.y = y.clamp(self.height / 2.0, HEIGHT - self.height / 2.0);
    }

    fn valid(self) -> bool {
        (1.0..=WIDTH).contains(&self.width)
            && (1.0..=HEIGHT).contains(&self.height)
            && (self.width / 2.0..=WIDTH - self.width / 2.0).contains(&self.x)
            && (self.height / 2.0..=HEIGHT - self.height / 2.0).contains(&self.y)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    slots: [Placement; Element::ALL.len()],
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            slots: Element::ALL.map(Element::initial),
        }
    }
}

impl Layout {
    pub fn get(&self, element: Element) -> Placement {
        self.slots[element as usize]
    }

    pub fn move_to(&mut self, element: Element, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.slots[element as usize].move_to(x, y);
        }
    }

    pub fn set_visible(&mut self, element: Element, visible: bool) {
        self.slots[element as usize].visible = visible;
    }

    pub fn set_size(&mut self, element: Element, width: f32, height: f32) {
        if width.is_finite() && height.is_finite() {
            let slot = &mut self.slots[element as usize];
            slot.width = width.clamp(1.0, WIDTH);
            slot.height = height.clamp(1.0, HEIGHT);
            slot.move_to(slot.x, slot.y);
        }
    }

    /// Przelicza lokalne współrzędne 0..1 na położenie diody na biurku.
    pub fn point(&self, element: Element, u: f32, v: f32) -> Point {
        let slot = self.get(element);
        let offset = |value: f32| {
            if value.is_nan() {
                0.0
            } else {
                value.clamp(0.0, 1.0) - 0.5
            }
        };
        Point {
            x: slot.x + offset(u) * slot.width,
            y: slot.y + offset(v) * slot.height,
        }
    }

    /// Oryginalna siatka klawiszy ma wymiary 22 × 5 również po skalowaniu.
    pub fn keyboard(&self, x: f32, y: f32) -> Point {
        self.point(Element::Keyboard, x / KEYBOARD_WIDTH, y / KEYBOARD_HEIGHT)
    }

    /// Jednowymiarową strefę prowadzimy środkiem wzdłuż dłuższej osi.
    pub fn strip(&self, element: Element, position: f32) -> Point {
        let slot = self.get(element);
        if slot.width >= slot.height {
            self.point(element, position, 0.5)
        } else {
            self.point(element, 0.5, position)
        }
    }

    pub fn load() -> io::Result<Self> {
        match File::open(layout_path()?) {
            Ok(file) => Self::read(file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&layout_path()?)
    }

    fn read(file: File) -> io::Result<Self> {
        let mut bytes = Vec::new();
        file.take(MAX_FILE_SIZE + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_FILE_SIZE {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let data: LayoutFile = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if data.version != VERSION {
            return Err(io::ErrorKind::InvalidData.into());
        }

        // Tablica ma stałą długość. Sprawdzając powtórzenia wykrywamy też braki.
        let mut seen = [false; Element::ALL.len()];
        let mut layout = Self::default();
        for entry in data.elements {
            let index = entry.element as usize;
            if seen[index] || !entry.placement.valid() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            seen[index] = true;
            layout.slots[index] = entry.placement;
        }
        Ok(layout)
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        let data = LayoutFile {
            version: VERSION,
            elements: Element::ALL.map(|element| Entry {
                element,
                placement: self.get(element),
            }),
        };
        let bytes = serde_json::to_vec_pretty(&data)?;
        let directory = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(directory)?;

        // Tworzymy nowy plik w tym samym katalogu, żeby silniki odczytały
        // albo poprzedni, albo w całości zapisany układ.
        let mut temp = tempfile::NamedTempFile::new_in(directory)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}

fn layout_path() -> io::Result<PathBuf> {
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(dir.join("NGineHub").join("layout.json"))
}

// Na dysku zapisujemy nazwy, by zmiana kolejności elementów w UI nie
// przypisała pozycji klawiatury innemu urządzeniu.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutFile {
    version: u8,
    elements: [Entry; Element::ALL.len()],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    element: Element,
    placement: Placement,
}

/// Jedna kopia na silnik. Pobierz current() na początku klatki i użyj
/// zwróconej referencji dla wszystkich stref i diod tej klatki.
#[derive(Debug)]
pub struct LayoutCache {
    layout: Layout,
    path: Option<PathBuf>,
    checked_at: Option<Instant>,
    stamp: Option<(SystemTime, u64)>,
}

impl Default for LayoutCache {
    fn default() -> Self {
        Self {
            layout: Layout::default(),
            path: layout_path().ok(),
            checked_at: None,
            stamp: None,
        }
    }
}

impl LayoutCache {
    pub fn current(&mut self) -> &Layout {
        self.at(Instant::now())
    }

    fn at(&mut self, now: Instant) -> &Layout {
        if self
            .checked_at
            .is_none_or(|last| now.duration_since(last) >= REFRESH_INTERVAL)
        {
            self.checked_at = Some(now);
            // Zachowaj ostatni poprawny układ. Po przywróceniu kopii plik
            // może mieć ten sam rozmiar i czas modyfikacji, więc odczytaj go ponownie.
            if self.refresh().is_err() {
                self.stamp = None;
            }
        }
        &self.layout
    }

    fn refresh(&mut self) -> io::Result<()> {
        let path = self.path.as_ref().ok_or(io::ErrorKind::NotFound)?;
        let file = File::open(path)?;
        let metadata = file.metadata()?;
        let stamp = metadata.modified().ok().map(|time| (time, metadata.len()));
        if stamp.is_none() || stamp != self.stamp {
            self.layout = Layout::read(file)?;
            self.stamp = stamp;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn coords(point: Point) -> (f32, f32) {
        (point.x, point.y)
    }

    fn read(path: &Path) -> io::Result<Layout> {
        Layout::read(File::open(path)?)
    }

    #[test]
    fn every_element_has_one_slot_inside_the_desk() {
        let layout = Layout::default();
        for (i, element) in Element::ALL.into_iter().enumerate() {
            assert_eq!(element as usize, i);
            assert!(layout.get(element).valid());
            assert!(!element.label().is_empty());
        }
        let w = layout.keyboard(3.0, 2.0);
        let mouse = layout.strip(Element::Mouse, 0.4);
        assert_eq!(coords(w), (22.0, 24.5));
        assert_eq!(coords(mouse), (45.0, 24.5));
        assert_eq!((mouse.x - w.x).hypot(mouse.y - w.y), 23.0);
    }

    #[test]
    fn moving_and_resizing_keeps_the_entire_rectangle_inside() {
        let mut layout = Layout::default();
        layout.move_to(Element::Keyboard, -100.0, 99.0);
        assert_eq!(coords(layout.keyboard(0.0, 5.0)), (0.0, HEIGHT));
        layout.set_size(Element::Keyboard, 44.0, 10.0);
        assert_eq!(coords(layout.keyboard(0.0, 5.0)), (0.0, HEIGHT));
        assert_eq!(coords(layout.keyboard(11.0, 2.5)), (22.0, 31.0));
        assert_eq!(coords(layout.keyboard(22.0, 0.0)), (44.0, 26.0));

        layout.set_size(Element::Wheel, -5.0, 200.0);
        let wheel = layout.get(Element::Wheel);
        assert_eq!(
            (wheel.width, wheel.height, wheel.y),
            (1.0, HEIGHT, HEIGHT / 2.0)
        );
        let before = layout.clone();
        layout.set_size(Element::Wheel, f32::NAN, 1.0);
        layout.move_to(Element::Mouse, 0.0, f32::INFINITY);
        assert_eq!(layout, before);
    }

    #[test]
    fn visibility_does_not_change_physical_coordinates() {
        let mut layout = Layout::default();
        layout.set_visible(Element::Mouse, false);
        assert!(!layout.get(Element::Mouse).visible);
        assert_eq!(coords(layout.strip(Element::Mouse, -1.0)), (45.0, 22.5));
        assert_eq!(coords(layout.strip(Element::Mouse, 1.1)), (45.0, 27.5));
        assert_eq!(coords(layout.strip(Element::Strip, 0.0)), (18.0, 2.5));
        assert_eq!(coords(layout.strip(Element::Strip, 1.0)), (42.0, 2.5));
        assert_eq!(coords(layout.strip(Element::Strip, f32::NAN)), (30.0, 2.5));
    }

    #[test]
    fn saving_replaces_the_file_and_loading_uses_names_not_array_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("layout.json");
        let mut layout = Layout::default();
        layout.save_to(&path).unwrap();
        layout.move_to(Element::Gpu, 5.0, 11.5);
        layout.set_visible(Element::Ram, true);
        layout.set_size(Element::Monitor, 24.5, 11.25);
        layout.save_to(&path).unwrap();
        assert_eq!(read(&path).unwrap(), layout);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);

        let mut file: LayoutFile = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        file.elements.reverse();
        fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        assert_eq!(read(&path).unwrap(), layout);
    }

    #[test]
    fn rejects_unknown_versions_duplicates_missing_elements_and_invalid_bounds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layout.json");
        Layout::default().save_to(&path).unwrap();
        let file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        for (field, invalid) in [
            ("/version", json!(2)),
            ("/elements", json!([])),
            ("/elements/0/element", json!("mouse")),
            ("/elements/0/element", json!("unknown")),
            ("/elements/0/placement/x", json!(0)),
            ("/elements/0/placement/y", json!(HEIGHT)),
            ("/elements/0/placement/width", json!(0)),
            ("/elements/0/placement/height", json!(HEIGHT + 1.0)),
        ] {
            let mut bad = file.clone();
            *bad.pointer_mut(field).unwrap() = invalid;
            fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
            assert_eq!(
                read(&path).unwrap_err().kind(),
                io::ErrorKind::InvalidData,
                "{field}"
            );
        }
        let mut large = file.to_string();
        large.push_str(&" ".repeat(MAX_FILE_SIZE as usize));
        fs::write(&path, large).unwrap();
        assert_eq!(read(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn cache_limits_checks_and_recovers_without_losing_the_last_good_layout() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layout.json");
        let mut cache = LayoutCache {
            path: Some(path.clone()),
            ..LayoutCache::default()
        };
        let start = Instant::now();
        let mut layout = Layout::default();
        assert_eq!(cache.at(start), &layout);
        layout.move_to(Element::Mouse, 40.0, 21.0);
        layout.save_to(&path).unwrap();
        assert_eq!(
            cache.at(start + Duration::from_millis(999)),
            &Layout::default()
        );
        assert_eq!(cache.at(start + REFRESH_INTERVAL), &layout);
        fs::write(&path, b"{").unwrap();
        assert_eq!(cache.at(start + 2 * REFRESH_INTERVAL), &layout);
        fs::remove_file(&path).unwrap();
        assert_eq!(cache.at(start + 3 * REFRESH_INTERVAL), &layout);
        layout.set_visible(Element::Strip, true);
        layout.save_to(&path).unwrap();
        assert_eq!(cache.at(start + 4 * REFRESH_INTERVAL), &layout);
    }
}
