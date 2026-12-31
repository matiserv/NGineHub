//! Własny rysunek modelu. Integracja podaje obraz i miejsca na nim, a podpisy,
//! światła, klikanie i malowanie zostają wspólne.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use gpui::{
    AnyElement, Bounds, Image, ImageFormat, IntoElement, ParentElement, Styled, canvas, div, fill,
    img, point, px, rgb, size,
};
use ngine_core::{
    config::Rgb,
    device::{LightZone, MouseButton},
};

#[cfg(windows)]
use ngine_core::extensions::{self, Catalog, Drawing, Mark};

pub use crate::stage::{Part, Place, Side};
pub mod audio;
pub mod desk;
mod key_layout;
pub mod keys;
pub mod mice;
pub mod pads;
use crate::{DetectedDevice, DeviceKind, Integration, device_art, widgets::hex};
pub use key_layout::KeyLayout;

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
    /// Passive case with a separate illuminated column of auxiliary keys.
    Keyboard { shell: &'static str, bank: KeyBank },
}

#[derive(Clone, Copy)]
pub struct KeyBank {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub step: f32,
    pub labels: &'static [&'static str],
    pub zone_end: f32,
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
    pub(crate) picture: Picture,
    buttons: &'static [(MouseButton, Place)],
    zones: &'static [(LightZone, Place)],
    studio_zones: bool,
    parts: &'static [(Part, Place)],
    keys: Option<Keys>,
    layout: KeyLayout,
    catalogue: bool,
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
            studio_zones: false,
            parts: &[],
            keys: None,
            layout: KeyLayout::Standard,
            catalogue: false,
        }
    }

    pub const fn buttons(mut self, places: &'static [(MouseButton, Place)]) -> Self {
        self.buttons = places;
        self
    }

    /// Require a complete model name after the optional vendor prefix.
    /// A named edition such as Thor 230 Lite must not inherit Thor 230.
    pub const fn catalogue(mut self) -> Self {
        self.catalogue = true;
        self
    }

    /// Bind a reusable enclosure to the names declared by one integration.
    pub const fn for_models(mut self, names: &'static [&'static str]) -> Self {
        self.models = names;
        // Family landmarks can locate a matching zone reported by a driver.
        // Studio only knows the device name. Require an explicit override
        // before showing individual LEDs for a shared enclosure there.
        self.studio_zones = false;
        self.catalogue()
    }

    /// Passive keycaps for thumbnails and Studio. Interactive controls always
    /// come from the connected driver's HID map.
    pub const fn layout(mut self, layout: KeyLayout) -> Self {
        self.layout = layout;
        self
    }

    pub(crate) fn caps(&self, block: Keys) -> Vec<key_layout::Cap> {
        self.layout.caps(block.columns)
    }

    pub(crate) fn key_rows(&self) -> u8 {
        self.layout.rows()
    }

    /// Five-row keyboards omit the function row from the shared effect grid.
    pub(crate) fn first_key_row(&self) -> f32 {
        f32::from(6 - self.key_rows())
    }

    /// Strefa bez nazwy to `Extra` z jej numerem od 1. Zmienia tylko rysunek,
    /// a efekt dalej liczy się z położenia w `lights::Shape`.
    pub const fn zones(mut self, places: &'static [(LightZone, Place)]) -> Self {
        self.zones = places;
        self.studio_zones = true;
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

    pub(crate) fn zone_places(&self) -> impl Iterator<Item = Place> {
        let zones = if self.studio_zones { self.zones } else { &[] };
        zones.iter().map(|(_, place)| *place)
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
        matches!(self.picture, Picture::Keyboard { .. })
    }

    pub(crate) fn draw(&self, preview: &Preview) -> AnyElement {
        let picture = match self.picture {
            Picture::Keyboard { shell, bank } => {
                let (w, h) = (preview.width, preview.height);
                let tint = preview
                    .lights
                    .iter()
                    .find(|((x, _), _)| *x < bank.zone_end)
                    .map_or(Rgb(37, 39, 44), |(_, c)| *c);
                let keys = bank.labels.iter().enumerate().map(|(index, &label)| {
                    crate::widgets::row()
                        .absolute()
                        .justify_center()
                        .left(px(bank.x * w))
                        .top(px((bank.y + index as f32 * bank.step) * h))
                        .w(px(bank.width * w))
                        .h(px(bank.height * h))
                        .rounded(px(0.13 * bank.width * w))
                        .border_1()
                        .border_color(rgb(hex(Rgb(69, 72, 81).mix(tint, 0.55))))
                        .bg(rgb(hex(Rgb(24, 25, 29).mix(tint, 0.25))))
                        .text_color(rgb(crate::widgets::TEXT))
                        .text_size(px((bank.width * w * 0.32).clamp(7., 13.)))
                        .children((bank.width * w >= 15.).then_some(label))
                });
                return div()
                    .relative()
                    .flex_none()
                    .w(px(w))
                    .h(px(h))
                    .child(img(vector(shell, w, h)).size_full())
                    .children(keys)
                    .into_any_element();
            }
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
pub(crate) fn vector(source: &'static str, width: f32, height: f32) -> Arc<Image> {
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
    use std::cell::RefCell;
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
pub fn find(all: &'static [Artwork], kind: DeviceKind, name: &str) -> Option<&'static Artwork> {
    let words = |text: &str| -> Vec<String> {
        let words = text.split(|c: char| !c.is_alphanumeric());
        words
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    // Keep the large catalogue allocation-free. Only package drawings and
    // legacy aliases use loose token matching. Respect punctuation in names
    // like 60HE+ and G9x, where a suffix identifies a different edition.
    let tokens = std::cell::OnceCell::new();
    // A receiver carries the model name with a link suffix.
    let bare = ngine_core::layout::split_link(name).0;
    let ends_with = |name: &str, model: &str| {
        let start = name.len().checked_sub(model.len());
        start
            .and_then(|start| name.split_at_checked(start))
            .is_some_and(|(prefix, tail)| {
                !tail.is_empty()
                    && (prefix.is_empty() || prefix.ends_with(char::is_whitespace))
                    && tail.eq_ignore_ascii_case(model)
            })
    };
    all.iter()
        .filter(|artwork| artwork.kind == kind)
        .filter_map(|artwork| {
            let lengths = artwork.models.iter().filter_map(|model| {
                if artwork.catalogue {
                    let fits = ends_with(name, model) || ends_with(bare, model);
                    return fits.then_some(model.len());
                }
                let name = tokens.get_or_init(|| words(name));
                let model = words(model);
                let fits = !model.is_empty() && name.windows(model.len()).any(|part| part == model);
                fits.then_some(
                    model.iter().map(String::len).sum::<usize>() + model.len().saturating_sub(1),
                )
            });
            Some((lengths.max()?, artwork))
        })
        .max_by_key(|(length, _)| *length)
        .map(|(_, artwork)| artwork)
}

/// Rysunki z paczek. Każda ma własne, tylko dla swoich urządzeń.
struct Added {
    /// Początek klucza egzemplarza.
    scope: Option<String>,
    drawings: &'static [Artwork],
}

static ADDED: Mutex<Vec<Added>> = Mutex::new(Vec::new());

/// Rysunek z paczki ma pierwszeństwo przed rysunkiem marki.
pub(crate) fn choose(
    brand: &'static [Artwork],
    kind: DeviceKind,
    name: &str,
    instance: Option<&str>,
) -> Option<&'static Artwork> {
    let added = ADDED.lock().unwrap_or_else(PoisonError::into_inner);
    let mut own = added.iter().filter(|added| match &added.scope {
        Some(scope) => instance.is_some_and(|instance| instance.starts_with(scope)),
        None => true,
    });
    own.find_map(|added| find(added.drawings, kind, name))
        .or_else(|| find(brand, kind, name))
}

/// Zastępuje rysunki tymi z ostatniego skanu.
#[cfg(windows)]
pub(crate) fn use_packages(catalog: &Catalog) {
    let packages = catalog.packages.iter().filter(|package| package.enabled);
    let added = packages
        .filter(|package| !package.manifest.artwork.is_empty())
        .map(|package| Added {
            // Paczka z samymi rysunkami może zmienić wygląd każdego modelu.
            scope: (!package.file_only).then(|| format!("sdk:{}:", package.manifest.id)),
            drawings: permanent(&package.digest, &package.manifest.artwork),
        });
    *ADDED.lock().unwrap_or_else(PoisonError::into_inner) = added.collect();
}

/// Rysunki marek są w pliku programu. Te z paczek też zostają do końca jego
/// pracy, a nową wersję paczki użytkownik musi najpierw zatwierdzić.
#[cfg(windows)]
fn permanent(digest: &str, drawings: &[Drawing]) -> &'static [Artwork] {
    static KEPT: Mutex<Option<HashMap<String, &'static [Artwork]>>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = kept.get_or_insert_default();
    if let Some(known) = kept.get(digest) {
        return known;
    }
    let drawings: Vec<_> = drawings.iter().filter_map(from_drawing).collect();
    let drawings: &'static [Artwork] = drawings.leak();
    kept.insert(digest.to_owned(), drawings);
    drawings
}

#[cfg(windows)]
fn from_drawing(drawing: &Drawing) -> Option<Artwork> {
    let text = |text: &str| -> &'static str { text.to_owned().leak() };
    let place = |mark: Mark| Place {
        x: mark.x,
        y: mark.y,
        side: match mark.side {
            extensions::Side::Left => Side::Left,
            extensions::Side::Right => Side::Right,
            extensions::Side::Inside => Side::Inside,
        },
    };
    let models: Vec<_> = drawing.models.iter().map(|model| text(model)).collect();
    let picture = match &drawing.picture {
        extensions::Picture::Svg(source) => Picture::Svg(text(source)),
        extensions::Picture::Png(bytes) => Picture::Png(bytes.to_vec().leak()),
    };
    let buttons: Vec<_> = drawing
        .buttons()
        .map(|(b, mark)| (b, place(mark)))
        .collect();
    let zones: Vec<_> = drawing.zones().map(|(z, mark)| (z, place(mark))).collect();
    let parts: Vec<_> = drawing
        .parts
        .iter()
        .filter_map(|(name, mark)| Some((Part::from_name(name)?, place(*mark))))
        .collect();
    let kind = DeviceKind::from_id(&drawing.kind)?;
    let size = (drawing.width, drawing.height);
    let artwork = Artwork::new(kind, models.leak(), size, picture)
        .buttons(buttons.leak())
        .zones(zones.leak())
        .parts(parts.leak());
    Some(match drawing.keys {
        Some(block) => artwork.keys(Keys {
            x: block.x,
            y: block.y,
            width: block.width,
            columns: block.columns,
        }),
        None => artwork,
    })
}

/// Miniatura urządzenia na liście, dopasowana do podanego pola.
pub fn thumbnail(
    entry: &Integration,
    device: &DetectedDevice,
    width: f32,
    height: f32,
) -> AnyElement {
    let element = device.kind.art();
    let instance = device.instance.as_deref();
    let artwork = choose(entry.artwork, device.kind, &device.name, instance);
    thumbnail_for(element, artwork, entry.accent, width, height)
}

pub(crate) fn thumbnail_for(
    element: ngine_core::layout::Element,
    artwork: Option<&Artwork>,
    tint: u32,
    width: f32,
    height: f32,
) -> AnyElement {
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
        return device_art::device(element, w, h, tint);
    };
    let [_, r, g, b] = tint.to_be_bytes();
    let accent = Rgb(r, g, b);
    let picture = artwork.draw(&Preview {
        width: w,
        height: h,
        accent,
        lights: &[],
    });
    let caps = artwork
        .keys
        .map(|keys| small_keys(keys, artwork.caps(keys), w, h, accent));
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .child(picture)
        .children(caps)
        .into_any_element()
}

/// Identical key geometry in the desktop thumbnail and mobile raster.
pub(crate) fn cap_areas(
    keys: Keys,
    caps: &[key_layout::Cap],
    width: f32,
    height: f32,
) -> impl Iterator<Item = [f32; 4]> {
    let unit = width * keys.width / keys.columns;
    caps.iter().map(move |key| {
        [
            keys.x * width + (key.x - key.width / 2.) * unit,
            keys.y * height + f32::from(key.row) * unit,
            (key.width - 0.14) * unit,
            (key.height - 0.14) * unit,
        ]
    })
}

/// Same kapturki, bez liter i klikania.
fn small_keys(
    keys: Keys,
    caps: Vec<key_layout::Cap>,
    width: f32,
    height: f32,
    accent: Rgb,
) -> impl IntoElement {
    let unit = width * keys.width / keys.columns;
    let colour = rgb(hex(Rgb(74, 75, 80).mix(accent, 0.03)));
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            for [left, top, w, h] in cap_areas(keys, &caps, width, height) {
                let corner = point(bounds.origin.x + px(left), bounds.origin.y + px(top));
                let area = size(px(w), px(h));
                window.paint_quad(
                    fill(Bounds::new(corner, area), colour).corner_radii(px(unit * 0.12)),
                );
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
    fn a_receiver_uses_the_drawing_of_its_model() {
        static LISTED: [Artwork; 2] = [
            Artwork::new(DeviceKind::Mouse, &["Q6"], (1., 1.), Picture::Svg("a")).catalogue(),
            Artwork::new(
                DeviceKind::Mouse,
                &["Q6 Ultra"],
                (1., 1.),
                Picture::Svg("b"),
            )
            .catalogue(),
        ];
        let source = |name| match find(&LISTED, DeviceKind::Mouse, name)?.picture {
            Picture::Svg(source) => Some(source),
            _ => None,
        };
        assert_eq!(source("Keychron Q6 Ultra"), Some("b"));
        assert_eq!(source("Keychron Q6 Ultra (2.4 GHz)"), Some("b"));
        assert_eq!(source("Keychron Q6 (2.4 GHz)"), Some("a"));
        assert_eq!(source("Keychron Q6 (2019)"), None);
        assert_eq!(source("Q6+ (2.4 GHz)"), None);
    }

    #[test]
    fn the_most_precise_name_wins() {
        assert_eq!(source(DeviceKind::Mouse, "Logitech G502 HERO"), Some("b"));
        assert_eq!(source(DeviceKind::Mouse, "G502 X PLUS"), Some("c"));
    }
}
