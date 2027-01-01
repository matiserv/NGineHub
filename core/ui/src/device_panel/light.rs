//! Światła jednego urządzenia: zapisany wygląd i kolory widoczne na rysunku.

use std::{
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use ngine_core::{
    config::Rgb,
    desk::{ProfileCache, SyncMode, SyncProfile},
    device::LightZone,
    keys::Key,
    layout::{Element, Layout, LayoutCache},
    lights::{self, Look, LooksCache, Renderer, Shape, Spot},
    live::{self, Frame},
};

use super::{Device, Lights};
use crate::artwork::Artwork;

const QUIET: Duration = Duration::from_millis(120);
const PROGRESS: Duration = Duration::from_millis(450);
const RETRY: Duration = Duration::from_secs(1);
const CHECK_LOOK: Duration = Duration::from_millis(250);

/// W trakcie ruchu pośrednie wartości przydają się sterownikom na żywo.
/// Na sprzęcie zapisującym każdą zmianę do pamięci czekamy na koniec ruchu.
struct Edits {
    first: Instant,
    last: Instant,
}

impl Edits {
    fn ready(&self, now: Instant, still: bool) -> bool {
        now.duration_since(self.last) >= QUIET
            || (!still && now.duration_since(self.first) >= PROGRESS)
    }
}

/// Skąd pochodzą kolory na rysunku.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    /// Dokładnie te kolory dostaje teraz urządzenie.
    Live,
    /// Studio steruje urządzeniem, ale nie ma jeszcze opublikowanej klatki.
    Unavailable,
    /// Sterownik jeszcze nic nie wysłał, więc strona liczy efekt sama.
    Simulated,
    /// Urządzenie pokazuje efekt ze swojej pamięci.
    Alone,
}

pub(super) struct Light {
    pub outputs: crate::rgb_outputs::Map,
    disabled: Vec<bool>,
    output_settings: std::sync::Arc<lights::outputs::Settings>,
    /// Wspólny klucz zapisu i klatek na żywo.
    pub key: String,
    pub element: Element,
    pub lights: Option<Lights>,
    /// Położenie klawiszy, gdy program nie steruje ich diodami.
    keyboard: Option<Shape>,
    pub look: Look,
    pub source: Source,
    pub frame: Frame,
    next_frame: Frame,
    live: live::Reader,
    pub board_keys: Vec<crate::stage::Placed>,
    key_colors: Vec<Option<Rgb>>,
    key_zones: Vec<Vec<usize>>,
    pub brush: Rgb,
    /// Otwarta strefa płyty i strona w siatce diod.
    pub zone_detail: Option<(usize, usize)>,
    pub zone_map: lights::zone_map::Map,
    pub erasing: bool,
    history: std::collections::VecDeque<Look>,
    stroke: bool,
    recorded: bool,
    preview_until: Option<Instant>,
    pub save_failed: bool,
    /// Kolory nadaje wspólne RGB, więc własny efekt czeka.
    pub is_shared: bool,
    /// Przypisanie warstwy Studio, niezależne od lokalnego podglądu.
    pub game: Option<SyncProfile>,
    /// Świadomy wybór podglądu szkicu, gdy na diody wysyła Studio.
    pub local_preview: bool,
    pub map_preview: Option<crate::studio::Target>,
    /// Czy wspólne RGB w ogóle wysyła kolory temu urządzeniu.
    pub joins_desk: bool,
    /// Zapis, o którym strona jeszcze nie powiadomiła sterowników.
    pub just_saved: bool,
    instance: String,
    profile: ProfileCache,
    layout: LayoutCache,
    renderer: Renderer,
    simulating: bool,
    dirty: Option<Edits>,
    writer: Option<JoinHandle<bool>>,
    retry_at: Instant,
    repaint: bool,
    checked: Instant,
    file: LooksCache,
    /// Ostatni wygląd odczytany z pliku.
    seen: Look,
}

pub(super) fn key(device: &Device) -> String {
    lights::key(device.kind.art(), &device.instance)
}

/// Strefa bez nazwy ma numer od 1.
pub(super) fn zone_name(index: usize, spot: &Spot) -> LightZone {
    spot.name
        .unwrap_or(LightZone::Extra((index + 1).min(255) as u8))
}

/// Sprzęt PC bez identyfikatora egzemplarza ma klucz zapisu
/// „marka:model@magistrala”, lecz na mapie pozostaje we wspólnej pozycji.
fn map_instance(element: Element, instance: &str) -> Option<&str> {
    let dedicated = matches!(element, Element::Motherboard | Element::Gpu | Element::Ram)
        && instance
            .split_once(':')
            .is_some_and(|(_, rest)| rest.contains('@'));
    (!dedicated).then_some(instance)
}

fn assigned_profile(
    master: SyncProfile,
    layout: &Layout,
    element: Element,
    instance: &str,
) -> Option<SyncProfile> {
    let id = map_instance(element, instance);
    layout
        .includes(element, id)
        .then(|| layout.effect_for(element, id).copied().unwrap_or(master))
}

impl Light {
    pub fn new(device: &Device) -> Self {
        let key = key(device);
        let mut file = LooksCache::default();
        let look = file.get(&key);
        let now = Instant::now();
        let mut light = Self {
            outputs: Default::default(),
            disabled: Vec::new(),
            output_settings: Default::default(),
            seen: look.clone(),
            look,
            file,
            live: live::Reader::new(&key),
            key,
            element: device.kind.art(),
            lights: None,
            keyboard: None,
            source: Source::Alone,
            frame: Frame::default(),
            next_frame: Frame::default(),
            board_keys: Vec::new(),
            key_colors: Vec::new(),
            key_zones: Vec::new(),
            brush: Rgb(255, 60, 0),
            zone_detail: None,
            zone_map: Vec::new(),
            erasing: false,
            history: Default::default(),
            stroke: false,
            recorded: false,
            preview_until: None,
            save_failed: false,
            is_shared: false,
            game: None,
            local_preview: false,
            map_preview: None,
            joins_desk: true,
            just_saved: false,
            instance: device.instance.clone(),
            profile: ProfileCache::default(),
            layout: LayoutCache::default(),
            renderer: Renderer::default(),
            simulating: false,
            dirty: None,
            writer: None,
            retry_at: now,
            repaint: true,
            checked: now,
        };
        light.set_device(device);
        light
    }

    pub fn set_device(&mut self, device: &Device) {
        let connection = device.connection.as_ref();
        let keyboard = connection.and_then(|connection| connection.keyboard_shape());
        if self.keyboard != keyboard {
            self.keyboard = keyboard;
            self.place_keys();
        }
        self.set_lights(device.lights.clone());
    }

    /// Mapa diod ma pierwszeństwo, bo opisuje konkretny egzemplarz.
    fn place_keys(&mut self) {
        if self.element == Element::Keyboard {
            let lights = self.lights.as_ref().map(|lights| &lights.shape);
            self.board_keys = crate::stage::board_layout(lights.or(self.keyboard.as_ref()));
        }
    }

    /// Układ fizyczny zmienia się przy wykryciu sprzętu, nie co klatkę.
    pub fn set_lights(&mut self, lights: Option<Lights>) {
        if self.lights == lights {
            return;
        }
        self.lights = lights;
        self.repaint = true;
        self.place_keys();
        if self.element == Element::Keyboard {
            let shape = self.lights.as_ref().map(|lights| &lights.shape);
            self.key_colors.resize(256, None);
            self.key_zones.clear();
            if let Some(shape) = shape.filter(|shape| !shape.spots().is_empty()) {
                self.key_zones.resize_with(256, Vec::new);
                if shape.spots().iter().any(|spot| spot.key.is_some()) {
                    for (i, spot) in shape.spots().iter().enumerate() {
                        if let Some(hid) = spot.key {
                            self.key_zones[usize::from(hid)].push(i);
                        }
                    }
                } else {
                    for key in &ngine_core::keys::KEYS {
                        self.key_zones[usize::from(key.hid)] = shape.spots_of(key);
                    }
                }
            }
        }
    }

    /// Keep the full controller layout even when some outputs are hidden.
    pub fn set_outputs(&mut self, map: crate::rgb_outputs::Map) {
        self.repaint = true;
        if self.outputs != map {
            self.history.clear();
            self.zone_detail = None;
        }
        self.outputs = map;
        self.update_outputs(lights::outputs::current());
    }

    fn update_outputs(&mut self, settings: std::sync::Arc<lights::outputs::Settings>) {
        let count = self.lights.as_ref().map_or(0, |l| l.shape.spots().len());
        self.disabled = self.outputs.hidden(&settings, &self.key, count);
        self.output_settings = settings;
    }

    pub fn visible(&self, n: usize) -> bool {
        !self.disabled.get(n).copied().unwrap_or(false)
    }

    pub fn has_hidden_outputs(&self) -> bool {
        self.disabled.contains(&true)
    }

    pub fn position(&self, n: usize, spot: &Spot) -> (f32, f32) {
        if self.outputs.logo == Some(n) {
            (0.39, 0.845)
        } else {
            (spot.x, spot.y)
        }
    }

    pub fn has_editor(&self) -> bool {
        self.lights.is_some()
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Look)) {
        // Formularz zmienia tylko efekt. Nie kopiujemy ręcznie pomalowanych
        // klawiszy i setek stref przy każdym ruchu suwaka.
        let before = self.look.lighting.clone();
        change(&mut self.look);
        if self.look.lighting != before {
            self.changed();
        }
    }

    fn changed(&mut self) {
        self.local_preview = self.is_shared && self.look.is_ours();
        self.queue_edit();
    }

    fn queue_edit(&mut self) {
        let now = Instant::now();
        self.dirty
            .get_or_insert(Edits {
                first: now,
                last: now,
            })
            .last = now;
        self.repaint = true;
    }

    pub fn pending(&self) -> bool {
        self.dirty.is_some() || self.writer.is_some()
    }

    pub fn begin_stroke(&mut self) {
        self.stroke = true;
        self.recorded = false;
    }

    pub fn end_stroke(&mut self) {
        self.stroke = false;
    }
    pub fn painting(&self) -> bool {
        self.stroke
    }
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn undo(&mut self) {
        self.end_stroke();
        if let Some(previous) = self.history.pop_back() {
            self.look.keys = previous.keys;
            self.look.zones = previous.zones;
            self.changed();
            self.preview_until = Some(Instant::now() + Duration::from_millis(650));
        }
    }

    fn paint(&mut self, edit: impl FnOnce(&mut Look)) {
        let before = self.look.clone();
        edit(&mut self.look);
        if self.look == before {
            return;
        }
        if !self.stroke || !self.recorded {
            if self.history.len() == 24 {
                self.history.pop_front();
            }
            self.history.push_back(before);
            self.recorded = true;
        }
        self.changed();
        self.preview_until = Some(Instant::now() + Duration::from_millis(650));
    }

    pub fn clear(&mut self) {
        let disabled = self.disabled.clone();
        self.paint(|look| {
            look.keys.clear();
            look.zones
                .retain(|n, _| disabled.get(*n as usize) == Some(&true));
        });
    }

    pub fn fill_visible(&mut self) {
        let count = self.lights.as_ref().map_or(0, |l| l.shape.spots().len());
        let disabled = self.disabled.clone();
        let colour = (!self.erasing).then_some(self.brush);
        self.paint(|look| {
            for i in 0..count.min(u16::MAX as usize + 1) {
                if disabled.get(i) == Some(&true) {
                    continue;
                }
                match colour {
                    Some(rgb) => look.zones.insert(i as u16, rgb),
                    None => look.zones.remove(&(i as u16)),
                };
            }
        });
    }

    fn finished(&mut self, success: bool) {
        self.save_failed = !success;
        if success {
            self.just_saved = true;
        } else {
            self.retry_at = Instant::now() + RETRY;
            // Ponawiamy najnowszy szkic, również po kolejnej zmianie w trakcie zapisu.
            if self.dirty.is_none() {
                self.queue_edit();
            }
        }
    }

    /// Na raz trwa najwyżej jeden zapis na urządzenie. Blokada pliku,
    /// serializacja i podmiana pliku nie zatrzymują zdarzeń okna.
    pub fn poll_save(&mut self, flush: bool) -> bool {
        self.poll_save_with(flush, lights::save)
    }

    fn poll_save_with(
        &mut self,
        flush: bool,
        store: impl FnOnce(&str, &Look) -> std::io::Result<()> + Send + 'static,
    ) -> bool {
        let failed = self.save_failed;
        if self.writer.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(writer) = self.writer.take()
        {
            self.finished(writer.join().unwrap_or(false));
        }
        let now = Instant::now();
        let still = self.lights.as_ref().is_some_and(|lights| lights.still);
        if self.writer.is_none()
            && now >= self.retry_at
            && self
                .dirty
                .as_ref()
                .is_some_and(|edit| flush || edit.ready(now, still))
        {
            self.look.align_zones(&self.zone_map);
            let key = self.key.clone();
            let look = self.look.clone();
            match thread::Builder::new()
                .name("rgb-save".into())
                .spawn(move || store(&key, &look).is_ok())
            {
                Ok(writer) => {
                    self.dirty = None;
                    self.writer = Some(writer);
                }
                Err(_) => self.finished(false),
            }
        }
        failed != self.save_failed
    }

    /// Zamknięcie panelu to ostatnia możliwość zapisania końcowej wartości.
    /// Starszy zapis musi się zakończyć przed ostatnim.
    pub fn save(&mut self) {
        self.save_with(lights::save);
    }

    fn save_with(&mut self, store: impl FnOnce(&str, &Look) -> std::io::Result<()>) {
        if let Some(writer) = self.writer.take() {
            self.finished(writer.join().unwrap_or(false));
        }
        if self.dirty.is_some() {
            self.look.align_zones(&self.zone_map);
            let success = store(&self.key, &self.look).is_ok();
            if success {
                self.dirty = None;
            }
            self.finished(success);
        }
    }

    /// Zmiana w formularzu jest widoczna przy najbliższym rysowaniu okna,
    /// nawet jeśli zegar nieruchomego podglądu jeszcze śpi.
    pub fn preview_edits(&mut self, gallery: bool) {
        let preview = self.previewing(gallery);
        let switched = self.is_shared && preview != (self.source == Source::Simulated);
        if switched || (self.repaint && self.pending()) {
            self.update_frame(preview);
        }
    }

    fn previewing(&self, gallery: bool) -> bool {
        if !gallery || !self.look.is_ours() {
            return false;
        }
        if self.is_shared {
            return self.local_preview;
        }
        self.pending() || self.preview_until.is_some_and(|t| t > Instant::now())
    }

    /// Stan profilu musi pozostać aktualny również po przewinięciu rysunku.
    pub fn refresh_settings(&mut self) -> bool {
        let mut updated = false;
        // Sterownik przenosi wygląd ze starszej wersji dopiero po wykryciu
        // sprzętu, czasem już po otwarciu strony.
        if !self.pending() && self.checked.elapsed() >= CHECK_LOOK {
            self.checked = Instant::now();
            let written = self.file.current().get(&self.key);
            if let Some(written) = written.filter(|written| **written != self.seen) {
                self.seen = written.clone();
                let mut next = written.clone();
                next.align_zones(&self.zone_map);
                if self.look.keys != next.keys || self.look.zones != next.zones {
                    self.history.clear();
                }
                if self.look != next {
                    self.look = next;
                    self.repaint = true;
                    updated = true;
                }
            }
        }
        let shared = self.shared_profile();
        let is_shared = shared.is_some();
        let game = shared.filter(|p| p.mode == SyncMode::Game);
        if self.game != game {
            self.game = game;
            updated = true;
        }
        let settings = lights::outputs::current();
        let reload = !std::sync::Arc::ptr_eq(&self.output_settings, &settings);
        if reload {
            self.update_outputs(settings);
            self.repaint = true;
        }
        if self.is_shared != is_shared {
            self.local_preview = false;
            self.map_preview = None;
            self.is_shared = is_shared;
            updated = true;
        }
        updated || reload
    }

    pub fn step(&mut self, gallery: bool) -> bool {
        self.update_frame(self.previewing(gallery))
    }

    /// Ostatni klient reaktywnego efektu zwalnia nasłuch Raw Input.
    /// Bufory i ostatnia klatka zostają na czas przewijania.
    pub fn suspend(&mut self) {
        if std::mem::take(&mut self.simulating) {
            self.renderer.step(std::iter::empty());
        }
    }

    fn update_frame(&mut self, preview: bool) -> bool {
        let Some(source) = self.colours(preview) else {
            return false;
        };
        for (off, color) in self.disabled.iter().zip(&mut self.next_frame.zones) {
            if *off {
                *color = Rgb(0, 0, 0);
            }
        }
        let changed = source != self.source || self.next_frame != self.frame;
        if (changed || self.repaint) && !self.key_colors.is_empty() {
            self.key_colors.fill(None);
            for &(hid, color) in &self.next_frame.keys {
                // Frame::key przy powtórzonym kodzie zwraca pierwszy kolor.
                self.key_colors[usize::from(hid)].get_or_insert(color);
            }
        }
        self.repaint = false;
        if source != Source::Simulated {
            self.suspend();
        }
        self.source = source;
        std::mem::swap(&mut self.frame, &mut self.next_frame);
        changed
    }

    fn shared_profile(&mut self) -> Option<SyncProfile> {
        if self.lights.is_none() || !self.joins_desk {
            return None;
        }
        let profile = self.profile.current();
        let takes_part = profile.pc || !crate::sync::is_built_in(self.element);
        if !profile.enabled || !takes_part {
            return None;
        }
        assigned_profile(profile, self.layout.current(), self.element, &self.instance)
    }

    pub fn shared_layout(&self) -> &Layout {
        self.layout.snapshot()
    }

    fn colours(&mut self, preview: bool) -> Option<Source> {
        if !preview {
            if self.live.read_into(&mut self.next_frame) {
                return Some(Source::Live);
            }
            if self.is_shared {
                return Some(Source::Unavailable);
            }
        }
        if self.source == Source::Simulated
            && !self.repaint
            && !lights::is_moving(&self.look.lighting)
        {
            return None;
        }
        if let Some(lights) = self.lights.as_ref().filter(|_| self.look.is_ours()) {
            self.renderer.step(std::iter::once(&self.look.lighting));
            self.simulating = true;
            if self.renderer.paint_into_for(
                self.element,
                Some(&self.instance),
                &lights.shape,
                &self.look,
                &mut self.next_frame,
            ) {
                return Some(Source::Simulated);
            }
        }
        self.next_frame.keys.clear();
        self.next_frame.zones.clear();
        Some(Source::Alone)
    }

    /// Światła do narysowania na urządzeniu innym niż klawiatura z diodą pod
    /// każdym klawiszem.
    pub fn spots(&self, artwork: Option<&Artwork>) -> Vec<((f32, f32), Rgb)> {
        let Some(lights) = &self.lights else {
            return Vec::new();
        };
        lights
            .shape
            .spots()
            .iter()
            .enumerate()
            .zip(&self.frame.zones)
            .filter(|((n, _), _)| self.visible(*n) && self.outputs.logo != Some(*n))
            .map(|((n, spot), colour)| {
                let own = artwork.and_then(|artwork| artwork.zone(zone_name(n, spot)));
                let place = own.map_or(self.position(n, spot), |place| (place.x, place.y));
                (place, *colour)
            })
            .collect()
    }

    // A zoned keyboard changes an entire section on a single click.
    pub fn board_groups(&self) -> Option<&[Spot]> {
        self.lights.as_ref().and_then(|l| match &l.shape {
            Shape::Board { spots, .. }
                if (1..=12).contains(&spots.len()) && spots.iter().all(|s| s.key.is_none()) =>
            {
                Some(spots.as_ref())
            }
            _ => None,
        })
    }

    /// Kolor klawisza: własna dioda albo najbliższa strefa klawiatury.
    pub fn on_key(&self, key: &Key) -> Option<Rgb> {
        let hid = usize::from(key.hid);
        self.key_colors.get(hid).copied().flatten().or_else(|| {
            let zone = *self.key_zones.get(hid)?.first()?;
            self.frame.zones.get(zone).copied()
        })
    }

    /// Klawiatura bez diody pod każdym klawiszem maluje całą jego strefę.
    pub fn paint_key(&mut self, key: &Key) {
        let zones = match self.lights.as_ref().map(|lights| &lights.shape) {
            None => return,
            Some(Shape::Keys { .. }) => None,
            Some(shape) => Some(shape.spots_of(key)),
        };
        let colour = (!self.erasing).then_some(self.brush);
        match zones {
            Some(zones) => {
                for zone in zones {
                    self.paint_zone(zone as u16);
                }
            }
            None => self.paint(|look| {
                match colour {
                    Some(colour) => look.keys.insert(key.hid, colour),
                    None => look.keys.remove(&key.hid),
                };
            }),
        }
    }

    pub fn is_painted(&self, key: &Key) -> bool {
        self.look.keys.contains_key(&key.hid)
            || self
                .key_zones
                .get(usize::from(key.hid))
                .is_some_and(|zones| {
                    zones
                        .iter()
                        .any(|zone| self.look.zones.contains_key(&(*zone as u16)))
                })
    }

    /// Diody bez klawisza, np. pasek pod klawiaturą, gdy pozostałe go mają.
    pub fn loose_zones(&self) -> Vec<usize> {
        let spots = self
            .lights
            .as_ref()
            .map_or(&[][..], |lights| lights.shape.spots());
        if spots.iter().all(|spot| spot.key.is_none()) {
            return Vec::new();
        }
        (0..spots.len())
            .filter(|n| spots[*n].key.is_none() && self.visible(*n))
            .collect()
    }

    pub fn paint_zone(&mut self, zone: u16) {
        self.paint_range(zone as usize, 1);
    }

    /// Jedna zmiana i jeden zapis także dla całego złącza ARGB.
    pub(super) fn paint_range(&mut self, start: usize, count: usize) {
        let Some(end) = start.checked_add(count) else {
            return;
        };
        if count == 0
            || end > u16::MAX as usize + 1
            || (start..end).any(|n| !self.visible(n))
            || !self
                .lights
                .as_ref()
                .is_some_and(|lights| end <= lights.shape.spots().len())
        {
            return;
        }
        let colour = (!self.erasing).then_some(self.brush);
        self.paint(|look| {
            for index in start..end {
                match colour {
                    Some(colour) => look.zones.insert(index as u16, colour),
                    None => look.zones.remove(&(index as u16)),
                };
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::{config::Effect, game};

    #[test]
    fn shared_game_banner_uses_the_group_assignment_only_on_the_right_instance() {
        let master = SyncProfile {
            enabled: true,
            mode: SyncMode::Game,
            ..Default::default()
        };
        let mut layout = Layout::default();
        let mouse = Element::Mouse;
        for id in ["A", "B", "C"] {
            layout.assign(mouse, id, "Rival 5");
        }
        let slots: Vec<_> = layout.slots(mouse).collect();
        let mut library = ngine_core::desk::studio::Library::new(master, layout);
        let group = library.add_group("A").unwrap();
        let inherit = library.add_group("B").unwrap();
        library.toggle_group(group);
        library.toggle_group(inherit);
        library.toggle_member(group, slots[0]);
        library.toggle_member(inherit, slots[1]);
        let own = SyncProfile {
            enabled: false,
            game_source: game::Source::Chroma,
            game_view: game::View::Lighting,
            ..master
        };
        library.active_mut().effects.insert(group, own);
        let output = library.effective_layout();
        assert_eq!(assigned_profile(master, &output, mouse, "A"), Some(own));
        assert_eq!(assigned_profile(master, &output, mouse, "B"), Some(master));
        assert_eq!(assigned_profile(master, &output, mouse, "C"), None);
    }

    #[test]
    fn dedicated_and_sdk_previews_use_the_same_slots_as_their_outputs() {
        let part = Element::Gpu;
        let sdk = "1234567890abcdef1234567890abcdef";
        let mut layout = ngine_core::layout::Layout::default();
        layout.assign_exact(part, sdk, "Second");
        layout.set_visible(part, false);
        assert!(layout.includes(part, map_instance(part, sdk)));
        assert!(!layout.includes(part, map_instance(part, "asus:gpu@pci")));
        assert!(!layout.includes(part, map_instance(part, "another")));
        assert_eq!(
            map_instance(Element::Mouse, "brand:device@usb"),
            Some("brand:device@usb")
        );
    }

    fn strip() -> Light {
        let mut light = Light::new(&Device {
            kind: crate::DeviceKind::Gpu,
            name: "Test".into(),
            instance: "preview-test-strip".into(),
            connection: None,
            note: String::new(),
            lights: Some(Shape::line(Element::Gpu, 5).into()),
        });
        light.look = Look::default();
        light.joins_desk = false;
        light
    }

    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn mouse_preview_switches_between_live_and_local_without_stale_zones() {
        let mut light = Light::new(&Device {
            kind: crate::DeviceKind::Mouse,
            name: "Rival 5".into(),
            instance: format!("preview-mouse-{}", std::process::id()),
            connection: None,
            note: String::new(),
            lights: Some(Shape::line(Element::Mouse, 10).into()),
        });
        light.look = Look::default();
        light.look.lighting.effect = Effect::Solid;
        light.look.lighting.brightness = 1.;
        light.look.lighting.color = Rgb(7, 8, 9);
        assert!(light.step(false));
        assert_eq!(light.frame.zones, [Rgb(7, 8, 9); 10]);
        let mut device = live::Publisher::try_new(&light.key).unwrap();
        let frame = Frame {
            zones: vec![Rgb(1, 2, 3); 10],
            ..Default::default()
        };
        assert!(device.publish(&frame));
        assert!(light.step(false));
        assert_eq!(light.source, Source::Live);
        assert_eq!(light.frame, frame);
        assert!(!light.step(false));
        drop(device);
        assert!(light.step(false));
        assert_eq!(light.source, Source::Simulated);
        assert_eq!(light.frame.zones, [Rgb(7, 8, 9); 10]);
        light.is_shared = true;
        assert!(light.step(false));
        assert_eq!(light.source, Source::Unavailable);
        assert!(light.frame.is_empty());
    }

    #[test]
    fn suspended_preview_keeps_the_last_frame_until_it_is_visible_again() {
        let mut light = strip();
        light.change(|look| look.lighting.effect = Effect::Rainbow);
        light.step(true);
        assert!(light.simulating);
        let last = light.frame.clone();
        light.suspend();
        assert!(!light.simulating);
        light.refresh_settings();
        assert_eq!(light.frame, last);
        assert!(!light.simulating);
        light.step(true);
        assert!(light.simulating);
    }

    #[test]
    fn static_preview_reuses_the_frame_until_the_next_change() {
        let mut light = strip();
        light.set_outputs(Default::default());
        light.change(|look| look.lighting.effect = Effect::Solid);
        light.preview_edits(true);
        assert_eq!(light.source, Source::Simulated);
        let first = light.frame.clone();
        assert!(light.colours(true).is_none());
        assert!(!light.step(true));
        light.change(|look| look.lighting.color = Rgb(7, 8, 9));
        light.preview_edits(true);
        assert_ne!(light.frame, first);
        assert!(light.colours(true).is_none());
    }

    #[test]
    fn shared_live_choice_overrides_edit_and_paint_previews() {
        let mut light = strip();
        light.is_shared = true;
        light.look.lighting.effect = Effect::Solid;
        assert!(!light.previewing(true));
        light.change(|look| look.lighting.color = Rgb(7, 8, 9));
        assert!(light.previewing(true));
        assert!(!light.previewing(false));
        light.preview_edits(true);
        assert_eq!(light.source, Source::Simulated);
        light.paint_zone(1);
        assert!(light.preview_until.is_some());
        light.local_preview = false;
        assert!(!light.previewing(true));
        light.preview_edits(true);
        assert_eq!(light.source, Source::Unavailable);
        assert!(light.frame.is_empty());
        light.dirty = None;
        light.finished(false);
        assert!(!light.previewing(true));
    }

    #[test]
    fn keyboard_index_follows_direct_keys_then_the_new_zone_layout() {
        use ngine_core::{keys::KEYS, lights::Board};
        let mut light = Light::new(&Device {
            kind: crate::DeviceKind::Keyboard,
            name: "Test".into(),
            instance: "preview-test-keys".into(),
            connection: None,
            note: String::new(),
            lights: Some(Shape::Keys { full: true }.into()),
        });
        light.look = Look::default();
        light.change(|look| look.lighting.effect = Effect::Solid);
        light.preview_edits(true);
        assert_eq!(light.board_keys.len(), KEYS.len());
        for key in &KEYS {
            assert_eq!(light.on_key(key), light.frame.key(key.hid));
        }
        let a = &KEYS[0];
        let b = &KEYS[1];
        let shape = Shape::board(
            Board::FULL,
            [
                Spot::new(0.1, 0.1).under(b.hid),
                Spot::new(0.4, 0.1).under(a.hid),
                Spot::new(0.5, 0.1).under(a.hid),
            ],
        );
        light.set_lights(Some(shape.into()));
        light.paint_zone(2);
        light.preview_edits(true);
        assert_eq!(light.board_keys.len(), 2);
        assert!(light.is_painted(a));
        assert!(!light.is_painted(b));
        assert_eq!(light.on_key(a), Some(light.frame.zones[1]));
        assert_eq!(light.on_key(b), Some(light.frame.zones[0]));
        assert_eq!(light.on_key(&KEYS[2]), None);
    }

    #[test]
    fn a_keyboard_without_our_lights_still_shows_its_own_keys() {
        use ngine_core::{
            device::{Connection, Error, Settings},
            lights::{Board, form::Form},
        };
        struct Onboard(Option<Shape>);
        impl Connection for Onboard {
            fn keyboard_shape(&self) -> Option<Shape> {
                self.0.clone()
            }
            fn read(&self) -> Result<Settings, Error> {
                unreachable!()
            }
            fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
                unreachable!()
            }
        }
        let device = |shape, lights: Option<Shape>| Device {
            kind: crate::DeviceKind::Keyboard,
            name: "Test".into(),
            instance: "preview-test-onboard".into(),
            connection: Some(std::sync::Arc::new(Onboard(shape))),
            note: String::new(),
            lights: lights.map(Into::into),
        };
        let keys = |light: &Light| -> Vec<u8> {
            light
                .board_keys
                .iter()
                .map(|placed| placed.key.hid)
                .collect()
        };
        // ISO: Enter i dodatkowy klawisz obok niego mają tę samą lewą krawędź.
        let own = Form::Tenkeyless.shape([0x29, 0x3a, 0x46, 0x28, 0x32, 0x65]);
        let mut light = Light::new(&device(Some(own.clone()), None));
        assert_eq!(keys(&light), [0x29, 0x3a, 0x46, 0x32, 0x28, 0x65]);
        assert!(light.lights.is_none());
        assert_eq!(light.on_key(light.board_keys[0].key), None);
        assert!(light.loose_zones().is_empty());
        // Mapa diod zastępuje opis obudowy, a po utracie sterowania on wraca.
        let led = Shape::board(Board::FULL, [Spot::new(0.1, 0.1).under(4)]);
        light.set_device(&device(Some(own.clone()), Some(led)));
        assert_eq!(keys(&light), [4]);
        light.set_device(&device(Some(own), None));
        assert_eq!(keys(&light).len(), 6);
        light.set_device(&device(None, None));
        assert!(light.board_keys.is_empty());
    }

    #[test]
    fn continuous_edits_only_publish_intermediate_changes_to_live_outputs() {
        let first = Instant::now();
        let last = first + PROGRESS - Duration::from_millis(10);
        let edits = Edits { first, last };
        assert!(!edits.ready(last, false));
        assert!(edits.ready(first + PROGRESS, false));
        assert!(!edits.ready(first + PROGRESS, true));
        assert!(edits.ready(last + QUIET, true));
    }

    #[test]
    fn closing_during_a_slow_write_persists_the_last_edit_in_order() {
        use std::sync::mpsc::channel;
        let mut light = strip();
        let (resume, wait) = channel();
        let (send, received) = channel();
        let first = send.clone();
        light.change(|look| look.lighting.brightness = 0.1);
        light.poll_save_with(true, move |_, look| {
            wait.recv().unwrap();
            first.send(look.lighting.brightness).unwrap();
            Ok(())
        });
        light.change(|look| look.lighting.brightness = 0.2);
        light.poll_save_with(true, |_, _| panic!("two writers for one panel"));
        light.change(|look| look.lighting.brightness = 0.3);
        resume.send(()).unwrap();
        light.save_with(|_, look| {
            send.send(look.lighting.brightness).unwrap();
            Ok(())
        });
        assert_eq!(received.try_iter().collect::<Vec<_>>(), [0.1, 0.3]);
        assert!(!light.pending());
        assert!(!light.save_failed);
    }

    #[test]
    fn failed_writes_keep_the_draft_and_retry_the_latest_value() {
        let mut light = strip();
        light.change(|look| look.lighting.brightness = 0.2);
        light.poll_save_with(true, |_, _| Err(std::io::ErrorKind::WouldBlock.into()));
        light.save_with(|_, _| Err(std::io::ErrorKind::PermissionDenied.into()));
        assert!(light.save_failed && light.pending());
        light.change(|look| look.lighting.brightness = 0.4);
        light.save_with(|_, look| {
            assert_eq!(look.lighting.brightness, 0.4);
            Ok(())
        });
        assert!(light.just_saved);
        assert!(!light.save_failed && !light.pending());
    }

    #[test]
    fn strip_painting_and_undo_preserve_hidden_channels() {
        let mut light = strip();
        light.disabled = vec![true, true, true, true, false];
        light.outputs.logo = Some(4);
        light.look.zones.insert(0, Rgb(1, 2, 3));
        light.paint_zone(0);
        assert!(!light.can_undo());
        light.fill_visible();
        assert_eq!(light.look.zones.len(), 2);
        assert_eq!(light.look.zones[&4], light.brush);
        light.clear();
        assert_eq!(light.look.zones[&0], Rgb(1, 2, 3));
        assert_eq!(light.look.zones.len(), 1);
        light.undo();
        light.undo();
        assert!(!light.look.zones.contains_key(&4));
        light.disabled.fill(false);
        light.begin_stroke();
        light.paint_zone(1);
        light.paint_zone(4);
        light.end_stroke();
        assert_eq!(light.look.zones.len(), 3);
        light.undo();
        assert_eq!(light.look.zones.len(), 1);
        assert!(!light.can_undo());
    }
}
