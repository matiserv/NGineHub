//! A confirmed clip uses the same text compositor as the device displays.
//! Windows only receives the resulting transparent image.
use crate::widgets::{ACCENT, CARD, TEXT, TRACK};
use image::{Rgba, RgbaImage};
use ngine_core::{
    badge::Badge,
    screen::{Display, Kind, Layout, Renderer, Widget},
};
use ngine_platform::moments::{Window, overlay};

const SIZE: [u32; 2] = [244, 68];

pub(super) fn show_clip_notification(window: &Window, title: &str, body: &str) -> bool {
    let line = |s: &str| {
        s.chars()
            .filter(|c| !c.is_control())
            .take(96)
            .collect::<String>()
    };
    let (title, body) = (line(title), line(body));
    overlay::show(window, SIZE, move |w, h| {
        card(w, h, &title, &body).into_raw()
    })
}

fn card(width: u32, height: u32, title: &str, body: &str) -> RgbaImage {
    let rgb = |value: u32| {
        let [_, r, g, b] = value.to_be_bytes();
        [r, g, b]
    };
    let label = |text: &str, color, y, height| Widget {
        text: text.to_owned(),
        y,
        height,
        color: rgb(color),
        ..Widget::new(Kind::Text)
    };
    let layout = Layout {
        background: rgb(CARD),
        widgets: vec![label(title, ACCENT, 210, 172), label(body, TEXT, 490, 260)],
        ..Layout::default()
    };
    let display = Display {
        width: width - height - height / 5,
        height,
        round: false,
        mono: false,
    };
    let frame = Renderer::default().render(&layout, display);
    let mut image = RgbaImage::new(width, height);
    let stroke = (height as f32 / SIZE[1] as f32).max(1.0);
    let radius = height as f32 * 0.19;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let edge = |coord: u32, length: u32| {
            (radius - (coord.min(length - coord - 1) as f32 + 0.5)).max(0.0)
        };
        let inset = radius - edge(x, width).hypot(edge(y, height));
        let [r, g, b] = rgb(if inset < stroke { TRACK } else { CARD });
        *pixel = Rgba([r, g, b, (245.0 * (inset + 0.5).clamp(0.0, 1.0)) as u8]);
    }
    // ScreenNGine centers each text block. Align both rows to the same
    // left margin next to the standard NGineHub badge.
    let rows = frame
        .rgb
        .as_chunks::<3>()
        .0
        .chunks_exact(display.width as usize);
    let split = (height * 44 / 100) as usize;
    for range in [0..split, split..height as usize] {
        let lines = rows.clone().take(range.end).enumerate().skip(range.start);
        let left = lines
            .clone()
            .filter_map(|(_, row)| row.iter().position(|&p| p != layout.background))
            .min()
            .unwrap_or(0);
        for (y, row) in lines {
            for (x, &[r, g, b]) in row.iter().skip(left).enumerate() {
                if [r, g, b] != layout.background {
                    image.put_pixel(height + x as u32, y as u32, Rgba([r, g, b, 255]));
                }
            }
        }
    }
    let size = height * 3 / 5;
    let padding = i64::from((height - size) / 2);
    if let Some(badge) = RgbaImage::from_raw(size, size, Badge::Hub.rgba(size, true, false)) {
        image::imageops::overlay(&mut image, &badge, padding, padding);
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_notice_has_two_visible_lines_in_each_language_and_scale() {
        let all = [
            include_str!("../../../runtime/i18n/pl/moments.json"),
            include_str!("../../../runtime/i18n/en/moments.json"),
            include_str!("../../../runtime/i18n/de/moments.json"),
            include_str!("../../../runtime/i18n/fr/moments.json"),
        ];
        for json in all {
            let messages: serde_json::Value = serde_json::from_str(json).unwrap();
            let body = messages["moments.saved"].as_str().unwrap();
            for [w, h] in [[174, 48], SIZE, [488, 136]] {
                let img = card(w, h, "momentsNgine", body);
                for (line, start, end) in [("title", 15, 44), ("body", 44, 80)] {
                    let light = |p: &Rgba<u8>| p[0] > 170;
                    assert!(
                        img.enumerate_pixels().any(|(x, y, p)| x >= h
                            && y >= h * start / 100
                            && y < h * end / 100
                            && light(p)),
                        "{body} {line}"
                    );
                }
                assert_eq!(img.get_pixel(0, 0)[3], 0);
                assert!(
                    img.enumerate_pixels()
                        .all(|(x, _, p)| x < w - h / 6 || p[0] < 170)
                );
            }
        }
    }
}
