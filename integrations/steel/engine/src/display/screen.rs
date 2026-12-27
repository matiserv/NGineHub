//! ScreenNGine zamienia wyłącznie warstwę stron. Właścicielem HID pozostaje
//! wątek urządzenia, a dekodowanie grafiki odbywa się poza tym wątkiem.
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use ngine_core::screen::{self, Frame, Layout, Renderer};
use ngine_oled::Bitmap;
use steelngine_core::{
    oled::{Area, STATION},
    screens,
};

type Slot = Mutex<Option<Weak<str>>>;
const PERIOD: Duration = Duration::from_millis(100);
fn slot(area: Area) -> &'static Slot {
    static STATION_ID: Slot = Mutex::new(None);
    static KEYBOARD_ID: Slot = Mutex::new(None);
    if area == STATION {
        &STATION_ID
    } else {
        &KEYBOARD_ID
    }
}

/// Silnik ma po jednym wątku na stację i klawiaturę. Tylko dla urządzenia,
/// którego kolekcję naprawdę otworzył dany wątek, wybieramy układ z huba.
/// Zakończenie wątku unieważnia Weak również przy utracie połączenia.
pub(crate) fn mount(pid: u16, id: Option<&str>) -> Option<Arc<str>> {
    let area = screens::area(pid)?;
    let id = id?;
    if id.trim().is_empty() {
        return None;
    }
    let instance: Arc<str> = screens::id(id).into();
    *slot(area).lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::downgrade(&instance));
    Some(instance)
}

#[derive(Default)]
pub(super) struct Pages {
    device: Option<Weak<str>>,
    read: Option<Instant>,
    layout: Option<Layout>,
    renderer: Option<Renderer>,
    cached: Option<(Duration, Bitmap)>,
}

impl Pages {
    pub fn update(&mut self, area: Area, now: Instant) -> bool {
        let id = slot(area)
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(Weak::upgrade);
        self.reload(id.as_ref(), now, screen::load)
    }

    fn reload(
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

    pub fn draw(&mut self, area: Area, clock: Duration) -> Option<Bitmap> {
        let layout = self.layout.as_ref()?;
        if let Some((at, image)) = &self.cached
            && clock.saturating_sub(*at) < PERIOD
        {
            return Some(image.clone());
        }
        let frame = self
            .renderer
            .get_or_insert_with(Renderer::default)
            .render(layout, screens::display(area));
        let image = bitmap(area, frame)?;
        self.cached = Some((clock, image.clone()));
        Some(image)
    }
}

pub(crate) fn bitmap((w, h): Area, frame: Frame) -> Option<Bitmap> {
    if frame.width as usize != w || frame.height as usize != h || frame.rgb.len() != 3 * w * h {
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
    use steelngine_core::oled::KEYBOARD;

    fn white() -> Layout {
        Layout {
            enabled: true,
            background: [255; 3],
            widgets: Vec::new(),
            ..Layout::default()
        }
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
        use super::super::{Content, Display, Displays, Events, Frame as Request, Live};
        let mut displays = Displays::new();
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
        for screen in [&mut displays.keyboard, &mut displays.station] {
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
}
