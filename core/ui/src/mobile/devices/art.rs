//! Same illustration lookup (including installed artwork packs) and proportions
//! as the device list. The request names a card, never a path or SVG source.
use super::*;
use crate::{
    DeviceItem,
    artwork::{self, Artwork, Picture},
};
use image::{Rgba, RgbaImage};
use ngine_core::layout::{Element, Layout};

fn drawing(d: &DeviceItem) -> Option<&'static Artwork> {
    let report = &d.report;
    let device = &report.device;
    artwork::choose(
        report.entry.artwork,
        device.kind,
        &device.name,
        device.instance.as_deref(),
    )
    .or_else(|| match device.kind.art() {
        Element::Keyboard => Some(&artwork::keys::KEY_FULL_WIDE),
        Element::Mousepad => Some(&artwork::desk::PAD_CLOTH),
        Element::Strip => Some(&artwork::desk::STRIPS),
        _ => None,
    })
}

fn rect(image: &mut RgbaImage, area: [f32; 4], radius: f32, color: u32) {
    let [x, y, w, h] = area;
    let [_, red, green, blue] = color.to_be_bytes();
    for row in (y.round() as u32)..((y + h).round() as u32).min(image.height()) {
        for col in (x.round() as u32)..((x + w).round() as u32).min(image.width()) {
            let dx = ((col as f32 + 0.5 - x - w / 2.).abs() - w / 2. + radius).max(0.);
            let dy = ((row as f32 + 0.5 - y - h / 2.).abs() - h / 2. + radius).max(0.);
            if dx * dx + dy * dy <= radius * radius {
                image.put_pixel(col, row, Rgba([red, green, blue, 255]));
            }
        }
    }
}

fn memory(accent: u32) -> RgbaImage {
    use crate::device_art::{Layer, ram_layers};
    let mut image = RgbaImage::new(75, 300);
    for layer in ram_layers(accent) {
        match layer {
            Layer::Fill(area, radius, color) => {
                rect(&mut image, area.map(|x| x * 5.), radius * 5., color)
            }
            Layer::Panel(area, radius, top, bottom, rim) => {
                let [x, y, w, h] = area.map(|x| x * 5.);
                rect(&mut image, [x, y, w, h], radius * 5., rim);
                let shade = (((top & 0xfefefe) + (bottom & 0xfefefe)) >> 1) & 0xffffff;
                rect(
                    &mut image,
                    [x + 1., y + 1., w - 2., h - 2.],
                    radius * 5.,
                    shade,
                );
            }
        }
    }
    image
}

fn thumbnail(art: &Artwork) -> Option<RgbaImage> {
    let mut image = raster(&art.picture, art.size())?;
    let (w, h) = (image.width() as f32, image.height() as f32);
    if let Some(keys) = art.key_block() {
        let radius = w * keys.width / keys.columns * 0.12;
        for area in artwork::cap_areas(keys, &art.caps(keys), w, h) {
            rect(&mut image, area, radius, 0x4a4b50);
        }
    }
    if let Picture::Keyboard { bank, .. } = &art.picture {
        for row in 0..bank.labels.len() {
            let area = [
                bank.x * w,
                (bank.y + row as f32 * bank.step) * h,
                bank.width * w,
                bank.height * h,
            ];
            rect(&mut image, area, 0.13 * bank.width * w, 0x424650)
        }
    }
    Some(image)
}

fn raster(picture: &Picture, (w, h): (f32, f32)) -> Option<RgbaImage> {
    let scale = (560. / w).min(320. / h);
    let width = ((w * scale).round() as u32).clamp(1, 560);
    let height = ((h * scale).round() as u32).clamp(1, 320);
    let source = match picture {
        Picture::Png(bytes) => {
            let png = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
            return Some(
                png.resize_exact(width, height, image::imageops::FilterType::Triangle)
                    .into_rgba8(),
            );
        }
        Picture::Svg(source) | Picture::Keyboard { shell: source, .. } => source,
    };
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_str(source, &usvg::Options::default()).ok()?;
    let mut image = tiny_skia::Pixmap::new(width, height)?;
    let transform = tiny_skia::Transform::from_scale(
        width as f32 / tree.size().width(),
        height as f32 / tree.size().height(),
    );
    resvg::render(&tree, transform, &mut image.as_mut());
    let rgba = image
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    RgbaImage::from_raw(width, height, rgba)
}

pub(in crate::mobile) fn art_field(item: &mut Item, d: &DeviceItem) {
    if drawing(d).is_some()
        || d.report.device.kind.art() == Element::Ram
        || crate::device_art::base(d.report.device.kind.art()).is_some()
    {
        item.field(
            "art",
            d.report.device.kind.label(),
            "render",
            "",
            false,
            false,
        );
    }
}

pub(in crate::mobile) fn render(d: &DeviceItem, req: &Request, a: &Action) -> Outcome {
    access(req)?;
    if a.action != "art" || !req.access.permits(&a.target) {
        return Err(Failure::Denied);
    }
    let element = d.report.device.kind.art();
    let image = if let Some(art) = drawing(d) {
        thumbnail(art)
    } else if element == Element::Ram {
        Some(memory(d.report.entry.accent))
    } else {
        let slot = Layout::default().get(element);
        crate::device_art::base(element)
            .and_then(|svg| raster(&Picture::Svg(svg), (slot.width, slot.height)))
    }
    .ok_or(Failure::Unavailable)?;
    super::super::frames(vec![image], 0)
}

#[test]
fn desktop_mouse_raster_has_pixels_and_correct_aspect() {
    let svg = crate::device_art::base(Element::Mouse).unwrap();
    let image = raster(&Picture::Svg(svg), (1., 2.)).unwrap();
    assert_eq!(image.dimensions(), (160, 320));
    assert!(image.pixels().any(|pixel| pixel[3] > 0));
}

#[test]
fn keyboard_includes_caps_and_ram_contains_the_integrations_led() {
    let image = thumbnail(&artwork::keys::KEY_FULL_WIDE).unwrap();
    assert!(image.pixels().any(|pixel| pixel.0 == [74, 75, 80, 255]));
    assert!(
        memory(0x102030)
            .pixels()
            .any(|pixel| pixel.0 == [16, 32, 48, 255])
    );
}
