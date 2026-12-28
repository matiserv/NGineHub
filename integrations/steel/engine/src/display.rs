//! Łączy otwarte urządzenia, źródła SDK i dane bieżącego silnika.
//! Kompozycja klatek i obsługa starszych ustawień są wspólne w ScreenNGine.

mod screen;
mod sdk;
pub(crate) use ngine_core::screen::playback::bitmap;
pub(crate) use screen::mount;

use crate::gamesense::GameSense;
use ngine_core::oled_sdk::Content;
use ngine_core::screen::{
    Demand as Needs, Feeds,
    playback::{self, Change, Input, Screen, Timeline},
};
use std::time::{Duration, Instant};
use steelngine_core::config::Config;
use steelngine_core::oled::{Display, KEYBOARD, Live, STATION};
use steelngine_core::{Panel, State, keyboards};

pub struct Displays {
    timeline: Timeline,
    station: Screen,
    keyboard: Screen,
    sdk: sdk::Service,
    feeds: Feeds,
    held: Option<(Panel, usize)>,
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
    playback::needs(screens.into_iter().flatten())
}

impl Displays {
    pub fn requested(&self) -> Needs {
        let a = self.station.demand();
        let b = self.keyboard.demand();
        Needs {
            music: a.music || b.music,
            stats: a.stats || b.stats,
            gpu: a.gpu || b.gpu,
            sound: a.sound || b.sound,
            keys: a.keys || b.keys,
            animated: a.animated || b.animated,
        }
    }

    pub fn readings(&mut self, stats: Option<Instant>, music: Option<Instant>) {
        self.feeds.shared_stats = true;
        self.feeds.stats = stats;
        self.feeds.music = music;
    }

    pub fn inputs(&mut self, mix: bool, mic: bool, keys: bool) {
        self.feeds.mix = mix;
        self.feeds.mic = mic;
        self.feeds.keys = keys;
    }

    pub fn new() -> Self {
        Self {
            timeline: Timeline::default(),
            station: Screen::new(STATION),
            keyboard: Screen::new(KEYBOARD),
            sdk: sdk::Service::default(),
            feeds: Feeds::default(),
            held: None,
        }
    }

    pub fn dial_moved(&mut self) {
        self.timeline.dial_moved();
    }

    pub fn next_page(&mut self) {
        self.timeline.next_page();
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
        screen.forget();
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
        let tick = self.timeline.tick(now, live, self.feeds, idle);
        // The SDK descriptors and the corresponding frame must refer to the
        // same two open sessions, even when a receiver reconnects mid-tick.
        let station_id = screen::device(STATION);
        let keyboard_id = screen::device(KEYBOARD);
        let approved = Active {
            station: self.station.allows_app_content(station_id.as_ref(), now),
            keyboard: self.keyboard.allows_app_content(keyboard_id.as_ref(), now),
        };
        let images = self.sdk.images(approved, now);
        let run = |screen: &mut Screen,
                   panel: Panel,
                   display: &Display,
                   enabled: bool,
                   sdk: Option<&Content>| {
            let area = screen.area();
            let device = match panel {
                Panel::Station => station_id.as_ref(),
                Panel::Keyboard => keyboard_id.as_ref(),
            };
            let held = self.held.filter(|(held, _)| *held == panel).map(|h| h.1);
            screen.present(
                &tick,
                Input {
                    device,
                    enabled,
                    display,
                    held,
                    sdk,
                    overlay: enabled.then(|| games.screen(area, now)).flatten(),
                },
            )
        };
        let (station, a) = run(
            &mut self.station,
            Panel::Station,
            &config.screens.station,
            active.station,
            images.station.as_deref(),
        );
        let (keyboard, b) = run(
            &mut self.keyboard,
            Panel::Keyboard,
            &config.screens.keyboard,
            active.keyboard,
            images.keyboard.as_deref(),
        );
        (station, keyboard, a.min(b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::oled::{
        Transition,
        render::{Bitmap, TRANSITION},
        templates,
    };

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
