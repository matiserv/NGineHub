//! Dostęp aplikacji do włączonych ekranów. Klient nigdy nie dostaje uchwytu HID.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ngine_core::oled_sdk::{Content, Screen, Server};
use steelngine_core::Panel;
use steelngine_core::config::Config;
use steelngine_core::oled::{Align, Area, Font, Item, KEYBOARD, Kind, Page, STATION};

use super::Active;

const STATION_ID: &str = "station";
const KEYBOARD_ID: &str = "keyboard";

#[derive(Default)]
pub(super) struct Service {
    server: Option<Server>,
    published: Active,
    retry: Option<Instant>,
}

#[derive(Default)]
pub(super) struct Images {
    pub station: Option<Arc<Content>>,
    pub keyboard: Option<Arc<Content>>,
}

fn allowed(config: &Config, active: Active) -> Active {
    let screens = &config.screens;
    Active {
        station: active.station && screens.station.on && screens.station.sdk,
        keyboard: active.keyboard && screens.keyboard.on && screens.keyboard.sdk,
    }
}

fn descriptors(allowed: Active) -> Vec<Screen> {
    let mut list = Vec::new();
    let mut add = |id: &str, name: &str, (width, height): Area| {
        list.push(Screen {
            id: id.into(),
            name: name.into(),
            width,
            height,
        });
    };
    if allowed.station {
        add(STATION_ID, "SteelSeries Nova", STATION);
    }
    if allowed.keyboard {
        add(KEYBOARD_ID, "SteelSeries Apex", KEYBOARD);
    }
    list
}

impl Service {
    /// Szybka ponowna enumeracja USB może nastąpić pomiędzy dwoma odświeżeniami.
    /// Wycofujemy wtedy ekran od razu, żeby nie odziedziczył poprzedniej klatki.
    pub fn forget(&mut self, which: Panel) {
        let visible = match which {
            Panel::Keyboard => &mut self.published.keyboard,
            Panel::Station => &mut self.published.station,
        };
        if *visible {
            *visible = false;
            if let Some(server) = &self.server {
                server.set_screens(descriptors(self.published));
            }
        }
    }

    pub fn images(&mut self, config: &Config, active: Active, now: Instant) -> Images {
        let next = allowed(config, active);
        if self.server.is_none() {
            if next == Active::default() || self.retry.is_some_and(|at| now < at) {
                return Images::default();
            }
            match Server::start("steelngine") {
                Ok(server) => self.server = Some(server),
                Err(error) => {
                    if self.retry.is_none() {
                        ngine_core::trace::error("steel oled", format_args!("SDK server: {error}"));
                    }
                    self.retry = Some(now + Duration::from_secs(5));
                    return Images::default();
                }
            }
        }
        let Some(server) = &self.server else {
            return Images::default();
        };
        if self.published != next {
            // Usunięcie ekranu z listy kasuje też jego niewygasłe dane.
            server.set_screens(descriptors(next));
            self.published = next;
        }
        let read = |visible: bool, id| if visible { server.content(id) } else { None };
        Images {
            station: read(next.station, STATION_ID),
            keyboard: read(next.keyboard, KEYBOARD_ID),
        }
    }
}

pub(super) struct Text {
    pub value: String,
    pub since: Duration,
    pub page: Page,
}

impl Text {
    pub fn new(area: Area, value: &str, since: Duration) -> Self {
        Self {
            value: value.into(),
            since,
            page: text_page(area, value),
        }
    }
}

/// Każdy wiersz dostaje własny obszar. Za długie napisy przewija wspólny Painter.
fn text_page((width, height): Area, text: &str) -> Page {
    let lines = text.split('\n').take(4);
    let line_height = height / lines.clone().count();
    let items = lines
        .enumerate()
        .map(|(index, line)| {
            let chars = line.chars().count();
            let preferred = match chars {
                0..=12 => 20,
                13..=14 => 15,
                15..=18 => 13,
                _ => 10,
            };
            Item {
                kind: Kind::Text(line.into()),
                y: (index * line_height) as i16,
                w: width as u16,
                h: line_height as u16,
                font: Font::PixelBold,
                size: preferred.min(line_height as u8),
                align: Align::Center,
                ..Default::default()
            }
        })
        .collect();
    Page {
        items,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnecting_a_keyboard_does_not_interrupt_the_station() {
        let mut service = Service {
            published: Active {
                station: true,
                keyboard: true,
            },
            ..Default::default()
        };
        service.forget(Panel::Keyboard);
        assert!(service.published.station);
        assert!(!service.published.keyboard);
        service.forget(Panel::Station);
        assert_eq!(service.published, Active::default());
    }

    #[test]
    fn publishes_only_present_enabled_and_approved_displays() {
        let mut config = Config::default();
        let both = Active {
            station: true,
            keyboard: true,
        };
        config.screens.station.on = true;
        config.screens.keyboard.on = true;
        assert!(descriptors(allowed(&config, both)).is_empty());
        config.screens.keyboard.sdk = true;
        let list = descriptors(allowed(&config, both));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "keyboard");
        assert_eq!((list[0].width, list[0].height), (128, 40));
        config.screens.station.sdk = true;
        config.screens.keyboard.on = false;
        let list = descriptors(allowed(&config, both));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "station");
        assert_eq!((list[0].width, list[0].height), (128, 64));
        assert!(descriptors(allowed(&config, Active::default())).is_empty());
        config.screens.station.sdk = false;
        assert!(descriptors(allowed(&config, both)).is_empty());
    }
}
