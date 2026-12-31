//! To, co w efektach zmienia się z chwili na chwilę: czas, naciśnięcia
//! klawiszy i muzyka. Prowadzi to silnik, a okno na potrzeby podglądu.

use crate::config::{Lighting, Rgb};
use crate::desk::Point;
use crate::keys::{KEYS, Key};
use crate::layout::{Layout, LayoutCache};

pub type Heat = [f32; KEYS.len()];

/// Tyle sekund pamiętamy naciśnięcia i uderzenia basu.
const LIFE: f32 = 4.0;
const MOST: usize = 48;
/// Tempo pisania liczymy z mniej więcej tylu ostatnich sekund.
const PACE: f32 = 6.0;

/// Miejsce, od którego rozchodzi się efekt.
#[derive(Clone, Copy, Debug)]
pub struct Spark {
    /// W szerokościach klawisza od lewej i w rzędach od góry.
    pub x: f32,
    pub y: f32,
    /// Sekundy.
    pub age: f32,
    pub seed: u32,
}

#[derive(Debug)]
pub struct Moment {
    pub(crate) studio: crate::desk::local::Clock,
    /// Ostatni układ odczytany przez silnik lub podgląd. Samo liczenie efektu
    /// nie odwołuje się do systemu plików.
    pub layout: Layout,
    /// Sekundy. Zaczyna od nowa co godzinę, żeby ułamki nie traciły dokładności.
    pub time: f32,
    /// Rozgrzanie klawiszy po naciśnięciu, 0.0–1.0.
    pub heat: Heat,
    /// Jak często używany jest klawisz, 0.0–1.0. Nigdzie tego nie zapisujemy.
    pub usage: Heat,
    /// Silniki Biurka korzystają z jednego strumienia klawiatury i myszy.
    /// Podglądy lokalne mogą też dostarczać same próbne klawisze.
    pub desk: Option<Vec<crate::desk::Impulse>>,
    pub presses: Vec<Spark>,
    pub clicks: Vec<Spark>,
    /// Rozgrzanie myszy po kliknięciu.
    pub click: f32,
    /// Uderzenia basu.
    pub beats: Vec<Spark>,
    /// Widmo dźwięku, 0–255 od basów do sopranów.
    pub spectrum: Vec<u8>,
    /// Liczba naciśnięć od początku.
    pub count: u32,
    clock: f64,
    down: [bool; KEYS.len()],
    clicked: bool,
    recent: f32,
    bass: f32,
    beat: u32,
}

impl Default for Moment {
    fn default() -> Self {
        Self {
            studio: Default::default(),
            layout: Layout::default(),
            time: 0.0,
            heat: [0.0; KEYS.len()],
            usage: [0.0; KEYS.len()],
            desk: None,
            presses: Vec::new(),
            clicks: Vec::new(),
            click: 0.0,
            beats: Vec::new(),
            spectrum: Vec::new(),
            count: 0,
            clock: 0.0,
            down: [false; KEYS.len()],
            clicked: false,
            recent: 0.0,
            bass: 0.0,
            beat: 0,
        }
    }
}

/// Co widać w tej chwili.
pub struct Input<F> {
    pub down: F,
    pub click: bool,
    pub spectrum: Vec<u8>,
    /// Jak szybko stygną klawisze, 0.0–1.0.
    pub cooling: f32,
}

impl Moment {
    pub fn desk_color(&self, point: Point, light: &Lighting) -> Rgb {
        self.ripple(point, light.color, light.background)
    }

    /// Odczyt historycznego efektu Biurko dla punktu wybranego przez geometrię urządzenia.
    pub fn desk_zone(&self, point: Point, light: &Lighting, position: f32) -> Rgb {
        let tinted = light.tinted(position, self.time * crate::tempo::turns(light.speed));
        self.desk_color(point, &tinted).scale(light.brightness)
    }

    pub(crate) fn ripple(&self, point: Point, color: Rgb, background: Rgb) -> Rgb {
        match &self.desk {
            Some(events) => crate::desk::ripple(point, events, color, background),
            None => crate::desk::wave_on(&self.layout, point, &self.presses, color, background),
        }
    }

    /// Silnik wywołuje raz na klatkę tylko przy aktywnym efekcie Biurko.
    pub fn refresh_layout(&mut self, cache: &mut LayoutCache) {
        let current = cache.current();
        if &self.layout != current {
            self.layout.clone_from(current);
        }
    }

    pub fn step(&mut self, passed: f32, input: Input<impl Fn(&Key) -> bool>) {
        self.clock += passed as f64;
        self.time = (self.clock % 3600.0) as f32;
        for list in [&mut self.presses, &mut self.clicks, &mut self.beats] {
            list.iter_mut().for_each(|spark| spark.age += passed);
            list.retain(|spark| spark.age < LIFE);
            let extra = list.len().saturating_sub(MOST);
            list.drain(..extra);
        }
        let cooling = passed / (1.6 - 1.4 * input.cooling.clamp(0.0, 1.0));
        self.recent *= (-passed / PACE).exp();
        let fading = 0.5f32.powf(passed / 180.0);
        for (n, key) in KEYS.iter().enumerate() {
            let down = (input.down)(key);
            self.heat[n] = if down {
                1.0
            } else {
                (self.heat[n] - cooling).max(0.0)
            };
            self.usage[n] *= fading;
            if down && !self.down[n] {
                self.count = self.count.wrapping_add(1);
                self.recent += 1.0;
                self.usage[n] += (1.0 - self.usage[n]) * 0.12;
                self.presses.push(Spark {
                    x: key.x,
                    y: key.row as f32,
                    age: 0.0,
                    seed: self.count,
                });
            }
            self.down[n] = down;
        }
        self.click = if input.click {
            1.0
        } else {
            (self.click - cooling).max(0.0)
        };
        if input.click && !self.clicked {
            self.clicks.push(Spark {
                x: 0.0,
                y: 0.0,
                age: 0.0,
                seed: self.clicks.len() as u32,
            });
        }
        self.clicked = input.click;
        self.spectrum = input.spectrum;
        self.listen(passed);
    }

    /// Uderzenie to bas wyraźnie głośniejszy niż przed chwilą.
    fn listen(&mut self, passed: f32) {
        let bass = self.bass();
        let rested = self.beats.last().is_none_or(|last| last.age > 0.3);
        if bass > 0.2 && bass > self.bass * 1.25 && rested {
            self.beat = self.beat.wrapping_add(1);
            self.beats.push(Spark {
                x: 0.0,
                y: 0.0,
                age: 0.0,
                seed: self.beat,
            });
            self.bass = self.bass.max(bass * 0.85);
        }
        self.bass += (bass - self.bass) * (passed * 2.0).min(1.0);
    }

    pub fn bass(&self) -> f32 {
        let low = &self.spectrum[..self.spectrum.len().min(6)];
        low.iter().max().map_or(0.0, |v| *v as f32 / 255.0)
    }

    /// Średnia głośność całego widma, 0.0–1.0.
    pub fn loudness(&self) -> f32 {
        let sum: f32 = self.spectrum.iter().map(|v| *v as f32 / 255.0).sum();
        (sum / self.spectrum.len().max(1) as f32 * 1.6).min(1.0)
    }

    /// Naciśnięcia na minutę.
    pub fn pace(&self) -> f32 {
        self.recent * 60.0 / PACE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(moment: &mut Moment, down: Option<&str>, bass: u8) {
        moment.step(
            0.033,
            Input {
                down: |key: &Key| Some(key.name) == down,
                click: false,
                spectrum: vec![bass; 32],
                cooling: 0.4,
            },
        );
    }

    #[test]
    fn a_held_key_counts_once_and_cools_after_release() {
        let mut moment = Moment::default();
        for _ in 0..10 {
            step(&mut moment, Some("W"), 0);
        }
        let w = KEYS.iter().position(|k| k.name == "W").unwrap();
        assert_eq!(
            (moment.count, moment.presses.len(), moment.heat[w]),
            (1, 1, 1.0)
        );
        for _ in 0..200 {
            step(&mut moment, None, 0);
        }
        assert_eq!((moment.presses.len(), moment.heat[w]), (0, 0.0));
        assert!(moment.usage[w] > 0.05);
    }

    #[test]
    fn steady_typing_gives_its_real_pace() {
        let mut moment = Moment::default();
        // Co dziesiąta klatka zaczyna nowe naciśnięcie: 3 na sekundę.
        for frame in 0..900 {
            step(&mut moment, (frame % 10 < 3).then_some("A"), 0);
        }
        assert!((moment.pace() - 182.0).abs() < 20.0, "{}", moment.pace());
    }

    #[test]
    fn bass_hits_are_heard_but_a_steady_hum_is_not() {
        let mut moment = Moment::default();
        for frame in 0..90 {
            step(&mut moment, None, if frame % 15 < 3 { 230 } else { 30 });
        }
        assert_eq!(moment.beats.len(), 6);
        let mut moment = Moment::default();
        for _ in 0..90 {
            step(&mut moment, None, 200);
        }
        assert_eq!(moment.beats.len(), 1);
    }

    #[test]
    fn time_keeps_running_after_days() {
        let mut moment = Moment {
            clock: 5e6,
            ..Default::default()
        };
        step(&mut moment, None, 0);
        let first = moment.time;
        step(&mut moment, None, 0);
        assert!((moment.time - first - 0.033).abs() < 0.001);
    }
}
