//! Bufor układu powiązany z czasem życia jednego otwarcia urządzenia.
//! Animacja może odświeżać się szybciej niż odczyt pliku konfiguracyjnego.
use crate::oled::{Area, render::Bitmap};
use crate::screen::{self, Frame, Layout, Renderer};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

const PERIOD: Duration = super::CALM;

#[derive(Default)]
pub(super) struct Pages {
    device: Option<Weak<str>>,
    read: Option<Instant>,
    layout: Option<Layout>,
    renderer: Option<Renderer>,
    cached: Option<(Duration, Bitmap)>,
    pub(super) feeds: screen::Feeds,
    pub(super) demand: screen::Demand,
}

impl Pages {
    pub(super) fn reload(
        &mut self,
        id: Option<&Arc<str>>,
        now: Instant,
        load: impl FnOnce(&str) -> Layout,
    ) -> bool {
        let Some(id) = id else {
            if self.device.is_some() {
                *self = Self::default();
            }
            return false;
        };
        let weak = Arc::downgrade(id);
        if !self.device.as_ref().is_some_and(|d| d.ptr_eq(&weak)) {
            *self = Self {
                device: Some(weak),
                ..Self::default()
            };
        }
        if self
            .read
            .is_none_or(|last| now.saturating_duration_since(last) >= PERIOD)
        {
            let layout = load(id);
            self.read = Some(now);
            self.layout = layout.enabled.then_some(layout);
            self.demand = self.layout.as_ref().map(Layout::demand).unwrap_or_default();
            if self.layout.is_none() {
                self.renderer = None;
                self.cached = None;
            }
        }
        self.layout.is_some()
    }

    pub fn active(&self) -> bool {
        self.layout.is_some()
    }

    pub(super) fn approved(&self) -> Option<&Layout> {
        self.layout.as_ref().filter(|layout| layout.app_content)
    }

    #[cfg(test)]
    fn draw(&mut self, area: Area, clock: Duration) -> Option<Bitmap> {
        self.draw_live(area, clock, &Default::default())
    }
    pub fn draw_live(
        &mut self,
        area: Area,
        clock: Duration,
        live: &crate::oled::Live,
    ) -> Option<Bitmap> {
        let layout = self.layout.as_ref()?;
        if let Some((at, image)) = &self.cached
            && clock.saturating_sub(*at)
                < if self.demand.animated {
                    super::LIVELY
                } else {
                    PERIOD
                }
        {
            return Some(image.clone());
        }
        let frame = self
            .renderer
            .get_or_insert_with(Renderer::default)
            .render_live(
                layout,
                screen::Display {
                    width: area.0 as u32,
                    height: area.1 as u32,
                    mono: true,
                    round: false,
                },
                live,
                self.feeds,
            );
        let image = bitmap(area, frame)?;
        self.cached = Some((clock, image.clone()));
        Some(image)
    }
}

pub fn bitmap((w, h): Area, frame: Frame) -> Option<Bitmap> {
    if w == 0
        || h == 0
        || frame.width as usize != w
        || frame.height as usize != h
        || frame.rgb.len() != w.checked_mul(h)?.checked_mul(3)?
    {
        return None;
    }
    let mut image = Bitmap::new(w, h);
    for (index, level) in frame.mono().into_iter().enumerate() {
        if level != 0 {
            image.set(index % w, index / w, true);
        }
    }
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oled::{KEYBOARD, STATION};

    fn white() -> Layout {
        Layout {
            enabled: true,
            background: [255; 3],
            widgets: Vec::new(),
            ..Layout::default()
        }
    }

    #[test]
    fn app_content_requires_the_exact_enabled_session_and_explicit_consent() {
        use super::super::{Input, Screen, Timeline};
        use crate::oled::Display;
        use crate::oled_sdk::Content;

        let id: Arc<str> = "current".into();
        let mut screen = Screen::new(STATION);
        let now = Instant::now();
        let off = Display::default();
        let previous = Display {
            on: true,
            sdk: true,
            ..Default::default()
        };
        let live = Default::default();
        let mut clock = Timeline::default();
        let sdk = Content::Frame(vec![0; STATION.0 * STATION.1 / 8]);
        let mut draw = |second: u64, display: &Display, enabled: bool, app_content: bool| {
            let at = now + Duration::from_secs(second);
            screen.custom.reload(Some(&id), at, |_| Layout {
                enabled,
                app_content,
                ..white()
            });
            assert_eq!(
                screen.allows_app_content(Some(&id), at),
                enabled && app_content
            );
            let tick = clock.tick(at, &live, Default::default(), Duration::ZERO);
            screen
                .present(
                    &tick,
                    Input {
                        device: Some(&id),
                        enabled: display.on,
                        display,
                        held: None,
                        sdk: Some(&sdk),
                        overlay: None,
                    },
                )
                .0
        };
        // A role-based grant cannot be inherited by a different USB device.
        assert_eq!(
            draw(0, &previous, true, false).unwrap().unwrap().lit(),
            STATION.0 * STATION.1
        );
        assert_eq!(draw(1, &off, true, true).unwrap().unwrap().lit(), 0);
        assert_eq!(
            draw(2, &off, true, false).unwrap().unwrap().lit(),
            STATION.0 * STATION.1
        );
        assert_eq!(draw(3, &off, false, true), Some(None));
        assert!(!screen.allows_app_content(None, now + Duration::from_secs(4)));
    }

    #[test]
    fn both_oled_formats_preserve_corners_without_crossing_rows() {
        for area @ (w, h) in [STATION, KEYBOARD] {
            let mut rgb = vec![0; w * h * 3];
            for point in [w - 1, w, w * h - 1] {
                rgb[3 * point..3 * point + 3].fill(255);
            }
            let frame = Frame {
                width: w as u32,
                height: h as u32,
                rgb,
            };
            let image = bitmap(area, frame).unwrap();
            assert!(image.get(w - 1, 0) && image.get(0, 1) && image.get(w - 1, h - 1));
            assert_eq!(image.lit(), 3);
        }
        assert!(
            bitmap(
                STATION,
                Frame {
                    width: 128,
                    height: 64,
                    rgb: vec![0; 10]
                }
            )
            .is_none()
        );
    }

    #[test]
    fn a_temporary_screen_layout_is_limited_to_ten_frames_and_releases_to_the_saved_layout() {
        let mut pages = Pages::default();
        let id = Arc::<str>::from("fixture");
        let start = Instant::now();
        pages.reload(Some(&id), start, |_| white());
        let base = pages.draw(STATION, Duration::ZERO).unwrap();
        let overlay = Layout {
            background: [0; 3],
            ..white()
        };
        pages.reload(Some(&id), start + PERIOD, |_| overlay);
        assert_eq!(
            pages.draw(STATION, PERIOD - Duration::from_millis(1)),
            Some(base.clone())
        );
        assert_eq!(pages.draw(STATION, PERIOD).unwrap().lit(), 0);
        pages.reload(Some(&id), start + PERIOD * 2, |_| white());
        assert_eq!(pages.draw(STATION, PERIOD * 2), Some(base));
    }

    #[test]
    fn custom_pages_yield_to_existing_sdk_games_and_page_editing() {
        use super::super::{Content, Display, Events, Frame as Request, Live, Screen};
        let id = Arc::<str>::from("fixture");
        let now = Instant::now();
        let mut legacy = Display {
            on: true,
            sdk: true,
            transition: super::super::Transition::Wipe,
            shift: false,
            invert: false,
            ..Display::default()
        };
        let off = Display {
            on: false,
            ..legacy.clone()
        };
        for mut screen in [Screen::new(KEYBOARD), Screen::new(STATION)] {
            let (w, h) = screen.area;
            legacy.pages = screen.templates.clone();
            assert!(legacy.pages.len() > 1);
            let live = Live::default();
            let mut request = Request {
                display: &legacy,
                live: &live,
                sdk: None,
                held: None,
                idle: Duration::ZERO,
                clock: Duration::ZERO,
                skipped: 0,
                events: Events {
                    dial: false,
                    track: false,
                    battery: false,
                },
            };
            let original = screen.refresh(&request, None).0.unwrap().unwrap();
            assert_eq!(screen.last.as_ref().map(|(index, _)| *index), Some(0));
            assert!(screen.custom.reload(Some(&id), now, |_| white()));
            let custom = screen.refresh(&request, None).0.unwrap().unwrap();
            assert_eq!(custom.lit(), w * h);
            assert_eq!(screen.refresh(&request, None).0, None);
            let sdk = Content::Frame(vec![0; w * h / 8]);
            request.sdk = Some(&sdk);
            assert_eq!(screen.refresh(&request, None).0.unwrap().unwrap().lit(), 0);
            request.sdk = None;
            assert_eq!(screen.refresh(&request, None).0, Some(Some(custom.clone())));
            let game = Bitmap::new(w, h);
            assert_eq!(
                screen.refresh(&request, Some(game.clone())).0,
                Some(Some(game))
            );
            request.held = Some(0);
            assert_eq!(screen.refresh(&request, None).0, Some(Some(original)));
            request.held = None;
            request.clock = Duration::from_secs(u64::from(legacy.rotate.max(1)));
            screen
                .custom
                .reload(Some(&id), now + Duration::from_secs(1), |_| {
                    Layout::default()
                });
            // Czas nakładki nie przewija pod spodem poprzedniej strony.
            request.sdk = Some(&sdk);
            assert_eq!(screen.refresh(&request, None).0.unwrap().unwrap().lit(), 0);
            request.sdk = None;
            let _ = screen.refresh(&request, None);
            assert_eq!(screen.paused, request.clock);
            assert_eq!(screen.last.as_ref().map(|(index, _)| *index), Some(0));
            assert!(screen.suspended.is_none());
            screen
                .custom
                .reload(Some(&id), now + Duration::from_secs(2), |_| white());
            request.display = &off;
            assert_eq!(screen.refresh(&request, None).0, Some(Some(custom)));
            screen
                .custom
                .reload(Some(&id), now + Duration::from_secs(3), |_| {
                    Layout::default()
                });
            assert_eq!(screen.refresh(&request, None).0, Some(None));
        }
    }

    #[test]
    fn reconnecting_a_second_unit_never_reuses_the_first_layout() {
        let mut pages = Pages::default();
        let now = Instant::now();
        let a = Arc::<str>::from("physical-a");
        let b = Arc::<str>::from("physical-b");
        assert!(pages.reload(Some(&a), now, |id| {
            assert_eq!(id, "physical-a");
            white()
        }));
        assert!(pages.reload(Some(&a), now, |_| panic!("cached")));
        assert!(!pages.reload(Some(&b), now, |id| {
            assert_eq!(id, "physical-b");
            Layout::default()
        }));
        assert!(pages.draw(KEYBOARD, Duration::ZERO).is_none());
        assert!(pages.reload(Some(&b), now + Duration::from_secs(1), |_| white()));
        assert!(!pages.reload(None, now + Duration::from_secs(2), |_| panic!("unplugged")));
        assert!(pages.draw(STATION, Duration::ZERO).is_none());
    }
    #[test]
    fn animated_layouts_use_the_existing_fast_deadline_but_files_stay_throttled() {
        use crate::{
            oled::Scene,
            screen::{Kind, Widget},
        };
        let id = Arc::<str>::from("fixture");
        let mut pages = Pages::default();
        let now = Instant::now();
        let motion = Layout {
            enabled: true,
            widgets: vec![Widget::new(Kind::Motion(Scene::Stars))],
            ..Default::default()
        };
        pages.reload(Some(&id), now, |_| motion);
        assert!(pages.demand.animated);
        let _ = pages.draw(STATION, Duration::ZERO);
        pages.reload(Some(&id), now + super::super::LIVELY, |_| {
            panic!("reopened the file")
        });
        let _ = pages.draw(STATION, super::super::LIVELY);
        assert_eq!(
            pages.cached.as_ref().map(|(at, _)| *at),
            Some(super::super::LIVELY)
        );
    }
}
