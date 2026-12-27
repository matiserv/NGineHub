//! Wybiera, co pokazać na obu ekranach OLED.

mod screen;
mod sdk;
pub(crate) use screen::bitmap;
pub(crate) use screen::mount;

use std::time::{Duration, Instant};

use ngine_core::oled_sdk::Content;
use ngine_oled::{Bitmap, Painter, TRANSITION, blend};
use steelngine_core::config::Config;
use steelngine_core::oled::{
    Align, Area, Display, Item, KEYBOARD, Kind, Live, Page, STATION, Source, Symbol, Transition,
    scene, templates,
};
use steelngine_core::{Panel, State, keyboards};

use crate::gamesense::GameSense;

const DIAL_SHOWN: Duration = Duration::from_secs(2);
const TRACK_SHOWN: Duration = Duration::from_secs(4);
const BATTERY_SHOWN: Duration = Duration::from_secs(5);
const BATTERY_EVERY: Duration = Duration::from_secs(300);
const CALM: Duration = Duration::from_millis(100);
const LIVELY: Duration = Duration::from_millis(40);

pub struct Displays {
    started: Instant,
    station: Screen,
    keyboard: Screen,
    sdk: sdk::Service,
    dial: Option<Instant>,
    track: Option<Instant>,
    title: String,
    battery: Option<Instant>,
    /// Strona przytrzymana na czas edycji w panelu.
    held: Option<(Panel, usize)>,
    /// Ile razy użytkownik kazał przejść dalej.
    skipped: usize,
}

struct Screen {
    area: Area,
    custom: screen::Pages,
    suspended: Option<Duration>,
    paused: Duration,
    painter: Painter,
    templates: Vec<Page>,
    /// Ostatnio wysłany obraz. `None`: ekran należy do urządzenia.
    shown: Option<Bitmap>,
    /// Numer i obraz ostatniej zwykłej strony.
    last: Option<(usize, Bitmap)>,
    /// Strona, która właśnie znika, i początek przejścia.
    leaving: Option<(Bitmap, Duration)>,
    /// Treść SDK pozostaje w pamięci tylko do końca transmisji.
    sdk_text: Option<sdk::Text>,
}

/// Zmiana dla jednego ekranu: `None` nic, `Some(None)` oddaj urządzeniu.
pub type Change = Option<Option<Bitmap>>;

/// Czego potrzebują widoczne strony.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    pub music: bool,
    pub stats: bool,
    pub sound: bool,
    pub keys: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Active {
    station: bool,
    keyboard: bool,
}

impl Active {
    pub fn new(config: &Config, state: &State) -> Self {
        Self {
            station: config.screens.station.on && state.nova.is_some(),
            keyboard: config.screens.keyboard.on
                && state
                    .keyboard
                    .and_then(keyboards::find)
                    .is_some_and(|model| model.screen != keyboards::Screen::None),
        }
    }
}

pub fn needs(config: &Config, state: &State) -> Needs {
    let active = Active::new(config, state);
    let screens = [
        active.station.then_some(&config.screens.station),
        active.keyboard.then_some(&config.screens.keyboard),
    ];
    let active = || screens.into_iter().flatten();
    let uses = |wanted: fn(&Item) -> bool| active().any(|s| s.pages.iter().any(|p| p.uses(wanted)));
    Needs {
        music: uses(|item| item.kind.needs_music()) || active().any(|s| s.show_track),
        stats: uses(|item| item.kind.needs_stats()),
        sound: uses(Item::needs_sound),
        keys: uses(Item::needs_keys),
    }
}

impl Displays {
    pub fn new() -> Self {
        let screen = |area| Screen {
            area,
            custom: screen::Pages::default(),
            suspended: None,
            paused: Duration::ZERO,
            painter: Painter::default(),
            templates: templates(area),
            shown: None,
            last: None,
            leaving: None,
            sdk_text: None,
        };
        Self {
            started: Instant::now(),
            station: screen(STATION),
            keyboard: screen(KEYBOARD),
            sdk: sdk::Service::default(),
            dial: None,
            track: None,
            title: String::new(),
            battery: None,
            held: None,
            skipped: 0,
        }
    }

    pub fn dial_moved(&mut self) {
        self.dial = Some(Instant::now());
    }

    pub fn next_page(&mut self) {
        self.skipped += 1;
    }

    pub fn hold(&mut self, page: Option<(Panel, usize)>) {
        self.held = page;
    }

    /// Urządzenie wróciło i nie pamięta obrazu.
    pub fn forget(&mut self, which: Panel) {
        self.sdk.forget(which);
        let screen = match which {
            Panel::Station => &mut self.station,
            Panel::Keyboard => &mut self.keyboard,
        };
        screen.shown = None;
        screen.sdk_text = None;
        screen.suspended = None;
        screen.paused = Duration::ZERO;
    }

    /// Zwraca zmiany dla stacji i klawiatury oraz czas do następnej klatki.
    pub fn refresh(
        &mut self,
        config: &Config,
        active: Active,
        live: &Live,
        games: &GameSense,
        idle: Duration,
    ) -> (Change, Change, Duration) {
        let now = Instant::now();
        let title = live.track.as_ref().map_or("", |t| &t.title);
        if title != self.title {
            self.title = title.into();
            self.track = (!title.is_empty()).then_some(now);
        }
        // Najniższy stopień baterii to 1 z 8.
        let low = live.battery.is_some_and(|b| b <= 1) && !live.charging;
        if !low {
            self.battery = None;
        } else if self.battery.is_none_or(|at| now - at > BATTERY_EVERY) {
            self.battery = Some(now);
        }

        let recent = |at: Option<Instant>, length| at.is_some_and(|at| now - at < length);
        let events = Events {
            dial: recent(self.dial, DIAL_SHOWN),
            track: recent(self.track, TRACK_SHOWN),
            battery: recent(self.battery, BATTERY_SHOWN),
        };
        let clock = now - self.started;
        let held = |which| self.held.filter(|(held, _)| *held == which).map(|h| h.1);
        let (station_held, keyboard_held) = (held(Panel::Station), held(Panel::Keyboard));
        let images = self.sdk.images(config, active, now);
        let mut pace = CALM;
        let mut run = |screen: &mut Screen,
                       display: &Display,
                       held: Option<usize>,
                       enabled: bool,
                       sdk: Option<&Content>| {
            let custom = screen.custom.update(screen.area, now);
            if !enabled && !custom {
                // Wyłączony ekran nie przyjmuje również klatek z GameSense.
                screen.last = None;
                screen.leaving = None;
                screen.sdk_text = None;
                screen.suspended = None;
                screen.paused = Duration::ZERO;
                return screen.shown.take().map(|_| None);
            }
            let game = enabled.then(|| games.screen(screen.area, now)).flatten();
            let frame = Frame {
                display,
                live,
                clock,
                idle,
                held,
                skipped: self.skipped,
                events,
                sdk,
            };
            let (change, lively) = screen.refresh(&frame, game);
            if lively {
                pace = LIVELY;
            }
            change
        };
        let station = run(
            &mut self.station,
            &config.screens.station,
            station_held,
            active.station,
            images.station.as_deref(),
        );
        let keyboard = run(
            &mut self.keyboard,
            &config.screens.keyboard,
            keyboard_held,
            active.keyboard,
            images.keyboard.as_deref(),
        );
        (station, keyboard, pace)
    }
}

#[derive(Clone, Copy)]
struct Events {
    dial: bool,
    track: bool,
    battery: bool,
}

struct Frame<'a> {
    display: &'a Display,
    sdk: Option<&'a Content>,
    live: &'a Live,
    clock: Duration,
    idle: Duration,
    held: Option<usize>,
    skipped: usize,
    events: Events,
}

impl Screen {
    fn refresh(&mut self, frame: &Frame, game: Option<Bitmap>) -> (Change, bool) {
        let overlay = self.custom.active() || (frame.display.sdk && frame.sdk.is_some());
        if overlay {
            self.suspended.get_or_insert(frame.clock);
        } else if let Some(since) = self.suspended.take() {
            self.paused += frame.clock.saturating_sub(since);
        }
        if !frame.display.sdk || !matches!(frame.sdk, Some(Content::Text(_))) {
            self.sdk_text = None;
        }
        let mut lively = false;
        let image = game.or_else(|| {
            if !frame.display.on {
                let custom = self.custom.draw(self.area, frame.clock);
                lively = custom.is_some();
                return custom;
            }
            let (image, moves) = self.draw(frame);
            lively = moves;
            Some(image)
        });
        if image == self.shown {
            return (None, lively);
        }
        self.shown = image.clone();
        (Some(image), lively)
    }

    fn draw(&mut self, frame: &Frame) -> (Bitmap, bool) {
        let Frame {
            display,
            live,
            clock,
            ..
        } = *frame;
        // Captions depend on the language. Pick overlays by content, even
        // when the engine cached them before the Hub switched languages.
        let overlay = |kind: Kind| {
            self.templates
                .iter()
                .find(|page| page.uses(|item| item.kind == kind))
        };
        let warning = low_battery(self.area, live);
        let event = if frame.held.is_some() {
            None
        } else if frame.events.dial && display.show_dial {
            overlay(Kind::Bar(Source::Game))
        } else if frame.events.battery && display.show_battery {
            Some(&warning)
        } else if frame.events.track && display.show_track {
            overlay(Kind::Title)
        } else {
            None
        };
        let asleep = display.sleep > 0
            && frame.idle >= Duration::from_secs(display.sleep as u64 * 60)
            && event.is_none()
            && frame.held.is_none();
        if asleep {
            (self.last, self.leaving) = (None, None);
            let Some(saver) = display.saver else {
                return (Bitmap::new(self.area.0, self.area.1), false);
            };
            let page = Page {
                items: vec![scene(saver, self.area.1)],
                ..Default::default()
            };
            return (self.painter.page(self.area, &page, live, clock), true);
        }

        // Zgoda dotyczy tylko tego ekranu. Nie dodajemy aplikacji do stron
        // ani do historii przejść, więc po wygaśnięciu wraca bieżąca strona.
        if let Some(content) = frame.sdk.filter(|_| display.sdk && event.is_none()) {
            (self.last, self.leaving) = (None, None);
            let image = match content {
                Content::Frame(bytes) => Bitmap::from_rows(self.area, bytes.iter().copied()),
                Content::Text(value) => {
                    if self
                        .sdk_text
                        .as_ref()
                        .is_none_or(|text| text.value != *value)
                    {
                        self.sdk_text = Some(sdk::Text::new(self.area, value, clock));
                    }
                    let text = self.sdk_text.as_ref().unwrap();
                    self.painter
                        .page(self.area, &text.page, live, clock - text.since)
                }
            };
            return (finish(image, frame), true);
        }

        if event.is_none()
            && frame.held.is_none()
            && let Some(image) = self.custom.draw(self.area, frame.clock)
        {
            (self.last, self.leaving) = (None, None);
            // ScreenNGine stosuje własne przesuwanie pikseli i wygaszanie.
            return (image, true);
        }
        let turn = clock.saturating_sub(self.paused).as_secs() / display.rotate.max(1) as u64;
        let chosen = frame.held.or_else(|| {
            let count = display.pages.len();
            (count > 0).then(|| (turn as usize + frame.skipped) % count)
        });
        // Włączony ekran bez stron pokazuje zegar.
        let page = event
            .or_else(|| display.pages.get(chosen?))
            .unwrap_or(&self.templates[0]);
        let mut lively = page.uses(Item::is_lively);
        let mut image = self.painter.page(self.area, page, live, clock);
        // Zdarzenia i edycja mają być widoczne od razu.
        let plain = event.is_none() && frame.held.is_none();
        let turned = chosen.filter(|_| plain && display.transition != Transition::Cut);
        match (self.last.take(), turned) {
            (Some((before, old)), Some(page)) if before != page => {
                self.leaving = Some((old, clock));
            }
            (_, None) => self.leaving = None,
            _ => {}
        }
        self.last = turned.map(|page| (page, image.clone()));
        if let Some((old, since)) = &self.leaving {
            let done = (clock - *since).as_secs_f32() / TRANSITION.as_secs_f32();
            if done < 1.0 {
                image = blend(display.transition, old, &image, done);
                lively = true;
            } else {
                self.leaving = None;
            }
        }
        (finish(image, frame), lively)
    }
}

fn finish(mut image: Bitmap, frame: &Frame) -> Bitmap {
    let Frame {
        display,
        live,
        clock,
        ..
    } = *frame;
    if live.mic_muted && display.show_mute && frame.held.is_none() {
        muted_sign(&mut image);
    }
    if display.shift && frame.held.is_none() {
        let (dx, dy) = [(0, 0), (1, 0), (1, 1), (0, 1)][(clock.as_secs() / 60 % 4) as usize];
        image = image.shifted(dx, dy);
    }
    if display.invert {
        image.invert();
    }
    image
}

/// Mały przekreślony mikrofon w prawym górnym rogu.
fn muted_sign(image: &mut Bitmap) {
    let left = image.width() as i32 - 10;
    image.fill(left - 1, 0, 11, 11, false);
    image.fill(left + 3, 1, 3, 5, true);
    image.fill(left + 4, 6, 1, 3, true);
    image.fill(left + 2, 9, 5, 1, true);
    image.line((left as f32, 1.0), (left as f32 + 8.0, 9.0));
}

fn low_battery((width, height): Area, live: &Live) -> Page {
    let text = ngine_core::t!("oled.battery.warning", live.text(Source::Battery));
    let item = |kind, x: usize, y: usize, w: usize, h: usize| Item {
        kind,
        x: x as i16,
        y: y as i16,
        w: w as u16,
        h: h as u16,
        align: Align::Center,
        ..Default::default()
    };
    let middle = height / 2;
    Page {
        name: Source::Battery.name().into(),
        items: vec![
            item(Kind::Symbol(Symbol::Headphones), 28, middle - 17, 16, 16),
            item(Kind::Battery, 52, middle - 16, 48, 14),
            item(Kind::Text(text), 0, middle + 4, width, 12),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bench {
        displays: Displays,
        config: Config,
        live: Live,
        games: GameSense,
    }

    impl Bench {
        fn new() -> Self {
            let mut bench = Self {
                displays: Displays::new(),
                config: Config::default(),
                live: Live::example(),
                games: GameSense::default(),
            };
            bench.config.screens.station.pages =
                vec![templates(STATION)[2].clone(), templates(STATION)[8].clone()];
            bench
        }

        fn run(&mut self, idle_minutes: u64) -> (Change, Change) {
            let idle = Duration::from_secs(idle_minutes * 60);
            let active = Active {
                station: self.config.screens.station.on,
                keyboard: self.config.screens.keyboard.on,
            };
            let (station, keyboard, _) =
                self.displays
                    .refresh(&self.config, active, &self.live, &self.games, idle);
            (station, keyboard)
        }

        fn station(&mut self) -> Bitmap {
            self.displays.forget(Panel::Station);
            self.run(0).0.unwrap().unwrap()
        }
    }

    #[test]
    fn event_overlays_use_localized_pixels_even_with_old_template_names() {
        let mut b = Bench::new();
        let screen = &mut b.displays.station;
        for page in &mut screen.templates {
            page.name = "old language".into();
        }
        let display = &mut b.config.screens.station;
        display.show_track = true;
        display.shift = false;
        display.invert = false;
        let frame = Frame {
            display,
            sdk: None,
            live: &b.live,
            clock: Duration::ZERO,
            idle: Duration::ZERO,
            held: None,
            skipped: 0,
            events: Events {
                track: true,
                dial: false,
                battery: false,
            },
        };
        let music = templates(STATION)
            .into_iter()
            .find(|p| p.name == ngine_core::t!("oled.template.music"))
            .unwrap();
        assert_eq!(
            screen.draw(&frame).0,
            Painter::default().page(STATION, &music, &b.live, Duration::ZERO)
        );
        assert_eq!(
            low_battery(KEYBOARD, &b.live).items[2].kind,
            Kind::Text(ngine_core::t!(
                "oled.battery.warning",
                b.live.text(Source::Battery)
            ))
        );
    }

    #[test]
    fn detached_or_screenless_keyboard_needs_no_updates() {
        let mut config = Config::default();
        config.screens.keyboard.on = true;
        config.screens.keyboard.show_track = true;
        let mut state = State::default();
        assert_eq!(needs(&config, &state), Needs::default());
        state.keyboard = Some(0x161a);
        assert_eq!(Active::new(&config, &state), Active::default());
        state.keyboard = Some(keyboards::APEX_7_TKL);
        assert!(needs(&config, &state).music);
        config.screens.keyboard.on = false;
        assert_eq!(needs(&config, &state), Needs::default());
    }

    #[test]
    fn sdk_pixels_are_temporary_and_never_part_of_local_pages() {
        let mut displays = Displays::new();
        for screen in [&mut displays.keyboard, &mut displays.station] {
            let (width, height) = screen.area;
            let mut rows = vec![0; width * height / 8];
            rows[0] = 0x80;
            *rows.last_mut().unwrap() = 0x01;
            let content = Content::Frame(rows);
            let live = Live::default();
            let local = Display {
                on: true,
                shift: false,
                ..Default::default()
            };
            let allowed = Display {
                sdk: true,
                ..local.clone()
            };
            let mut frame = Frame {
                display: &local,
                live: &live,
                sdk: Some(&content),
                clock: Duration::ZERO,
                idle: Duration::ZERO,
                held: None,
                skipped: 0,
                events: Events {
                    dial: false,
                    battery: false,
                    track: false,
                },
            };
            let before = screen.refresh(&frame, None).0.unwrap().unwrap();
            assert!(before.lit() > 2);
            frame.display = &allowed;
            let bitmap = screen.refresh(&frame, None).0.unwrap().unwrap();
            assert_eq!(bitmap.lit(), 2);
            assert!(bitmap.get(0, 0) && bitmap.get(width - 1, height - 1));
            assert_eq!(screen.refresh(&frame, None).0, None);
            frame.sdk = None;
            assert_eq!(screen.refresh(&frame, None).0, Some(Some(before.clone())));
            frame.sdk = Some(&content);
            assert_eq!(screen.refresh(&frame, None).0, Some(Some(bitmap)));
            frame.display = &local;
            assert_eq!(screen.refresh(&frame, None).0, Some(Some(before)));
        }
    }

    #[test]
    fn sdk_text_uses_all_rows_respects_sleep_and_releases_the_cache() {
        let mut displays = Displays::new();
        let screen = &mut displays.keyboard;
        let content = Content::Text("One\nDwa\nTrois\nVier".into());
        let display = Display {
            on: true,
            sdk: true,
            sleep: 1,
            ..Default::default()
        };
        let mut frame = Frame {
            display: &display,
            live: &Live::default(),
            sdk: Some(&content),
            clock: Duration::ZERO,
            idle: Duration::ZERO,
            held: None,
            skipped: 0,
            events: Events {
                dial: false,
                battery: false,
                track: false,
            },
        };
        let image = screen.refresh(&frame, None).0.unwrap().unwrap();
        for row in 0..4 {
            assert!((row * 10..row * 10 + 10).any(|y| (0..128).any(|x| image.get(x, y))));
        }
        frame.idle = Duration::from_secs(60);
        assert_eq!(screen.refresh(&frame, None).0.unwrap().unwrap().lit(), 0);
        frame.sdk = None;
        assert_eq!(screen.refresh(&frame, None).0, None);
        assert!(screen.sdk_text.is_none());
    }

    #[test]
    fn device_screens_are_left_alone_and_given_back() {
        let mut bench = Bench::new();
        bench.displays.dial_moved();
        assert_eq!(bench.run(0), (None, None));
        bench.config.screens.station.on = true;
        let (station, keyboard) = bench.run(0);
        assert!(station.flatten().is_some() && keyboard.is_none());
        bench.config.screens.station.on = false;
        assert_eq!(bench.run(0).0, Some(None));
    }

    #[test]
    fn dial_mute_and_next_page_change_the_picture() {
        let mut bench = Bench::new();
        bench.config.screens.station.on = true;
        bench.config.screens.station.rotate = 3600;
        let first = bench.station();
        bench.displays.next_page();
        let second = bench.station();
        assert_ne!(first, second);
        bench.live.mic_muted = true;
        assert_ne!(bench.station(), second);
        bench.live.mic_muted = false;
        bench.displays.dial_moved();
        assert_ne!(bench.station(), second);
        // Podczas edycji nic nie zasłania strony.
        bench.displays.hold(Some((Panel::Station, 1)));
        assert_eq!(bench.station(), second);
    }

    #[test]
    fn pages_change_through_a_transition() {
        let mut bench = Bench::new();
        bench.config.screens.station.on = true;
        bench.config.screens.station.rotate = 3600;
        bench.config.screens.station.transition = Transition::Wipe;
        let first = bench.station();
        bench.displays.next_page();
        // Pierwsza klatka to jeszcze stara strona z krawędzią zasłony.
        let moving = bench.station();
        assert!(first != moving);
        std::thread::sleep(TRANSITION + Duration::from_millis(30));
        let second = bench.station();
        assert_ne!(moving, second);
        bench.config.screens.station.transition = Transition::Cut;
        assert_eq!(bench.station(), second);
    }

    #[test]
    fn a_saver_moves_instead_of_going_dark() {
        let mut bench = Bench::new();
        bench.config.screens.station.on = true;
        bench.config.screens.station.saver = Some(steelngine_core::oled::Scene::Snow);
        let first = bench.run(11).0.unwrap().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let second = bench.run(11).0.unwrap().unwrap();
        assert!(first.lit() > 10 && first != second);
    }

    #[test]
    fn idle_screen_goes_dark_and_low_battery_speaks_up() {
        let mut bench = Bench::new();
        bench.config.screens.station.on = true;
        bench.run(0);
        assert_eq!(bench.run(11).0, Some(Some(Bitmap::new(128, 64))));
        bench.live.battery = Some(1);
        let warned = bench.run(11).0.unwrap().unwrap();
        assert!(warned.lit() > 50);
    }
}
