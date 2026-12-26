//! Światła jednego urządzenia: zapisany wygląd i kolory widoczne na rysunku.

use std::time::{Duration, Instant};

use ngine_core::{
    config::Rgb,
    desk::ProfileCache,
    device::LightZone,
    keys::Key,
    layout::{Element, LayoutCache},
    lights::{self, Board, Look, LooksCache, Renderer, Shape, Spot},
    live::{self, Frame},
};

use super::{Device, Lights};
use crate::{artwork::Artwork, lighting::Samples};

/// Przeciąganie suwaka zmienia wygląd co klatkę, a plik zapisujemy rzadziej.
const BETWEEN_SAVES: Duration = Duration::from_millis(150);

/// Skąd pochodzą kolory na rysunku.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    /// Dokładnie te kolory dostaje teraz urządzenie.
    Live,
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
    pub look: Look,
    pub source: Source,
    pub frame: Frame,
    pub samples: Samples,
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
    /// Czy wspólne RGB w ogóle wysyła kolory temu urządzeniu.
    pub joins_desk: bool,
    /// Zapis, o którym strona jeszcze nie powiadomiła sterowników.
    pub just_saved: bool,
    instance: String,
    profile: ProfileCache,
    layout: LayoutCache,
    renderer: Renderer,
    dirty: bool,
    saved: Instant,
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

impl Light {
    pub fn new(device: &Device) -> Self {
        let key = key(device);
        let look = lights::load(&key).unwrap_or_default();
        Self {
            outputs: Default::default(),
            disabled: Vec::new(),
            output_settings: Default::default(),
            seen: look.clone(),
            look,
            file: LooksCache::default(),
            key,
            element: device.kind.art(),
            lights: device.lights.clone(),
            source: Source::Alone,
            frame: Frame::default(),
            samples: Samples::default(),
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
            joins_desk: true,
            just_saved: false,
            instance: device.instance.clone(),
            profile: ProfileCache::default(),
            layout: LayoutCache::default(),
            renderer: Renderer::default(),
            dirty: false,
            saved: Instant::now(),
        }
    }

    /// Keep the full controller layout even when some outputs are hidden.
    pub fn set_outputs(&mut self, map: crate::rgb_outputs::Map) {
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
        let before = self.look.clone();
        change(&mut self.look);
        self.dirty |= self.look != before;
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
            self.dirty = true;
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
        self.dirty = true;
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

    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        self.saved = Instant::now();
        self.look.align_zones(&self.zone_map);
        self.save_failed = lights::save(&self.key, &self.look).is_err();
        self.just_saved = !self.save_failed;
        // Nieudany zapis ponawia następna klatka.
        self.dirty = self.save_failed;
    }

    /// Nowe kolory rysunku i próbek. Zwraca, czy jest co rysować.
    pub fn step(&mut self, gallery: bool) -> bool {
        if self.dirty && self.saved.elapsed() >= BETWEEN_SAVES {
            self.save();
        }
        if gallery {
            self.samples.step();
        }
        // Sterownik przenosi wygląd ze starszej wersji dopiero po wykryciu
        // sprzętu, czasem już po otwarciu strony.
        let written = self.file.current().get(&self.key);
        if let Some(written) = written.filter(|written| **written != self.seen) {
            self.seen = written.clone();
            if !self.dirty {
                let mut next = written.clone();
                next.align_zones(&self.zone_map);
                if self.look.keys != next.keys || self.look.zones != next.zones {
                    self.history.clear();
                }
                self.look = next;
            }
        }
        let is_shared = self.lights.is_some() && self.joins_desk && self.follows_desk();
        let settings = lights::outputs::current();
        let reload = !std::sync::Arc::ptr_eq(&self.output_settings, &settings);
        if reload {
            self.update_outputs(settings);
        }
        let preview = gallery
            && self.look.is_ours()
            && (is_shared || self.preview_until.is_some_and(|t| t > Instant::now()));
        let (source, mut frame) = self.colours(preview);
        for (off, color) in self.disabled.iter().zip(&mut frame.zones) {
            if *off {
                *color = Rgb(0, 0, 0);
            }
        }
        let changed = source != self.source || frame != self.frame || is_shared != self.is_shared;
        self.is_shared = is_shared;
        self.source = source;
        self.frame = frame;
        changed || gallery || reload
    }

    fn follows_desk(&mut self) -> bool {
        let profile = self.profile.current();
        let takes_part = profile.pc || !crate::sync::is_built_in(self.element);
        profile.enabled
            && takes_part
            && self
                .layout
                .current()
                .includes(self.element, Some(&self.instance))
    }

    fn colours(&mut self, preview: bool) -> (Source, Frame) {
        if !preview && let Some(frame) = live::latest(&self.key).filter(|frame| !frame.is_empty()) {
            return (Source::Live, frame);
        }
        let painted = self
            .lights
            .as_ref()
            .filter(|_| self.look.is_ours())
            .and_then(|lights| {
                self.renderer.step(std::iter::once(&self.look.lighting));
                self.renderer.paint(self.element, &lights.shape, &self.look)
            });
        painted.map_or((Source::Alone, Frame::default()), |frame| {
            (Source::Simulated, frame)
        })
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

    pub fn board(&self) -> Board {
        self.lights
            .as_ref()
            .map_or(Board::FULL, |lights| lights.shape.board_size())
    }

    /// Kolor klawisza: własna dioda albo najbliższa strefa klawiatury.
    pub fn on_key(&self, key: &Key) -> Option<Rgb> {
        self.frame.key(key.hid).or_else(|| {
            let zone = *self.lights.as_ref()?.shape.spots_of(key).first()?;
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
            || self.lights.as_ref().is_some_and(|lights| {
                let zones = lights.shape.spots_of(key);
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
    #[test]
    fn strip_painting_and_undo_preserve_hidden_channels() {
        let device = Device {
            kind: crate::DeviceKind::Gpu,
            name: "Test".into(),
            instance: "preview-test-strip".into(),
            connection: None,
            note: String::new(),
            lights: Some(Shape::line(Element::Gpu, 5).into()),
        };
        let mut light = Light::new(&device);
        light.disabled = vec![true, true, true, true, false];
        light.outputs.logo = Some(4);
        light.look = Look::default();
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
