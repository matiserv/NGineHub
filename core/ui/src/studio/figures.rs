//! Rysunki na mapie biurka. Podłączony model wygląda tu tak samo jak na swojej
//! stronie i ma swoje proporcje. Bez własnego rysunku dostaje ogólny.
use gpui::{
    AnyElement, App, Bounds, IntoElement, canvas, div, fill, point, prelude::*, px, rgb, size,
};
use ngine_core::{
    config::Rgb,
    desk::{self, SyncFrame},
    layout::{Element as Part, HEIGHT, Layout, Placement, Slot, WIDTH},
};

use crate::{
    artwork::{self, Artwork, Keys, Preview},
    device_art,
    widgets::*,
};

const FLOOR: u32 = 0x101216;
const CAP: Rgb = Rgb(41, 46, 55);
/// Tyle klawiszy mieści w szerz siatka, z której silniki biorą kolory.
const GRID: f32 = 22.;

/// Podświetlane urządzenia, które program teraz widzi. Mapa i listy pokazują
/// tylko je, pod nazwami modeli. Miejsca pozostałych czekają w pliku układu.
#[derive(Default)]
pub(crate) struct Models(Vec<Model>);

struct Model {
    part: Part,
    instance: Option<String>,
    name: String,
    artwork: Option<&'static Artwork>,
}

impl Models {
    pub(crate) fn connected(cx: &App) -> Self {
        let mut all: Vec<_> = cx
            .try_global::<crate::Inventory>()
            .into_iter()
            .flat_map(|inventory| inventory.lighting())
            .filter(|report| report.device.shared_rgb)
            .map(|report| {
                let device = &report.device;
                let instance = device.instance.as_deref();
                Model {
                    part: device.kind.art(),
                    instance: device.instance.clone(),
                    name: device.name.clone(),
                    artwork: artwork::choose(
                        report.entry.artwork,
                        device.kind,
                        &device.name,
                        instance,
                    ),
                }
            })
            .collect();
        // Pamięci, wentylatory i monitory zna dopiero sterownik podzespołów.
        let found = all.len();
        for part in controller_parts(cx) {
            if !all[..found].iter().any(|model| model.part == part.part) {
                all.push(part);
            }
        }
        Self(all)
    }

    fn matching<'a>(&'a self, layout: &'a Layout, slot: Slot) -> impl Iterator<Item = &'a Model> {
        let instance = layout.instance_id(slot);
        self.0.iter().filter(move |model| {
            model.part == slot.element
                && (instance.is_none() || model.instance.as_deref() == instance)
        })
    }

    pub(crate) fn has(&self, layout: &Layout, slot: Slot) -> bool {
        self.matching(layout, slot).next().is_some()
    }

    /// Wszystkie podłączone urządzenia, także te niedodane do mapy.
    pub(crate) fn slots(&self, layout: &Layout) -> Vec<Slot> {
        Part::ALL
            .into_iter()
            .flat_map(|part| layout.slots(part))
            .filter(|&slot| self.has(layout, slot))
            .collect()
    }

    /// Dwie klawiatury mają wspólne miejsce, więc i wspólny podpis.
    pub(crate) fn name(&self, layout: &Layout, slot: Slot) -> String {
        let mut names: Vec<&str> = Vec::new();
        for model in self.matching(layout, slot) {
            if !names.contains(&model.name.as_str()) {
                names.push(&model.name);
            }
        }
        if names.is_empty() {
            layout.label(slot).to_owned()
        } else {
            names.join(", ")
        }
    }

    fn get<'a>(&'a self, layout: &'a Layout, slot: Slot) -> Option<&'a Model> {
        let mut all = self.matching(layout, slot);
        // Wspólne miejsce pokazuje model tylko wtedy, gdy jest jeden.
        all.next().filter(|_| all.next().is_none())
    }

    fn is_compact(&self, layout: &Layout, slot: Slot) -> bool {
        self.has(layout, slot)
            && self
                .matching(layout, slot)
                .all(|model| is_compact(&model.name))
    }

    /// Miejsce rysunku w jednostkach mapy. Może się różnić od pola, z którego
    /// silnik bierze kolory: pole klawiatury obejmuje też blok numeryczny.
    pub(crate) fn area(&self, layout: &Layout, slot: Slot) -> Placement {
        let place = layout.get(slot);
        let artwork = self.get(layout, slot).and_then(|model| model.artwork);
        if slot.element == Part::Keyboard {
            if let Some(artwork) = artwork {
                if let Some(keys) = artwork.key_block() {
                    return keyboard_area(place, artwork, keys);
                }
                // Keypads and split boards with a passive drawing have no
                // rectangular key grid. Fit their silhouette like other devices.
            } else {
                if self.is_compact(layout, slot) {
                    let width = place.width * device_art::TENKEYLESS;
                    return Placement {
                        x: place.x - (place.width - width) / 2.,
                        width,
                        ..place
                    };
                }
                return place;
            }
        }
        let shape = match artwork {
            Some(artwork) => artwork.size(),
            None if slot.element.keeps_shape() => slot.element.size(),
            None => return place,
        };
        let scale = (place.width / shape.0).min(place.height / shape.1);
        Placement {
            width: shape.0 * scale,
            height: shape.1 * scale,
            ..place
        }
    }
}

#[cfg(test)]
impl Models {
    pub(super) fn sample(parts: &[Part]) -> Self {
        let model = |part: &Part| Model {
            part: *part,
            instance: None,
            name: format!("{part:?}"),
            artwork: None,
        };
        Self(parts.iter().map(model).collect())
    }
}

fn controller_parts(cx: &App) -> Vec<Model> {
    let (Some(services), Some(registry)) = (
        cx.try_global::<crate::sync::Services>(),
        cx.try_global::<crate::login::Registry>(),
    ) else {
        return Vec::new();
    };
    registry
        .0
        .iter()
        .filter_map(|entry| match entry.rgb {
            Some(crate::RgbSupport::Controller(hardware)) => {
                services.sessions.roster(hardware.family)
            }
            _ => None,
        })
        .flat_map(|roster| {
            let lit = roster.devices.iter().filter(|target| target.paintable);
            lit.map(|target| Model {
                part: target.part,
                instance: target.instance.clone(),
                name: target.device.name.clone(),
                artwork: None,
            })
            .collect::<Vec<_>>()
        })
        .collect()
}

/// Nazwa jest jedynym źródłem dla klawiatur bez własnego rysunku.
fn is_compact(name: &str) -> bool {
    name.split(|c: char| !c.is_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case("tkl") || word.eq_ignore_ascii_case("tenkeyless"))
}

/// Klawisz na rysunku ma leżeć tam, skąd silnik bierze jego kolor.
fn keyboard_area(place: Placement, artwork: &Artwork, keys: Keys) -> Placement {
    let shape = artwork.size();
    let unit = place.width / GRID;
    let width = keys.columns * unit / keys.width;
    let height = width * shape.1 / shape.0;
    let left = place.x - place.width / 2. - keys.x * width;
    let top = place.y - (3. - artwork.first_key_row()) * unit - keys.y * height;
    Placement {
        x: left + width / 2.,
        y: top + height / 2.,
        width,
        height,
        ..place
    }
}

/// Skąd urządzenie na mapie bierze kolory.
#[derive(Clone, Copy)]
pub(super) enum Light<'a> {
    Frame(&'a SyncFrame),
    Plain(u32),
}

impl Light<'_> {
    fn at(self, at: desk::Point) -> Rgb {
        match self {
            Self::Frame(frame) => frame.at(at),
            Self::Plain(color) => {
                let [_, r, g, b] = color.to_be_bytes();
                Rgb(r, g, b)
            }
        }
    }
}

pub(super) fn figure(
    models: &Models,
    layout: &Layout,
    slot: Slot,
    scale: f32,
    light: Light,
) -> gpui::Div {
    let light = match light {
        Light::Frame(frame) => {
            Light::Frame(frame.for_device(slot.element, layout.instance_id(slot)))
        }
        plain => plain,
    };
    let area = models.area(layout, slot);
    let (width, height) = (area.width * scale, area.height * scale);
    let middle = layout.point(slot, 0.5, 0.5);
    let accent = match light {
        Light::Frame(frame)
            if !frame.profile.pc
                && matches!(slot.element, Part::Motherboard | Part::Gpu | Part::Ram) =>
        {
            TRACK
        }
        _ => hex(light.at(middle)),
    };
    let artwork = models.get(layout, slot).and_then(|model| model.artwork);
    let art = match (artwork, slot.element) {
        (Some(artwork), _) => photo(artwork, layout, slot, (width, height), light),
        (None, Part::Keyboard) => {
            let keys = matches!(light, Light::Frame(_)).then(|| {
                Box::new(std::array::from_fn(|y| {
                    std::array::from_fn(|x| {
                        let color = light.at(layout.keyboard(x as f32 + 0.5, y as f32));
                        hex(CAP.mix(color, 0.85))
                    })
                }))
            });
            if models.is_compact(layout, slot) {
                device_art::tenkeyless(width, height, accent, keys)
            } else {
                device_art::illuminated(slot.element, width, height, accent, keys, None)
            }
        }
        (None, Part::Strip) => {
            let colors = std::array::from_fn(|i| hex(light.at(layout.strip(slot, i as f32 / 23.))));
            device_art::illuminated(slot.element, width, height, accent, None, Some(colors))
        }
        _ => device_art::device(slot.element, width, height, accent),
    };
    div()
        .absolute()
        .left(px(area.x * scale - width / 2.))
        .top(px(area.y * scale - height / 2.))
        .w(px(width))
        .h(px(height))
        .child(art)
}

fn photo(
    artwork: &'static Artwork,
    layout: &Layout,
    slot: Slot,
    (width, height): (f32, f32),
    light: Light,
) -> AnyElement {
    let first = light.at(layout.point(slot, 0., 0.5));
    let picture = artwork.draw(&Preview {
        width,
        height,
        accent: first,
        lights: &[((0., 0.5), first)],
    });
    let zones: Vec<_> = artwork
        .zone_places()
        .map(|place| {
            let color = light.at(layout.point(slot, place.x, place.y));
            (place.x, place.y, hex(color))
        })
        .collect();
    let caps: Vec<_> = artwork
        .key_block()
        .into_iter()
        .flat_map(|keys| {
            let unit = width * keys.width / keys.columns;
            artwork.caps(keys).into_iter().map(move |key| {
                let row = f32::from(key.row) + artwork.first_key_row();
                let color = light.at(layout.keyboard(key.x, row));
                let left = keys.x * width + (key.x - key.width / 2.) * unit;
                let top = keys.y * height + f32::from(key.row) * unit;
                let area = [
                    left,
                    top,
                    (key.width - 0.14) * unit,
                    (key.height - 0.14) * unit,
                ];
                (area, hex(CAP.mix(color, 0.85)), unit)
            })
        })
        .collect();
    // Keep an effect swatch for a passive enclosure without inventing LEDs.
    let swatch =
        (zones.is_empty() && caps.is_empty()).then(|| hex(light.at(layout.point(slot, 0.5, 0.5))));
    let glow = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if let Some(color) = swatch {
                let bar = Bounds::new(
                    bounds.origin + point(px(width * 0.33), px((height - 2.).max(0.))),
                    size(px(width * 0.34), px(2.)),
                );
                window.paint_quad(fill(bar, rgb(color)).corner_radii(px(1.)));
            }
            for ([left, top, wide, tall], color, unit) in caps {
                let corner = bounds.origin + point(px(left), px(top));
                let cap = Bounds::new(corner, size(px(wide), px(tall)));
                window.paint_quad(fill(cap, rgb(color)).corner_radii(px(unit * 0.12)));
            }
            let dot = (width * 0.055).clamp(1.2, 7.);
            for (x, y, color) in zones {
                let center = bounds.origin + point(px(x * width), px(y * height));
                for (radius, alpha) in [(dot * 2.2, 0.2), (dot * 1.4, 0.4), (dot * 0.75, 1.)] {
                    let half = point(px(radius), px(radius));
                    let disc = Bounds::new(center - half, size(px(radius * 2.), px(radius * 2.)));
                    window.paint_quad(fill(disc, faded(color, alpha)).corner_radii(px(radius)));
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full();
    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .child(picture)
        .child(glow)
        .into_any_element()
}

/// Biurko z siatką. Jeden canvas zamiast osobnych kontrolek w każdym punkcie.
pub(super) fn surface(scale: f32) -> gpui::Div {
    let grid = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let mark = |x: f32, y: f32, w: f32, h: f32, color| {
                let at = bounds.origin + point(px(x), px(y));
                fill(Bounds::new(at, size(px(w), px(h))), rgb(color))
            };
            let step = if scale >= 8. { 2 } else { 4 };
            for x in (step..WIDTH as usize).step_by(step) {
                for y in (step..HEIGHT as usize).step_by(step) {
                    let is_major = x % 8 == 0 && y % 8 == 0;
                    let (d, color) = if is_major {
                        (2., 0x3a424e)
                    } else {
                        (1., 0x292e36)
                    };
                    let at = |v: usize| v as f32 * scale - d / 2.;
                    window.paint_quad(mark(at(x), at(y), d, d, color));
                }
            }
            // Podziałka przy brzegu odpowiada siatce, nie zmienia współrzędnych urządzeń.
            let (w, h) = (WIDTH * scale, HEIGHT * scale);
            for x in (4..WIDTH as usize).step_by(4) {
                let length = if x % 8 == 0 { 7. } else { 4. };
                for y in [0., h - length] {
                    window.paint_quad(mark(x as f32 * scale, y, 1., length, TRACK));
                }
            }
            for y in (4..HEIGHT as usize).step_by(4) {
                let length = if y % 8 == 0 { 7. } else { 4. };
                for x in [0., w - length] {
                    window.paint_quad(mark(x, y as f32 * scale, length, 1., TRACK));
                }
            }
        },
    )
    .absolute()
    .size_full();
    div()
        .relative()
        .flex_none()
        .overflow_hidden()
        .rounded_xl()
        .bg(rgb(FLOOR))
        .w(px(WIDTH * scale))
        .h(px(HEIGHT * scale))
        .child(grid)
}

/// Od spodu: podkładka i obudowa, potem reszta w kolejności listy.
pub(super) fn layers<'a>(
    models: &'a Models,
    layout: &'a Layout,
) -> impl Iterator<Item = Slot> + 'a {
    const BACK: [Part; 3] = [Part::Mousepad, Part::Case, Part::Motherboard];
    BACK.into_iter()
        .chain(Part::ALL.into_iter().filter(|part| !BACK.contains(part)))
        .flat_map(|part| layout.slots(part))
        .filter(|&part| layout.get(part).visible && models.has(layout, part))
}

pub(super) fn pulse_ring(map: gpui::Div, scale: f32, event: Option<desk::Impulse>) -> gpui::Div {
    let Some(event) = event else { return map };
    let radius = (event.age * desk::WAVE_SPEED * scale).max(1.);
    let at = event.origin;
    let circle = |width: f32, alpha: f32| {
        div()
            .absolute()
            .top(px(at.y * scale - radius))
            .left(px(at.x * scale - radius))
            .size(px(2. * radius))
            .rounded_full()
            .border(px(width.min(radius)))
            .border_color(faded(ACCENT, alpha))
    };
    map.child(circle(scale * 1.6, 0.11)).child(circle(2., 0.85))
}

/// Fragment mapy, na którym stoi sprzęt: lewy górny róg i powiększenie.
/// Dwa urządzenia nie giną wtedy w rogu pustego biurka.
fn closeup(models: &Models, layout: &Layout) -> (f32, f32, f32) {
    const MARGIN: f32 = 2.5;
    const MAX: f32 = 2.4;
    let areas: Vec<_> = layers(models, layout)
        .map(|slot| models.area(layout, slot))
        .collect();
    if areas.is_empty() {
        return (0., 0., 1.);
    }
    let edge = |of: fn(&Placement) -> f32, pick: fn(f32, f32) -> f32| {
        areas.iter().map(of).reduce(pick).unwrap_or_default()
    };
    let left = edge(|p| p.x - p.width / 2., f32::min) - MARGIN;
    let right = edge(|p| p.x + p.width / 2., f32::max) + MARGIN;
    let top = edge(|p| p.y - p.height / 2., f32::min) - MARGIN;
    let bottom = edge(|p| p.y + p.height / 2., f32::max) + MARGIN;
    let zoom = (WIDTH / (right - left))
        .min(HEIGHT / (bottom - top))
        .clamp(1., MAX);
    let start = |low: f32, high: f32, whole: f32| {
        ((low + high - whole / zoom) / 2.).clamp(0., whole - whole / zoom)
    };
    (start(left, right, WIDTH), start(top, bottom, HEIGHT), zoom)
}

/// Podgląd zbliżony do urządzeń. `whole` zostawia całe biurko, gdy na mapie
/// trzeba coś wskazać.
pub(crate) fn sync_preview(frame: &SyncFrame, scale: f32, whole: bool, cx: &App) -> gpui::Div {
    let models = Models::connected(cx);
    let layout = &frame.layout;
    let (left, top, zoom) = if whole {
        (0., 0., 1.)
    } else {
        closeup(&models, layout)
    };
    let inner = scale * zoom;
    let parts = layers(&models, layout)
        .map(|part| figure(&models, layout, part, inner, Light::Frame(frame)));
    let mut map = surface(inner).children(parts);
    if frame.profile.mode == desk::SyncMode::Desk && !frame.profile.route.enabled {
        for &event in frame.events.iter().rev().take(4) {
            map = pulse_ring(map, inner, Some(event));
        }
    }
    div()
        .relative()
        .flex_none()
        .overflow_hidden()
        .rounded_xl()
        .bg(rgb(FLOOR))
        .w(px(WIDTH * scale))
        .h(px(HEIGHT * scale))
        .child(map.absolute().left(px(-left * inner)).top(px(-top * inner)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DeviceKind, artwork::Picture};

    static BOARD: Artwork = Artwork::new(
        DeviceKind::Keyboard,
        &["Apex 7 TKL"],
        (1885., 720.),
        Picture::Svg("board"),
    )
    .keys(Keys {
        x: 30. / 1885.,
        y: 62. / 720.,
        width: 1825. / 1885.,
        columns: 18.25,
    });

    fn models(part: Part, instance: Option<&str>, artwork: Option<&'static Artwork>) -> Models {
        Models(vec![Model {
            part,
            instance: instance.map(str::to_owned),
            name: "K70 TKL".into(),
            artwork,
        }])
    }

    #[test]
    fn keys_of_a_pictured_keyboard_lie_where_their_color_comes_from() {
        let layout = Layout::default();
        let models = models(Part::Keyboard, None, Some(&BOARD));
        let area = models.area(&layout, Part::Keyboard.into());
        // Prawdziwa klawiatura ma 35,6 cm szerokości i 13,9 cm wysokości.
        assert!((area.width * 1.905 - 35.6).abs() < 1., "{}", area.width);
        assert!((area.height * 1.905 - 13.9).abs() < 1., "{}", area.height);
        let keys = BOARD.key_block().unwrap();
        for x in [0., 9., 18.25] {
            let drawn =
                area.x - area.width / 2. + area.width * (keys.x + keys.width * x / keys.columns);
            assert!((drawn - layout.keyboard(x, 0.).x).abs() < 0.001);
        }
    }

    #[test]
    fn five_row_preview_starts_on_the_number_row_of_the_effect_grid() {
        static MINI: Artwork = artwork::keys::KEY_MINI_WIDE;
        let layout = Layout::default();
        let place = layout.get(Part::Keyboard);
        let keys = MINI.key_block().unwrap();
        let area = keyboard_area(place, &MINI, keys);
        let top = area.y - area.height / 2. + area.height * keys.y;
        assert_eq!(MINI.first_key_row(), 1.);
        assert!((top - (place.y - 2. * place.width / GRID)).abs() < 0.001);
    }

    #[test]
    fn a_family_landmark_requires_a_driver_zone_or_a_model_override() {
        use crate::artwork::Place;
        use ngine_core::device::LightZone;
        const ZONES: &[(LightZone, Place)] = &[(LightZone::Logo, Place::left(0.4, 0.5))];
        const FAMILY: Artwork =
            Artwork::new(DeviceKind::Mouse, &[], (2., 3.), Picture::Svg("case"))
                .zones(ZONES)
                .for_models(&["A", "B"]);
        assert!(FAMILY.zone(LightZone::Logo).is_some());
        assert_eq!(FAMILY.zone_places().count(), 0);
        assert_eq!(FAMILY.zones(ZONES).zone_places().count(), 1);
    }

    #[test]
    fn passive_keypads_keep_their_own_aspect_ratio_in_the_keyboard_slot() {
        static PAD: Artwork = artwork::keys::KEY_PAD_GAMEBOARD;
        let layout = Layout::default();
        let place = layout.get(Part::Keyboard);
        let area = models(Part::Keyboard, None, Some(&PAD)).area(&layout, Part::Keyboard.into());
        assert_eq!((area.x, area.y), (place.x, place.y));
        assert!(area.width <= place.width && area.height <= place.height + 0.001);
        assert!((area.width / area.height - PAD.size().0 / PAD.size().1).abs() < 0.001);
    }

    #[test]
    fn board_without_a_picture_loses_only_its_number_pad() {
        assert!(is_compact("K70 RGB TKL") && is_compact("G915 tkl"));
        assert!(!is_compact("K70 RGB PRO"));
        let layout = Layout::default();
        let full = layout.get(Part::Keyboard);
        let area = models(Part::Keyboard, None, None).area(&layout, Part::Keyboard.into());
        assert!(area.width < full.width * 0.85);
        let left = |place: Placement| place.x - place.width / 2.;
        assert!((left(area) - left(full)).abs() < 0.001);
        assert_eq!(Models::default().area(&layout, Part::Keyboard.into()), full);
    }

    #[test]
    fn stretched_devices_are_drawn_in_their_own_proportions() {
        let mut layout = Layout::default();
        for part in Part::ALL {
            layout.set_size(part, 12., 12.);
            let area = Models::default().area(&layout, part.into());
            assert!(area.width < 12.001 && area.height < 12.001);
            let (w, h) = part.size();
            let is_true = (area.width / area.height - w / h).abs() < 0.001;
            assert_eq!(is_true, part.keeps_shape() || w == h, "{part:?}");
            assert!(is_true || area.width == area.height, "{part:?}");
        }
    }

    #[test]
    fn closeup_keeps_every_device_in_view() {
        let layout = Layout::default();
        let all = [Part::Keyboard, Part::Mouse, Part::Headset, Part::Case];
        for count in 0..=all.len() {
            let models = Models::sample(&all[..count]);
            let (left, top, zoom) = closeup(&models, &layout);
            assert!(zoom >= 1. && left >= 0. && top >= 0.);
            for slot in models.slots(&layout) {
                let area = models.area(&layout, slot);
                assert!(area.x - area.width / 2. >= left);
                assert!(area.y - area.height / 2. >= top);
                assert!(area.x + area.width / 2. <= left + WIDTH / zoom);
                assert!(area.y + area.height / 2. <= top + HEIGHT / zoom);
            }
        }
        assert!(closeup(&Models::sample(&all[..1]), &layout).2 > 2.);
    }

    #[test]
    fn two_mice_never_borrow_each_others_picture() {
        let mut layout = Layout::default();
        layout.assign(Part::Mouse, "a", "Rival 5");
        layout.assign(Part::Mouse, "b", "Rival 3");
        let models = models(Part::Mouse, Some("b"), None);
        let known: Vec<_> = layout
            .slots(Part::Mouse)
            .map(|slot| models.get(&layout, slot).is_some())
            .collect();
        assert_eq!(known, [false, true]);
    }

    #[test]
    fn only_recognized_devices_are_listed_and_by_their_own_names() {
        let layout = Layout::default();
        assert!(Models::default().slots(&layout).is_empty());
        let mut models = models(Part::Gpu, None, None);
        models.0[0].name = "RTX 4070".into();
        let slots = models.slots(&layout);
        assert_eq!(slots, [Part::Gpu.into()]);
        assert_eq!(models.name(&layout, slots[0]), "RTX 4070");
        assert_eq!(layers(&models, &layout).collect::<Vec<_>>(), slots);
        for name in ["RTX 4070", "Arc B580"] {
            models.0.push(Model {
                part: Part::Gpu,
                instance: None,
                name: name.into(),
                artwork: None,
            });
        }
        assert_eq!(models.name(&layout, slots[0]), "RTX 4070, Arc B580");
        assert_eq!(models.slots(&layout).len(), 1);
    }
}
