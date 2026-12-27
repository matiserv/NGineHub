//! Nieruchome światła słuchawek. Każda zmiana może trafiać do pamięci
//! trwałej, więc słuchawki nie dostają klatek wspólnego RGB, zmian uśpienia
//! ani zdarzeń z gier, tylko zapisany wygląd, i to dopiero gdy się ustali.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::hid::HidResult;
use ngine_core::layout::Element;
use ngine_core::lights::{LooksCache, key};
use ngine_core::live::Frame;
use steelngine_core::config::Rgb;
use steelngine_core::lamps::{self, Model};

use super::{GAP, Line, Opened, Present, RETRY, Shown, open, plugged};

/// Panel zapisuje plik wiele razy w trakcie przeciągania suwaka.
const CALM: Duration = Duration::from_secs(1);
/// Tak często sprawdzamy zapisany wygląd.
const CHECK: Duration = Duration::from_millis(250);

/// Zamyka wątek.
pub struct Quit;

pub fn spawn(present: impl Fn(Present) + Send + 'static) -> (Sender<Quit>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || {
        loop {
            let headsets = lamps::MODELS.iter().filter(|model| model.is_headset());
            let model = plugged(headsets.map(|m| m.pid)).and_then(lamps::find);
            let device = model.and_then(|m| open(m.pid, m.interface, m.page));
            if let (Some(model), Some(device)) = (model, device) {
                present(Some((model.pid, device.instance.clone())));
                if serve(&device, model, &rx).is_ok() {
                    return;
                }
                present(None);
            }
            if is_over(&rx, RETRY) {
                return;
            }
        }
    });
    (tx, thread)
}

fn is_over(commands: &Receiver<Quit>, pause: Duration) -> bool {
    !matches!(commands.recv_timeout(pause), Err(RecvTimeoutError::Timeout))
}

/// Kończy się bez błędu tylko razem z silnikiem.
fn serve(opened: &Opened, model: &Model, commands: &Receiver<Quit>) -> HidResult<()> {
    let mut line = Line::new(&opened.device, GAP);
    let id = opened.instance.as_deref();
    let key = key(Element::Headset, id.unwrap_or_default());
    let mut shown = Shown::new(Element::Headset, id);
    let mut looks = LooksCache::default();
    let mut resting = Resting::new(Instant::now());
    let mut checked = Instant::now();
    loop {
        let wanted = model
            .still(&looks.get(&key))
            .filter(|_| !ngine_core::openrgb::external_active());
        let order = shown.order();
        let wire = wanted
            .as_ref()
            .map(|colors| order.zones(colors).into_owned());
        let send = |colors: &[Rgb]| line.send_all(&model.colors(colors));
        match resting.follow(wire, Instant::now(), send)? {
            Some(_) => shown.set(Frame {
                zones: wanted.unwrap_or_default(),
                ..Default::default()
            }),
            None if resting.wanted.is_none() => drop(shown.clear()),
            None => {}
        }
        if is_over(commands, CHECK) {
            return Ok(());
        }
        if checked.elapsed() >= RETRY {
            checked = Instant::now();
            opened.check(model.pid)?;
        }
    }
}

/// Czeka, aż wygląd przestanie się zmieniać, i pilnuje, żeby nie zapisać
/// drugi raz tego samego.
struct Resting {
    wanted: Option<Vec<Rgb>>,
    since: Instant,
    written: Option<Vec<Rgb>>,
}

impl Resting {
    fn new(now: Instant) -> Self {
        Self {
            wanted: None,
            since: now,
            written: None,
        }
    }

    /// Zwraca kolory, które słuchawki teraz pokazują, gdy wygląd się ustalił.
    fn follow(
        &mut self,
        wanted: Option<Vec<Rgb>>,
        now: Instant,
        send: impl FnOnce(&[Rgb]) -> HidResult<()>,
    ) -> HidResult<Option<Vec<Rgb>>> {
        if self.wanted != wanted {
            self.wanted = wanted;
            self.since = now;
        }
        let calm = now.saturating_duration_since(self.since) >= CALM;
        let Some(colors) = self.wanted.as_ref().filter(|_| calm) else {
            return Ok(None);
        };
        if self.written.as_ref() != Some(colors) {
            send(colors)?;
            self.written = Some(colors.clone());
        }
        Ok(Some(colors.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::hid::HidError;

    /// Zapisany wygląd, zegar i słuchawki, które tylko liczą zapisy.
    struct Fake {
        start: Instant,
        resting: Resting,
        writes: Vec<Vec<Rgb>>,
    }

    impl Fake {
        fn new() -> Self {
            let start = Instant::now();
            Self {
                start,
                resting: Resting::new(start),
                writes: Vec::new(),
            }
        }

        fn at(&mut self, millis: u64, red: Option<u8>) -> Option<Vec<Rgb>> {
            let now = self.start + Duration::from_millis(millis);
            let wanted = red.map(|red| vec![Rgb(red, 0, 0); 2]);
            let writes = &mut self.writes;
            let send = |colors: &[Rgb]| {
                writes.push(colors.to_vec());
                Ok(())
            };
            self.resting.follow(wanted, now, send).unwrap()
        }
    }

    #[test]
    fn dragging_a_slider_writes_only_the_final_colour() {
        let mut fake = Fake::new();
        for step in 0..40 {
            assert_eq!(fake.at(u64::from(step) * 150, Some(step)), None);
        }
        // Ostatnia zmiana była w 5850 ms.
        assert_eq!(fake.at(6849, Some(39)), None);
        assert!(fake.writes.is_empty());
        let last = vec![Rgb(39, 0, 0); 2];
        assert_eq!(fake.at(6850, Some(39)), Some(last.clone()));
        for later in 7..60 {
            fake.at(later * 1000, Some(39));
        }
        assert_eq!(fake.writes, [last]);
    }

    #[test]
    fn a_colour_that_is_already_there_is_not_written_again() {
        let mut fake = Fake::new();
        fake.at(0, Some(1));
        fake.at(1000, Some(1));
        fake.at(1100, Some(2));
        fake.at(1200, Some(1));
        assert!(fake.at(2200, Some(1)).is_some());
        // Efekt urządzenia niczego nie wysyła i anuluje czekającą zmianę.
        fake.at(2300, Some(5));
        for later in 0..10 {
            assert_eq!(fake.at(2400 + later * 500, None), None);
        }
        fake.at(8000, Some(1));
        assert!(fake.at(9000, Some(1)).is_some());
        assert_eq!(fake.writes.len(), 1);
    }

    #[test]
    fn a_failed_write_is_not_taken_for_a_stored_one() {
        let start = Instant::now();
        let mut resting = Resting::new(start);
        let colors = || Some(vec![Rgb(1, 2, 3)]);
        resting.follow(colors(), start, |_| Ok(())).unwrap();
        let fail = |_: &[Rgb]| Err(HidError::HidApiErrorEmpty);
        assert!(resting.follow(colors(), start + CALM, fail).is_err());
        assert_eq!(resting.written, None);
    }
}
