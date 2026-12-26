//! Jeden wątek pilnuje sesji wszystkich marek. Własny serwer wykrywa sprzęt od
//! nowa i może przy tym zresetować światła, więc startuje rzadko. Obok OpenRGB
//! użytkownika działa tylko dla rodziny, której on nie widzi, i ustępuje, gdy
//! tylko ją zobaczy.
use super::{Event, Link, OpenRgbPackage, Roster, Shared};
use crate::hardware::{Hardware, Identified};
use ngine_core::{
    adapters::usb_instance_for_hid,
    openrgb::{self, Controller, Family, Running, Session, StartError},
};
use std::{
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Przerwy przed kolejnymi próbami. Po ostatniej czekamy na użytkownika.
const PAUSES: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(120),
];
/// Sesja, która działała tyle czasu, nie jest już częścią serii niepowodzeń.
const STABLE: Duration = Duration::from_secs(600);
const CHECK: Duration = Duration::from_secs(4);
/// Tyle kolejnych pytań bez odpowiedzi oznacza martwy serwer.
const SILENCE: u8 = 2;
/// OpenRGB sam zauważa część podłączonych urządzeń. Tyle sprawdzeń czekamy,
/// zanim uruchomimy wykrywanie od nowa.
const PATIENCE: u8 = 2;
/// Lista OpenRGB użytkownika musi tyle czasu stać w miejscu, żeby brak rodziny
/// nie oznaczał trwającego wykrywania. Protokół nie zgłasza jego końca.
const QUIET: Duration = Duration::from_secs(10);
/// Tyle razy ustępujemy tej samej rodzinie, zanim zostawimy ją na stałe.
const YIELDS: u8 = 3;

#[derive(Default)]
struct Brand {
    hardware: Option<Hardware>,
    expected: Vec<String>,
    link: Link,
    roster: Option<Roster>,
    failures: usize,
    next: Option<Instant>,
    since: Option<Instant>,
    silent: u8,
    counted: u32,
    survey: bool,
    /// Egzemplarze obecne podczas ostatniego wykrywania.
    detected_with: Vec<String>,
    waited: u8,
    /// Połączenie z OpenRGB użytkownika, obok którego działa własny serwer.
    witness: Option<Arc<Session>>,
    /// Od kiedy jego lista się nie zmienia, choć brakuje na niej tej rodziny.
    absent: Option<(Instant, Neighbours)>,
    yields: u8,
    /// Własne serwery, które jeszcze się zamykają.
    leaving: Vec<JoinHandle<()>>,
}

/// Lista z OpenRGB użytkownika. `None` to kontroler o niezrozumiałym opisie.
type Neighbours = Vec<Option<Controller>>;

fn locate(device: &Controller) -> Option<String> {
    usb_instance_for_hid(device.location.strip_prefix("HID:")?.trim())
}

/// Czy OpenRGB użytkownika steruje tą rodziną albo którymś z naszych urządzeń.
/// Każda wątpliwość rozstrzygana jest na jego korzyść.
fn taken(
    hardware: Hardware,
    expected: &[String],
    ours: &[Identified],
    theirs: &[Option<Controller>],
    locate: impl Fn(&Controller) -> Option<String>,
) -> bool {
    const GPU: u32 = 2;
    theirs.iter().any(|device| {
        let Some(device) = device else { return true };
        // Interfejs NVIDIA nie podaje, której karty dotyczy.
        let vague = device.kind == GPU && !device.location.to_ascii_lowercase().starts_with("i2c");
        (hardware.matches)(device)
            || (vague && hardware.family.has_parts())
            || same_place(ours, device)
            || locate(device).is_some_and(|id| {
                expected.contains(&id) || ours.iter().any(|own| own.instance.as_ref() == Some(&id))
            })
    })
}

fn same_place(ours: &[Identified], device: &Controller) -> bool {
    let place = device.location.trim();
    let same = |own: &Identified| own.device.location.trim().eq_ignore_ascii_case(place);
    !place.is_empty() && ours.iter().any(same)
}

impl Brand {
    fn failed(&mut self, now: Instant) {
        let stable = self.since.take().is_some_and(|at| now - at >= STABLE);
        self.failures = if stable { 1 } else { self.failures + 1 };
        let pause = PAUSES.get(self.failures - 1);
        self.next = Some(now + *pause.unwrap_or(&PAUSES[PAUSES.len() - 1]));
        self.link = Link::Retrying;
    }

    fn fresh(&mut self) {
        self.failures = 0;
        self.next = None;
    }

    fn drop_session(&mut self) {
        if let Some(roster) = self.roster.take() {
            self.retire(move || roster.session.close());
        }
        self.witness = None;
        self.absent = None;
        self.silent = 0;
        self.waited = 0;
    }

    /// Koniec procesu może trwać, a na stan czeka też okno.
    fn retire(&mut self, close: impl FnOnce() + Send + 'static) {
        self.leaving.retain(|closing| !closing.is_finished());
        self.leaving.push(thread::spawn(close));
    }

    /// Nowy serwer obok zamykanego walczyłby z nim o te same diody.
    fn is_leaving(&self) -> bool {
        self.leaving.iter().any(|closing| !closing.is_finished())
    }

    /// Czy rodzina należy do OpenRGB użytkownika. `None`, dopóki nie wiadomo.
    fn judge(&mut self, seen: Option<(Neighbours, bool)>, now: Instant) -> Option<bool> {
        let Some((list, false)) = seen else {
            self.absent = None;
            return seen.map(|_| true);
        };
        match &self.absent {
            Some((since, before)) if *before == list => (now - *since >= QUIET).then_some(false),
            _ => {
                self.absent = Some((now, list));
                None
            }
        }
    }

    /// Podłączone już po wykrywaniu, a na liście serwera ich nie ma.
    fn needs_detection(&self) -> bool {
        let Some(roster) = &self.roster else {
            return false;
        };
        !roster.session.attached()
            && self.expected.iter().any(|id| {
                !self.detected_with.contains(id)
                    && !roster
                        .devices
                        .iter()
                        .any(|device| device.instance.as_ref() == Some(id))
            })
    }
}

#[derive(Default)]
pub(super) struct State {
    brands: [Brand; Family::COUNT],
    /// Ostatni start nie znalazł pakietu.
    no_package: bool,
    revision: u64,
    pub changed: bool,
    closing: bool,
}

impl State {
    fn brand(&mut self, family: Family) -> &mut Brand {
        &mut self.brands[family as usize]
    }

    pub fn has(&self, family: Family) -> bool {
        self.brands[family as usize].hardware.is_some()
    }

    pub fn is_wanted(&self, family: Family, expected: &[String]) -> bool {
        self.has(family) && self.brands[family as usize].expected == expected
    }

    pub fn want(&mut self, hardware: Hardware, expected: Vec<String>) {
        let brand = self.brand(hardware.family);
        // Nowy sprzęt usprawiedliwia kolejne próby.
        if expected.iter().any(|id| !brand.expected.contains(id)) {
            brand.fresh();
            brand.yields = 0;
        }
        if brand.hardware.is_none() {
            brand.link = Link::Connecting;
        }
        brand.hardware = Some(hardware);
        brand.expected = expected;
        brand.survey = true;
        brand.waited = 0;
    }

    pub fn forget(&mut self, family: Family) {
        let brand = self.brand(family);
        brand.drop_session();
        *brand = Brand {
            leaving: std::mem::take(&mut brand.leaving),
            ..Brand::default()
        };
    }

    pub fn survey(&mut self, family: Family) {
        self.brand(family).survey = true;
    }

    pub fn retry(&mut self, family: Family) {
        let brand = self.brand(family);
        brand.fresh();
        brand.yields = 0;
        if brand.hardware.is_some() && !brand.link.connected() {
            brand.link = Link::Connecting;
        }
    }

    pub fn package_ready(&mut self) {
        self.no_package = false;
    }

    pub fn link(&self, family: Family) -> Link {
        self.brands[family as usize].link
    }

    pub fn roster(&self, family: Family) -> Option<Roster> {
        self.brands[family as usize].roster.clone()
    }

    pub fn shut_down(&mut self) {
        self.closing = true;
        for brand in &mut self.brands {
            brand.drop_session();
        }
    }

    pub fn is_leaving(&self) -> bool {
        self.brands.iter().any(Brand::is_leaving)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    /// Połączenie z OpenRGB użytkownika.
    Attached,
    /// Własny serwer. Podczas jego startu nie działał żaden inny.
    Alone,
    /// Własny serwer obok tego samego OpenRGB użytkownika co podczas startu.
    Beside,
}

impl Held {
    fn new(session: &Session, witness: Option<&Session>, running: Running) -> Self {
        match (witness, running) {
            _ if session.attached() => Self::Attached,
            (Some(user), Running::Server(pid)) if user.process() == pid => Self::Beside,
            _ => Self::Alone,
        }
    }
}

/// Wszystko, od czego zależy następny krok jednej marki.
#[derive(Clone, Copy)]
struct View {
    running: Running,
    held: Option<Held>,
    /// Czy OpenRGB użytkownika ma tę rodzinę. `None`, dopóki nie wiadomo.
    taken: Option<bool>,
    /// Ustąpiliśmy już tyle razy, że więcej nie próbujemy.
    yielded: bool,
    alive: bool,
    no_package: bool,
    failures: usize,
    due: bool,
    needs_detection: bool,
    /// Poprzedni serwer tej rodziny jeszcze się zamyka.
    leaving: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Keep,
    /// Serwer zniknął. Następna próba po przerwie.
    Lost,
    /// OpenRGB użytkownika dopiero wystartował albo zobaczył tę rodzinę, więc
    /// zamykamy własny serwer.
    HandOver,
    /// Zamknij własny serwer i wykryj sprzęt od nowa.
    Restart,
    Attach,
    Start,
    AskForPackage,
    StandAside,
    Wait,
    GiveUp,
}

impl View {
    fn for_platform(mut self, bundled: bool) -> Self {
        if !bundled {
            // Bez własnego serwera zostajemy na połączeniu użytkownika
            // również wtedy, gdy nie zgłosił jeszcze żadnego kontrolera.
            self.yielded = true;
            self.no_package = true;
        }
        self
    }
}

fn decide(view: View) -> Step {
    if let Some(held) = view.held {
        let newcomer = held == Held::Alone && view.running != Running::Nobody;
        return if newcomer || (held == Held::Beside && view.taken == Some(true)) {
            Step::HandOver
        } else if !view.alive {
            Step::Lost
        } else if view.needs_detection {
            Step::Restart
        } else if held != Held::Attached || view.taken != Some(false) || view.yielded {
            Step::Keep
        } else {
            start(view).unwrap_or(Step::Keep)
        };
    }
    match view.running {
        _ if view.leaving => Step::Wait,
        Running::Unreachable => Step::StandAside,
        // Dołączenie niczego nie resetuje, więc próbujemy bez końca.
        Running::Server(_) if view.due => Step::Attach,
        Running::Server(_) => Step::Wait,
        Running::Nobody => start(view).unwrap_or(Step::Wait),
    }
}

/// Własny serwer, o ile nie trzeba na nic czekać.
fn start(view: View) -> Option<Step> {
    if view.no_package {
        Some(Step::AskForPackage)
    } else if view.failures > PAUSES.len() {
        Some(Step::GiveUp)
    } else {
        view.due.then_some(Step::Start)
    }
}

/// Co widzi strona, gdy łączymy się tylko z OpenRGB użytkownika.
fn attached_link(taken: Option<bool>, yielded: bool) -> Link {
    match taken {
        None => Link::Connecting,
        Some(false) if !yielded => Link::Retrying,
        Some(_) => Link::Attached,
    }
}

pub(super) fn spawn(shared: Arc<Shared>, tell: impl Fn(Event) + Send + 'static) {
    thread::spawn(move || {
        loop {
            {
                let mut state = shared.lock();
                while !state.closing && state.brands.iter().all(|b| b.hardware.is_none()) {
                    state = shared
                        .wake
                        .wait(state)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
                if state.closing {
                    return;
                }
                state.changed = false;
            }
            for index in 0..Family::COUNT {
                visit(&shared, index, &tell);
            }
            rest(&shared);
        }
    });
}

/// Czeka na następne sprawdzenie, zmianę stanu albo koniec zamykanego serwera.
fn rest(shared: &Shared) {
    const CLOSING: Duration = Duration::from_millis(200);
    let until = Instant::now() + CHECK;
    let mut state = shared.lock();
    let leaving = state.is_leaving();
    while !state.changed && !state.closing && leaving == state.is_leaving() {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        let pause = if leaving { left.min(CLOSING) } else { left };
        let result = shared.wake.wait_timeout(state, pause);
        state = result.unwrap_or_else(|poisoned| poisoned.into_inner()).0;
    }
}

/// Jeden krok jednej marki. Rozmowa z serwerem odbywa się bez blokady stanu.
fn visit(shared: &Shared, index: usize, tell: &impl Fn(Event)) {
    let (hardware, held, witness, ours, expected, before) = {
        let state = shared.lock();
        let brand = &state.brands[index];
        let Some(hardware) = brand.hardware.filter(|_| !state.closing) else {
            return;
        };
        let session = brand.roster.as_ref().map(|r| r.session.clone());
        let ours = brand.roster.as_ref().map(|r| r.devices.clone());
        (
            hardware,
            session,
            brand.witness.clone(),
            ours.unwrap_or_default(),
            brand.expected.clone(),
            brand.link,
        )
    };
    let probe = held.as_ref().map(|session| session.probe());
    // Sprawdzamy przed każdym startem, bo użytkownik mógł włączyć OpenRGB
    // chwilę temu.
    let running = openrgb::running();
    let kind = held
        .as_ref()
        .map(|session| Held::new(session, witness.as_deref(), running));
    let user = match kind {
        // Lista z naszymi urządzeniami wystarcza za odpowiedź.
        Some(Held::Attached) if ours.is_empty() => held.as_ref(),
        Some(Held::Beside) => witness.as_ref(),
        _ => None,
    };
    let seen = user.and_then(|user| user.everything().ok()).map(|list| {
        let taken = taken(hardware, &expected, &ours, &list, locate);
        (list, taken)
    });
    let (step, link) = {
        let mut state = shared.lock();
        let no_package = state.no_package;
        let brand = &mut state.brands[index];
        // Podczas rozmowy ktoś mógł zakończyć sesję.
        if brand.roster.is_some() != held.is_some() {
            return;
        }
        match &probe {
            Some(Ok(count)) => {
                brand.silent = 0;
                brand.survey |= brand.counted != *count;
            }
            Some(Err(_)) => brand.silent = brand.silent.saturating_add(1),
            None => {}
        }
        brand.waited = if brand.needs_detection() {
            brand.waited.saturating_add(1)
        } else {
            0
        };
        let taken = if kind == Some(Held::Attached) && !ours.is_empty() {
            Some(true)
        } else {
            brand.judge(seen, Instant::now())
        };
        let yielded = brand.yields >= YIELDS;
        let view = View {
            running,
            held: kind,
            taken,
            yielded,
            alive: brand.silent < SILENCE,
            no_package,
            failures: brand.failures,
            due: brand.next.is_none_or(|at| at <= Instant::now()),
            needs_detection: brand.waited > PATIENCE,
            leaving: brand.is_leaving(),
        }
        .for_platform(ngine_platform::CAPABILITIES.bundled_openrgb);
        (decide(view), attached_link(taken, view.yielded))
    };
    match step {
        Step::Keep => {
            if kind == Some(Held::Attached) {
                settle(shared, hardware.family, before, link, tell);
            }
            let answered = matches!(probe, Some(Ok(_)));
            if let Some(session) = held.filter(|_| answered) {
                refresh(shared, hardware, &session, tell);
            }
        }
        Step::Lost => {
            let mut state = shared.lock();
            let brand = state.brand(hardware.family);
            brand.drop_session();
            brand.failed(Instant::now());
            drop(state);
            tell(Event::Devices);
        }
        Step::HandOver | Step::Restart => {
            let mut state = shared.lock();
            let brand = state.brand(hardware.family);
            brand.drop_session();
            brand.fresh();
            if kind == Some(Held::Beside) && step == Step::HandOver {
                brand.yields += 1;
            }
            brand.link = Link::Connecting;
            // Następny krok bez czekania na kolejne sprawdzenie.
            state.changed = true;
            drop(state);
            tell(Event::Devices);
        }
        Step::Attach => connect(shared, hardware, true, None, tell),
        // Sesja z OpenRGB użytkownika zostaje, żeby pilnować jego listy.
        Step::Start => connect(shared, hardware, false, held, tell),
        Step::AskForPackage => {
            settle(shared, hardware.family, before, Link::Package, tell);
            if !ngine_platform::CAPABILITIES.bundled_openrgb && before != Link::Package {
                tell(Event::Package(OpenRgbPackage::Missing));
            }
        }
        Step::StandAside => settle(shared, hardware.family, before, Link::Unreachable, tell),
        Step::GiveUp => settle(shared, hardware.family, before, Link::Failed, tell),
        Step::Wait => {}
    }
}

fn settle(shared: &Shared, family: Family, before: Link, link: Link, tell: &impl Fn(Event)) {
    shared.lock().brand(family).link = link;
    if before != link {
        tell(Event::Link);
    }
}

fn connect(
    shared: &Shared,
    hardware: Hardware,
    attach: bool,
    witness: Option<Arc<Session>>,
    tell: &impl Fn(Event),
) {
    let expected = {
        let mut state = shared.lock();
        let brand = state.brand(hardware.family);
        brand.link = Link::Connecting;
        brand.expected.clone()
    };
    tell(Event::Link);
    let session = if attach {
        Session::attach(hardware.family)
    } else {
        Session::open(hardware.family, witness.is_some())
    };
    let result = session.and_then(|session| {
        let count = session.probe().map_err(|_| StartError::Server)?;
        let devices = survey(hardware, &session).ok_or(StartError::Server)?;
        Ok((Arc::new(session), count, devices))
    });
    crate::preferences::diagnostics::openrgb_session(result.as_ref().err());
    // Podczas naszego startu OpenRGB użytkownika mógł znaleźć to samo.
    let conflict = match (&witness, &result) {
        (Some(user), Ok((_, _, devices))) => user
            .everything()
            .is_ok_and(|list| taken(hardware, &expected, devices, &list, locate)),
        _ => false,
    };
    let mut state = shared.lock();
    // Program się kończy albo sprzęt odłączono w trakcie wykrywania.
    let session = |brand: &Brand| brand.roster.as_ref().map(|r| Arc::as_ptr(&r.session));
    let replaced =
        session(&state.brands[hardware.family as usize]) != witness.as_ref().map(Arc::as_ptr);
    if state.closing || !state.has(hardware.family) || replaced {
        if let Ok((session, ..)) = result {
            let brand = state.brand(hardware.family);
            brand.retire(move || session.close());
        }
        return;
    }
    match result {
        Ok((session, ..)) if conflict => {
            let brand = state.brand(hardware.family);
            brand.retire(move || session.close());
            // Drugi start skończyłby się tak samo i znów zresetował światła.
            brand.yields = YIELDS;
            brand.link = Link::Attached;
            brand.survey = true;
        }
        Ok((session, count, devices)) => {
            state.revision += 1;
            let revision = state.revision;
            let attached = session.attached();
            let useful = !attached || !devices.is_empty();
            let brand = state.brand(hardware.family);
            brand.link = match (attached, useful) {
                (false, _) => Link::Ready,
                (true, true) => Link::Attached,
                // Najpierw trzeba sprawdzić, czy ta rodzina nie jest nasza.
                (true, false) => Link::Connecting,
            };
            brand.witness = witness;
            brand.absent = None;
            brand.since = Some(Instant::now());
            brand.next = None;
            brand.counted = count;
            brand.survey = false;
            brand.detected_with = expected;
            brand.roster = Some(Roster {
                session,
                devices: devices.into(),
                revision,
            });
            drop(state);
            if useful {
                tell(Event::Package(OpenRgbPackage::Ready));
            }
        }
        Err(StartError::Package) => {
            state.no_package = true;
            state.brand(hardware.family).link = Link::Package;
            drop(state);
            tell(Event::Package(OpenRgbPackage::Missing));
        }
        Err(StartError::Server) => state.brand(hardware.family).failed(Instant::now()),
    }
    tell(Event::Devices);
}

fn survey(hardware: Hardware, session: &Session) -> Option<Vec<Identified>> {
    let found = session.survey().ok()?;
    Some(
        found
            .into_iter()
            .filter_map(|found| hardware.identify(found))
            .collect(),
    )
}

fn refresh(shared: &Shared, hardware: Hardware, session: &Arc<Session>, tell: &impl Fn(Event)) {
    if !std::mem::take(&mut shared.lock().brand(hardware.family).survey) {
        return;
    }
    let count = session.probe();
    let devices = survey(hardware, session);
    let mut state = shared.lock();
    let revision = state.revision + 1;
    let brand = state.brand(hardware.family);
    let (Ok(count), Some(devices)) = (count, devices) else {
        // Lista zmieniała się w trakcie odczytu. Spróbujemy przy następnym
        // sprawdzeniu.
        brand.survey = true;
        return;
    };
    let Some(roster) = &mut brand.roster else {
        return;
    };
    if !Arc::ptr_eq(&roster.session, session) {
        return;
    }
    brand.counted = count;
    if roster.devices[..] == devices[..] {
        return;
    }
    roster.devices = devices.into();
    roster.revision = revision;
    state.revision = revision;
    drop(state);
    tell(Event::Devices);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::layout::Element;

    const FREE: View = View {
        running: Running::Nobody,
        held: None,
        taken: None,
        yielded: false,
        alive: true,
        no_package: false,
        failures: 0,
        due: true,
        needs_detection: false,
        leaving: false,
    };

    const HARDWARE: Hardware = Hardware {
        family: Family::Razer,
        read: || Ok(Vec::new()),
        matches: |_| true,
        position: |_| Element::Mouse,
        instance: |_| None,
    };

    #[test]
    fn a_ready_package_starts_by_itself_and_a_missing_one_never_downloads() {
        assert_eq!(decide(FREE), Step::Start);
        let missing = View {
            no_package: true,
            ..FREE
        };
        assert_eq!(decide(missing), Step::AskForPackage);
    }

    const USER: Running = Running::Server(7);

    #[test]
    fn external_only_mode_never_launches_a_server_or_drops_a_missing_family() {
        let offline = FREE.for_platform(false);
        assert_eq!(decide(offline), Step::AskForPackage);
        let online = View {
            running: USER,
            ..offline
        };
        assert_eq!(decide(online), Step::Attach);
        let empty = View {
            held: Some(Held::Attached),
            taken: Some(false),
            ..online
        };
        assert_eq!(decide(empty), Step::Keep);
        assert_eq!(attached_link(empty.taken, empty.yielded), Link::Attached);
    }

    fn device(vendor: &str, name: &str, kind: u32, location: &str) -> Controller {
        Controller {
            vendor: vendor.into(),
            name: name.into(),
            location: location.into(),
            kind,
            leds: 1,
        }
    }

    fn family(family: Family) -> Hardware {
        let matches: fn(&Controller) -> bool = match family {
            Family::Gigabyte => |device| device.vendor == "Gigabyte",
            Family::Gainward => |device| device.vendor == "Palit",
            _ => |device| device.vendor == "Razer",
        };
        Hardware {
            family,
            matches,
            position: |device| match device.kind {
                2 => Element::Gpu,
                _ => Element::Motherboard,
            },
            ..HARDWARE
        }
    }

    fn identified(hardware: Hardware, device: Controller) -> Identified {
        let found = ngine_core::openrgb::Found {
            device,
            zones: Vec::new(),
            positions: Vec::new(),
            paintable: true,
            has_effects: false,
        };
        hardware.identify(found).unwrap()
    }

    /// Kolejne kroki jednej rodziny przy zadanej liście OpenRGB użytkownika.
    fn follow(
        hardware: Hardware,
        theirs: &[Option<Controller>],
        mut held: Option<Held>,
    ) -> (Vec<Step>, Option<Held>) {
        let mut brand = Brand::default();
        let mut now = Instant::now();
        let mut steps = Vec::new();
        for _ in 0..8 {
            let list = theirs.to_vec();
            let owned = taken(hardware, &[], &[], &list, |_| None);
            let judged = match held {
                Some(Held::Attached | Held::Beside) => brand.judge(Some((list, owned)), now),
                _ => None,
            };
            let step = decide(View {
                running: USER,
                held,
                taken: judged,
                ..FREE
            });
            match step {
                Step::Attach => held = Some(Held::Attached),
                Step::Start => held = Some(Held::Beside),
                Step::HandOver => held = None,
                _ => {}
            }
            steps.push(step);
            now += CHECK;
        }
        steps.dedup();
        (steps, held)
    }

    #[test]
    fn two_families_are_split_between_both_servers() {
        let board = device("Gigabyte", "B550", 0, "HID: board");
        let keyboard = device("SteelSeries", "Apex 7", 5, "HID: keyboard");
        let theirs = [Some(board), Some(keyboard)];
        // Płytę ma OpenRGB użytkownika.
        let (steps, held) = follow(family(Family::Gigabyte), &theirs, None);
        assert_eq!(steps, [Step::Attach, Step::Keep]);
        assert_eq!(held, Some(Held::Attached));
        // Karty nie widzi, więc dostaje własny serwer tylko dla siebie.
        let (steps, held) = follow(family(Family::Gainward), &theirs, None);
        assert_eq!(steps, [Step::Attach, Step::Keep, Step::Start, Step::Keep]);
        assert_eq!(held, Some(Held::Beside));
    }

    #[test]
    fn an_openrgb_started_later_goes_first_and_then_gets_only_what_it_sees() {
        let gainward = family(Family::Gainward);
        let (steps, held) = follow(gainward, &[], Some(Held::Alone));
        let again = [Step::Attach, Step::Keep, Step::Start, Step::Keep];
        assert_eq!(steps[0], Step::HandOver);
        assert_eq!(steps[1..], again);
        assert_eq!(held, Some(Held::Beside));
        // Później sam znalazł kartę, więc nasz serwer się zamyka.
        let card = [Some(device("Palit", "RTX", 2, "I2C: 1"))];
        let (steps, held) = follow(gainward, &card, Some(Held::Beside));
        assert_eq!(steps, [Step::HandOver, Step::Attach, Step::Keep]);
        assert_eq!(held, Some(Held::Attached));
    }

    #[test]
    fn a_slow_server_blocks_only_the_next_start_and_never_the_window() {
        let (finish, wait) = std::sync::mpsc::channel::<()>();
        let mut state = State::default();
        state.want(HARDWARE, Vec::new());
        let brand = state.brand(Family::Razer);
        // Wraca od razu, choć proces jeszcze żyje.
        brand.retire(move || wait.recv().unwrap());
        state.forget(Family::Razer);
        state.want(HARDWARE, Vec::new());
        assert!(state.is_leaving());
        let view = |state: &mut State| View {
            leaving: state.brand(Family::Razer).is_leaving(),
            ..FREE
        };
        for running in [Running::Nobody, USER, Running::Unreachable] {
            let view = View {
                running,
                ..view(&mut state)
            };
            assert_eq!(decide(view), Step::Wait);
        }
        finish.send(()).unwrap();
        while state.is_leaving() {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(decide(view(&mut state)), Step::Start);
    }

    #[test]
    fn a_silent_openrgb_keeps_our_server_off() {
        let silent = View {
            running: Running::Unreachable,
            ..FREE
        };
        assert_eq!(decide(silent), Step::StandAside);
        let ours = View {
            held: Some(Held::Alone),
            ..silent
        };
        assert_eq!(decide(ours), Step::HandOver);
    }

    #[test]
    fn a_missing_family_still_needs_the_package_and_ends_after_failures() {
        let absent = View {
            running: USER,
            held: Some(Held::Attached),
            taken: Some(false),
            ..FREE
        };
        assert_eq!(decide(absent), Step::Start);
        let step = |view| decide(view);
        assert_eq!(
            step(View {
                no_package: true,
                ..absent
            }),
            Step::AskForPackage
        );
        assert_eq!(
            step(View {
                due: false,
                ..absent
            }),
            Step::Keep
        );
        assert_eq!(
            step(View {
                failures: PAUSES.len() + 1,
                ..absent
            }),
            Step::GiveUp
        );
        // Rodzina krąży między serwerami, więc zostaje u użytkownika.
        assert_eq!(
            step(View {
                yielded: true,
                ..absent
            }),
            Step::Keep
        );
        assert_eq!(attached_link(Some(false), true), Link::Attached);
        assert_eq!(attached_link(None, false), Link::Connecting);
    }

    #[test]
    fn the_list_has_to_settle_before_a_family_counts_as_missing() {
        let mut brand = Brand::default();
        let now = Instant::now();
        let list = |name: &str| vec![Some(device("Other", name, 0, "HID: x"))];
        let mut judge = |name, after: u64| {
            let seen = Some((list(name), false));
            brand.judge(seen, now + Duration::from_secs(after))
        };
        assert_eq!(judge("a", 0), None);
        assert_eq!(judge("a", 8), None);
        // Wykrywanie wciąż trwa.
        assert_eq!(judge("b", 12), None);
        assert_eq!(judge("b", 20), None);
        assert_eq!(judge("b", 22), Some(false));
        assert_eq!(brand.judge(None, now + QUIET * 9), None);
        assert_eq!(brand.judge(Some((list("a"), true)), now), Some(true));
    }

    #[test]
    fn both_servers_never_drive_the_same_device() {
        let gainward = family(Family::Gainward);
        let place = "I2C: NVIDIA GPU 0, address 0x49";
        let ours = [identified(gainward, device("Palit", "RTX", 2, place))];
        let check = |theirs: Controller| taken(gainward, &[], &ours, &[Some(theirs)], |_| None);
        // Ta sama karta pod nazwą innej marki.
        let twin = device("PNY", "RTX", 2, &place.to_lowercase());
        assert!(check(twin));
        assert!(!check(device(
            "PNY",
            "RTX",
            2,
            "I2C: NVIDIA GPU 1, address 0x49"
        )));
        // Karta bez adresu może być każdą z zamontowanych.
        assert!(check(device("NVIDIA", "RTX", 2, "")));
        assert!(taken(gainward, &[], &ours, &[None], |_| None));

        // Egzemplarz USB znany ze skanu, choć OpenRGB nazywa go inaczej.
        let razer = family(Family::Razer);
        let theirs = [Some(device("Other", "Mouse", 6, "HID: path"))];
        let usb = |_: &Controller| Some("one".to_owned());
        assert!(taken(razer, &["one".into()], &[], &theirs, usb));
        assert!(!taken(razer, &["two".into()], &[], &theirs, usb));
    }

    #[test]
    fn failures_slow_down_and_end_with_a_button() {
        let mut brand = Brand::default();
        let now = Instant::now();
        for pause in PAUSES {
            brand.failed(now);
            assert_eq!(brand.next, Some(now + pause));
            let waiting = View {
                failures: brand.failures,
                due: false,
                ..FREE
            };
            assert_eq!(decide(waiting), Step::Wait);
            assert_eq!(
                decide(View {
                    due: true,
                    ..waiting
                }),
                Step::Start
            );
        }
        brand.failed(now);
        let last = View {
            failures: brand.failures,
            ..FREE
        };
        assert_eq!(decide(last), Step::GiveUp);
        // Dołączanie do cudzego serwera niczego nie resetuje.
        let server = View {
            running: USER,
            ..last
        };
        assert_eq!(decide(server), Step::Attach);
    }

    #[test]
    fn a_crash_soon_after_start_continues_the_series() {
        let now = Instant::now();
        let mut brand = Brand {
            failures: 2,
            since: Some(now),
            ..Default::default()
        };
        brand.failed(now + Duration::from_secs(20));
        assert_eq!(brand.failures, 3);
        brand.since = Some(now);
        brand.failed(now + STABLE);
        assert_eq!(brand.failures, 1);
    }

    #[test]
    fn a_dead_or_outdated_session_is_replaced() {
        let held = View {
            held: Some(Held::Alone),
            ..FREE
        };
        assert_eq!(decide(held), Step::Keep);
        let dead = View {
            alive: false,
            ..held
        };
        assert_eq!(decide(dead), Step::Lost);
        let outdated = View {
            needs_detection: true,
            ..held
        };
        assert_eq!(decide(outdated), Step::Restart);
    }

    #[test]
    fn plugging_in_a_new_device_resets_the_series_but_the_same_scan_does_not() {
        let mut state = State::default();
        assert!(!state.has(Family::Razer));
        state.want(HARDWARE, vec!["a".into()]);
        assert_eq!(state.link(Family::Razer), Link::Connecting);
        assert!(state.is_wanted(Family::Razer, &["a".into()]));
        state.brand(Family::Razer).failures = 4;
        state.want(HARDWARE, vec!["a".into()]);
        assert_eq!(state.brand(Family::Razer).failures, 4);
        state.want(HARDWARE, vec!["a".into(), "b".into()]);
        assert_eq!(state.brand(Family::Razer).failures, 0);
        state.forget(Family::Razer);
        assert_eq!(state.link(Family::Razer), Link::Idle);
        assert!(state.roster(Family::Razer).is_none());
    }
}
