//! Jeden wątek pilnuje sesji wszystkich marek. Własny serwer wykrywa sprzęt od
//! nowa i może przy tym zresetować światła, więc startuje rzadko. Wykrycie innego OpenRGB
//! wstrzymuje sterowanie do jego zamknięcia, również gdy udostępnia SDK.
use super::{Event, Link, OpenRgbPackage, Roster, Shared};
use crate::hardware::{Hardware, Identified};
use ngine_core::{
    hid::lent::{self, Busy},
    openrgb::{self, Family, Running, Session, StartError},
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
pub(crate) const CHECK: Duration = Duration::from_secs(4);
/// Tyle kolejnych pytań bez odpowiedzi oznacza martwy serwer.
const SILENCE: u8 = 2;
/// OpenRGB sam zauważa część podłączonych urządzeń. Tyle sprawdzeń czekamy,
/// zanim uruchomimy wykrywanie od nowa.
const PATIENCE: u8 = 2;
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
    /// Własne serwery, które jeszcze się zamykają.
    leaving: Vec<JoinHandle<()>>,
    /// Serwer sam rozmawia ze sprzętem, więc nagrywanie czeka na jego koniec.
    busy: Vec<Busy>,
    /// Serwer wykrył USB, którego nie można bezpiecznie przypisać do klucza.
    unknown_usb: bool,
}

/// Urządzenia USB, do których może pisać działający serwer.
fn hold(
    expected: &[String],
    devices: &[Identified],
    unknown_usb: bool,
) -> std::io::Result<Vec<Busy>> {
    let mut busy = Vec::new();
    for instance in expected {
        busy.push(Busy::with(instance)?.ok_or(std::io::ErrorKind::InvalidInput)?);
    }
    for instance in devices.iter().filter_map(|target| target.instance.as_ref()) {
        busy.push(Busy::with(instance)?.ok_or(std::io::ErrorKind::InvalidInput)?);
    }
    if unknown_usb {
        busy.push(Busy::with_any()?);
    }
    Ok(busy)
}

/// Kontroler USB, którego nie umiemy powiązać z egzemplarzem ze skanu.
fn is_usb(location: &str) -> bool {
    let place = location.to_ascii_lowercase();
    place.contains("hid") || place.contains("usb")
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
            let busy = std::mem::take(&mut self.busy);
            self.retire(move || {
                roster.session.close();
                drop(busy);
            });
        }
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

    /// Czy serwer tej rodziny musi ustąpić nagrywaniu. Bez serwera czekamy na
    /// koniec każdego nagrania, bo wykrywanie pyta wszystkie urządzenia.
    fn is_in_the_way(&self) -> bool {
        lent::is_any()
            && self.roster.as_ref().is_none_or(|roster| {
                let mut known = roster
                    .devices
                    .iter()
                    .filter_map(|target| target.instance.as_ref())
                    .chain(&self.expected);
                self.unknown_usb || known.any(|instance| lent::is_leaving(instance))
            })
    }

    fn needs_detection(&self) -> bool {
        let Some(roster) = &self.roster else {
            return false;
        };
        if self.hardware.is_some_and(|hardware| {
            roster.devices.iter().any(|target| {
                target
                    .instance
                    .as_deref()
                    .is_some_and(|id| !crate::hardware::sdk_allowed(id, hardware.family))
            })
        }) {
            return true;
        }
        self.expected.iter().any(|id| {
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

#[derive(Clone, Copy)]
struct View {
    running: Running,
    held: bool,
    alive: bool,
    no_package: bool,
    failures: usize,
    due: bool,
    needs_detection: bool,
    /// Poprzedni serwer tej rodziny jeszcze się zamyka.
    leaving: bool,
    /// Trwa nagrywanie urządzenia, do którego serwer mógłby pisać.
    lent: bool,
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
    /// Zamknij własny serwer do końca nagrywania.
    Lend,
    Start,
    AskForPackage,
    StandAside,
    Wait,
    GiveUp,
}

fn decide(view: View) -> Step {
    if view.lent {
        return if view.held { Step::Lend } else { Step::Wait };
    }
    if view.held {
        return if view.running != Running::Nobody {
            Step::HandOver
        } else if !view.alive {
            Step::Lost
        } else if view.needs_detection {
            Step::Restart
        } else {
            Step::Keep
        };
    }
    if view.leaving {
        Step::Wait
    } else if view.running != Running::Nobody {
        Step::StandAside
    } else {
        start(view).unwrap_or(Step::Wait)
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
    let (hardware, held, before) = {
        let state = shared.lock();
        let brand = &state.brands[index];
        let Some(hardware) = brand.hardware.filter(|_| !state.closing) else {
            return;
        };
        let session = brand.roster.as_ref().map(|r| r.session.clone());
        (hardware, session, brand.link)
    };
    let probe = held.as_ref().map(|session| session.probe());
    // Sprawdzamy przed każdym startem, bo użytkownik mógł włączyć OpenRGB
    // chwilę temu.
    let running = openrgb::running();
    let step = {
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
        decide(View {
            running,
            held: held.is_some(),
            alive: brand.silent < SILENCE,
            no_package,
            failures: brand.failures,
            due: brand.next.is_none_or(|at| at <= Instant::now()),
            needs_detection: brand.waited > PATIENCE,
            leaving: brand.is_leaving(),
            lent: brand.is_in_the_way(),
        })
    };
    match step {
        Step::Keep => {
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
            tell(Event::Devices(hardware.family));
        }
        Step::HandOver | Step::Restart | Step::Lend => {
            let mut state = shared.lock();
            let brand = state.brand(hardware.family);
            brand.drop_session();
            brand.fresh();
            brand.link = Link::Connecting;
            // Następny krok bez czekania na kolejne sprawdzenie.
            state.changed = true;
            drop(state);
            tell(Event::Devices(hardware.family));
        }
        Step::Start => connect(shared, hardware, tell),
        Step::AskForPackage => settle(shared, hardware.family, before, Link::Package, tell),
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

fn connect(shared: &Shared, hardware: Hardware, tell: &impl Fn(Event)) {
    // Nagrywanie mogło zacząć się przed chwilą, a wykrywanie trwa kilka sekund.
    let Ok(turn) = lent::enter_any() else {
        return;
    };
    let expected = {
        let mut state = shared.lock();
        let brand = state.brand(hardware.family);
        brand.link = Link::Connecting;
        brand.expected.clone()
    };
    tell(Event::Link);
    let sampled = Instant::now();
    let result = Session::open(hardware.family).and_then(|session| {
        let count = session.probe().map_err(|_| StartError::Server)?;
        let devices = survey(hardware, &session, &[]).ok_or(StartError::Server)?;
        Ok((Arc::new(session), count, devices))
    });
    crate::preferences::diagnostics::openrgb_session(result.as_ref().err());
    let conflict = result.is_ok() && openrgb::running() != Running::Nobody;
    let mut state = shared.lock();
    let brand = &state.brands[hardware.family as usize];
    let replaced = brand.roster.is_some() || brand.expected != expected;
    if state.closing || !state.has(hardware.family) || replaced {
        if let Ok((session, ..)) = result {
            let brand = state.brand(hardware.family);
            brand.retire(move || {
                session.close();
                drop(turn);
            });
        }
        return;
    }
    match result {
        Ok((session, ..)) if conflict => {
            let brand = state.brand(hardware.family);
            brand.retire(move || {
                session.close();
                drop(turn);
            });
            // Drugi start skończyłby się tak samo i znów zresetował światła.
            brand.link = Link::Unreachable;
        }
        Ok((session, count, (devices, unknown_usb))) => {
            let Ok(busy) = hold(&expected, &devices, unknown_usb) else {
                let brand = state.brand(hardware.family);
                brand.retire(move || {
                    session.close();
                    drop(turn);
                });
                brand.failed(Instant::now());
                drop(state);
                tell(Event::Link);
                return;
            };
            state.revision += 1;
            let revision = state.revision;
            let brand = state.brand(hardware.family);
            brand.link = Link::Ready;
            brand.since = Some(Instant::now());
            brand.next = None;
            brand.counted = count;
            brand.survey = false;
            brand.busy = busy;
            brand.unknown_usb = unknown_usb;
            brand.detected_with = expected;
            brand.roster = Some(Roster {
                session,
                devices: devices.into(),
                sampled,
                revision,
            });
            drop(state);
            tell(Event::Package(OpenRgbPackage::Ready));
        }
        Err(StartError::Package) => {
            state.no_package = true;
            state.brand(hardware.family).link = Link::Package;
            drop(state);
            tell(Event::Package(OpenRgbPackage::Missing));
        }
        Err(StartError::Server) => state.brand(hardware.family).failed(Instant::now()),
    }
    tell(Event::Devices(hardware.family));
}

fn survey(
    hardware: Hardware,
    session: &Session,
    previous: &[Identified],
) -> Option<(Vec<Identified>, bool)> {
    let found = session.survey().ok()?;
    let mut unknown_usb = false;
    let mut devices: Vec<_> = found
        .into_iter()
        .filter_map(|found| {
            // Odrzucenie kontrolera z listy panelu nie usuwa go z serwera.
            let usb = is_usb(&found.device.location);
            let target = hardware.identify(found);
            unknown_usb |= usb
                && target
                    .as_ref()
                    .is_none_or(|target| target.instance.is_none());
            target
        })
        .collect();
    crate::rgb_outputs::apply_gpu_defaults(&mut devices, ngine_core::adapters::adapters);
    for target in &devices {
        if target.variable_zones()
            && !previous.contains(target)
            && let Err(error) =
                ngine_core::lights::zone_map::reconcile(&target.key(), &target.zones)
        {
            ngine_core::trace::error("openrgb", format_args!("zone map: {error}"));
        }
    }
    Some((devices, unknown_usb))
}

fn refresh(shared: &Shared, hardware: Hardware, session: &Arc<Session>, tell: &impl Fn(Event)) {
    if !std::mem::take(&mut shared.lock().brand(hardware.family).survey) {
        return;
    }
    // Podczas ponownego wykrywania mogą dojść urządzenia bez znacznika.
    let Ok(turn) = lent::enter_any() else {
        shared.lock().brand(hardware.family).survey = true;
        return;
    };
    let count = session.probe();
    let previous = shared.lock().roster(hardware.family);
    let sampled = Instant::now();
    let devices = survey(
        hardware,
        session,
        previous.as_ref().map_or(&[], |roster| &roster.devices[..]),
    );
    let mut state = shared.lock();
    let revision = state.revision + 1;
    let brand = state.brand(hardware.family);
    let Some(roster) = &mut brand.roster else {
        return;
    };
    if !Arc::ptr_eq(&roster.session, session) {
        return;
    }
    let refreshed = count
        .ok()
        .zip(devices)
        .and_then(|(count, (devices, unknown_usb))| {
            let busy = hold(&brand.expected, &devices, unknown_usb).ok()?;
            Some((count, devices, unknown_usb, busy))
        });
    let Some((count, devices, unknown_usb, busy)) = refreshed else {
        // Zachowaj stare znaczniki i ochronę nowych urządzeń aż do zatrzymania.
        brand.busy.push(turn);
        brand.drop_session();
        brand.failed(Instant::now());
        drop(state);
        tell(Event::Devices(hardware.family));
        return;
    };
    brand.busy = busy;
    brand.unknown_usb = unknown_usb;
    brand.counted = count;
    roster.sampled = sampled;
    if roster.devices[..] == devices[..] {
        return;
    }
    roster.devices = devices.into();
    roster.revision = revision;
    state.revision = revision;
    drop(state);
    tell(Event::Devices(hardware.family));
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_bad_usb_key_cannot_give_the_server_partial_protection() {
        let expected = vec![format!("{:032x}", std::process::id()), "unknown".into()];
        assert!(super::hold(&expected, &[], false).is_err());
        assert_eq!(super::hold(&[], &[], true).unwrap().len(), 1);
    }

    use super::*;
    use ngine_core::layout::Element;

    const FREE: View = View {
        running: Running::Nobody,
        held: false,
        alive: true,
        no_package: false,
        failures: 0,
        due: true,
        needs_detection: false,
        leaving: false,
        lent: false,
    };

    #[test]
    fn a_recording_closes_the_server_and_nothing_starts_until_it_ends() {
        let lent = View { lent: true, ..FREE };
        assert_eq!(decide(lent), Step::Wait);
        assert_eq!(decide(View { held: true, ..lent }), Step::Lend);
        // Nawet gdy serwer nie odpowiada albo brakuje w nim urządzenia.
        let odd = View {
            held: true,
            alive: false,
            needs_detection: true,
            ..lent
        };
        assert_eq!(decide(odd), Step::Lend);
        assert_eq!(decide(FREE), Step::Start);
    }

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
    fn never_use_external_openrgb_even_when_its_sdk_is_available() {
        for running in [USER, Running::Unreachable] {
            let conflict = View { running, ..FREE };
            assert_eq!(decide(conflict), Step::StandAside);
            assert_eq!(
                decide(View {
                    held: true,
                    ..conflict
                }),
                Step::HandOver
            );
            assert_eq!(
                decide(View {
                    no_package: true,
                    ..conflict
                }),
                Step::StandAside
            );
        }
        assert_eq!(decide(FREE), Step::Start);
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
        let server = View {
            running: USER,
            ..last
        };
        assert_eq!(decide(server), Step::StandAside);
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
        let held = View { held: true, ..FREE };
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
