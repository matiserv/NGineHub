//! Kolory na żywo. Działają tylko w trybie programu, dlatego urządzenie
//! wraca do trybu sprzętowego po oddaniu świateł, po błędzie i przy
//! zamykaniu. Klatki nie zapisują pamięci.

use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::Duration,
};

use ngine_core::{
    config::Rgb,
    device::Error,
    lights::{Output, Shape, Spot},
    live::Frame,
};

use super::{
    CONTINUE_HEAD, Canvas, Command, DONE, Entered, HANDLE_BUSY, Link, SELF, WRITE_HEAD, Wire,
};
use crate::protocols::{Debt, port::Port, turn};

/// Bez poleceń urządzenie wraca do własnych efektów, a hub wysyła nieruchomy
/// obraz tylko raz. iCUE odzywa się co 52 s, OpenLinkHub co 20 s.
const HEARTBEAT: Duration = Duration::from_secs(10);

/// Diody w kolejności, w jakiej przyjmuje je urządzenie.
pub enum Leds {
    Zones(&'static [Spot]),
    Keys { count: usize, full: bool },
}

/// Dioda pod klawiszem ma numer równy jego kodowi HID, poza modyfikatorami.
/// Klawisze, których nie ma na wspólnym rysunku, świecą jak sąsiedni.
#[rustfmt::skip]
const LIKE: [(usize, u8); 30] = [
    (105, 224), (106, 225), (107, 226), (108, 227), (109, 228), (110, 229), (111, 230), (112, 231),
    // PrtSc, ScrLk i Pause.
    (70, 73), (71, 74), (72, 75),
    // Klawisz ISO przy Enterze, ISO przy lewym Shifcie, Menu i Fn.
    (50, 40), (100, 225), (101, 240), (122, 240),
    // Nad blokiem numerycznym: głośność i odtwarzanie.
    (102, 85), (103, 86), (104, 86), (123, 83), (126, 84), (124, 85), (125, 86),
    // Nad klawiszami F: profil, jasność i blokada.
    (128, 58), (113, 59), (114, 60),
    // K70 PRO: logo i dwie dodatkowe diody pod spacją.
    (137, 64), (138, 65), (139, 65), (140, 44), (141, 44),
];

impl Leds {
    pub fn shape(&self) -> Shape {
        match *self {
            Self::Zones(spots) => Shape::zones(spots.iter().copied()),
            Self::Keys { full, .. } => Shape::Keys { full },
        }
    }

    fn colours(&self, frame: &Frame) -> Vec<Rgb> {
        match *self {
            Self::Zones(spots) => (0..spots.len())
                .map(|zone| frame.zones.get(zone).copied().unwrap_or_default())
                .collect(),
            Self::Keys { count, .. } => (0..count)
                .map(|led| {
                    let like = LIKE.iter().find(|(place, _)| *place == led);
                    let key = like.map_or(led as u8, |(_, key)| *key);
                    frame.key(key).unwrap_or_default()
                })
                .collect(),
        }
    }
}

impl Canvas {
    /// Ten zasób sam opisuje swój rodzaj w dwóch pierwszych bajtach.
    const TRIPLETS_KIND: [u8; 2] = [0x12, 0x00];

    fn data(self, colours: &[Rgb]) -> Vec<u8> {
        match self {
            Self::Planes => {
                let plane = |pick: fn(&Rgb) -> u8| colours.iter().map(pick);
                (plane(|colour| colour.0))
                    .chain(plane(|colour| colour.1))
                    .chain(plane(|colour| colour.2))
                    .collect()
            }
            Self::Triplets => (Self::TRIPLETS_KIND.into_iter())
                .chain(colours.iter().flat_map(|Rgb(r, g, b)| [*r, *g, *b]))
                .collect(),
        }
    }
}

impl Link<'_> {
    fn open(&mut self, canvas: Canvas) -> Result<bool, Error> {
        let mut status = self.exchange(Command::Open(canvas))?.status;
        if status == HANDLE_BUSY {
            // Uchwyt mógł zostać po programie, który się nie zamknął.
            self.exchange(Command::Close)?;
            status = self.exchange(Command::Open(canvas))?.status;
        }
        Ok(status == DONE)
    }

    /// K100 gubi pakiety wysłane bez czekania na odpowiedź, więc czekamy zawsze.
    fn write(&mut self, data: &[u8]) -> Result<(), Error> {
        let room = self.port.room();
        let first = room.checked_sub(WRITE_HEAD).ok_or(Error::Unavailable)?;
        let (first, rest) = data.split_at(first.min(data.len()));
        self.accept(Command::Write(data.len() as u32, first))?;
        rest.chunks(room - CONTINUE_HEAD)
            .try_for_each(|part| self.accept(Command::Continue(part)))
    }

    fn accept(&mut self, command: Command) -> Result<(), Error> {
        match self.exchange(command)?.status {
            DONE => Ok(()),
            _ => Err(Error::UnexpectedReply),
        }
    }
}

struct State<P> {
    port: P,
    debt: Debt,
    leds: &'static Leds,
    /// Niektóre modele przyjmują oba zasoby, ale świecą tylko z jednego.
    only: Option<Canvas>,
    /// `None`: światła ma urządzenie.
    canvas: Option<Canvas>,
    rival: fn() -> bool,
}

impl<P: Port> State<P> {
    fn link(&mut self) -> Link<'_> {
        Link {
            port: &mut self.port,
            wire: Wire::Plain,
            target: SELF,
        }
    }

    fn take_over(&mut self) -> Result<Canvas, Error> {
        let only = self.only;
        let mut link = self.link();
        // Do trybu sprzętowego wracamy także wtedy, gdy tryb programu
        // zostawił ktoś przed nami, więc wynik nie jest potrzebny.
        let _ = link.enter_software()?;
        let choices = match &only {
            Some(canvas) => std::slice::from_ref(canvas),
            None => &[Canvas::Planes, Canvas::Triplets],
        };
        for &canvas in choices {
            if link.open(canvas)? {
                return Ok(canvas);
            }
        }
        Err(Error::UnexpectedReply)
    }

    fn paint(&mut self, frame: &Frame) -> Result<(), Error> {
        let canvas = match self.canvas {
            Some(canvas) => canvas,
            None => {
                self.debt.owe();
                self.take_over()?
            }
        };
        self.canvas = Some(canvas);
        let data = canvas.data(&self.leds.colours(frame));
        self.link().write(&data)
    }

    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if (self.rival)() {
            // iCUE przejmuje urządzenie samo. Przywrócenie trybu wyłączyłoby
            // mu światła.
            self.canvas = None;
            self.debt.settle();
            return Err(Error::Unavailable);
        }
        let _turn = turn(&self.debt.0);
        let sent = self.paint(frame);
        if sent.is_err() {
            // Nie wiemy, na czym stanęło, więc przywracamy stan sprzętowy.
            let _ = self.give_back();
        }
        sent
    }

    fn give_back(&mut self) -> Result<(), Error> {
        self.canvas = None;
        let mut link = self.link();
        let closed = link.exchange(Command::Close).map(drop);
        closed.and(link.leave_software(Entered(vec![SELF])))?;
        self.debt.settle();
        Ok(())
    }

    fn release(&mut self) -> Result<(), Error> {
        if !self.debt.is_owed() || (self.rival)() {
            return Ok(());
        }
        let _turn = turn(&self.debt.0);
        self.give_back()
    }

    fn beat(&mut self) {
        if self.canvas.is_some() && !(self.rival)() {
            let _turn = turn(&self.debt.0);
            // O zerwanym połączeniu powie następna klatka.
            let _ = self.link().exchange(Command::Ping);
        }
    }
}

pub struct Live<P: Port + Send + 'static> {
    state: Arc<Mutex<State<P>>>,
    /// Upuszczony nadajnik kończy wątek podtrzymania.
    _heart: Sender<()>,
}

fn lock<P>(state: &Mutex<State<P>>) -> MutexGuard<'_, State<P>> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl<P: Port + Send + 'static> Live<P> {
    pub fn new(port: P, instance: &str, leds: &'static Leds, only: Option<Canvas>) -> Self {
        Self::with(
            port,
            Debt(instance.to_owned()),
            leds,
            only,
            crate::protocols::rival,
            HEARTBEAT,
        )
    }

    fn with(
        port: P,
        debt: Debt,
        leds: &'static Leds,
        only: Option<Canvas>,
        rival: fn() -> bool,
        heartbeat: Duration,
    ) -> Self {
        let state = Arc::new(Mutex::new(State {
            port,
            debt,
            leds,
            only,
            canvas: None,
            rival,
        }));
        let (heart, stopped) = mpsc::channel();
        let shared = state.clone();
        thread::spawn(move || {
            while stopped.recv_timeout(heartbeat) == Err(RecvTimeoutError::Timeout) {
                lock(&shared).beat();
            }
        });
        Self {
            state,
            _heart: heart,
        }
    }
}

impl<P: Port + Send + 'static> Output for Live<P> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        lock(&self.state).send(frame)
    }

    fn release(&mut self) -> Result<(), Error> {
        lock(&self.state).release()
    }
}

impl<P: Port + Send + 'static> Drop for Live<P> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::FakeDevice;
    use super::*;
    use ngine_core::keys::KEYS;

    static PAD: Leds = Leds::Zones(&[Spot::new(0., 0.5), Spot::new(1., 0.5), Spot::new(0.9, 0.1)]);
    static BOARD: Leds = Leds::Keys {
        count: 142,
        full: true,
    };
    const RARELY: Duration = Duration::from_secs(3600);

    fn live(device: FakeDevice, leds: &'static Leds) -> Live<FakeDevice> {
        Live::with(device, Debt::fresh(), leds, None, || false, RARELY)
    }

    fn sent(live: &Live<FakeDevice>) -> Vec<Vec<u8>> {
        lock(&live.state).port.sent.clone()
    }

    fn pad_frame() -> Frame {
        Frame {
            keys: Vec::new(),
            zones: vec![Rgb(1, 2, 3), Rgb(4, 5, 6), Rgb(7, 8, 9)],
        }
    }

    #[test]
    fn a_mousepad_gets_three_leds_as_colour_planes() {
        let mut lights = live(FakeDevice::default(), &PAD);
        lights.send(&pad_frame()).unwrap();
        lights.send(&pad_frame()).unwrap();
        let frame = [0x08, 0x06, 0x00, 0x09, 0, 0, 0, 1, 4, 7, 2, 5, 8, 3, 6, 9];
        let all = sent(&lights);
        let at = |bytes: &[u8]| all.iter().position(|packet| packet == bytes).unwrap();
        // Najpierw tryb programu, potem zasób z kolorami i dopiero dane.
        assert!(at(&[0x08, 0x01, 0x03, 0, 2, 0, 0, 0]) < at(&[0x08, 0x0d, 0, 0x01, 0]));
        assert!(at(&[0x08, 0x0d, 0, 0x01, 0]) < at(&frame));
        assert_eq!(all.iter().filter(|packet| **packet == frame).count(), 2);
        assert_eq!(lock(&lights.state).port.mode(SELF), 2);

        lights.release().unwrap();
        assert_eq!(
            sent(&lights)[all.len()..][..1],
            [vec![0x08, 0x05, 0x01, 0x00]]
        );
        assert_eq!(lock(&lights.state).port.mode(SELF), 1);
    }

    #[test]
    fn a_keyboard_without_planes_gets_triplets_in_several_packets() {
        let device = FakeDevice {
            canvases: vec![0x22],
            ..Default::default()
        };
        let mut lights = live(device, &BOARD);
        let keys = vec![(4, Rgb(1, 2, 3)), (224, Rgb(4, 5, 6))];
        let zones = Vec::new();
        lights.send(&Frame { keys, zones }).unwrap();
        let state = lock(&lights.state);
        let total = 142 * 3 + 2;
        assert_eq!(state.port.pixels.len(), total);
        assert_eq!(state.port.pixels[..2], [0x12, 0x00]);
        assert_eq!(state.port.pixels[2 + 4 * 3..][..3], [1, 2, 3]);
        assert_eq!(state.port.pixels[2 + 105 * 3..][..3], [4, 5, 6]);
        let packets = |command| {
            let all = state.port.sent.iter();
            all.filter(|packet| packet[1] == command)
                .map(|packet| packet.len())
                .collect::<Vec<_>>()
        };
        // Raport ma 64 bajty: 7 lub 3 bajty nagłówka i dane.
        assert_eq!(packets(0x06), [64]);
        assert_eq!(
            packets(0x07),
            [64, 64, 64, 64, 64, 64, 3 + total - 57 - 6 * 61]
        );
        assert_eq!(state.port.sent.iter().filter(|p| p[1] == 0x0d).count(), 2);
    }

    #[test]
    fn a_handle_left_open_by_someone_else_is_reopened() {
        let device = FakeDevice {
            open: true,
            ..Default::default()
        };
        let mut lights = live(device, &PAD);
        lights.send(&pad_frame()).unwrap();
        assert_eq!(lock(&lights.state).port.pixels.len(), 9);
    }

    #[test]
    fn hardware_mode_returns_after_an_error_and_when_the_program_ends() {
        let device = FakeDevice {
            canvases: Vec::new(),
            ..Default::default()
        };
        let mut lights = live(device, &PAD);
        assert!(lights.send(&pad_frame()).is_err());
        assert_eq!(lock(&lights.state).port.mode(SELF), 1);

        let mut lights = live(FakeDevice::default(), &PAD);
        lights.send(&pad_frame()).unwrap();
        let state = lights.state.clone();
        drop(lights);
        assert_eq!(lock(&state).port.mode(SELF), 1);
    }

    #[test]
    fn the_next_handle_pays_the_debt_of_a_lost_one() {
        let mut lights = live(FakeDevice::default(), &PAD);
        lights.send(&pad_frame()).unwrap();
        lights.release().unwrap();
        let before = sent(&lights).len();
        lights.release().unwrap();
        assert_eq!(sent(&lights).len(), before);
        // Poprzedni uchwyt przejął światła i zniknął.
        lock(&lights.state).debt.owe();
        lights.release().unwrap();
        assert!(sent(&lights).len() > before);
        assert_eq!(lock(&lights.state).port.mode(SELF), 1);
    }

    #[test]
    fn the_sensitivity_survives_both_changes_of_the_mode() {
        let mouse = FakeDevice {
            profile_dpi: Some(800),
            ..FakeDevice::with(&[(0x21, 1200), (0x22, 1200)])
        };
        let mut lights = live(mouse, &PAD);
        lights.send(&pad_frame()).unwrap();
        assert_eq!(lock(&lights.state).port.value(SELF, 0x21), Some(1200));
        lights.release().unwrap();
        assert_eq!(lock(&lights.state).port.value(SELF, 0x22), Some(1200));
    }

    #[test]
    fn nothing_is_sent_while_the_vendor_program_runs() {
        let mut lights = Live::with(
            FakeDevice::default(),
            Debt::fresh(),
            &PAD,
            None,
            || true,
            RARELY,
        );
        assert_eq!(lights.send(&pad_frame()), Err(Error::Unavailable));
        lights.release().unwrap();
        assert!(sent(&lights).is_empty());
    }

    #[test]
    fn a_still_picture_is_kept_alive_only_while_the_lights_are_ours() {
        let pings = |lights: &Live<FakeDevice>| {
            let all = sent(lights);
            all.iter().filter(|p| **p == [0x08, 0x12]).count()
        };
        let mut lights = live(FakeDevice::default(), &PAD);
        lock(&lights.state).beat();
        assert_eq!(pings(&lights), 0);
        lights.send(&pad_frame()).unwrap();
        lock(&lights.state).beat();
        assert_eq!(pings(&lights), 1);
        lights.release().unwrap();
        lock(&lights.state).beat();
        assert_eq!(pings(&lights), 1);
    }

    #[test]
    fn every_drawn_key_has_an_led_and_borrowed_leds_point_at_drawn_keys() {
        let lit = |key: u8| {
            let frame = Frame {
                keys: vec![(key, Rgb(9, 9, 9))],
                zones: Vec::new(),
            };
            let colours = BOARD.colours(&frame);
            colours
                .iter()
                .filter(|colour| **colour != Rgb(0, 0, 0))
                .count()
        };
        for key in &KEYS {
            assert!(lit(key.hid) >= 1, "{}", key.name);
        }
        for (_, key) in LIKE {
            assert!(KEYS.iter().any(|drawn| drawn.hid == key), "{key}");
        }
    }
}
