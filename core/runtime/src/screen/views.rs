//! Gotowe strony dla dowolnego ekranu, ułożone z tych samych widżetów co
//! własne układy.
use super::{Display, Instrument, Kind, Page, Widget, import::convert};
use crate::oled::{self, Source};

/// Kolejne wskaźniki na ekranie kolorowym różnią się barwą, a napisy
/// pozostają białe.
const INKS: [[u8; 3]; 4] = [
    [67, 220, 183],
    [105, 190, 250],
    [255, 168, 92],
    [244, 108, 140],
];

impl Kind {
    /// Dane, które podaje wyłącznie silnik słuchawek i klawiatur SteelSeries.
    pub fn needs_engine(self) -> bool {
        let Kind::Instrument(item) = self else {
            return false;
        };
        matches!(
            item.element().source(),
            Some(
                Source::Download
                    | Source::Upload
                    | Source::Game
                    | Source::Chat
                    | Source::Mic
                    | Source::Spare
                    | Source::Battery
                    | Source::Typing
            )
        )
    }

    /// Napis, a nie wykres, kształt ani obraz.
    pub fn is_text(self) -> bool {
        match self {
            Kind::Instrument(item) => {
                matches!(item, Instrument::Caption(_) | Instrument::Value(..))
            }
            Kind::Text
            | Kind::Clock
            | Kind::ShortClock
            | Kind::StackedClock
            | Kind::Date
            | Kind::LongDate
            | Kind::Weekday
            | Kind::Uptime
            | Kind::Track
            | Kind::Artist
            | Kind::TrackTime => true,
            kind => crate::telemetry::Metric::from_kind(kind).is_some(),
        }
    }

    pub fn needs_sound(self) -> bool {
        matches!(self, Kind::Instrument(Instrument::Spectrum(_)))
    }
}

/// Strony dopasowane do proporcji ekranu. `engine`: ekran obsługuje silnik,
/// który zna ChatMix, mikrofon, sieć i tempo pisania.
pub fn views(display: Display, engine: bool) -> Vec<Page> {
    let area = if display.height * 2 >= display.width * 9 / 10 {
        oled::STATION
    } else {
        oled::KEYBOARD
    };
    let pages = oled::templates(area).into_iter().map(|page| {
        let mut inks = INKS.iter().cycle();
        let widgets = page.items.iter().filter_map(|item| {
            let mut widget = convert(item, area)?;
            if !display.mono && !widget.kind.is_text() {
                widget.color = *inks.next()?;
            }
            if display.round {
                inset(&mut widget);
            }
            Some(widget)
        });
        Page {
            widgets: widgets.collect(),
            name: page.name,
            background: [0; 3],
        }
    });
    pages
        .filter(|page| engine || !page.widgets.iter().any(|w| w.kind.needs_engine()))
        .collect()
}

/// Mieści stronę w kwadracie wpisanym w okrągły ekran. Tło na cały ekran
/// pozostaje bez zmian.
fn inset(widget: &mut Widget) {
    if widget.width == 1000 && widget.height == 1000 {
        return;
    }
    let shrink = |n: u16| (u32::from(n) * 720 / 1000) as u16;
    widget.x = 140 + shrink(widget.x);
    widget.y = 140 + shrink(widget.y);
    widget.width = shrink(widget.width).max(1);
    widget.height = shrink(widget.height).max(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::{Layout, Renderer};

    #[test]
    fn every_view_draws_example_data_on_every_kind_of_panel() {
        let panel = |width, height, round, mono| Display {
            width,
            height,
            round,
            mono,
        };
        for display in [
            panel(128, 40, false, true),
            panel(128, 64, false, true),
            panel(480, 480, true, false),
            panel(320, 240, false, false),
        ] {
            let all = views(display, true);
            assert!(all.len() > 15);
            let local = views(display, false);
            assert!(local.len() < all.len());
            for page in all {
                let layout = Layout {
                    widgets: page.widgets.clone(),
                    ..Default::default()
                };
                assert!(layout.valid(), "{}", page.name);
                let frame = Renderer::default().render_example(&layout, display);
                let lit = frame.rgb.chunks(3).filter(|p| *p != [0, 0, 0]).count();
                assert!(lit > 40, "{} {display:?}: {lit}", page.name);
            }
        }
    }
}
