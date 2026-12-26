//! Własny rysunek modelu. Integracja podaje obraz i miejsca na nim, a podpisy,
//! światła, klikanie i malowanie zostają wspólne.

use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Image, ImageFormat, IntoElement, ParentElement, Styled, canvas, div, fill,
    img, point, px, rgb, size,
};
use ngine_core::{
    config::Rgb,
    device::{LightZone, MouseButton},
    keys::KEYS,
};

pub use crate::stage::{Part, Place, Side};
use crate::{DetectedDevice, DeviceKind, Integration, device_art, widgets::hex};

/// Rozmiar rysunku i światła do pokazania. Położenia od 0.0 do 1.0.
pub struct Preview<'a> {
    pub width: f32,
    pub height: f32,
    pub accent: Rgb,
    pub lights: &'a [((f32, f32), Rgb)],
}

pub enum Picture {
    /// Treść pliku z `include_str!`.
    Svg(&'static str),
    /// Treść pliku z `include_bytes!`.
    Png(&'static [u8]),
    /// Rysunek w kodzie. Sam pokazuje swoje światła.
    Drawn(fn(&Preview) -> AnyElement),
}

/// Blok klawiszy na obrazie klawiatury. Położenie i szerokość to część obrazu,
/// a `columns` szerokość bloku liczona w klawiszach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keys {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub columns: f32,
}

pub struct Artwork {
    kind: DeviceKind,
    models: &'static [&'static str],
    size: (f32, f32),
    picture: Picture,
    buttons: &'static [(MouseButton, Place)],
    zones: &'static [(LightZone, Place)],
    parts: &'static [(Part, Place)],
    keys: Option<Keys>,
}

impl Artwork {
    /// `models` to nazwy modeli, `size` proporcje obrazu. Miejsca, których
    /// integracja nie poda, zostają tam, gdzie na zwykłym rysunku.
    pub const fn new(
        kind: DeviceKind,
        models: &'static [&'static str],
        size: (f32, f32),
        picture: Picture,
    ) -> Self {
        Self {
            kind,
            models,
            size,
            picture,
            buttons: &[],
            zones: &[],
            parts: &[],
            keys: None,
        }
    }

    pub const fn buttons(mut self, places: &'static [(MouseButton, Place)]) -> Self {
        self.buttons = places;
        self
    }

    /// Strefa bez nazwy to `Extra` z jej numerem od 1. Zmienia tylko rysunek,
    /// a efekt dalej liczy się z położenia w `lights::Shape`.
    pub const fn zones(mut self, places: &'static [(LightZone, Place)]) -> Self {
        self.zones = places;
        self
    }

    pub const fn parts(mut self, places: &'static [(Part, Place)]) -> Self {
        self.parts = places;
        self
    }

    /// Na klawiaturze obraz jest obudową, a klawisze rysuje program.
    pub const fn keys(mut self, keys: Keys) -> Self {
        self.keys = Some(keys);
        self
    }

    pub(crate) fn button(&self, button: MouseButton) -> Option<Place> {
        placed(self.buttons, button)
    }

    pub(crate) fn zone(&self, zone: LightZone) -> Option<Place> {
        placed(self.zones, zone)
    }

    pub(crate) fn part(&self, part: Part) -> Option<Place> {
        placed(self.parts, part)
    }

    pub(crate) fn key_block(&self) -> Option<Keys> {
        self.keys
    }

    pub(crate) fn size(&self) -> (f32, f32) {
        self.size
    }

    pub(crate) fn shows_lights(&self) -> bool {
        matches!(self.picture, Picture::Drawn(_))
    }

    pub(crate) fn draw(&self, preview: &Preview) -> AnyElement {
        let picture = match self.picture {
            Picture::Drawn(draw) => return draw(preview),
            Picture::Svg(source) => vector(source, preview.width, preview.height),
            Picture::Png(bytes) => image(bytes.as_ptr(), 0, || {
                Image::from_bytes(ImageFormat::Png, bytes.to_vec())
            }),
        };
        img(picture)
            .w(px(preview.width))
            .h(px(preview.height))
            .flex_none()
            .into_any_element()
    }
}

fn placed<T: PartialEq>(places: &[(T, Place)], wanted: T) -> Option<Place> {
    let mut places = places.iter();
    places
        .find(|(name, _)| *name == wanted)
        .map(|(_, place)| *place)
}

/// GPUI rozbija SVG na piksele w rozmiarze z jego nagłówka. Duży obraz mocno
/// zmniejszony ma poszarpane krawędzie, więc nagłówek dopasowujemy do miejsca.
/// Kilka stałych rozmiarów wystarcza i nie zapełnia pamięci przy zmianie okna.
fn vector(source: &'static str, width: f32, height: f32) -> Arc<Image> {
    let step = (width.max(16.).log2() * 2.).ceil();
    let wide = (step / 2.).exp2();
    let tall = wide * height / width.max(1.);
    image(source.as_ptr(), step as u32, || {
        Image::from_bytes(ImageFormat::Svg, resized(source, wide, tall).into_bytes())
    })
}

/// Zmienia tylko `width` i `height` w pierwszym znaczniku.
fn resized(source: &str, width: f32, height: f32) -> String {
    let start = source.find("<svg").unwrap_or(0);
    let end = source[start..].find('>').map_or(start, |end| start + end);
    let (head, rest) = source.split_at(end);
    let mut head = head.to_owned();
    if !head.contains("viewBox=") {
        return source.to_owned();
    }
    for (name, value) in [(" width=\"", width), (" height=\"", height)] {
        if let Some(from) = head.find(name).map(|at| at + name.len())
            && let Some(length) = head[from..].find('"')
        {
            head.replace_range(from..from + length, &value.to_string());
        }
    }
    head + rest
}

/// Obraz ma numer z całej treści, więc nie liczymy go od nowa w każdej klatce.
fn image(source: *const u8, step: u32, load: impl FnOnce() -> Image) -> Arc<Image> {
    use std::{cell::RefCell, collections::HashMap};
    thread_local! {
        static IMAGES: RefCell<HashMap<(*const u8, u32), Arc<Image>>> = RefCell::default();
    }
    IMAGES.with_borrow_mut(|images| {
        let known = images.entry((source, step));
        known.or_insert_with(|| Arc::new(load())).clone()
    })
}

/// Nazwa musi zawierać wszystkie słowa modelu obok siebie, więc „Rival 5” nie
/// pasuje do „Rival 500”. Wygrywa najdokładniejszy opis.
pub(crate) fn find(
    all: &'static [Artwork],
    kind: DeviceKind,
    name: &str,
) -> Option<&'static Artwork> {
    let words = |text: &str| -> Vec<String> {
        let words = text.split(|c: char| !c.is_alphanumeric());
        words
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let name = words(name);
    all.iter()
        .filter(|artwork| artwork.kind == kind)
        .filter_map(|artwork| {
            let lengths = artwork.models.iter().filter_map(|model| {
                let model = words(model);
                let fits = !model.is_empty() && name.windows(model.len()).any(|part| part == model);
                fits.then_some(model.len())
            });
            Some((lengths.max()?, artwork))
        })
        .max_by_key(|(length, _)| *length)
        .map(|(_, artwork)| artwork)
}

/// Miniatura urządzenia na liście, dopasowana do podanego pola.
pub fn thumbnail(
    entry: &Integration,
    device: &DetectedDevice,
    width: f32,
    height: f32,
) -> AnyElement {
    let element = device.kind.art();
    let artwork = find(entry.artwork, device.kind, &device.name);
    let (across, down) = match artwork {
        Some(artwork) => artwork.size,
        None => {
            let place = ngine_core::layout::Layout::default().get(element);
            (place.width, place.height)
        }
    };
    let scale = (width / across).min(height / down);
    let (w, h) = (across * scale, down * scale);
    let Some(artwork) = artwork else {
        return device_art::device(element, w, h, entry.accent);
    };
    let [_, r, g, b] = entry.accent.to_be_bytes();
    let accent = Rgb(r, g, b);
    let picture = artwork.draw(&Preview {
        width: w,
        height: h,
        accent,
        lights: &[],
    });
    let caps = artwork.keys.map(|keys| small_keys(keys, w, h, accent));
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .child(picture)
        .children(caps)
        .into_any_element()
}

/// Same kapturki, bez liter i klikania.
fn small_keys(keys: Keys, width: f32, height: f32, accent: Rgb) -> impl IntoElement {
    let unit = width * keys.width / keys.columns;
    let colour = rgb(hex(Rgb(65, 76, 91).mix(accent, 0.1)));
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let shown = KEYS
                .iter()
                .filter(|key| key.x + key.width / 2. <= keys.columns + 0.1);
            for key in shown {
                let left = keys.x * width + (key.x - key.width / 2.) * unit;
                let top = keys.y * height + f32::from(key.row) * unit;
                let corner = point(bounds.origin.x + px(left), bounds.origin.y + px(top));
                let area = size(px(key.width * unit * 0.86), px(unit * 0.86));
                window.paint_quad(fill(Bounds::new(corner, area), colour));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    static ALL: [Artwork; 3] = [
        Artwork::new(DeviceKind::Mouse, &["Rival 5"], (1., 1.), Picture::Svg("a")),
        Artwork::new(DeviceKind::Mouse, &["G502"], (1., 1.), Picture::Svg("b")),
        Artwork::new(
            DeviceKind::Mouse,
            &["G502 X", "G502 X Plus"],
            (1., 1.),
            Picture::Svg("c"),
        ),
    ];

    fn source(kind: DeviceKind, name: &str) -> Option<&'static str> {
        match find(&ALL, kind, name)?.picture {
            Picture::Svg(source) => Some(source),
            _ => None,
        }
    }

    #[test]
    fn a_picture_belongs_to_whole_words_of_the_model_name() {
        let mouse = |name| source(DeviceKind::Mouse, name);
        assert_eq!(mouse("Rival 5"), Some("a"));
        assert_eq!(mouse("SteelSeries rival-5 (2)"), Some("a"));
        assert_eq!(mouse("Rival 500"), None);
        assert_eq!(source(DeviceKind::Keyboard, "Rival 5"), None);
    }

    #[test]
    fn only_the_size_of_the_picture_changes() {
        let source =
            "<svg width=\"340\" height=\"640\" viewBox=\"0 0 340 640\"><rect width=\"9\"/></svg>";
        assert_eq!(
            resized(source, 34., 64.),
            "<svg width=\"34\" height=\"64\" viewBox=\"0 0 340 640\"><rect width=\"9\"/></svg>"
        );
        let fixed = "<svg width=\"3\"></svg>";
        assert_eq!(resized(fixed, 1., 1.), fixed);
    }

    #[test]
    fn the_most_precise_name_wins() {
        assert_eq!(source(DeviceKind::Mouse, "Logitech G502 HERO"), Some("b"));
        assert_eq!(source(DeviceKind::Mouse, "G502 X PLUS"), Some("c"));
    }
}
