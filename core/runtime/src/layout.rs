//! Geometria wspólna dla edytora i silników integracji. Jednostką jest
//! szerokość klawisza. Początek układu leży w lewym górnym rogu biurka.

use crate::desk::{Point, SyncProfile};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

pub const WIDTH: f32 = 64.0;
pub const HEIGHT: f32 = 36.0;
const KEY_GRID_WIDTH: f32 = 22.0;
const KEY_GRID_HEIGHT: f32 = 5.0;
const VERSION: u8 = 1;
const MAX_FILE_SIZE: u64 = 256 * 1024;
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
    Gamepad,
}

impl Element {
    /// Starsze sterowniki podzespołów używają wspólnego miejsca bez klucza
    /// egzemplarza. Zachowujemy je obok indywidualnych kontrolerów SDK.
    fn shared_pc_slot(self) -> bool {
        matches!(self, Self::Motherboard | Self::Gpu | Self::Ram)
    }

    /// Nie ma go w układach zapisanych przed dodaniem kontrolerów.
    fn is_recent(self) -> bool {
        self == Self::Gamepad
    }

    pub const ALL: [Self; 15] = [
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
        Self::Gamepad,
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
            Self::Gamepad => crate::t!("layout.gamepad"),
        }
    }

    /// Prawdziwe wymiary w jednostkach ok. 19 mm. Monitor liczymy z podstawą,
    /// głośniki parą, a obudowę komputera widzianą z boku.
    pub const fn size(self) -> (f32, f32) {
        match self {
            Self::Keyboard => (22.0, 7.5),
            Self::Mouse => (3.5, 6.5),
            Self::Mousepad => (38.0, 14.0),
            Self::Headset => (9.0, 10.5),
            Self::Microphone => (5.0, 10.0),
            Self::Monitor => (30.0, 21.5),
            Self::Case => (21.0, 25.0),
            Self::Motherboard => (13.0, 16.0),
            Self::Gpu => (17.5, 7.0),
            Self::Ram => (2.0, 7.0),
            Self::Fan => (6.0, 6.0),
            Self::Strip => (24.0, 1.0),
            Self::Speakers => (7.0, 10.5),
            Self::Wheel => (14.0, 14.0),
            Self::Gamepad => (8.0, 5.5),
        }
    }

    /// Mysz czy karta graficzna może być większa lub mniejsza, ale nie szersza
    /// bez zmiany wysokości. Monitory, podkładki i listwy bywają dowolne.
    pub const fn keeps_shape(self) -> bool {
        !matches!(
            self,
            Self::Keyboard | Self::Mousepad | Self::Monitor | Self::Case | Self::Strip
        )
    }

    fn initial(self) -> Placement {
        // Komputer pokazujemy z boku, z kartą przed gniazdami PCIe.
        let (x, y, visible) = match self {
            Self::Keyboard => (25.0, 28.5, true),
            Self::Mouse => (39.0, 28.5, true),
            Self::Mousepad => (23.0, 28.5, false),
            Self::Headset => (5.5, 14.5, true),
            Self::Microphone => (5.5, 28.5, false),
            Self::Monitor => (26.0, 12.5, true),
            Self::Case => (52.5, 17.5, true),
            Self::Motherboard => (50.0, 15.5, true),
            Self::Gpu => (52.0, 22.0, true),
            Self::Ram => (54.0, 12.5, false),
            Self::Fan => (59.5, 11.0, false),
            Self::Strip => (26.0, 1.0, false),
            Self::Speakers => (5.5, 5.5, false),
            Self::Wheel => (7.0, 28.0, false),
            Self::Gamepad => (7.0, 22.5, false),
        };
        let (width, height) = self.size();
        Placement {
            x,
            y,
            width,
            height,
            visible,
        }
    }

    /// Miejsce i rozmiar sprzed wspólnej skali. Trafiały do pliku razem
    /// z pierwszą zmianą układu, także dla nietkniętych urządzeń.
    fn dated(self) -> Placement {
        let (x, y, width, height) = match self {
            Self::Keyboard => (30.0, 25.0, 22.0, 5.0),
            Self::Mouse => (45.0, 25.0, 3.0, 5.0),
            Self::Mousepad => (33.0, 25.0, 34.0, 10.0),
            Self::Headset => (11.0, 13.0, 6.0, 7.0),
            Self::Microphone => (13.0, 24.0, 3.0, 6.0),
            Self::Monitor => (30.0, 11.0, 20.0, 10.0),
            Self::Case => (56.0, 15.0, 12.0, 22.0),
            Self::Motherboard => (56.0, 11.0, 8.0, 8.0),
            Self::Gpu => (56.0, 20.0, 9.0, 3.0),
            Self::Ram => (59.0, 11.0, 1.5, 6.0),
            Self::Fan => (56.0, 24.0, 3.0, 3.0),
            Self::Strip => (30.0, 2.5, 24.0, 1.0),
            Self::Speakers => (43.0, 12.0, 4.0, 6.0),
            Self::Wheel => (7.0, 25.0, 8.0, 8.0),
            // Przed wspólną skalą kontrolera jeszcze nie było.
            Self::Gamepad => return self.initial(),
        };
        Placement {
            x,
            y,
            width,
            height,
            visible: true,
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

    pub(crate) fn point(self, u: f32, v: f32) -> Point {
        let offset = |value: f32| {
            if value.is_nan() {
                0.0
            } else {
                value.clamp(0.0, 1.0) - 0.5
            }
        };
        Point {
            x: self.x + offset(u) * self.width,
            y: self.y + offset(v) * self.height,
        }
    }

    /// Oryginalna siatka klawiszy ma wymiary 22 × 5 również po skalowaniu.
    pub fn keyboard(self, x: f32, y: f32) -> Point {
        self.point(x / KEY_GRID_WIDTH, y / KEY_GRID_HEIGHT)
    }

    pub(crate) fn strip(self, position: f32) -> Point {
        if self.width >= self.height {
            self.point(position, 0.5)
        } else {
            self.point(0.5, position)
        }
    }

    fn same_size(self, other: Self) -> bool {
        self.width == other.width && self.height == other.height
    }

    fn same_place(self, other: Self) -> bool {
        self.x == other.x && self.y == other.y && self.same_size(other)
    }

    fn valid(self) -> bool {
        (1.0..=WIDTH).contains(&self.width)
            && (1.0..=HEIGHT).contains(&self.height)
            && (self.width / 2.0..=WIDTH - self.width / 2.0).contains(&self.x)
            && (self.height / 2.0..=HEIGHT - self.height / 2.0).contains(&self.y)
    }
}

/// Identyfikator w edytorze. Indeks jest lokalny dla danego układu.
/// Silniki wyszukują po kluczu urządzenia, a nie po kolejności podłączeń.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Slot {
    pub element: Element,
    index: Option<usize>,
}

impl From<Element> for Slot {
    fn from(element: Element) -> Self {
        Self {
            element,
            index: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Instance {
    element: Element,
    id: String,
    name: String,
    placement: Placement,
    /// Tej pozycji nie wolno przenosić po samej nazwie modelu, nawet
    /// gdy jej dostawca jest teraz wyłączony i nie bierze udziału w skanie.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    exact: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effect: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "LayoutFile", into = "LayoutFile")]
pub struct Layout {
    slots: [Placement; Element::ALL.len()],
    instances: Arc<Vec<Instance>>,
    // Tylko w mapie wynikowej. Jedna kopia efektu na grupę, przypisania
    // w miejscach urządzeń, bez przeszukiwania grup dla każdej diody.
    effects: Arc<Vec<(u32, SyncProfile)>>,
    by_element: [Option<u8>; Element::ALL.len()],
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            slots: Element::ALL.map(Element::initial),
            instances: Arc::default(),
            effects: Arc::default(),
            by_element: [None; Element::ALL.len()],
        }
    }
}

impl Layout {
    pub fn effects(&self) -> impl Iterator<Item = &SyncProfile> {
        self.effects.iter().map(|(_, profile)| profile)
    }

    /// Decyzja o pobraniu obrazu musi być taka sama jak wybór próbnika.
    pub fn uses_global(&self, element: Element, id: Option<&str>) -> bool {
        self.effect_index(element, id).is_none()
    }

    pub(crate) fn global_visible(&self) -> bool {
        Element::ALL.into_iter().any(|element| {
            self.slots(element).any(|slot| {
                let id = self.instance(slot).map(|instance| instance.id.as_str());
                self.get(slot).visible && self.uses_global(element, id)
            })
        })
    }

    pub fn effect_for(&self, element: Element, id: Option<&str>) -> Option<&SyncProfile> {
        self.effects
            .get(self.effect_index(element, id)?)
            .map(|(_, profile)| profile)
    }

    /// The group actually projected onto this device. Never infer ownership
    /// from equal effect parameters or a translated group name.
    pub fn group_for(&self, slot: Slot) -> Option<u32> {
        self.effects
            .get(self.effect_index(slot.element, self.instance_id(slot))?)
            .map(|(id, _)| *id)
    }

    pub(crate) fn group_index(&self, id: u32) -> Option<usize> {
        self.effects.iter().position(|&(group, _)| group == id)
    }

    pub(crate) fn effect_index(&self, element: Element, id: Option<&str>) -> Option<usize> {
        if self.effects.is_empty() {
            return None;
        }
        let index = match self.instance(self.instance_slot(element, id)) {
            Some(instance) => instance.effect,
            None => self.by_element[element as usize],
        };
        index.map(usize::from)
    }

    /// Układ zapisany przed wprowadzeniem wspólnej skali ma mysz mniejszą od
    /// karty RAM i kwadratową płytę główną. Poprawiamy tylko rozmiary, których
    /// nikt nie zmieniał. Edytor nie pozwala już nadać takich proporcji, więc
    /// poprawka nie zadziała drugi raz.
    fn correct_dated_sizes(&mut self) {
        let is_dated = [
            Element::Motherboard,
            Element::Gpu,
            Element::Mouse,
            Element::Ram,
        ]
        .into_iter()
        .any(|part| {
            self.slots(part)
                .any(|slot| self.get(slot).same_size(part.dated()))
        });
        if !is_dated {
            return;
        }
        let slots: Vec<_> = Element::ALL
            .into_iter()
            .flat_map(|part| self.slots(part))
            .collect();
        let is_untouched = slots.iter().all(|&slot| {
            let place = self.get(slot);
            !place.visible || place.same_place(slot.element.dated())
        });
        for slot in slots {
            let part = slot.element;
            let place = self.get_mut(slot);
            if !place.same_size(part.dated()) {
                continue;
            }
            let (x, y) = if place.same_place(part.dated()) && (is_untouched || !place.visible) {
                (part.initial().x, part.initial().y)
            } else {
                (place.x, place.y)
            };
            (place.width, place.height) = part.size();
            place.move_to(x, y);
        }
    }

    pub(crate) fn assign_effect(&mut self, slot: Slot, group: u32, profile: SyncProfile) {
        let index = self.group_index(group).unwrap_or_else(|| {
            Arc::make_mut(&mut self.effects).push((group, profile));
            self.effects.len() - 1
        });
        let id = Some(index as u8);
        if let Some(i) = slot.index {
            Arc::make_mut(&mut self.instances)[i].effect = id;
        } else {
            self.by_element[slot.element as usize] = id;
        }
    }

    pub(crate) fn clear_effects(&mut self) {
        if !self.effects.is_empty() {
            self.effects = Arc::default();
            self.by_element.fill(None);
            for item in Arc::make_mut(&mut self.instances) {
                item.effect = None;
            }
        }
    }

    pub fn get(&self, slot: impl Into<Slot>) -> Placement {
        let slot = slot.into();
        self.instance(slot)
            .map_or(self.slots[slot.element as usize], |v| v.placement)
    }

    fn get_mut(&mut self, slot: Slot) -> &mut Placement {
        if let Some(i) = slot.index
            && self.instance(slot).is_some()
        {
            return &mut Arc::make_mut(&mut self.instances)[i].placement;
        }
        &mut self.slots[slot.element as usize]
    }

    fn instance(&self, slot: Slot) -> Option<&Instance> {
        self.instances
            .get(slot.index?)
            .filter(|item| item.element == slot.element)
    }

    pub fn label(&self, slot: Slot) -> &str {
        self.instance(slot)
            .map_or_else(|| slot.element.label(), |v| v.name.as_str())
    }

    /// Identyfikator sprzętu pozostaje taki sam po zmianie kolejności slotów.
    pub fn instance_id(&self, slot: Slot) -> Option<&str> {
        self.instance(slot).map(|instance| instance.id.as_str())
    }

    /// Po reconcile zmieniamy klucz członka grupy tylko wtedy, gdy stary
    /// zniknął z mapy i odpowiada mu dokładnie jeden egzemplarz.
    pub(crate) fn moved_instance(
        &self,
        old: &Self,
        element: Element,
        id: Option<&str>,
    ) -> Option<&str> {
        if self.instance_slot(element, id).index.is_some() {
            return None;
        }
        let model = if id.is_some() {
            Some(model_key(
                &old.instance(old.instance_slot(element, id))?.name,
            ))
        } else if old.instances.iter().any(|item| item.element == element) {
            return None;
        } else {
            None
        };
        let mut matches = self.instances.iter().filter(|item| {
            item.element == element
                && model
                    .as_ref()
                    .is_none_or(|key| model_key(&item.name) == *key)
        });
        let found = matches.next()?;
        // Dawny wspólny punkt nie potwierdza tożsamości nowej sztuki.
        (!found.exact && matches.next().is_none()).then_some(found.id.as_str())
    }

    pub fn slots(&self, element: Element) -> impl Iterator<Item = Slot> + '_ {
        let basic = self.keeps_shared_pc_slot(element)
            || !self.instances.iter().any(|v| v.element == element);
        basic.then(|| element.into()).into_iter().chain(
            self.instances
                .iter()
                .enumerate()
                .filter(move |(_, v)| v.element == element)
                .map(move |(i, _)| Slot {
                    element,
                    index: Some(i),
                }),
        )
    }

    /// Dodaje nowe egzemplarze obok siebie. Nie nadpisuje ręcznie ustawionych
    /// współrzędnych po ponownym skanowaniu lub zmianie kolejności urządzeń.
    pub fn assign(&mut self, element: Element, id: &str, name: &str) {
        self.assign_instance(element, id, name, false);
    }

    /// Zachowuje powiązanie ze wskazaną sztuką również po odłączeniu.
    pub fn assign_exact(&mut self, element: Element, id: &str, name: &str) {
        self.assign_instance(element, id, name, true);
    }

    fn assign_instance(&mut self, element: Element, id: &str, name: &str, exact: bool) {
        if !valid_instance(id, name) {
            return;
        }
        let mut placement = self.get(element);
        let instances = Arc::make_mut(&mut self.instances);
        if let Some(existing) = instances
            .iter_mut()
            .find(|v| v.element == element && v.id == id)
        {
            existing.name = name.to_owned();
            existing.exact |= exact;
            return;
        }
        let n = instances.iter().filter(|v| v.element == element).count()
            + usize::from(exact && element.shared_pc_slot());
        let (x, y) = if element == Element::Strip {
            (
                placement.x,
                placement.y + n as f32 * (placement.height + 0.75),
            )
        } else {
            let x = placement.x + n as f32 * (placement.width + 0.75);
            let y = if x + placement.width / 2. > WIDTH {
                placement.y - placement.height - 1.
            } else {
                placement.y
            };
            (x, y)
        };
        placement.move_to(x, y);
        // Po dojściu do prawej krawędzi kolejne kontrolery SDK zaczynałyby
        // dokładnie jeden na drugim, np. już przy drugiej karcie graficznej.
        while exact
            && placement.x > placement.width / 2.
            && instances
                .iter()
                .any(|item| item.element == element && item.placement.same_place(placement))
        {
            placement.move_to(placement.x - placement.width - 0.75, placement.y);
        }
        instances.push(Instance {
            element,
            id: id.into(),
            name: name.into(),
            placement,
            exact,
            effect: None,
        });
    }

    /// Przypisuje wynik pełnego skanu. To samo urządzenie może wrócić pod
    /// innym kluczem USB albo z nazwą odczytaną ze sprzętu zamiast z katalogu.
    /// Jego dawny wpis scalamy. Odłączona sztuka z pary "#1", "#2" zostaje.
    pub fn reconcile(&mut self, element: Element, connected: &[(&str, &str)]) {
        for &(id, name) in connected {
            let model = model_key(name);
            let unique = connected
                .iter()
                .filter(|(_, other)| model_key(other) == model)
                .count()
                == 1;
            if model.is_empty() || !unique || !valid_instance(id, name) {
                continue;
            }
            let mut present = self
                .instances
                .iter()
                .any(|v| v.element == element && v.id == id);
            let new = !present;
            Arc::make_mut(&mut self.instances).retain_mut(|v| {
                let stale = !v.exact
                    && v.element == element
                    && !connected.iter().any(|(other, _)| *other == v.id)
                    && model_key(&v.name) == model
                    && (new || v.name != name);
                if stale && !present {
                    // Nowy klucz przejmuje ustawione wcześniej miejsce.
                    v.id = id.to_owned();
                    present = true;
                    return true;
                }
                !stale
            });
        }
        for &(id, name) in connected {
            self.assign(element, id, name);
        }
    }

    fn keeps_shared_pc_slot(&self, element: Element) -> bool {
        element.shared_pc_slot()
            && self
                .instances
                .iter()
                .any(|v| v.element == element && v.exact)
    }

    /// Po przypisaniu konkretnych egzemplarzy nie wolno wysłać sygnału
    /// nieznanej sztuce tylko dlatego, że dawny wspólny punkt był widoczny.
    pub fn includes(&self, element: Element, id: Option<&str>) -> bool {
        self.visible_slot(element, id).is_some()
    }

    /// Resolve within this layout only. Re-resolve by identity after a rescan
    /// or profile change, as numeric slot indices can change.
    pub fn visible_slot(&self, element: Element, id: Option<&str>) -> Option<Slot> {
        let slot = self.instance_slot(element, id);
        if slot.index.is_none()
            && self.instances.iter().any(|v| v.element == element)
            && !(id.is_none() && self.keeps_shared_pc_slot(element))
        {
            return None;
        }
        self.get(slot).visible.then_some(slot)
    }

    /// Raw Input wskazuje węzeł USB. Odbiornik HID++ może zgłaszać
    /// więcej niż jedną mysz z tym samym węzłem i różnymi numerami slotu.
    pub fn mouse_slot(&self, usb: Option<&str>) -> Option<Slot> {
        let mut candidates = self.slots(Element::Mouse).filter(|&slot| {
            let Some(instance) = self.instance(slot) else {
                return true;
            };
            let id = instance.id.split(':').next();
            usb.is_some() && id == usb
        });
        let slot = candidates.next()?;
        // Ukryte sztuki też liczą się przy ustalaniu niejednoznaczności.
        (candidates.next().is_none() && self.get(slot).visible).then_some(slot)
    }

    fn instance_slot(&self, element: Element, id: Option<&str>) -> Slot {
        let index = id.and_then(|id| {
            self.instances
                .iter()
                .position(|v| v.element == element && v.id == id)
        });
        Slot { element, index }
    }

    /// Wyszukanie po nazwie raz na klatkę, a nie dla każdej diody.
    pub(crate) fn instance_placement(&self, element: Element, id: Option<&str>) -> Placement {
        self.get(self.instance_slot(element, id))
    }

    pub fn instance_point(&self, element: Element, id: Option<&str>, u: f32, v: f32) -> Point {
        self.point(self.instance_slot(element, id), u, v)
    }

    pub fn instance_strip(&self, element: Element, id: Option<&str>, position: f32) -> Point {
        self.strip(self.instance_slot(element, id), position)
    }

    pub fn move_to(&mut self, element: impl Into<Slot>, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.get_mut(element.into()).move_to(x, y);
        }
    }

    pub fn set_visible(&mut self, element: impl Into<Slot>, visible: bool) {
        self.get_mut(element.into()).visible = visible;
    }

    pub fn set_size(&mut self, element: impl Into<Slot>, width: f32, height: f32) {
        if width.is_finite() && height.is_finite() {
            let slot = self.get_mut(element.into());
            slot.width = width.clamp(1.0, WIDTH);
            slot.height = height.clamp(1.0, HEIGHT);
            slot.move_to(slot.x, slot.y);
        }
    }

    /// Przelicza lokalne współrzędne 0..1 na położenie diody na biurku.
    pub fn point(&self, element: impl Into<Slot>, u: f32, v: f32) -> Point {
        self.get(element).point(u, v)
    }

    pub fn keyboard(&self, x: f32, y: f32) -> Point {
        self.get(Element::Keyboard).keyboard(x, y)
    }

    /// Jednowymiarową strefę prowadzimy środkiem wzdłuż dłuższej osi.
    pub fn strip(&self, element: impl Into<Slot>, position: f32) -> Point {
        self.get(element).strip(position)
    }

    pub fn load() -> io::Result<Self> {
        Self::load_from(&layout_path()?)
    }

    pub(crate) fn load_from(path: &Path) -> io::Result<Self> {
        match File::open(path) {
            Ok(file) => Self::read(file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let dir = ngine_platform::data_dir()?;
        let _lock = crate::desk::media::desk_lock(&dir)?;
        self.save_to(&dir.join("layout.json"))
    }

    fn read(file: File) -> io::Result<Self> {
        let mut bytes = Vec::new();
        file.take(MAX_FILE_SIZE + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_FILE_SIZE {
            return Err(io::ErrorKind::InvalidData.into());
        }
        serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    pub(crate) fn encoded(&self) -> io::Result<Vec<u8>> {
        let bytes = serde_json::to_vec_pretty(self)?;
        if bytes.len() as u64 > MAX_FILE_SIZE {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        let bytes = self.encoded()?;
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

/// Jak model jest teraz podłączony, o ile mówi to jego nazwa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Cable,
    Radio,
}

/// Nazwa bez dopisku o połączeniu. Kabel i odbiornik mają osobne numery USB,
/// choć to jedno urządzenie.
pub fn split_link(name: &str) -> (&str, Option<Link>) {
    let Some((model, link)) = name.rsplit_once(" (") else {
        return (name, None);
    };
    let link = match link {
        "Wired)" | "na kablu)" => Link::Cable,
        "Wireless)" | "2.4 GHz)" | "bezprzewodowo)" => Link::Radio,
        _ => return (name, None),
    };
    (model, Some(link))
}

/// Model bez producenta i ogólnych słów: "Logitech G502 HERO" z katalogu USB
/// i "G502 HERO Gaming Mouse" z HID++ to ta sama mysz. Numer "#2" pozostaje
/// częścią klucza, bo oznacza osobną sztukę.
fn model_key(name: &str) -> Vec<String> {
    let (model, number) = match name.rsplit_once(" #") {
        Some((model, number)) => (model, Some(format!("#{number}"))),
        None => (name, None),
    };
    split_link(model)
        .0
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|word| !matches!(word.as_str(), "logitech" | "g" | "gaming" | "mouse"))
        .chain(number)
        .collect()
}

fn valid_instance(id: &str, name: &str) -> bool {
    [id, name].iter().all(|text| {
        !text.trim().is_empty() && text.len() <= 256 && !text.chars().any(char::is_control)
    })
}

fn layout_path() -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("layout.json"))
}

// Na dysku zapisujemy nazwy, by zmiana kolejności elementów w UI nie
// przypisała pozycji klawiatury innemu urządzeniu.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutFile {
    version: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    instances: Vec<Instance>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    effects: Vec<(u32, SyncProfile)>,
    elements: Vec<Entry>,
}

impl From<Layout> for LayoutFile {
    fn from(layout: Layout) -> Self {
        Self {
            version: VERSION,
            elements: Element::ALL
                .into_iter()
                .map(|element| Entry {
                    element,
                    placement: layout.slots[element as usize],
                    effect: layout.by_element[element as usize],
                })
                // Nietknięty kontroler zostaje poza plikiem, więc starsza wersja
                // i działający jeszcze silnik nadal go odczytają.
                .filter(|entry| !entry.element.is_recent() || !entry.is_initial())
                .collect(),
            instances: Arc::unwrap_or_clone(layout.instances),
            effects: Arc::unwrap_or_clone(layout.effects),
        }
    }
}

// Tak samo sprawdzamy geometrię layout.json i map osadzonych w profilach RGB.
impl TryFrom<LayoutFile> for Layout {
    type Error = io::ErrorKind;

    fn try_from(data: LayoutFile) -> Result<Self, Self::Error> {
        let mut group_ids = std::collections::HashSet::new();
        if data.version != VERSION
            || data.effects.len() > crate::desk::studio::MAX_GROUPS
            || data.effects.iter().any(|(id, effect)| {
                *id == 0 || !group_ids.insert(*id) || !effect.valid_group_effect()
            })
        {
            return Err(io::ErrorKind::InvalidData);
        }
        let invalid =
            |index: Option<u8>| index.is_some_and(|i| usize::from(i) >= data.effects.len());
        let mut seen = [false; Element::ALL.len()];
        let mut layout = Self::default();
        for entry in data.elements {
            let index = entry.element as usize;
            if seen[index] || !entry.placement.valid() || invalid(entry.effect) {
                return Err(io::ErrorKind::InvalidData);
            }
            seen[index] = true;
            layout.slots[index] = entry.placement;
            layout.by_element[index] = entry.effect;
        }
        if Element::ALL
            .into_iter()
            .any(|part| !seen[part as usize] && !part.is_recent())
        {
            return Err(io::ErrorKind::InvalidData);
        }
        let mut ids = std::collections::HashSet::new();
        for item in &data.instances {
            if !item.placement.valid()
                || invalid(item.effect)
                || !valid_instance(&item.id, &item.name)
                || !ids.insert((item.element, &item.id))
            {
                return Err(io::ErrorKind::InvalidData);
            }
        }
        layout.instances = Arc::new(data.instances);
        layout.effects = Arc::new(data.effects);
        layout.correct_dated_sizes();
        Ok(layout)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    element: Element,
    placement: Placement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effect: Option<u8>,
}

impl Entry {
    fn is_initial(&self) -> bool {
        self.effect.is_none() && self.placement == self.element.initial()
    }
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
    /// Read the mapping already used by the last update, without polling
    /// the filesystem from a render callback.
    pub fn snapshot(&self) -> &Layout {
        &self.layout
    }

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
    }

    #[test]
    fn default_devices_share_a_physical_scale() {
        let layout = Layout::default();
        let monitor = layout.get(Element::Monitor);
        let keyboard = layout.get(Element::Keyboard);
        let mouse = layout.get(Element::Mouse);
        let headset = layout.get(Element::Headset);
        let case = layout.get(Element::Case);
        let board = layout.get(Element::Motherboard);
        let gpu = layout.get(Element::Gpu);

        assert!((1.25..1.55).contains(&(monitor.width / keyboard.width)));
        assert!((2.8..3.3).contains(&(keyboard.width / keyboard.height)));
        assert!((0.8..1.1).contains(&(mouse.height / keyboard.height)));
        assert!((2.3..3.0).contains(&(headset.width / mouse.width)));
        assert!((0.78..0.83).contains(&(board.width / board.height)));
        assert!((0.75..0.9).contains(&(gpu.width / case.width)));

        for part in [
            Element::Motherboard,
            Element::Gpu,
            Element::Ram,
            Element::Fan,
        ] {
            let item = layout.get(part);
            assert!((case.x - item.x).abs() + item.width / 2.0 <= case.width / 2.0);
            assert!((case.y - item.y).abs() + item.height / 2.0 <= case.height / 2.0);
        }
    }

    #[test]
    fn default_desktop_devices_do_not_cover_each_other() {
        let layout = Layout::default();
        let parts = [
            Element::Keyboard,
            Element::Mouse,
            Element::Headset,
            Element::Monitor,
            Element::Case,
        ];
        for (i, first) in parts.iter().enumerate() {
            let a = layout.get(*first);
            for second in &parts[i + 1..] {
                let b = layout.get(*second);
                assert!(
                    (a.x - b.x).abs() >= (a.width + b.width) / 2.0
                        || (a.y - b.y).abs() >= (a.height + b.height) / 2.0,
                    "{first:?} overlaps {second:?}"
                );
            }
        }
    }

    #[test]
    fn led_strips_have_separate_positions_and_are_opt_in() {
        let mut layout = Layout::default();
        for id in ["one", "two", "three"] {
            layout.assign(Element::Strip, id, "LED");
            assert!(!layout.includes(Element::Strip, Some(id)));
        }
        let slots: Vec<_> = layout.slots(Element::Strip).collect();
        assert_eq!(slots.len(), 3);
        layout.set_visible(slots[1], true);
        assert!(layout.includes(Element::Strip, Some("two")));
        assert!(!layout.includes(Element::Strip, Some("one")));
        for pair in slots.windows(2) {
            assert!(layout.get(pair[1]).y > layout.get(pair[0]).y);
        }
    }

    #[test]
    fn saved_instances_keep_independent_positions_after_reorder_and_reconnect() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layout.json");
        let mut layout = Layout::default();
        let mouse = Element::Mouse;
        layout.assign(mouse, "aaa", "Rival 5 #1");
        layout.assign(mouse, "bbb", "Rival 5 #2");
        let right = layout.slots(mouse).nth(1).unwrap();
        layout.move_to(right, 50., 32.);
        layout.save_to(&path).unwrap();
        let mut loaded = read(&path).unwrap();
        loaded.assign(mouse, "bbb", "Rival 5 #1");
        loaded.assign(mouse, "aaa", "Rival 5 #2");
        assert_eq!(loaded.slots(mouse).count(), 2);
        assert_eq!(loaded.instance_point(mouse, Some("bbb"), 0.5, 0.5).x, 50.);
        assert_eq!(loaded.instance_strip(mouse, Some("aaa"), 0.5).x, 39.);
        assert_eq!(loaded.instance_strip(mouse, None, 0.5).x, 39.);
        assert_eq!(loaded.instance_strip(mouse, Some("absent"), 0.5).x, 39.);
    }

    #[test]
    fn one_mouse_under_two_names_and_keys_becomes_a_single_entry() {
        let mouse = Element::Mouse;
        let usb = "Logitech G502 HERO";
        let hidpp = "G502 HERO Gaming Mouse";
        let mut layout = Layout::default();
        layout.assign(mouse, "old", usb);
        layout.assign(mouse, "new", hidpp);
        let kept = layout.instance_point(mouse, Some("new"), 0.5, 0.5);
        layout.reconcile(mouse, &[("new", hidpp)]);
        let slots: Vec<_> = layout.slots(mouse).collect();
        assert_eq!(slots.len(), 1);
        assert_eq!(layout.label(slots[0]), hidpp);
        assert_eq!(
            coords(layout.instance_point(mouse, Some("new"), 0.5, 0.5)),
            coords(kept)
        );
        assert!(!layout.includes(mouse, Some("old")));

        // Po zmianie klucza mysz zachowuje miejsce i ukrycie.
        layout.move_to(slots[0], 50., 30.);
        layout.set_visible(slots[0], false);
        layout.reconcile(mouse, &[("port", hidpp)]);
        assert_eq!(layout.slots(mouse).count(), 1);
        assert_eq!(layout.instance_point(mouse, Some("port"), 0.5, 0.5).x, 50.);
        assert!(!layout.includes(mouse, Some("port")));
    }

    #[test]
    fn unplugging_the_cable_keeps_the_place_on_the_desk() {
        let mouse = Element::Mouse;
        let mut layout = Layout::default();
        layout.assign(mouse, "cable", "Razer Viper Ultimate (Wired)");
        layout.assign(mouse, "other", "Rival 5");
        let slot = layout.slots(mouse).next().unwrap();
        layout.move_to(slot, 50., 30.);
        let radio = [("radio", "Razer Viper Ultimate (Wireless)")];
        layout.reconcile(mouse, &radio);
        assert_eq!(layout.slots(mouse).count(), 2);
        assert!(layout.includes(mouse, Some("radio")));
        assert_eq!(layout.instance_point(mouse, Some("radio"), 0.5, 0.5).x, 50.);
        assert_eq!(
            split_link("NK68 Pro (2.4 GHz)"),
            ("NK68 Pro", Some(Link::Radio))
        );
        assert_eq!(split_link("Viper (2019)"), ("Viper (2019)", None));
        assert_ne!(model_key("Viper (Wired) #1"), model_key("Viper (Wired) #2"));
    }

    #[test]
    fn exact_assignments_survive_reloads_and_older_files_need_no_extra_field() {
        let mut layout = Layout::default();
        let mouse = Element::Mouse;
        layout.assign(mouse, "a", "Twin");
        let old = serde_json::to_value(&layout).unwrap();
        assert!(old["instances"][0].get("exact").is_none());
        let mut restored: Layout = serde_json::from_value(old).unwrap();
        assert_eq!(restored, layout);

        restored.assign_exact(mouse, "a", "Twin");
        restored.assign(mouse, "a", "Twin");
        let saved = serde_json::to_value(&restored).unwrap();
        assert_eq!(saved["instances"][0]["exact"], true);
        let mut layout: Layout = serde_json::from_value(saved).unwrap();
        layout.reconcile(mouse, &[("b", "Twin")]);
        assert_eq!(layout.slots(mouse).count(), 2);
        assert!(layout.includes(mouse, Some("a")));
        assert!(layout.includes(mouse, Some("b")));
    }

    #[test]
    fn reconcile_keeps_other_models_and_disconnected_twins() {
        let mouse = Element::Mouse;
        let mut layout = Layout::default();
        let pair = [("a", "Rival 5 #1"), ("b", "Rival 5 #2")];
        layout.reconcile(mouse, &pair);
        layout.reconcile(mouse, &[("a", "Rival 5")]);
        assert_eq!(layout.slots(mouse).count(), 2);
        layout.reconcile(mouse, &[("b", "Rival 5")]);
        assert_eq!(layout.slots(mouse).count(), 2);
        layout.reconcile(mouse, &[("c", "Logitech G502 HERO")]);
        assert_eq!(layout.slots(mouse).count(), 3);
        // Obie sztuki są podłączone, więc różnica nazw niczego nie scala.
        let mixed = [("c", "Logitech G502 HERO"), ("d", "G502 HERO Gaming Mouse")];
        layout.reconcile(mouse, &mixed);
        assert_eq!(layout.slots(mouse).count(), 4);
        layout.reconcile(mouse, &[]);
        assert_eq!(layout.slots(mouse).count(), 4);
    }

    #[test]
    fn saved_layout_keeps_the_old_key_and_mouse_coordinates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layout.json");
        let mut layout = Layout::default();
        layout.set_size(Element::Keyboard, 22.0, 5.0);
        layout.move_to(Element::Keyboard, 30.0, 25.0);
        layout.set_size(Element::Mouse, 4.0, 5.0);
        layout.move_to(Element::Mouse, 45.0, 25.0);
        layout.save_to(&path).unwrap();
        let loaded = read(&path).unwrap();
        assert_eq!(coords(loaded.keyboard(3.0, 2.0)), (22.0, 24.5));
        assert_eq!(coords(loaded.strip(Element::Mouse, 0.4)), (45.0, 24.5));
    }

    fn dated() -> Layout {
        let mut layout = Layout::default();
        for part in Element::ALL {
            let visible = layout.get(part).visible;
            *layout.get_mut(part.into()) = Placement {
                visible,
                ..part.dated()
            };
        }
        layout
    }

    fn reload(layout: &Layout) -> Layout {
        serde_json::from_slice(&layout.encoded().unwrap()).unwrap()
    }

    #[test]
    fn untouched_dated_layout_becomes_the_current_default() {
        let loaded = reload(&dated());
        assert_eq!(loaded, Layout::default());
        assert_eq!(reload(&loaded), loaded);
    }

    #[test]
    fn dated_sizes_are_corrected_without_moving_arranged_devices() {
        let mut layout = dated();
        layout.assign(Element::Mouse, "a", "Rival 5");
        layout.set_size(Element::Keyboard, 21.0, 7.0);
        layout.move_to(Element::Keyboard, 28.0, 25.0);
        layout.set_visible(Element::Monitor, false);
        let loaded = reload(&layout);
        assert_eq!(loaded.get(Element::Keyboard), layout.get(Element::Keyboard));
        let mouse = loaded.get(loaded.slots(Element::Mouse).next().unwrap());
        assert_eq!((mouse.width, mouse.height), Element::Mouse.size());
        assert_eq!((mouse.x, mouse.y), (45.0, 25.0));
        // Ukryty monitor może od razu wrócić na nowe miejsce.
        assert_eq!(
            loaded.get(Element::Monitor),
            Placement {
                visible: false,
                ..Element::Monitor.initial()
            }
        );
        for part in Element::ALL {
            assert!(loaded.get(part).valid(), "{part:?}");
        }
        assert_eq!(reload(&loaded), loaded);
    }

    #[test]
    fn sizes_chosen_on_a_current_layout_stay() {
        let mut layout = Layout::default();
        let (width, height) = (20.0, 10.0);
        layout.set_size(Element::Monitor, width, height);
        assert!(
            layout
                .get(Element::Monitor)
                .same_size(Element::Monitor.dated())
        );
        assert_eq!(reload(&layout), layout);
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
    fn only_visible_assigned_instances_participate() {
        let mut layout = Layout::default();
        assert!(layout.includes(Element::Mouse, Some("A")));
        assert!(!layout.includes(Element::Microphone, None));
        layout.assign(Element::Mouse, "A", "A");
        layout.assign(Element::Mouse, "B", "B");
        let slot = layout.instance_slot(Element::Mouse, Some("B"));
        layout.set_visible(slot, false);
        assert!(layout.includes(Element::Mouse, Some("A")));
        for id in [Some("B"), Some("C"), None] {
            assert!(!layout.includes(Element::Mouse, id));
        }
        layout.set_visible(slot, true);
        assert!(layout.includes(Element::Mouse, Some("B")));
    }

    #[test]
    fn visibility_does_not_change_physical_coordinates() {
        let mut layout = Layout::default();
        layout.set_size(Element::Mouse, 3.0, 5.0);
        layout.move_to(Element::Mouse, 45.0, 25.0);
        layout.move_to(Element::Strip, 30.0, 2.5);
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
    fn a_layout_from_before_controllers_still_loads_and_stays_readable_there() {
        let mut layout = Layout::default();
        layout.move_to(Element::Mouse, 45.0, 25.0);
        let names = |layout: &Layout| -> Vec<Value> {
            let file: Value = serde_json::from_slice(&layout.encoded().unwrap()).unwrap();
            let elements = file["elements"].as_array().unwrap();
            elements.iter().map(|e| e["element"].clone()).collect()
        };
        // Tyle wpisów, ile czyta poprzednia wersja, bez nieznanej jej nazwy.
        assert_eq!(names(&layout).len(), Element::ALL.len() - 1);
        assert!(!names(&layout).contains(&json!("gamepad")));
        assert_eq!(reload(&layout), layout);
        layout.set_visible(Element::Gamepad, true);
        assert!(names(&layout).contains(&json!("gamepad")));
        assert_eq!(reload(&layout), layout);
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
    fn cached_geometry_refreshes_group_effects_when_the_main_profile_stays_the_same() {
        use crate::config::Rgb;
        use crate::desk::{SyncFrame, SyncMode};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layout.json");
        let mut cache = LayoutCache {
            path: Some(path.clone()),
            ..Default::default()
        };
        let main = SyncProfile {
            mode: SyncMode::Solid,
            enabled: true,
            brightness: 1.,
            ..Default::default()
        };
        let start = Instant::now();
        for (i, color) in [Rgb(1, 2, 3), Rgb(100, 200, 150)].into_iter().enumerate() {
            let mut projected = Layout::default();
            projected.assign_effect(Element::Mouse.into(), 7, SyncProfile { color, ..main });
            projected.save_to(&path).unwrap();
            let layout = cache.at(start + REFRESH_INTERVAL * i as u32).clone();
            let frame = SyncFrame::new(main, layout, vec![], 0);
            assert_eq!(frame.color(Element::Mouse, 0.3), color);
            assert_eq!(frame.color(Element::Keyboard, 0.3), main.color);
        }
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
