//! Rozmowa z efektem, który pracuje w silniku dźwięku Windows.
//!
//! Efekt widzi strumienie bez nazw, a mikser Windows zna programy i ich
//! poziomy. Miernik programu pokazuje dokładnie, co do bitu, szczyt jednej z
//! ostatnich porcji jego strumienia, już po korektorze. Strumień należy więc
//! do programu, którego kolejne wskazania się w nim znajdują.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use steelngine_core::EffectState;
use steelngine_effect::share::{self, SLOTS, Stream};
use steelngine_effect::{Role, Route, Shape, Share};

use crate::install;

/// Wskazanie miernika pochodzi z porcji nie starszej niż tyle kroków po 10 ms…
const OLDEST: u64 = 14;
/// …a samą porcję możemy zobaczyć trochę później niż wskazanie.
const NEWEST: u64 = 3;
/// Porcje cichsze niż −80 dB niczego nie mówią.
const QUIET: f32 = 1e-4;
/// Tyle trafień wystarczy, bo przypadkowe zdarza się raz na setki prób.
const ENOUGH: f32 = 3.0;
/// Po tylu trafieniach starsze liczą się o połowę mniej.
const MEMORY: f32 = 64.0;

/// Poziom programu w tej chwili.
pub struct Level<'a> {
    pub session: &'a str,
    pub route: Route,
    pub peak: f32,
}

#[derive(Default)]
struct Voice {
    route: Route,
    last: f32,
    /// Nowe wskazania miernika, które czekają na swoją porcję.
    waiting: VecDeque<(u64, f32)>,
    present: bool,
}

struct Tracked {
    owner: u32,
    read: u32,
    /// Szczyty ostatnich porcji po korektorze.
    recent: VecDeque<(u64, f32)>,
    hits: HashMap<String, f32>,
    /// Program, do którego strumień należy.
    session: Option<String>,
    route: Route,
    /// Najgłośniejsza porcja od poprzedniego kroku, przed korektorem.
    peak: f32,
}

#[derive(Default)]
struct Matcher {
    tick: u64,
    voices: HashMap<String, Voice>,
    tracked: HashMap<usize, Tracked>,
}

impl Matcher {
    fn levels<'a>(&mut self, levels: impl Iterator<Item = Level<'a>>) {
        self.tick += 1;
        self.voices
            .values_mut()
            .for_each(|voice| voice.present = false);
        for level in levels {
            if !self.voices.contains_key(level.session) {
                self.voices.insert(level.session.into(), Voice::default());
            }
            let voice = self.voices.get_mut(level.session).unwrap();
            voice.route = level.route;
            voice.present = true;
            // Miernik trzyma wskazanie przez chwilę, a liczy się ono raz.
            if level.peak != voice.last && level.peak > QUIET {
                voice.waiting.push_back((self.tick, level.peak));
            }
            voice.last = level.peak;
        }
        self.voices.retain(|_, voice| voice.present);
    }

    /// Porcje, które przyszły strumieniem od poprzedniego kroku.
    fn stream(&mut self, stream: &Stream, peaks: impl Fn(u32) -> [f32; 2]) {
        let fresh = || Tracked {
            owner: stream.owner,
            read: stream.count,
            recent: VecDeque::new(),
            hits: HashMap::new(),
            session: None,
            route: Route::Unknown,
            peak: 0.0,
        };
        let entry = self.tracked.entry(stream.slot).or_insert_with(fresh);
        if entry.owner != stream.owner {
            *entry = fresh();
        }
        // Historia w efekcie jest krótka, więc po zacięciu bierzemy jej koniec.
        let new = stream
            .count
            .wrapping_sub(entry.read)
            .min(share::HISTORY as u32 / 2);
        entry.peak = 0.0;
        for back in (1..=new).rev() {
            let [before, after] = peaks(stream.count.wrapping_sub(back));
            entry.peak = entry.peak.max(before);
            entry.recent.push_back((self.tick, after));
        }
        entry.read = stream.count;
        let start = self.tick.saturating_sub(OLDEST + NEWEST);
        while entry.recent.front().is_some_and(|(at, _)| *at < start) {
            entry.recent.pop_front();
        }
    }

    /// Przypisuje dojrzałe wskazania i oddaje strumienie, które zmieniły drogę.
    fn settle(&mut self) -> Vec<(usize, Route)> {
        for (session, voice) in &mut self.voices {
            while let Some((at, level)) = voice.waiting.front().copied() {
                if at + NEWEST > self.tick {
                    break;
                }
                voice.waiting.pop_front();
                let fits = |(when, peak): &(u64, f32)| {
                    *when + OLDEST >= at && *when <= at + NEWEST && *peak == level
                };
                for entry in self.tracked.values_mut() {
                    if entry.recent.iter().any(fits) {
                        *entry.hits.entry(session.clone()).or_default() += 1.0;
                    }
                }
            }
        }
        let mut changed = Vec::new();
        for (slot, entry) in &mut self.tracked {
            if let Some(session) = decide(&entry.hits, &self.voices) {
                entry.session = Some(session);
            }
            if entry.hits.values().sum::<f32>() >= MEMORY {
                entry.hits.values_mut().for_each(|hits| *hits /= 2.0);
            }
            // Przeniesienie programu do Czatu przenosi jego strumień od razu.
            let voice = entry.session.as_ref().and_then(|s| self.voices.get(s));
            let route = match voice {
                Some(voice) => voice.route,
                // Strumień może przeżyć sesję. Oddaj mu neutralny korektor.
                None if entry.session.is_some() => {
                    entry.session = None;
                    entry.hits.clear();
                    Route::Bypass
                }
                None => continue,
            };
            if route != entry.route {
                entry.route = route;
                changed.push((*slot, route));
            }
        }
        changed
    }

    /// Prawdziwy poziom programu, jeśli znamy jego strumień.
    fn heard(&self, session: &str) -> Option<f32> {
        let own = self
            .tracked
            .values()
            .filter(|t| t.session.as_deref() == Some(session));
        own.map(|t| t.peak).reduce(f32::max)
    }
}

/// Program z wyraźną przewagą trafień nad programami z innych dróg.
fn decide(hits: &HashMap<String, f32>, voices: &HashMap<String, Voice>) -> Option<String> {
    let known = || {
        hits.iter()
            .filter_map(|(s, n)| Some((s, *n, voices.get(s)?.route)))
    };
    let (session, best, route) = known().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let rival = known()
        .filter(|x| x.2 != route)
        .map(|x| x.1)
        .fold(0.0, f32::max);
    (best >= ENOUGH && best >= rival * 3.0).then(|| session.clone())
}

/// Połączenie z efektem na jednym wyjściu.
pub struct Link {
    device: String,
    share: Option<Share>,
    checked: Option<Instant>,
    installed: bool,
    matcher: Matcher,
    /// Efekt odezwał się choć raz, więc Windows go wpuścił.
    works: bool,
    /// Od kiedy coś gra, a efekt milczy.
    ignored: Option<Instant>,
    shapes: Option<[Shape; 2]>,
}

impl Link {
    pub fn new(device: &str) -> Self {
        Self {
            device: device.into(),
            share: None,
            checked: None,
            installed: false,
            matcher: Matcher::default(),
            works: false,
            ignored: None,
            shapes: None,
        }
    }

    /// Poziom programu przed korektorem, wzięty wprost z jego strumieni.
    pub fn heard(&self, session: &str) -> Option<f32> {
        self.matcher.heard(session)
    }

    /// Czy korektorem zajmuje się efekt.
    pub fn works(&self) -> bool {
        self.works
    }

    pub fn state(&self) -> EffectState {
        let refused = self
            .ignored
            .is_some_and(|at| at.elapsed() > Duration::from_secs(4));
        match self.installed {
            false => EffectState::Absent,
            true if self.works => EffectState::Working,
            true if refused => EffectState::Refused,
            true => EffectState::Waiting,
        }
    }

    /// Wołane co 10 ms z poziomami wszystkich programów.
    pub fn tick<'a>(&mut self, levels: impl Iterator<Item = Level<'a>>, shapes: [Shape; 2]) {
        if self
            .checked
            .is_none_or(|at| at.elapsed() > Duration::from_secs(1))
        {
            self.checked = Some(Instant::now());
            self.installed = install::is_on(Role::Channels, &self.device);
            if !self.installed {
                self.share = None;
                self.works = false;
            } else if self.share.is_none() {
                self.share = Share::open(&share::path());
                self.shapes = None;
            }
        }
        let Some(share) = &self.share else { return };
        share.engine_is_alive();
        if self.shapes != Some(shapes) {
            share.set_shapes(&shapes[0], &shapes[1]);
            self.shapes = Some(shapes);
        }
        let mut playing = false;
        self.matcher
            .levels(levels.inspect(|level| playing |= level.peak > QUIET));
        let streams: Vec<Stream> = share.streams().take(SLOTS).collect();
        for stream in &streams {
            let peaks = |number| share.peaks(stream.slot, number);
            self.matcher.stream(stream, peaks);
            // Dopóki nie wiadomo, czyj to dźwięk, nie dostaje niczyjego korektora.
            if share.route(stream) == Route::Unknown
                || (self.matcher.tracked[&stream.slot].route == Route::Unknown
                    && share.route(stream) != Route::Bypass)
            {
                share.set_route(stream, Route::Bypass);
            }
        }
        self.matcher
            .tracked
            .retain(|slot, _| streams.iter().any(|s| s.slot == *slot));
        for (slot, route) in self.matcher.settle() {
            if let Some(stream) = streams.iter().find(|s| s.slot == slot) {
                share.set_route(stream, route);
            }
        }
        self.works |= !streams.is_empty();
        if !playing || self.works {
            self.ignored = None;
        } else if self.ignored.is_none() {
            self.ignored = Some(Instant::now());
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        if let Some(share) = &self.share {
            share.engine_leaves();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Powtarzalny szum: poziomy mowy albo gry w kolejnych porcjach.
    fn loudness(seed: u32, block: u64) -> f32 {
        let mut x = (block as u32).wrapping_mul(2_654_435_761) ^ seed.wrapping_mul(97_531);
        x ^= x >> 15;
        x = x.wrapping_mul(2_246_822_519);
        x ^= x >> 13;
        10f32.powf(-0.3 - (x % 1000) as f32 / 700.0)
    }

    /// Trzy programy, każdy ze swoim strumieniem. Mierniki pokazują najgłośniejszą
    /// z czterech ostatnich porcji, a Discord nasłuchuje też całego miksu.
    struct World {
        matcher: Matcher,
        routes: [Route; 3],
        homes: [Route; 3],
    }

    const NAMES: [&str; 3] = ["gra", "discord", "silnik"];

    impl World {
        fn new() -> Self {
            Self {
                matcher: Matcher::default(),
                routes: [Route::Unknown; 3],
                homes: [Route::Game, Route::Chat, Route::Bypass],
            }
        }

        fn run(&mut self, ticks: std::ops::Range<u64>, playing: [bool; 3]) {
            for tick in ticks {
                let after = |n: usize, block: u64| {
                    if playing[n] {
                        loudness(n as u32 + 1, block) * 1.7
                    } else {
                        0.0
                    }
                };
                let meter = |n: usize| {
                    let from = tick.saturating_sub(3);
                    (from..=tick)
                        .map(|block| after(n, block))
                        .fold(0.0, f32::max)
                };
                let mix = meter(0) * 0.17;
                let levels = (0..3).map(|n| Level {
                    session: NAMES[n],
                    route: self.homes[n],
                    peak: if n == 1 { meter(1).max(mix) } else { meter(n) },
                });
                self.matcher.levels(levels);
                for slot in 0..3 {
                    let stream = Stream {
                        slot,
                        owner: slot as u32 + 1,
                        count: tick as u32,
                    };
                    self.matcher.stream(&stream, |number| {
                        let peak = after(slot, number as u64 + 1);
                        [peak / 1.7, peak]
                    });
                }
                for (slot, route) in self.matcher.settle() {
                    self.routes[slot] = route;
                }
            }
        }
    }

    #[test]
    fn streams_find_their_programs_quickly() {
        let mut world = World::new();
        world.run(1..30, [true; 3]);
        assert_eq!(world.routes, [Route::Game, Route::Chat, Route::Bypass]);
        // Gdy ktoś milknie, jego strumień dalej jest jego.
        world.run(30..2000, [true, false, true]);
        world.run(2000..4000, [true; 3]);
        assert_eq!(world.routes, [Route::Game, Route::Chat, Route::Bypass]);
    }

    #[test]
    fn unassigned_and_departed_sessions_release_the_equaliser() {
        let mut world = World::new();
        world.run(1..60, [true; 3]);
        world.homes[0] = Route::Bypass;
        world.run(60..61, [false; 3]);
        assert_eq!(world.routes[0], Route::Bypass);
        world.matcher.levels(std::iter::empty());
        assert_eq!(world.matcher.settle(), vec![(1, Route::Bypass)]);
    }

    #[test]
    fn listening_to_the_mix_is_not_talking() {
        let mut world = World::new();
        world.run(1..60, [true, true, false]);
        world.run(60..100, [true, false, false]);
        // Miernik Discorda pokazuje grę, ale jego strumień milczy.
        assert_eq!(world.matcher.heard("discord"), Some(0.0));
        assert!(world.matcher.heard("gra").unwrap() > 0.0);
        assert_eq!(world.matcher.heard("nieznany"), None);
    }

    #[test]
    fn nothing_is_decided_in_silence_or_doubt() {
        let mut world = World::new();
        world.run(1..200, [false; 3]);
        assert_eq!(world.routes, [Route::Unknown; 3]);

        // Gra i Discord z identycznym dźwiękiem: nie ma czego zgadywać.
        let mut matcher = Matcher::default();
        for tick in 1..200u64 {
            let both = [("gra", Route::Game), ("discord", Route::Chat)];
            matcher.levels(both.iter().map(|(session, route)| Level {
                session,
                route: *route,
                peak: loudness(3, tick),
            }));
            let stream = Stream {
                slot: 0,
                owner: 1,
                count: tick as u32,
            };
            matcher.stream(&stream, |number| [loudness(3, number as u64 + 1); 2]);
            assert_eq!(matcher.settle(), []);
        }
    }

    #[test]
    fn moving_a_program_moves_its_stream_at_once() {
        let mut world = World::new();
        world.run(1..50, [true; 3]);
        world.homes[0] = Route::Chat;
        world.run(50..51, [true; 3]);
        assert_eq!(world.routes[0], Route::Chat);
    }
}
