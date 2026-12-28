//! Jednokierunkowa konwersja starszych projektów OLED do szkicu Ekranów.
//! Import nie uruchamia wyświetlacza i nie odczytuje plików multimedialnych.
use super::{Instrument, Kind, Layout, MAX_PAGES, Page, Widget};
use crate::oled::{Area, DateStyle, Display, Item, Kind as Old, Source};

/// Druga wartość oznacza liczbę pominiętych elementów. Nawet przy całkowicie
/// nieobsługiwanej stronie zwracamy jej nazwę i licznik, zamiast udawać brak
/// projektu. Nie przenosimy uprawnień SDK, alertów ani stanu przejęcia ekranu.
pub fn import_oled(display: &Display, area: Area) -> Option<(Layout, usize)> {
    if display.pages.is_empty() || area.0 == 0 || area.1 == 0 {
        return None;
    }
    let mut skipped = 0;
    let mut pages = Vec::new();
    for old in &display.pages {
        if pages.len() == MAX_PAGES {
            skipped += old.items.len();
            continue;
        }
        let mut page = Page {
            name: old
                .name
                .chars()
                .filter(|c| !c.is_control())
                .take(64)
                .collect(),
            background: if display.invert { [255; 3] } else { [0; 3] },
            widgets: Vec::new(),
        };
        let mut media = 0;
        for item in &old.items {
            if page.widgets.len() >= 64 {
                skipped += 1;
                continue;
            }
            let Some(mut widget) = convert(item, area) else {
                skipped += 1;
                continue;
            };
            if widget.kind == Kind::Media {
                if media == 4 {
                    skipped += 1;
                    continue;
                }
                media += 1;
            }
            if display.invert != item.invert {
                widget.color = [0; 3];
            }
            page.widgets.push(widget);
        }
        pages.push(page);
    }
    let first = pages.remove(0);
    let layout = Layout {
        enabled: false,
        burn_in_shift: display.shift,
        blank_after: display.sleep,
        page_name: first.name,
        background: first.background,
        widgets: first.widgets,
        other_pages: pages,
        ..Layout::default()
    };
    layout.valid().then_some((layout, skipped))
}

// Renderer zaokrągla obie krawędzie w dół. Zaokrąglenie przy imporcie w górę
// odtwarza oryginalne piksele i wspólną krawędź sąsiadujących obiektów.
fn axis(origin: i16, length: u16, pixels: usize) -> Option<(u16, u16)> {
    let edge = |position: i32| {
        let clipped = (position.max(0) as usize).min(pixels);
        (clipped * 1000).div_ceil(pixels) as u16
    };
    let start = edge(i32::from(origin));
    let end = edge(i32::from(origin) + i32::from(length));
    (end > start).then(|| (start, end - start))
}

pub(super) fn convert(item: &Item, area: Area) -> Option<Widget> {
    let (x, width) = axis(item.x, item.w, area.0)?;
    let (y, height) = axis(item.y, item.h, area.1)?;
    let kind = match &item.kind {
        Old::Time { seconds: false, .. } => Kind::ShortClock,
        Old::Time { .. } => Kind::Clock,
        Old::Analog { .. } => Kind::Analog,
        Old::Binary => Kind::Binary,
        Old::Date(DateStyle::Long) => Kind::LongDate,
        Old::Date(DateStyle::Weekday) => Kind::Weekday,
        Old::Date(DateStyle::Short) => Kind::Date,
        Old::Motion(scene) => Kind::Motion(*scene),
        Old::Text(_) | Old::Sample => Kind::Text,
        Old::Caption(source) => Kind::Instrument(Instrument::Caption(*source)),
        Old::Title => Kind::Track,
        Old::Artist => Kind::Artist,
        Old::TrackBar => Kind::TrackBar,
        Old::TrackTime => Kind::TrackTime,
        Old::Value { source, label } => Kind::Instrument(Instrument::Value(*source, *label)),
        Old::Graph(Source::Cpu) => Kind::CpuGraph,
        Old::Image { .. } => Kind::Media,
        Old::Bar(source) => Kind::Instrument(Instrument::Bar(*source)),
        Old::Ring(source) => Kind::Instrument(Instrument::Ring(*source)),
        Old::Graph(source) => Kind::Instrument(Instrument::Graph(*source)),
        Old::Gauge(source) => Kind::Instrument(Instrument::Gauge(*source)),
        Old::Column(source) => Kind::Instrument(Instrument::Column(*source)),
        Old::Cells(source) => Kind::Instrument(Instrument::Cells(*source)),
        Old::Battery => Kind::Instrument(Instrument::Battery),
        Old::Spectrum(style) => Kind::Instrument(Instrument::Spectrum(*style)),
        Old::Symbol(symbol) => Kind::Instrument(Instrument::Symbol(*symbol)),
        Old::Frame => Kind::Instrument(Instrument::Frame),
        Old::Line => Kind::Instrument(Instrument::Line),
    };
    let text = match &item.kind {
        Old::Image { path, .. } => path.to_str()?,
        _ => item.kind.caption().unwrap_or_default(),
    };
    if text.len() > 4096 || text.contains('\0') {
        return None;
    }
    Some(Widget {
        x,
        y,
        width,
        height,
        text: text.to_owned(),
        ..Widget::new(kind)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oled::{KEYBOARD, Page as OldPage, STATION, Scene, Tone};

    fn item(kind: Old) -> Item {
        Item {
            kind,
            ..Item::default()
        }
    }

    #[test]
    fn migration_preserves_page_order_positions_and_the_original_without_taking_control() {
        let old = Display {
            on: true,
            sdk: true,
            invert: true,
            shift: true,
            sleep: 3,
            pages: vec![
                OldPage {
                    name: "A".into(),
                    items: vec![
                        Item {
                            x: 17,
                            y: 1,
                            w: 51,
                            h: 12,
                            ..item(Old::Text("Poznań".into()))
                        },
                        item(Old::Battery),
                        item(Old::Motion(Scene::Cat)),
                    ],
                },
                OldPage {
                    name: "B".into(),
                    items: vec![item(Old::Artist), item(Old::Graph(Source::Cpu))],
                },
            ],
            ..Display::default()
        };
        let before = old.clone();
        for area in [KEYBOARD, STATION] {
            let (mut layout, skipped) = import_oled(&old, area).unwrap();
            assert_eq!(skipped, 0);
            assert!(
                layout.valid()
                    && layout.burn_in_shift
                    && !layout.enabled
                    && !layout.notifications
                    && !layout.app_content
            );
            assert_eq!(layout.blank_after, 3);
            assert_eq!(layout.page_count(), 2);
            assert_eq!(layout.page_name, "A");
            assert_eq!(layout.background, [255; 3]);
            let label = &layout.widgets[0];
            assert_eq!(label.text, "Poznań");
            assert_eq!(label.x as usize * area.0 / 1000, 17);
            assert_eq!(label.y as usize * area.1 / 1000, 1);
            assert_eq!((label.x + label.width) as usize * area.0 / 1000, 68);
            assert_eq!(
                layout.widgets[1].kind,
                Kind::Instrument(Instrument::Battery)
            );
            assert_eq!(layout.widgets[2].kind, Kind::Motion(Scene::Cat));
            assert!(layout.select_page(1));
            assert_eq!(layout.page_name, "B");
            assert_eq!(layout.widgets[0].kind, Kind::Artist);
            assert_eq!(layout.widgets[1].kind, Kind::CpuGraph);
        }
        assert_eq!(old, before);
    }

    #[test]
    fn import_retains_conditional_meters_and_rejects_excess_images() {
        let mut old = Display::default();
        assert!(import_oled(&old, KEYBOARD).is_none());
        old.pages.push(OldPage {
            name: "\n".repeat(90),
            items: vec![item(Old::Bar(Source::Mic))],
        });
        let (empty, count) = import_oled(&old, KEYBOARD).unwrap();
        assert_eq!(count, 0);
        assert_eq!(
            empty.widgets[0].kind,
            Kind::Instrument(Instrument::Bar(Source::Mic))
        );
        assert!(import_oled(&old, (0, 40)).is_none());
        let image = item(Old::Image {
            path: "nonexistent.gif".into(),
            tone: Tone::Sharp,
        });
        old.pages.push(OldPage {
            name: "B".repeat(100),
            items: vec![image; 5],
        });
        old.pages.push(OldPage {
            name: "C".into(),
            items: vec![item(Old::Title); 65],
        });
        old.pages.resize(
            MAX_PAGES + 1,
            OldPage {
                name: "D".into(),
                items: vec![item(Old::Text("x".into()))],
            },
        );
        let (layout, count) = import_oled(&old, STATION).unwrap();
        assert_eq!(count, 3);
        assert!(layout.valid());
        assert_eq!(layout.page_count(), MAX_PAGES);
        assert_eq!(layout.page(1).unwrap().widgets.len(), 4);
        assert_eq!(layout.page(2).unwrap().widgets.len(), 64);
        assert_eq!(axis(-2, 6, 40), Some((0, 100)));
        assert_eq!(axis(i16::MIN, u16::MAX, 128), Some((0, 1000)));
        assert_eq!(axis(128, 8, 128), None);
    }
}
