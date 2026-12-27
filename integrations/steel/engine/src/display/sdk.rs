//! Dostęp aplikacji do włączonych ekranów. Klient nigdy nie dostaje uchwytu HID.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ngine_core::oled_sdk::{Content, Screen, Server};
use steelngine_core::Panel;
use steelngine_core::oled::{Area, KEYBOARD, STATION};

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

    pub fn images(&mut self, next: Active, now: Instant) -> Images {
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
    fn publishes_only_the_approved_primary_surfaces() {
        assert!(descriptors(Active::default()).is_empty());
        let list = descriptors(Active {
            keyboard: true,
            station: false,
        });
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "keyboard");
        assert_eq!((list[0].width, list[0].height), (128, 40));
        let list = descriptors(Active {
            keyboard: false,
            station: true,
        });
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "station");
        assert_eq!((list[0].width, list[0].height), (128, 64));
        assert_eq!(
            descriptors(Active {
                keyboard: true,
                station: true
            })
            .len(),
            2
        );
    }
}
