//! Klawiatury, o których nie wiadomo, czy zapisują na stałe każdy wysłany
//! kolor. Ciągła transmisja zużyłaby wtedy pamięć, więc najpierw idzie jeden
//! wzór, a użytkownik odłącza kabel. Dopiero wzór, który zniknął, odblokowuje
//! animacje. Wersje, których program przeczytaliśmy, nie potrzebują próby.
//!
//! Zgoda dotyczy jednej sztuki i jednej wersji oprogramowania. Nie zapisujemy
//! jej na dysku. Bez numeru seryjnego ten sam port po restarcie może oznaczać
//! inną klawiaturę.

use std::{
    collections::BTreeMap,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use ngine_core::{
    adapters::UsbDescription,
    config::Rgb,
    device::{self, Error},
    hid::Collection,
    layout::Element,
    lights::{self, Output, Shape},
    live::Frame,
    moment::Moment,
    openrgb, trace,
};

use super::{
    port::{HidPort, Port},
    turn,
};

/// Część sterowników zapisuje zmiany dopiero po chwili spokoju. Wcześniej
/// odłączony kabel udawałby, że klawiatura niczego nie zapamiętała.
const SAVING_TIME: Duration = Duration::from_secs(10);
/// Tak często sprawdzamy, czy ktoś nie zmienił efektu skrótem na klawiaturze.
const CHECK_TIME: Duration = Duration::from_secs(2);

pub(crate) trait Board: Clone + PartialEq + Send + Sized + 'static {
    /// Nazwa do dziennika.
    const NAME: &'static str;
    const USB: (u16, u16);
    /// Tę samą klawiaturę obsługuje OpenRGB, więc może z nią teraz rozmawiać.
    const SHARED_WITH_OPENRGB: bool = false;
    /// Najkrótsza przerwa między klatkami.
    const PAUSE: Duration = Duration::from_millis(50);

    fn sessions() -> &'static Sessions<Self>;
    fn identify(port: &mut dyn Port) -> Result<Self, Error>;
    /// Wiadomo z programu klawiatury, że wysłane kolory giną po odłączeniu.
    fn forgets(&self) -> bool {
        false
    }
    /// Czy klawiatura świeci teraz kolorami klawiszy.
    fn is_ready(&self, port: &mut dyn Port) -> Result<bool, Error>;
    fn details(&self) -> String;
    fn shape(&self) -> Shape;
    /// Kolory w kolejności `shape`. `shown` to te, które klawiatura już ma.
    fn show(
        &self,
        port: &mut dyn Port,
        colours: &[Rgb],
        shown: Option<&[Rgb]>,
    ) -> Result<(), Error>;
    /// Kolory z pamięci klawiatury, jeśli potrafi je oddać.
    fn stored(&self, _port: &mut dyn Port) -> Result<Option<Vec<Rgb>>, Error> {
        Ok(None)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    #[default]
    Manual,
    SampleSent,
    Unplugged,
    /// Wzór przetrwał odłączenie, więc animacji nie będzie.
    Stored,
    Verified,
    /// Ta wersja oprogramowania nie wymaga próby.
    Known,
}

#[derive(Clone)]
pub(crate) struct State<B> {
    pub board: B,
    pub stage: Stage,
    pub ready: bool,
    /// Kolory użytkownika, które trzeba oddać po próbie albo animacji.
    own: Option<Vec<Rgb>>,
    sent: Option<Instant>,
    /// Zapis ze strony zmienił kolory, które wysłała animacja.
    repainted: bool,
}

impl<B: Board> State<B> {
    pub fn live(&self) -> bool {
        self.ready && (self.stage == Stage::Verified || self.board.forgets())
    }

    fn shown_stage(&self) -> Stage {
        if self.board.forgets() {
            return Stage::Known;
        }
        self.stage
    }

    /// Skan powtarza to przez cały czas, gdy klawiatury nie ma.
    fn unplug(&mut self, now: Instant) {
        self.ready = false;
        let waited = |sent| now.saturating_duration_since(sent) >= SAVING_TIME;
        self.stage = match self.stage {
            Stage::Unplugged => Stage::Unplugged,
            Stage::SampleSent if self.sent.is_some_and(waited) => Stage::Unplugged,
            _ => Stage::Manual,
        };
    }

    fn verify(&mut self) -> Result<(), Error> {
        if !self.ready || self.stage != Stage::Unplugged {
            return Err(Error::ChangedMeanwhile);
        }
        self.stage = Stage::Verified;
        Ok(())
    }
}

pub(crate) struct Sessions<B>(Mutex<BTreeMap<String, State<B>>>);

impl<B: Board> Sessions<B> {
    pub const fn new() -> Self {
        Self(Mutex::new(BTreeMap::new()))
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, State<B>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn state(&self, id: &str) -> Option<State<B>> {
        self.lock().get(id).cloned()
    }

    fn granted(&self, id: &str, board: &B) -> bool {
        let known = self.lock();
        known.get(id).is_some_and(|s| s.board == *board && s.live())
    }

    /// Skan opisów USB nie rozmawia z urządzeniem.
    pub fn disconnected(&self, devices: &[UsbDescription]) {
        self.lock().retain(|id, state| {
            let is_here = |d: &UsbDescription| d.usb.id == *id && (d.usb.vid, d.usb.pid) == B::USB;
            if devices.iter().any(is_here) {
                return true;
            }
            // Po podłączeniu ta klawiatura sama pokaże kolory użytkownika.
            if state.board.forgets() {
                return false;
            }
            state.unplug(Instant::now());
            // Kolory użytkownika czekają na oddanie także po przerwanej próbie.
            state.stage == Stage::Unplugged || state.own.is_some()
        });
    }

    pub fn observe(&self, id: &str, board: &B, ready: bool) {
        let mut known = self.lock();
        if let Some(state) = known.get_mut(id)
            && state.board == *board
        {
            state.ready = ready;
            if !ready && state.stage != Stage::Unplugged {
                state.stage = Stage::Manual;
            }
            return;
        }
        trace::note(
            "dark",
            format_args!("{} · {} · key colours: {ready}", B::NAME, board.details()),
        );
        known.insert(
            id.to_owned(),
            State {
                board: board.clone(),
                stage: Stage::Manual,
                ready,
                own: None,
                sent: None,
                repainted: false,
            },
        );
    }

    fn change(&self, id: &str, board: &B, stage: Stage) -> Result<(), Error> {
        let mut known = self.lock();
        let state = known.get_mut(id).filter(|s| s.board == *board);
        let state = state.ok_or(Error::ChangedMeanwhile)?;
        match stage {
            Stage::Verified => state.verify()?,
            _ => state.stage = stage,
        }
        state.sent = (stage == Stage::SampleSent).then(Instant::now);
        trace::note("dark", format_args!("{}: {stage:?}", B::NAME));
        Ok(())
    }

    /// Kolory użytkownika na czas, gdy klawiatura pokazuje nasze.
    pub fn own(&self, id: &str) -> Option<Vec<Rgb>> {
        self.lock().get(id)?.own.clone()
    }

    pub fn keep(&self, id: &str, own: Option<Vec<Rgb>>) {
        if let Some(state) = self.lock().get_mut(id) {
            state.own = own;
        }
    }

    /// To samo po zapisie ze strony. Wzoru już nie ma, więc próba przepada,
    /// a animacja musi wysłać całą klatkę.
    pub fn repainted(&self, id: &str, own: Option<Vec<Rgb>>) {
        if let Some(state) = self.lock().get_mut(id) {
            state.own = own;
            state.repainted = true;
            if state.stage == Stage::SampleSent {
                state.stage = Stage::Manual;
            }
        }
    }

    fn take_repainted(&self, id: &str) -> bool {
        let mut known = self.lock();
        let state = known.get_mut(id);
        state.is_some_and(|state| std::mem::take(&mut state.repainted))
    }
}

/// Stan próby bez rodzaju klawiatury, dla strony urządzenia.
pub(crate) struct Summary {
    pub details: String,
    pub shape: Shape,
    pub stage: Stage,
    pub ready: bool,
    pub live: bool,
}

pub(crate) fn summary<B: Board>(id: &str) -> Option<Summary> {
    let state = B::sessions().state(id)?;
    Some(Summary {
        details: state.board.details(),
        shape: state.board.shape(),
        stage: state.shown_stage(),
        ready: state.ready,
        live: state.live(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Inspect,
    Sample,
    Apply,
    Confirm,
    Stop,
}

/// Każde otwarcie sprawdza model na tym samym uchwycie, na którym pójdą kolory.
fn inspect<B: Board>(port: &mut dyn Port, id: &str) -> Result<B, Error> {
    let board = B::identify(port)?;
    let ready = board.is_ready(port)?;
    B::sessions().observe(id, &board, ready);
    Ok(board)
}

/// Pytanie przy skanie, żeby Studio znało klawiaturę, zanim ktoś otworzy jej
/// stronę. Gotowej i tej w trakcie próby nie przeszkadza.
pub(crate) fn look<B: Board>(place: Collection, id: &str) {
    let state = B::sessions().state(id);
    if state.is_some_and(|state| state.ready || state.stage != Stage::Manual) {
        return;
    }
    let Ok(_exclusive) = device::exclusive(id) else {
        return;
    };
    let _turn = turn();
    let seen = place.open(id).map(HidPort);
    let seen = seen.and_then(|mut port| inspect::<B>(&mut port, id));
    if let Err(error) = seen {
        trace::note("dark", format_args!("{}: {error:?}", B::NAME));
    }
}

/// Esc na czerwono, spacja na zielono, a strzałka w prawo na niebiesko.
fn sample(shape: &Shape) -> Vec<Rgb> {
    let colour = |key| match key {
        Some(41) => Rgb(255, 0, 0),
        Some(44) => Rgb(0, 255, 0),
        Some(79) => Rgb(0, 0, 255),
        _ => Rgb::default(),
    };
    shape.spots().iter().map(|spot| colour(spot.key)).collect()
}

/// Zapamiętuje kolory użytkownika przed pierwszą klatką.
fn borrow<B: Board>(port: &mut dyn Port, id: &str, board: &B) -> Result<(), Error> {
    if B::sessions().own(id).is_none() {
        let own = board.stored(port)?;
        B::sessions().keep(id, own);
    }
    Ok(())
}

/// Oddaje kolory użytkownika. Po błędzie zostają w pamięci do następnej próby.
fn restore<B: Board>(port: &mut dyn Port, id: &str, board: &B) -> Result<(), Error> {
    if let Some(own) = B::sessions().own(id) {
        board.show(port, &own, None)?;
        B::sessions().keep(id, None);
    }
    Ok(())
}

/// Po ponownym podłączeniu klawiatura, która oddaje kolory, sama odpowiada na
/// pytanie, czy wzór przetrwał. Każdy inny stan niż poprzedni to zapis.
/// Po przerwanej próbie tylko wracają kolory użytkownika.
fn judge<B: Board>(port: &mut dyn Port, id: &str, board: &B) -> Result<(), Error> {
    let sessions = B::sessions();
    let Some(state) = sessions.state(id) else {
        return Ok(());
    };
    match state.stage {
        Stage::Unplugged => {}
        Stage::Manual => return restore(port, id, board),
        _ => return Ok(()),
    }
    let (Some(own), Some(stored)) = (state.own, board.stored(port)?) else {
        return Ok(());
    };
    if stored == own && own != sample(&board.shape()) {
        return Ok(());
    }
    sessions.change(id, board, Stage::Stored)?;
    restore(port, id, board)
}

pub(crate) fn run<B: Board>(place: Collection, id: &str, action: Action) -> Result<(), Error> {
    let _exclusive = device::exclusive(id)?;
    let _turn = turn();
    let sessions = B::sessions();
    if action == Action::Stop && sessions.own(id).is_none() {
        let board = sessions.state(id).ok_or(Error::Unavailable)?.board;
        return sessions.change(id, &board, Stage::Manual);
    }
    if B::SHARED_WITH_OPENRGB && openrgb::external_active() {
        return Err(Error::Unavailable);
    }
    act::<B>(&mut HidPort(place.open(id)?), id, action)
}

fn act<B: Board>(port: &mut dyn Port, id: &str, action: Action) -> Result<(), Error> {
    let sessions = B::sessions();
    let before = sessions.state(id);
    let board: B = inspect(port, id)?;
    if action == Action::Inspect {
        return judge(port, id, &board);
    }
    if before.is_none_or(|s| s.board != board) {
        return Err(Error::OtherModel);
    }
    if action == Action::Stop {
        sessions.change(id, &board, Stage::Manual)?;
        return restore(port, id, &board);
    }
    let state = sessions.state(id).ok_or(Error::Unavailable)?;
    if !state.ready || state.live() {
        return Err(Error::ChangedMeanwhile);
    }
    match action {
        Action::Sample => {
            let sample = sample(&board.shape());
            // Po nieudanej próbie w klawiaturze może jeszcze być część wzoru.
            let own = match sessions.own(id) {
                None => board.stored(port)?,
                own => own,
            };
            let is_readable = own.is_some();
            sessions.keep(id, own);
            board.show(port, &sample, None)?;
            // Bez wiernego odczytu późniejsza ocena nic by nie znaczyła.
            if is_readable && board.stored(port)? != Some(sample) {
                restore(port, id, &board)?;
                return Err(Error::NotConfirmed);
            }
            sessions.change(id, &board, Stage::SampleSent)
        }
        Action::Apply => {
            let key = lights::key(Element::Keyboard, id);
            let look = lights::load(&key).map_err(|_| Error::LightingUnavailable)?;
            let frame = lights::paint(&Moment::default(), Element::Keyboard, &board.shape(), &look)
                .ok_or(Error::LightingUnavailable)?;
            let mapping = lights::channels::current().mapping(Element::Keyboard, &key);
            sessions.change(id, &board, Stage::Manual)?;
            board.show(port, &mapping.frame(&frame).zones, None)
        }
        Action::Confirm => {
            judge(port, id, &board)?;
            sessions.change(id, &board, Stage::Verified)
        }
        Action::Inspect | Action::Stop => unreachable!(),
    }
}

pub(crate) fn open<B: Board>(place: Collection, id: &str) -> Option<(Shape, Box<dyn Output>)> {
    let board = B::sessions().state(id)?.board;
    Some((
        board.shape(),
        Box::new(Live {
            board,
            place,
            id: id.into(),
            port: None,
            shown: None,
        }),
    ))
}

struct Live<B> {
    board: B,
    place: Collection,
    id: String,
    port: Option<(HidPort, Instant)>,
    shown: Option<Vec<Rgb>>,
}

impl<B: Board> Live<B> {
    fn granted(&self) -> bool {
        B::sessions().granted(&self.id, &self.board)
    }

    fn give_back(&mut self) -> Result<(), Error> {
        self.shown = None;
        if let Some((port, _)) = &mut self.port {
            restore(port, &self.id, &self.board)?;
        }
        self.port = None;
        Ok(())
    }

    fn open(&mut self) -> Result<(), Error> {
        let mut port = HidPort(self.place.open(&self.id)?);
        if inspect::<B>(&mut port, &self.id)? != self.board || !self.granted() {
            return Err(Error::ChangedMeanwhile);
        }
        borrow(&mut port, &self.id, &self.board)?;
        self.port = Some((port, Instant::now()));
        Ok(())
    }
}

impl<B: Board> Output for Live<B> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let _turn = turn();
        if B::SHARED_WITH_OPENRGB && openrgb::external_active() {
            self.port = None;
            return Err(Error::Unavailable);
        }
        if !self.granted() {
            let _ = self.give_back();
            return Err(Error::ChangedMeanwhile);
        }
        if self.port.is_none() {
            self.open()?;
        }
        let (port, checked) = self.port.as_mut().ok_or(Error::Unavailable)?;
        // Zmiana efektu skrótem na klawiaturze oddaje jej sterowanie.
        if checked.elapsed() >= CHECK_TIME {
            let ready = self.board.is_ready(port)?;
            *checked = Instant::now();
            B::sessions().observe(&self.id, &self.board, ready);
            if !ready {
                let _ = self.give_back();
                return Err(Error::ChangedMeanwhile);
            }
        }
        if B::sessions().take_repainted(&self.id) {
            self.shown = None;
            borrow(port, &self.id, &self.board)?;
        }
        // Po błędzie nie wiadomo, co doszło, więc następna klatka idzie cała.
        let shown = self.shown.take();
        self.board.show(port, &frame.zones, shown.as_deref())?;
        self.shown = Some(frame.zones.clone());
        Ok(())
    }

    fn release(&mut self) -> Result<(), Error> {
        let _turn = turn();
        self.give_back()
    }

    fn pause(&self) -> Duration {
        B::PAUSE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::{adapters::UsbInstance, lights::form::Form};
    use std::cell::RefCell;

    const KEYS: [u8; 4] = [41, 44, 79, 4];
    /// Wersja, o której wiadomo, że niczego nie zapamiętuje.
    const FORGETFUL: u8 = 9;

    /// Klawiatura w pamięci. `flash` przeżywa odłączenie, `ram` nie.
    struct Fake {
        ready: bool,
        version: u8,
        ram: Vec<Rgb>,
        flash: Vec<Rgb>,
        saves: bool,
        readable: bool,
    }

    thread_local! {
        /// Każdy test ma własny wątek, więc i własną klawiaturę.
        static FAKE: RefCell<Fake> = RefCell::new(Fake {
            ready: true,
            version: 1,
            ram: vec![Rgb(9, 8, 7); KEYS.len()],
            flash: vec![Rgb(9, 8, 7); KEYS.len()],
            saves: false,
            readable: true,
        });
    }

    fn fake<T>(action: impl FnOnce(&mut Fake) -> T) -> T {
        FAKE.with_borrow_mut(action)
    }

    /// Rozmowa idzie przez `FAKE`, więc port nie dostaje żadnych raportów.
    struct NoPort;
    impl Port for NoPort {
        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }
        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            unreachable!()
        }
        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }
        fn input(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }
        fn pause(&mut self, _: Duration) {}
    }

    #[derive(Clone, Debug, PartialEq)]
    struct Model(u8);

    impl Board for Model {
        const NAME: &'static str = "Test";
        const USB: (u16, u16) = (1, 2);

        fn sessions() -> &'static Sessions<Self> {
            static SESSIONS: Sessions<Model> = Sessions::new();
            &SESSIONS
        }
        fn identify(_: &mut dyn Port) -> Result<Self, Error> {
            Ok(Self(fake(|fake| fake.version)))
        }
        fn forgets(&self) -> bool {
            self.0 == FORGETFUL
        }
        fn is_ready(&self, _: &mut dyn Port) -> Result<bool, Error> {
            Ok(fake(|fake| fake.ready))
        }
        fn details(&self) -> String {
            format!("Test {}", self.0)
        }
        fn shape(&self) -> Shape {
            Form::Full.shape(KEYS)
        }
        fn show(&self, _: &mut dyn Port, colours: &[Rgb], _: Option<&[Rgb]>) -> Result<(), Error> {
            fake(|fake| {
                fake.ram = colours.to_vec();
                if fake.saves {
                    fake.flash = colours.to_vec();
                }
            });
            Ok(())
        }
        fn stored(&self, _: &mut dyn Port) -> Result<Option<Vec<Rgb>>, Error> {
            Ok(fake(|fake| fake.readable.then(|| fake.ram.clone())))
        }
    }

    fn act(id: &str, action: Action) -> Result<(), Error> {
        super::act::<Model>(&mut NoPort, id, action)
    }

    fn stage(id: &str) -> Stage {
        Model::sessions().state(id).unwrap().stage
    }

    fn granted(id: &str, version: u8) -> bool {
        Model::sessions().granted(id, &Model(version))
    }

    fn unplug(id: &str, waited: Duration) {
        let mut known = Model::sessions().lock();
        known.get_mut(id).unwrap().unplug(Instant::now() + waited);
        fake(|fake| fake.ram = fake.flash.clone());
    }

    #[test]
    fn streaming_needs_a_sample_power_cycle_same_model_and_user_confirmation() {
        let id = "gate";
        fake(|fake| fake.readable = false);
        act(id, Action::Inspect).unwrap();
        assert!(act(id, Action::Confirm).is_err());
        act(id, Action::Sample).unwrap();
        assert!(act(id, Action::Confirm).is_err());
        unplug(id, SAVING_TIME);
        assert!(!granted(id, 1));
        // Inna wersja oprogramowania za tym samym numerem USB.
        fake(|fake| fake.version = 2);
        assert_eq!(act(id, Action::Confirm), Err(Error::OtherModel));
        assert!(act(id, Action::Confirm).is_err());
        fake(|fake| fake.version = 1);

        act(id, Action::Inspect).unwrap();
        act(id, Action::Sample).unwrap();
        unplug(id, SAVING_TIME);
        act(id, Action::Inspect).unwrap();
        assert!(!granted(id, 1));
        act(id, Action::Confirm).unwrap();
        assert!(granted(id, 1) && !granted(id, 2) && !granted("other", 1));
        // Inny efekt zabiera zgodę, a powrót do kolorów jej nie oddaje.
        for ready in [false, true] {
            fake(|fake| fake.ready = ready);
            act(id, Action::Inspect).unwrap();
            assert!(!granted(id, 1));
        }
    }

    #[test]
    fn a_keyboard_that_keeps_the_sample_never_gets_an_animation() {
        let id = "saves";
        fake(|fake| fake.saves = true);
        let flash = || fake(|fake| fake.flash.clone());
        let own = flash();
        act(id, Action::Inspect).unwrap();
        act(id, Action::Sample).unwrap();
        assert_ne!(flash(), own);
        unplug(id, SAVING_TIME);
        // Nawet od razu potwierdzony wzór najpierw sprawdza odczyt.
        for _ in 0..2 {
            assert!(act(id, Action::Confirm).is_err());
            assert_eq!(stage(id), Stage::Stored);
            assert_eq!(flash(), own);
        }
        assert!(!granted(id, 1));
    }

    #[test]
    fn a_keyboard_that_forgets_the_sample_can_be_unlocked() {
        let id = "forgets";
        let ram = || fake(|fake| fake.ram.clone());
        let own = ram();
        act(id, Action::Inspect).unwrap();
        act(id, Action::Sample).unwrap();
        // Zbyt szybkie odłączenie niczego nie dowodzi.
        unplug(id, SAVING_TIME - Duration::from_secs(1));
        assert_eq!(stage(id), Stage::Manual);
        act(id, Action::Inspect).unwrap();
        assert!(act(id, Action::Confirm).is_err());
        act(id, Action::Sample).unwrap();
        unplug(id, SAVING_TIME);
        act(id, Action::Inspect).unwrap();
        assert_eq!(stage(id), Stage::Unplugged);
        act(id, Action::Confirm).unwrap();
        assert!(granted(id, 1));
        // Rezygnacja oddaje kolory użytkownika.
        fake(|fake| fake.ram = vec![Rgb(1, 1, 1); KEYS.len()]);
        act(id, Action::Stop).unwrap();
        assert_eq!(ram(), own);
        assert_eq!(Model::sessions().own(id), None);
        assert!(!granted(id, 1));
    }

    #[test]
    fn an_interrupted_test_still_gives_the_colours_back() {
        let id = "interrupted";
        fake(|fake| fake.saves = true);
        let flash = || fake(|fake| fake.flash.clone());
        let own = flash();
        act(id, Action::Inspect).unwrap();
        act(id, Action::Sample).unwrap();
        // Skan powtarza się, dopóki klawiatury nie ma na liście.
        for _ in 0..2 {
            unplug(id, Duration::ZERO);
        }
        assert_eq!(stage(id), Stage::Manual);
        assert_ne!(flash(), own);
        assert_eq!(Model::sessions().own(id), Some(own.clone()));
        act(id, Action::Inspect).unwrap();
        assert_eq!(flash(), own);
        assert_eq!(Model::sessions().own(id), None);
    }

    #[test]
    fn a_reconnected_keyboard_needs_a_new_test() {
        let id = "again";
        act(id, Action::Inspect).unwrap();
        act(id, Action::Sample).unwrap();
        for _ in 0..2 {
            unplug(id, SAVING_TIME);
        }
        act(id, Action::Inspect).unwrap();
        act(id, Action::Confirm).unwrap();
        assert!(granted(id, 1));
        unplug(id, SAVING_TIME);
        act(id, Action::Inspect).unwrap();
        assert!(!granted(id, 1));
    }

    #[test]
    fn a_known_version_needs_no_test_but_still_the_right_effect() {
        let id = "known";
        fake(|fake| fake.version = FORGETFUL);
        for ready in [false, true] {
            fake(|fake| fake.ready = ready);
            act(id, Action::Inspect).unwrap();
            assert_eq!(granted(id, FORGETFUL), ready);
        }
        assert_eq!(summary::<Model>(id).unwrap().stage, Stage::Known);
        // Wzór testowy przerwałby animację bez powodu.
        assert!(act(id, Action::Sample).is_err());
        // Aktualizacja oprogramowania odbiera zgodę aż do próby.
        fake(|fake| fake.version = 1);
        act(id, Action::Inspect).unwrap();
        assert!(!granted(id, 1) && !granted(id, FORGETFUL));

        let sessions = Sessions::<Model>::new();
        sessions.observe(id, &Model(FORGETFUL), true);
        sessions.keep(id, Some(vec![Rgb(1, 2, 3)]));
        sessions.disconnected(&[]);
        assert!(sessions.state(id).is_none());
    }

    #[test]
    fn a_save_from_the_page_cancels_the_test_and_redraws_the_frame() {
        let id = "saved meanwhile";
        act(id, Action::Inspect).unwrap();
        act(id, Action::Sample).unwrap();
        let chosen = vec![Rgb(4, 5, 6); KEYS.len()];
        Model::sessions().repainted(id, Some(chosen.clone()));
        assert_eq!(stage(id), Stage::Manual);
        assert!(Model::sessions().take_repainted(id));
        assert!(!Model::sessions().take_repainted(id));
        unplug(id, SAVING_TIME);
        assert!(act(id, Action::Confirm).is_err());
        act(id, Action::Inspect).unwrap();
        assert_eq!(fake(|fake| fake.ram.clone()), chosen);
    }

    #[test]
    fn a_missing_keyboard_keeps_only_an_unfinished_test() {
        let sessions = Sessions::<Model>::new();
        let here = UsbDescription {
            usb: UsbInstance {
                vid: 1,
                pid: 2,
                id: "one".into(),
            },
            product: String::new(),
            serial: String::new(),
        };
        sessions.observe("one", &Model(1), true);
        sessions.disconnected(std::slice::from_ref(&here));
        assert!(sessions.state("one").is_some());
        sessions.keep("one", Some(vec![Rgb(1, 2, 3)]));
        sessions.disconnected(&[]);
        assert!(sessions.own("one").is_some());
        sessions.keep("one", None);
        sessions.disconnected(&[]);
        assert!(sessions.state("one").is_none());
    }
}
