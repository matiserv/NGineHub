//! Wspólne odtwarzanie starszych stron monochromatycznych i nowych układów.
//! Każdy fizyczny ekran ma osobny bufor. Silnik decyduje, które urządzenie
//! jest otwarte, oraz dostarcza odczyty i treść z dozwolonych źródeł.

mod overlay;
mod pages;
use super::{Demand, Feeds};
use crate::oled::render::{Bitmap, Painter, TRANSITION, blend};
use crate::oled::{
    Align, Area, Display, Item, Kind, Live, Page, Source, Symbol, Transition, scene, templates,
};
use crate::oled_sdk::Content;
pub use overlay::{Line, Overlay};
pub use pages::bitmap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DIAL_SHOWN: Duration = Duration::from_secs(2);
const TRACK_SHOWN: Duration = Duration::from_secs(4);
const BATTERY_SHOWN: Duration = Duration::from_secs(5);
const BATTERY_EVERY: Duration = Duration::from_secs(300);
const CALM: Duration = Duration::from_millis(100);
const LIVELY: Duration = Duration::from_millis(40);

pub struct Screen {
    area: Area,
    resumed: u64,
    custom: pages::Pages,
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
    sdk_text: Option<overlay::Text>,
}

/// Zmiana dla jednego ekranu: `None` nic, `Some(None)` oddaj urządzeniu.
pub type Change = Option<Option<Bitmap>>;

/// Wymagania starych układów. Przekazujemy tylko ekrany dopuszczone
/// przez silnik po sprawdzeniu obecności urządzenia i jego możliwości.
pub fn needs<'a>(screens: impl IntoIterator<Item = &'a Display>) -> Demand {
    let mut needs = Demand::default();
    for display in screens {
        needs.music |= display.show_track;
        for page in &display.pages {
            needs.music |= page.uses(|item| item.kind.needs_music());
            needs.stats |= page.uses(|item| item.kind.needs_stats());
            needs.gpu |= page.uses(|item| item.kind.needs_gpu());
            needs.sound |= page.uses(Item::needs_sound);
            needs.keys |= page.uses(Item::needs_keys);
        }
    }
    needs
}

/// Zegar zdarzeń i przewijania współdzielony przez ekrany jednego silnika.
pub struct Timeline {
    started: Instant,
    dial: Option<Instant>,
    track: Option<Instant>,
    title: String,
    battery: Option<Instant>,
    skipped: usize,
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            dial: None,
            track: None,
            title: String::new(),
            battery: None,
            skipped: 0,
        }
    }
}

impl Timeline {
    pub fn dial_moved(&mut self) {
        self.dial = Some(Instant::now());
    }

    pub fn next_page(&mut self) {
        self.skipped = self.skipped.wrapping_add(1);
    }

    pub fn tick<'a>(
        &mut self,
        now: Instant,
        live: &'a Live,
        feeds: Feeds,
        idle: Duration,
    ) -> Tick<'a> {
        let title = live.track.as_ref().map_or("", |t| &t.title);
        if title != self.title {
            self.title = title.into();
            self.track = (!title.is_empty()).then_some(now);
        }
        // Najniższy stopień baterii to 1 z 8.
        let low = live.battery.is_some_and(|b| b <= 1) && !live.charging;
        if !low {
            self.battery = None;
        } else if self
            .battery
            .is_none_or(|at| now.saturating_duration_since(at) > BATTERY_EVERY)
        {
            self.battery = Some(now);
        }

        let recent = |at: Option<Instant>, length| {
            at.is_some_and(|at| now.saturating_duration_since(at) < length)
        };
        let events = Events {
            dial: recent(self.dial, DIAL_SHOWN),
            track: recent(self.track, TRACK_SHOWN),
            battery: recent(self.battery, BATTERY_SHOWN),
        };
        let clock = now.saturating_duration_since(self.started);
        Tick {
            now,
            clock,
            live,
            feeds,
            idle,
            events,
            skipped: self.skipped,
        }
    }
}

pub struct Tick<'a> {
    now: Instant,
    clock: Duration,
    live: &'a Live,
    feeds: Feeds,
    idle: Duration,
    events: Events,
    skipped: usize,
}

pub struct Input<'a> {
    /// Tożsamość otwartej sesji (zmiana unieważnia układ i bufor).
    pub device: Option<&'a Arc<str>>,
    pub enabled: bool,
    pub display: &'a Display,
    pub held: Option<usize>,
    pub sdk: Option<&'a Content>,
    pub overlay: Option<Overlay>,
}

impl Screen {
    /// Geometria fizyczna w pikselach, z opisu wyświetlacza.
    pub fn new(area: Area) -> Self {
        Self {
            area,
            resumed: crate::lights::watch::resume_revision(),
            custom: pages::Pages::default(),
            suspended: None,
            paused: Duration::ZERO,
            painter: Painter::default(),
            templates: templates((area.0, area.1.clamp(40, 64))),
            shown: None,
            last: None,
            leaving: None,
            sdk_text: None,
        }
    }

    pub fn area(&self) -> Area {
        self.area
    }

    pub fn demand(&self) -> Demand {
        self.custom.demand
    }

    pub fn forget(&mut self) {
        self.shown = None;
        self.sdk_text = None;
        self.suspended = None;
        self.paused = Duration::ZERO;
    }

    /// Zgoda dotyczy otwartego egzemplarza. Odczyt i rysowanie z tym samym
    /// znacznikiem czasu korzystają z jednego odczytu projektu.
    pub fn allows_app_content(&mut self, device: Option<&Arc<str>>, now: Instant) -> bool {
        self.custom.reload(device, now, super::load);
        self.custom.approved().is_some()
    }

    /// Zmiana bufora i czas do następnej klatki.
    pub fn present(&mut self, tick: &Tick, input: Input) -> (Change, Duration) {
        let revision = crate::lights::watch::resume_revision();
        if self.resumed != revision {
            self.resumed = revision;
            self.shown = None;
        }
        let custom = self.custom.reload(input.device, tick.now, super::load);
        self.custom.feeds = tick.feeds;
        if !input.enabled && !custom {
            self.last = None;
            self.leaving = None;
            self.sdk_text = None;
            self.suspended = None;
            self.paused = Duration::ZERO;
            return (self.shown.take().map(|_| None), CALM);
        }
        // Starsze ustawienia dotyczą roli (klawiatura lub stacja) i nie
        // identyfikują sprzętu. Nie wolno ich traktować jako zgody dla nowej
        // klawiatury. Nie włączamy też poprzedniej rotacji stron.
        let approved = input
            .sdk
            .and_then(|_| self.custom.approved())
            .map(|layout| Display {
                on: true,
                sdk: true,
                shift: layout.burn_in_shift,
                sleep: layout.blank_after,
                invert: input.enabled && input.display.invert,
                show_dial: input.enabled && input.display.show_dial,
                show_mute: input.enabled && input.display.show_mute,
                show_battery: input.enabled && input.display.show_battery,
                show_track: input.enabled && input.display.show_track,
                ..Default::default()
            });
        let frame = Frame {
            display: approved.as_ref().unwrap_or(input.display),
            live: tick.live,
            clock: tick.clock,
            idle: tick.idle,
            held: input.held,
            skipped: tick.skipped,
            events: tick.events,
            sdk: input.sdk.filter(|_| approved.is_some()),
        };
        let game = input
            .overlay
            .filter(|_| input.enabled)
            .map(|data| data.bitmap(self.area));
        let (change, lively) = self.refresh(&frame, game);
        (change, if lively { LIVELY } else { CALM })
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
                let custom = self.custom.draw_live(self.area, frame.clock, frame.live);
                lively = custom.is_some() && self.custom.demand.animated;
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
            return (
                self.painter
                    .page_when(self.area, &page, live, clock, |source| {
                        self.custom.feeds.available(live, source)
                    }),
                true,
            );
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
                        self.sdk_text = Some(overlay::Text::new(self.area, value, clock));
                    }
                    let text = self.sdk_text.as_ref().unwrap();
                    self.painter.page_when(
                        self.area,
                        &text.page,
                        live,
                        clock.saturating_sub(text.since),
                        |source| self.custom.feeds.available(live, source),
                    )
                }
            };
            return (finish(image, frame), true);
        }

        if event.is_none()
            && frame.held.is_none()
            && let Some(image) = self.custom.draw_live(self.area, frame.clock, frame.live)
        {
            (self.last, self.leaving) = (None, None);
            // ScreenNGine stosuje własne przesuwanie pikseli i wygaszanie.
            return (image, self.custom.demand.animated);
        }
        let turn = clock.saturating_sub(self.paused).as_secs() / display.rotate.max(1) as u64;
        let chosen = frame.held.or_else(|| {
            let count = display.pages.len();
            (count > 0).then(|| ((turn as usize).wrapping_add(frame.skipped)) % count)
        });
        // Włączony ekran bez stron pokazuje zegar.
        let page = event
            .or_else(|| display.pages.get(chosen?))
            .unwrap_or(&self.templates[0]);
        let mut lively = page.uses(Item::is_lively);
        let mut image = self
            .painter
            .page_when(self.area, page, live, clock, |source| {
                self.custom.feeds.available(live, source)
            });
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
            let done = (clock.saturating_sub(*since)).as_secs_f32() / TRANSITION.as_secs_f32();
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
    let text = crate::t!("oled.battery.warning", live.text(Source::Battery));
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
            item(
                Kind::Symbol(Symbol::Headphones),
                28,
                middle.saturating_sub(17),
                16,
                16,
            ),
            item(Kind::Battery, 52, middle.saturating_sub(16), 48, 14),
            item(Kind::Text(text), 0, middle + 4, width, 12),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oled::{KEYBOARD, STATION};

    #[test]
    fn an_unavailable_legacy_readout_is_never_zero() {
        let mut painter = Painter::default();
        let value = |kind| Page {
            items: vec![Item {
                kind,
                ..Item::default()
            }],
            ..Page::default()
        };
        let cpu = value(Kind::Value {
            source: Source::Cpu,
            label: false,
        });
        let live = Live::default();
        let at = Duration::ZERO;
        let missing = painter.page_when(STATION, &cpu, &live, at, |_| false);
        assert_eq!(
            missing,
            painter.page(STATION, &value(Kind::Text("–".into())), &live, at)
        );
        assert!(missing.lit() > 0);
        assert_ne!(missing, painter.page(STATION, &cpu, &live, at));
    }

    #[test]
    fn event_overlays_use_localized_pixels_even_with_old_template_names() {
        let mut screen = Screen::new(STATION);
        let live = Live::example();
        for page in &mut screen.templates {
            page.name = "old language".into();
        }
        let display = &mut Display::default();
        display.show_track = true;
        display.shift = false;
        display.invert = false;
        let frame = Frame {
            display,
            sdk: None,
            live: &live,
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
            .find(|p| p.name == crate::t!("oled.template.music"))
            .unwrap();
        assert_eq!(
            screen.draw(&frame).0,
            Painter::default().page(STATION, &music, &live, Duration::ZERO)
        );
        assert_eq!(
            low_battery(KEYBOARD, &live).items[2].kind,
            Kind::Text(crate::t!(
                "oled.battery.warning",
                live.text(Source::Battery)
            ))
        );
    }

    #[test]
    fn sdk_pixels_are_temporary_and_never_part_of_local_pages() {
        for mut screen in [Screen::new(KEYBOARD), Screen::new(STATION)] {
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
        let mut screen = Screen::new(KEYBOARD);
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
}
