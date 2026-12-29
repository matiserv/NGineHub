//! Nagrywanie programu producenta na żywo i decyzja o nierozpoznanych pakietach,
//! wspólna z importem pliku. Do raportu od razu trafiają tylko dane bezpieczne.
//! Reszta leży w pamięci kreatora, a zgoda na nią dotyczy jednego raportu.

use std::time::{Duration, Instant};

use gpui::AnyElement;
use ngine_core::privacy::{GroupId, GroupView};
use ngine_core::trace::{Kind, Moment, scrub};
use ngine_core::usb_capture::{self as usb, Availability, Finish, Offer, Prompt};
use ngine_core::usb_record::{Capture, Recording};

use super::*;
use crate::report::{Outcome, RawCapture, Session, Stage, Trouble};

const GUIDE: &str = if cfg!(windows) {
    "https://github.com/matiserv/NGineHub/blob/main/docs/diagnostics.md#record-from-the-problem-report"
} else {
    "https://github.com/matiserv/NGineHub/blob/main/docs/linux.md#usb-recording"
};
/// Grupy i pakiety na jednej stronie podglądu.
const PAGE: usize = 20;
const LIVE: Duration = Duration::from_millis(300);
/// Tak często usuwamy przeterminowane dane, gdy nikt nic nie robi.
const IDLE: Duration = Duration::from_secs(20);
/// Tyle surowe nagranie czeka w pamięci na zapisanie do pliku.
const RAW_LIFE: Duration = Duration::from_secs(30 * 60);

#[derive(Default)]
pub(super) struct Wizard {
    step: Step,
    /// Rośnie z każdym krokiem, więc spóźnione wyniki się nie liczą.
    turn: u32,
    /// Należy do bieżącego kroku i znika razem z nim.
    raw: Option<Raw>,
}

/// Nagranie na żywo, które użytkownik może zapisać do pliku.
struct Raw {
    capture: RawCapture,
    model: Option<(u16, u16)>,
    since: Instant,
    saving: bool,
    /// Ścieżka zapisanego pliku albo błąd.
    saved: Option<Result<String, ()>>,
}

#[derive(Default)]
enum Step {
    #[default]
    Closed,
    Checking,
    /// Przed każdym nagraniem, bez wyjątku.
    Warning(Ready),
    Live(Live),
    Failed(Trouble, Option<String>),
    /// Osobno w pamięci, bo jest dużo większy od pozostałych kroków.
    Review(Box<Review>),
}

struct Ready {
    unit: Unit,
    state: Availability,
    prompt: Prompt,
    /// Polecenie do skopiowania, które usuwa przeszkodę.
    command: Option<String>,
}

struct Live {
    session: Session,
    unit: Unit,
    /// Co użytkownik za chwilę zmieni.
    next: String,
}

/// Skąd wzięło się nagranie i czego w nim brakuje.
#[derive(Clone, Copy, Default)]
struct Ending {
    finish: Option<Finish>,
    dropped: u64,
    lost: Option<u64>,
}

struct Review {
    /// Tylko tutaj są nierozpoznane dane. `None` po zapisaniu raportu.
    capture: Option<Capture>,
    ending: Ending,
    steps: Vec<(Moment, String)>,
    /// Nagranie bez nierozpoznanych danych.
    safe: Arc<Recording>,
    /// Ostatni pomiar gotowego raportu po filtrze i skrótach.
    length: Option<usize>,
    /// Użytkownik chce je przejrzeć. Do raportu trafią dopiero po zgodzie.
    offered: bool,
    /// Tyle pakietów wybrano.
    added: usize,
    written: Option<usize>,
    groups: Vec<GroupView>,
    page: usize,
    open: Option<(GroupId, usize)>,
}

impl Review {
    /// Bez zgody do raportu idą same dane bezpieczne.
    fn new(mut capture: Capture, ending: Ending, steps: Vec<(Moment, String)>) -> Self {
        let (plain, start) = (capture.finish(None), capture.start());
        let mut review = Self {
            capture: Some(capture),
            ending,
            steps,
            safe: Arc::new(plain.clone()),
            length: None,
            offered: false,
            added: 0,
            written: None,
            groups: Vec::new(),
            page: 0,
            open: None,
        };
        review.safe = Arc::new(review.with_steps(plain, start));
        review.refresh();
        review
    }

    /// Pokazuje nierozpoznane dane. Raport się od tego nie zmienia.
    fn offer(&mut self, on: bool) {
        (self.offered, self.open, self.page) = (on, None, 0);
        // Wyłączenie zapomina też wcześniejszy wybór.
        if let Some(capture) = &mut self.capture {
            capture.store_mut().include_all(on);
        }
        self.refresh();
    }

    /// Zgoda na to, co widać zaznaczone, i tylko w tym raporcie. `None`, gdy
    /// tych danych już nie ma.
    fn add(&mut self) -> Option<Arc<Recording>> {
        let capture = self.capture.as_mut()?;
        let Some(consent) = capture.store_mut().agree() else {
            self.refresh();
            return None;
        };
        let (recording, start) = (capture.finish(Some(consent)), capture.start());
        self.added = recording.receipt.count();
        (self.offered, self.open) = (false, None);
        self.refresh();
        Some(Arc::new(self.with_steps(recording, start)))
    }

    fn undo(&mut self) {
        (self.added, self.written) = (0, None);
    }

    /// Raport jest zapisany, więc zgoda się skończyła, a dane warunkowe znikają
    /// z pamięci. `false`, gdy raport ich nie miał.
    fn end(&mut self) -> bool {
        if self.added == 0 {
            return false;
        }
        self.capture = None;
        self.written = None;
        self.length = None;
        self.groups.clear();
        (self.offered, self.open) = (false, None);
        true
    }

    fn refresh(&mut self) {
        let Some(capture) = &self.capture else { return };
        self.groups = capture.store().groups();
        self.clamp_pages();
    }

    fn clamp_pages(&mut self) {
        self.open = self.open.and_then(|(id, page)| {
            let group = self.groups.iter().find(|g| g.id == id && g.items > 0)?;
            Some((id, page.min(pages(group.items) - 1)))
        });
        self.page = self.page.min(pages(self.groups.len()) - 1);
    }

    fn chosen(&self) -> usize {
        self.groups.iter().map(|group| group.included).sum()
    }

    fn available(&self) -> usize {
        self.groups.iter().map(|group| group.items).sum()
    }

    /// Czynności na osi czasu nagrania. Zaznaczone przed pierwszym pakietem
    /// należą do jego początku.
    fn with_steps(&self, mut recording: Recording, start: Moment) -> Recording {
        let steps = self.steps.iter();
        let steps = steps.map(|(at, what)| (at.saturating_sub(start), scrub(what)));
        recording.steps = steps.collect();
        recording
    }
}

impl Wizard {
    /// Usuwa nagranie razem z danymi i anuluje to, co trwa.
    pub fn close(&mut self) {
        self.enter(Step::Closed);
    }

    fn enter(&mut self, step: Step) {
        self.turn += 1;
        self.step = step;
        self.raw = None;
    }

    fn keep_raw(&mut self, capture: Option<RawCapture>, model: Option<(u16, u16)>) {
        self.raw = capture.map(|capture| Raw {
            capture,
            model,
            since: Instant::now(),
            saving: false,
            saved: None,
        });
    }

    /// `true`, gdy właśnie minął czas na zapisanie.
    fn expire_raw(&mut self) -> bool {
        let is_old = |raw: &Raw| !raw.saving && raw.since.elapsed() > RAW_LIFE;
        let expired = self.raw.as_ref().is_some_and(is_old);
        if expired {
            self.raw = None;
        }
        expired
    }

    /// Kreator zajmuje miejsce przycisków, dopóki nie ma nagrania.
    pub fn is_busy(&self) -> bool {
        !matches!(self.step, Step::Closed | Step::Review(_))
    }

    /// Bezpieczna wersja nagrania. Tylko ona może przetrwać poza formularzem.
    pub fn safe(&self) -> Option<Arc<Recording>> {
        match &self.step {
            Step::Review(review) => Some(review.safe.clone()),
            _ => None,
        }
    }
}

fn pages(count: usize) -> usize {
    count.div_ceil(PAGE).max(1)
}

fn size(bytes: u64) -> String {
    match bytes {
        ..1_000_000 => format!("{}\u{a0}kB", bytes.div_ceil(1000)),
        _ => format!("{}\u{a0}MB", bytes.div_ceil(1_000_000)),
    }
}

/// Dalsze wiersze tekstu stoją pod pierwszym, a nie pod znakiem.
fn listed(mark: impl Into<SharedString>, text: impl Into<SharedString>) -> gpui::Div {
    let text = hint(text).flex_1().min_w_0();
    row().items_start().gap_2().child(hint(mark)).child(text)
}

fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn obstacle(state: Availability) -> &'static str {
    match state {
        Availability::Missing if cfg!(windows) => t!("diagnostics.live.driver_missing"),
        Availability::Inactive => t!("diagnostics.live.restart"),
        Availability::HelperMissing => t!("diagnostics.live.helper_missing"),
        Availability::NotPermitted => t!("diagnostics.live.not_permitted"),
        Availability::Untrusted if cfg!(windows) => t!("diagnostics.live.driver_untrusted"),
        Availability::Untrusted => t!("diagnostics.live.helper_untrusted"),
        Availability::Ready | Availability::Missing | Availability::Unavailable => {
            t!("diagnostics.live.unavailable")
        }
    }
}

fn trouble_text(trouble: &Trouble, device: &str, command: bool) -> String {
    let text = match trouble {
        Trouble::Useless(ngine_core::usb_record::Problem::NoDevice(_)) => {
            t!("diagnostics.live.no_device")
        }
        Trouble::Useless(problem) => return recording::advice(problem, device),
        Trouble::Unavailable(state) => obstacle(*state),
        Trouble::StillInUse => t!("diagnostics.live.still_in_use"),
        Trouble::Gone => t!("diagnostics.live.gone"),
        Trouble::NotCovered => t!("diagnostics.live.not_covered"),
        Trouble::Another => t!("diagnostics.live.another"),
        Trouble::Refused => t!("diagnostics.live.refused"),
        Trouble::NoAnswer => t!("diagnostics.live.no_answer"),
        Trouble::NoPrompt if !command => t!("diagnostics.live.no_agent"),
        Trouble::NoPrompt => t!("diagnostics.live.no_prompt"),
        Trouble::Driver => t!("diagnostics.live.driver_busy"),
        Trouble::Stranger => t!("diagnostics.live.stranger"),
        Trouble::System => t!("diagnostics.live.system"),
    };
    text.into()
}

fn ending_texts(ending: Ending) -> Vec<String> {
    let early = match ending.finish {
        Some(Finish::TimeLimit) => Some(t!("diagnostics.live.time_limit")),
        Some(Finish::SizeLimit) => Some(t!("diagnostics.live.size_limit")),
        Some(Finish::Unplugged) => Some(t!("diagnostics.live.unplugged")),
        Some(Finish::Interrupted | Finish::Damaged) => Some(t!("diagnostics.live.interrupted")),
        _ => None,
    };
    let mut texts: Vec<_> = early.into_iter().map(String::from).collect();
    if ending.finish.is_some() {
        match ending.lost {
            None => texts.push(t!("diagnostics.live.unknown_loss", ending.dropped)),
            Some(lost) if lost > 0 || ending.dropped > 0 => {
                texts.push(t!("diagnostics.live.loss", ending.dropped, lost))
            }
            _ => {}
        }
    }
    texts
}

fn group_name(group: &GroupView) -> String {
    let byte = |byte: Option<u8>| byte.map_or("?".into(), |byte| format!("0x{byte:02X}"));
    let (report, command) = (byte(group.report), byte(group.command));
    match group.kind {
        Kind::Write | Kind::SetFeature => {
            t!("diagnostics.unknown.sent", group.place, report, command)
        }
        Kind::Read | Kind::GetFeature => {
            t!("diagnostics.unknown.received", group.place, report, command)
        }
    }
}

impl Form {
    fn undo_consent(&mut self) -> Option<Arc<Recording>> {
        if self.saving {
            return None;
        }
        let Step::Review(review) = &mut self.wizard.step else {
            return None;
        };
        review.undo();
        review.refresh();
        Some(review.safe.clone())
    }

    /// Po zapisaniu raportu. Kolejny zaczyna od samych danych bezpiecznych.
    pub(super) fn end_consent(&mut self) {
        if let Step::Review(review) = &mut self.wizard.step
            && review.end()
        {
            self.answers.recording = Some(review.safe.clone());
            self.lines = None;
        }
    }
}

impl Settings {
    /// Sprawdza system i pokazuje ostrzeżenie. Niczego jeszcze nie uruchamia.
    pub(super) fn ask_to_record(&mut self, cx: &mut Context<Self>) {
        let form = &mut self.diagnostics;
        if form.saving || form.collecting {
            return;
        }
        let chosen = form.facts.as_ref().and_then(|f| f.chosen(&form.answers));
        let Some(unit) = chosen.cloned() else { return };
        form.wizard.enter(Step::Checking);
        let turn = form.wizard.turn;
        cx.spawn(async move |view, cx| {
            let check = async move {
                let place = usb::find(&unit.key);
                let command = usb::advice(place.as_ref());
                Ready {
                    state: usb::availability_for(place.as_ref()),
                    prompt: usb::prompt_for(place.as_ref()),
                    command,
                    unit,
                }
            };
            let ready = cx.background_spawn(check).await;
            let _ = view.update(cx, |view, cx| {
                if view.diagnostics.wizard.turn == turn {
                    view.diagnostics.wizard.enter(Step::Warning(ready));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn record(&mut self, cx: &mut Context<Self>) {
        // Nowe nagranie zastępuje poprzednie razem z jego danymi.
        if self.diagnostics.saving {
            return;
        }
        self.answer(cx, Answers::detach);
        let wizard = &mut self.diagnostics.wizard;
        let Step::Warning(ready) = std::mem::take(&mut wizard.step) else {
            return;
        };
        let unit = ready.unit;
        wizard.enter(match Session::start(unit.clone()) {
            Ok(session) => Step::Live(Live {
                session,
                unit,
                next: String::new(),
            }),
            Err(_) => Step::Failed(Trouble::System, None),
        });
        self.watch_wizard(LIVE, cx);
    }

    /// Działa tylko, dopóki kreator jest w tym samym kroku.
    fn watch_wizard(&self, pause: Duration, cx: &mut Context<Self>) {
        let turn = self.diagnostics.wizard.turn;
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(pause).await;
                let goes_on = view.update(cx, |view, cx| {
                    let is_current = view.diagnostics.wizard.turn == turn;
                    if is_current {
                        view.wizard_tick(cx);
                    }
                    is_current
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn wizard_tick(&mut self, cx: &mut Context<Self>) {
        if self.diagnostics.wizard.expire_raw() {
            cx.notify();
        }
        match &mut self.diagnostics.wizard.step {
            Step::Live(live) => {
                if let Some(result) = live.session.take() {
                    let (raw, model) = (live.session.take_raw(), live.unit.model());
                    match result {
                        Ok(outcome) => self.review_live(outcome, cx),
                        Err(trouble) => self.recording_failed(trouble, cx),
                    }
                    self.diagnostics.wizard.keep_raw(raw, model);
                }
                cx.notify();
            }
            Step::Review(review) => {
                let Some(capture) = &mut review.capture else {
                    return;
                };
                let lost = capture.store().lost();
                capture.store_mut().expire();
                if capture.store().lost() != lost {
                    review.refresh();
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn recording_failed(&mut self, trouble: Trouble, cx: &mut Context<Self>) {
        let wizard = &mut self.diagnostics.wizard;
        let unit = match std::mem::take(&mut wizard.step) {
            Step::Live(live) => Some(live.unit),
            _ => None,
        };
        // Tylko nieudane pytanie o hasło mówi, że brakuje dla niego okna.
        let needs_command = matches!(trouble, Trouble::NoPrompt | Trouble::Unavailable(_));
        wizard.enter(Step::Failed(trouble, None));
        let turn = wizard.turn;
        self.watch_wizard(IDLE, cx);
        let Some(unit) = unit.filter(|_| needs_command) else {
            return;
        };
        cx.spawn(async move |view, cx| {
            let find = async move { usb::advice(usb::find(&unit.key).as_ref()) };
            let command = cx.background_spawn(find).await;
            let _ = view.update(cx, |view, cx| {
                let wizard = &mut view.diagnostics.wizard;
                if wizard.turn == turn
                    && let Step::Failed(_, shown) = &mut wizard.step
                {
                    *shown = command;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn review_live(&mut self, outcome: Outcome, cx: &mut Context<Self>) {
        let ending = Ending {
            finish: Some(outcome.finish),
            dropped: outcome.dropped,
            lost: outcome.lost,
        };
        self.start_review(outcome.capture, ending, outcome.steps, cx);
    }

    /// Gotowy plik przechodzi tę samą drogę co nagranie na żywo.
    pub(super) fn review_file(&mut self, capture: Capture, cx: &mut Context<Self>) {
        self.start_review(capture, Ending::default(), Vec::new(), cx);
    }

    fn start_review(
        &mut self,
        capture: Capture,
        ending: Ending,
        steps: Vec<(Moment, String)>,
        cx: &mut Context<Self>,
    ) {
        let review = Review::new(capture, ending, steps);
        let safe = review.safe.clone();
        let step = Step::Review(Box::new(review));
        self.diagnostics.wizard.enter(step);
        self.answer(cx, |answers| {
            answers.recording = Some(safe);
            answers.attached = answers.device.clone();
            answers.live = ending.finish.map(|finish| report::Loss {
                finish,
                lost: ending.lost,
                dropped: ending.dropped,
            });
        });
        self.watch_wizard(IDLE, cx);
    }

    /// Długość raportu poznajemy, składając go, a to potrafi chwilę potrwać.
    pub(super) fn measure_report(&mut self, cx: &mut Context<Self>) {
        let form = &mut self.diagnostics;
        let Step::Review(review) = &mut form.wizard.step else {
            return;
        };
        review.length = None;
        review.written = None;
        form.revision += 1;
        let revision = form.revision;
        let turn = form.wizard.turn;
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let Ok(Some((facts, answers))) = view.update(cx, |view, _| {
                let form = &view.diagnostics;
                let facts = form.facts.as_ref()?;
                (form.revision == revision
                    && form.wizard.turn == turn
                    && form.answers.can_export(facts))
                .then(|| (facts.clone(), form.answers.clone()))
            }) else {
                return;
            };
            let measure = async move {
                let report = report::render(&facts, &answers, Scope::File);
                (report.text().len(), report::included(report.text()))
            };
            let (length, written) = cx.background_spawn(measure).await;
            let _ = view.update(cx, |view, cx| {
                let wizard = &mut view.diagnostics.wizard;
                if wizard.turn == turn
                    && view.diagnostics.revision == revision
                    && let Step::Review(review) = &mut wizard.step
                {
                    review.length = Some(length);
                    review.written = Some(written);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn change_review(&mut self, change: impl FnOnce(&mut Review)) {
        if self.diagnostics.saving {
            return;
        }
        if let Step::Review(review) = &mut self.diagnostics.wizard.step {
            change(review);
            review.refresh();
        }
    }

    fn add_unknown(&mut self, cx: &mut Context<Self>) {
        if self.diagnostics.saving {
            return;
        }
        let Step::Review(review) = &mut self.diagnostics.wizard.step else {
            return;
        };
        if let Some(recording) = review.add() {
            self.answer(cx, |answers| answers.recording = Some(recording));
        }
    }

    fn remove_unknown(&mut self, cx: &mut Context<Self>) {
        if let Some(safe) = self.diagnostics.undo_consent() {
            self.answer(cx, |answers| answers.recording = Some(safe));
        }
    }

    /// Krok, w którym jest kreator. `None`, gdy nie ma czego pokazać.
    pub(super) fn wizard(&self, device: &str, cx: &mut Context<Self>) -> Option<gpui::Div> {
        match &self.diagnostics.wizard.step {
            Step::Closed => None,
            Step::Checking => Some(hint(t!("diagnostics.live.checking"))),
            Step::Warning(ready) if ready.state.offer() == Offer::Record => {
                Some(self.record_warning(ready, device, cx))
            }
            Step::Warning(ready) => {
                let text = obstacle(ready.state).into();
                let offer = ready.state.offer();
                Some(self.obstacle_view(text, ready.command.as_deref(), offer, cx))
            }
            Step::Live(live) => Some(self.live_view(live, cx)),
            Step::Failed(trouble, command) => {
                let offer = match trouble {
                    Trouble::Unavailable(state) => state.offer(),
                    _ => Offer::Record,
                };
                let text = trouble_text(trouble, device, command.is_some());
                let raw = self.raw_view(cx);
                let page = self.obstacle_view(text, command.as_deref(), offer, cx);
                Some(page.children(raw))
            }
            Step::Review(review) => {
                let parts = [self.raw_view(cx), self.review_view(review, cx)];
                let mut parts = parts.into_iter().flatten().peekable();
                parts.peek()?;
                Some(column().gap_2().children(parts))
            }
        }
    }

    /// Zapis surowego nagrania. Nie zależy od raportu ani od zgody na pakiety.
    fn raw_view(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let raw = self.diagnostics.wizard.raw.as_ref()?;
        let bytes = size(raw.capture.len() as u64);
        let save = button_with(
            "report-raw-save",
            Icon::Save,
            t!("diagnostics.raw.save", bytes),
            !raw.saving,
            cx,
            Self::save_raw,
        );
        let result = raw.saved.as_ref().map(|saved| match saved {
            Ok(path) => hint(t!("diagnostics.raw.saved", path)).text_color(rgb(GOOD)),
            Err(()) => warning(t!("diagnostics.raw.failed")),
        });
        let cut = raw.capture.is_cut;
        Some(
            column()
                .gap_2()
                .child(row().child(save))
                .children(result)
                .children(cut.then(|| hint(t!("diagnostics.raw.cut"))))
                .child(warning(t!("diagnostics.raw.warning"))),
        )
    }

    fn save_raw(&mut self, cx: &mut Context<Self>) {
        let wizard = &mut self.diagnostics.wizard;
        let Some(raw) = wizard.raw.as_mut().filter(|raw| !raw.saving) else {
            return;
        };
        let Some(folder) = std::env::home_dir().filter(|folder| folder.is_absolute()) else {
            raw.saved = Some(Err(()));
            return;
        };
        raw.saving = true;
        raw.saved = None;
        let capture = raw.capture.clone();
        let turn = wizard.turn;
        let downloads = folder.join("Downloads");
        let folder = if downloads.is_dir() {
            downloads
        } else {
            folder
        };
        let name = RawCapture::file_name(raw.model, usb::now());
        let prompt = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |view, cx| {
            let saved = match prompt.await {
                Ok(Ok(Some(path))) => {
                    let write = async move { capture.save(&path) };
                    Some(cx.background_spawn(write).await)
                }
                // Zamknięte okno wyboru to nie błąd.
                Ok(Ok(None)) => None,
                _ => Some(Err(std::io::ErrorKind::Other.into())),
            };
            let _ = view.update(cx, |view, cx| {
                if let Some(Ok(path)) = &saved {
                    cx.reveal_path(path);
                }
                let wizard = &mut view.diagnostics.wizard;
                if let Some(raw) = wizard.raw.as_mut().filter(|_| wizard.turn == turn) {
                    raw.saving = false;
                    raw.saved = saved.map(|saved| {
                        let shown = saved.map(|path| path.display().to_string());
                        shown.map_err(|error| {
                            trace::error("report", format_args!("recording not saved: {error}"));
                        })
                    });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn close_button(cx: &mut Context<Self>) -> AnyElement {
        button_with(
            "report-live-close",
            Icon::Close,
            t!("diagnostics.live.cancel"),
            true,
            cx,
            |view, _| view.diagnostics.wizard.close(),
        )
    }

    fn record_warning(&self, ready: &Ready, device: &str, cx: &mut Context<Self>) -> gpui::Div {
        let mut points = vec![
            t!("diagnostics.live.point_apps"),
            t!("diagnostics.live.point_private"),
            t!("diagnostics.live.point_lights"),
            t!("diagnostics.live.point_limits"),
        ];
        match ready.prompt {
            Prompt::None => {}
            Prompt::Permission => points.push(t!("diagnostics.live.point_permission")),
            Prompt::PermissionAndModule => points.push(t!("diagnostics.live.point_module")),
        }
        let points = points.into_iter().map(|text| listed("•", text));
        let start = primary(
            "report-live-start",
            Icon::Record,
            t!("diagnostics.live.start"),
            cx,
            Self::record,
        );
        column()
            .gap_2()
            .child(warning(t!("diagnostics.live.experimental")))
            .child(hint(t!("diagnostics.live.before", device)))
            .children(points)
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(start)
                    .child(Self::close_button(cx)),
            )
    }

    fn obstacle_view(
        &self,
        text: String,
        command: Option<&str>,
        offer: Offer,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut actions = row().gap_2().flex_wrap();
        if let Offer::Website(address) = offer {
            actions = actions.child(button_with(
                "report-live-website",
                Icon::External,
                t!("diagnostics.live.website"),
                true,
                cx,
                move |_, cx| cx.open_url(address),
            ));
        }
        let actions = actions
            .child(button_with(
                "report-live-retry",
                Icon::Refresh,
                t!("diagnostics.live.retry"),
                true,
                cx,
                Self::ask_to_record,
            ))
            .child(button_with(
                "report-live-guide",
                Icon::External,
                t!("diagnostics.live.guide"),
                true,
                cx,
                |_, cx| cx.open_url(GUIDE),
            ))
            .child(Self::close_button(cx));
        let command = command.map(|command| {
            let copied = command.to_owned();
            row()
                .gap_2()
                .p_2()
                .rounded_md()
                .bg(rgb(BACKGROUND))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .child(command.to_owned()),
                )
                .child(icon_button(
                    "report-live-command",
                    Icon::Copy,
                    t!("diagnostics.live.copy"),
                    true,
                    cx,
                    move |_, cx| {
                        let text = gpui::ClipboardItem::new_string(copied.clone());
                        cx.write_to_clipboard(text);
                    },
                ))
        });
        column()
            .gap_2()
            .child(warning(text))
            .children(command)
            .child(actions)
    }

    fn live_view(&self, live: &Live, cx: &mut Context<Self>) -> gpui::Div {
        let stage = live.session.stage();
        let page = column().gap_2();
        let status = match stage {
            Stage::Releasing => t!("diagnostics.live.releasing"),
            Stage::Asking => t!("diagnostics.live.asking"),
            Stage::Reading => t!("diagnostics.recording.reading"),
            Stage::Recording => {
                return self.recording_view(page, live, cx);
            }
        };
        page.child(hint(status))
            .child(row().child(Self::close_button(cx)))
    }

    fn recording_view(&self, page: gpui::Div, live: &Live, cx: &mut Context<Self>) -> gpui::Div {
        let limits = usb::Limits::default();
        let progress = live.session.progress();
        let status = progress.map(|now| {
            let missing = now.dropped.saturating_add(now.lost.unwrap_or_default());
            let status = t!(
                "diagnostics.live.recording",
                clock(now.elapsed),
                clock(limits.time),
                now.packets,
                size(now.bytes)
            );
            let lost = (missing > 0).then(|| warning(t!("diagnostics.live.missing", missing)));
            let status = row()
                .gap_2()
                .child(icon(Icon::Record, 15., GOOD))
                .child(hint(status).text_color(rgb(GOOD)));
            column().gap_1().child(status).children(lost)
        });
        let full = live.session.step_limit();
        let mark = button_with(
            "report-live-mark",
            Icon::Check,
            t!("diagnostics.live.mark"),
            !full && !live.next.trim().is_empty(),
            cx,
            |view, _| {
                if let Step::Live(live) = &mut view.diagnostics.wizard.step
                    && live.session.step(&live.next)
                {
                    live.next.clear();
                }
            },
        );
        let field = text_field(
            "report-live-step",
            &live.next,
            t!("diagnostics.live.step"),
            self,
            cx,
            |view, text, _| {
                if let Step::Live(live) = &mut view.diagnostics.wizard.step {
                    live.next = text;
                }
            },
        );
        let steps = live.session.steps().into_iter().enumerate();
        let steps = steps.map(|(n, what)| listed(format!("{}.", n + 1), what));
        let stop = primary(
            "report-live-stop",
            Icon::Square,
            t!("diagnostics.live.stop"),
            cx,
            |view, _| {
                if let Step::Live(live) = &view.diagnostics.wizard.step {
                    live.session.stop();
                }
            },
        );
        // Kroki na końcu, żeby kolejne nie odsuwały przycisków.
        page.children(status)
            .child(hint(t!("diagnostics.live.during")))
            .children(full.then(|| warning(t!("diagnostics.live.step_limit"))))
            .child(
                row()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(field))
                    .child(mark),
            )
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(stop)
                    .child(Self::close_button(cx)),
            )
            .children(steps)
    }

    /// Czego brakuje w nagraniu i jak długi będzie raport.
    pub(super) fn review_notes(&self) -> Vec<gpui::Div> {
        let Step::Review(review) = &self.diagnostics.wizard.step else {
            let Some(live) = self.diagnostics.answers.live else {
                return Vec::new();
            };
            return ending_texts(Ending {
                finish: Some(live.finish),
                lost: live.lost,
                dropped: live.dropped,
            })
            .into_iter()
            .map(warning)
            .collect();
        };
        // Samo przeglądanie nie zmienia raportu, więc jego długości też nie.
        let length = review.length;
        let length =
            length.map(|length| hint(t!("diagnostics.unknown.length", size(length as u64))));
        let endings = ending_texts(review.ending).into_iter().map(warning);
        endings.chain(length).collect()
    }

    /// Decyzja o nierozpoznanych pakietach. `None`, gdy ich nie było.
    fn review_view(&self, review: &Review, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let mut page = column().gap_2();
        let Some(capture) = &review.capture else {
            return Some(page.child(hint(t!("diagnostics.unknown.saved"))));
        };
        let lost = capture.store().lost();
        if lost > 0 {
            page = page.child(warning(t!("diagnostics.unknown.lost", lost)));
        }
        if review.added > 0 {
            let undo = button_with(
                "report-unknown-undo",
                Icon::Undo,
                t!("diagnostics.unknown.undo"),
                !self.diagnostics.saving,
                cx,
                Self::remove_unknown,
            );
            return Some(
                page.child(
                    hint(match review.written {
                        Some(written) => t!(
                            "diagnostics.unknown.result",
                            review.added,
                            written,
                            review.added.saturating_sub(written)
                        ),
                        None => t!("diagnostics.unknown.measuring", review.added),
                    })
                    .text_color(rgb(GOOD)),
                )
                .child(row().child(undo)),
            );
        }
        if review.available() == 0 {
            return (lost > 0).then_some(page);
        }
        let on = review.offered;
        page = page.child(switch(
            "report-unknown",
            t!("diagnostics.unknown"),
            t!("diagnostics.unknown.hint"),
            on,
            cx,
            move |view, _| {
                view.change_review(|review| review.offer(!on));
            },
        ));
        if !on {
            return Some(page);
        }
        let first = review.page * PAGE;
        let groups = review.groups.iter().skip(first).take(PAGE);
        let groups: Vec<_> = groups
            .map(|group| self.group_view(review, capture, group, cx))
            .collect();
        let add = button_with(
            "report-unknown-add",
            Icon::Plus,
            t!("diagnostics.unknown.add", review.chosen()),
            review.chosen() > 0 && !self.diagnostics.saving,
            cx,
            Self::add_unknown,
        );
        let pending = String::from(t!("diagnostics.unknown.pending"));
        let page = page
            .child(warning(t!("diagnostics.unknown.warning")))
            .children(groups)
            .children(review.open.map(|_| hint(t!("diagnostics.unknown.zeros"))))
            .children(pager(
                "report-unknown-groups",
                review.page,
                review.groups.len(),
                cx,
                |review, page| review.page = page,
            ))
            .child(hint(pending))
            .child(row().child(add));
        Some(page)
    }

    fn group_view(
        &self,
        review: &Review,
        capture: &Capture,
        group: &GroupView,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let id = group.id;
        let name = group_name(group);
        let open = review.open.filter(|(open, _)| *open == id);
        let note = t!(
            "diagnostics.unknown.group",
            group.included,
            group.items,
            size(group.bytes as u64)
        );
        // Częściowy wybór też trafi do raportu, więc nie może wyglądać na
        // wyłączony, a pierwsze kliknięcie usuwa całą grupę.
        let on = group.included > 0;
        let choose = switch(
            format!("report-unknown-{id:?}"),
            name,
            note,
            on,
            cx,
            move |view, _| {
                view.change_review(|review| {
                    if let Some(capture) = &mut review.capture {
                        capture.store_mut().include_group(id, !on);
                    }
                });
            },
        );
        let (symbol, tip) = match open {
            Some(_) => (Icon::Minus, t!("diagnostics.unknown.hide")),
            None => (Icon::Down, t!("diagnostics.unknown.show")),
        };
        let is_open = open.is_some();
        let show = icon_button(
            format!("report-unknown-open-{id:?}"),
            symbol,
            tip,
            true,
            cx,
            move |view, _| {
                view.change_review(|review| review.open = (!is_open).then_some((id, 0)));
            },
        );
        let mut content = column().gap_2().child(
            row()
                .gap_2()
                .child(show)
                .child(div().flex_1().min_w_0().child(choose)),
        );
        if let Some((_, page)) = open {
            let start = page * PAGE;
            let items = capture.store().items(id).skip(start).take(PAGE);
            let items: Vec<_> = items
                .map(|item| {
                    let (id, on) = (item.id, item.is_included);
                    let at = item.at.saturating_sub(capture.start());
                    let at = format!("{:.3} s", at as f64 / 1e6);
                    let toggle = move |view: &mut Self, _: &mut Context<Self>| {
                        view.change_review(|review| {
                            if let Some(capture) = &mut review.capture {
                                capture.store_mut().include(id, !on);
                            }
                        });
                    };
                    div().font_family(MONO_FONT).child(switch(
                        format!("report-unknown-{id:?}"),
                        at,
                        // Cały pakiet, bo zgoda dotyczy też jego końca.
                        item.preview.text().to_owned(),
                        on,
                        cx,
                        toggle,
                    ))
                })
                .collect();
            content = content.child(column().gap_2().pl(px(38.)).children(items).children(pager(
                "report-unknown-items",
                page,
                group.items,
                cx,
                move |review, page| review.open = Some((id, page)),
            )));
        }
        content
    }
}

/// `None`, gdy wszystko mieści się na jednej stronie.
fn pager(
    id: &str,
    page: usize,
    count: usize,
    cx: &mut Context<Settings>,
    turn: impl Fn(&mut Review, usize) + Copy + 'static,
) -> Option<gpui::Div> {
    let all = pages(count);
    let back = icon_button(
        format!("{id}-back"),
        Icon::Left,
        t!("diagnostics.unknown.previous"),
        page > 0,
        cx,
        move |view, _| view.change_review(|review| turn(review, page.saturating_sub(1))),
    );
    let next = icon_button(
        format!("{id}-next"),
        Icon::Right,
        t!("diagnostics.unknown.next"),
        page + 1 < all,
        cx,
        move |view, _| view.change_review(|review| turn(review, page + 1)),
    );
    (all > 1).then(|| {
        row()
            .gap_2()
            .child(back)
            .child(hint(format!("{} / {all}", page + 1)))
            .child(next)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::corpus::{self, PEOPLE, Tool};
    use ngine_core::usb_record::{self, Wanted};

    /// Nagranie nieznanego urządzenia, w którym jest co przeglądać.
    fn review() -> (Review, Vec<Vec<u8>>, Vec<Vec<u8>>) {
        let who = &PEOPLE[0];
        let scenes = corpus::scenes(who).into_iter();
        let scene = scenes.max_by_key(|scene| scene.conditional.len()).unwrap();
        let file = corpus::pcap(&scene, who, Tool::UsbPcap);
        let wanted = Wanted {
            model: scene.model,
            connected: &[],
            serials: &[],
        };
        let capture = usb_record::read(&*file, &wanted).unwrap();
        let step = (
            capture.start() + 1_500_000,
            format!("Serial {}", who.serial),
        );
        let review = Review::new(capture, Ending::default(), vec![step]);
        (review, scene.conditional, scene.forbidden)
    }

    fn report(answers: &Answers) -> String {
        let (vid, pid) = answers.recording.as_ref().unwrap().model;
        let unit = Unit {
            usb: Some((vid, pid, 1)),
            ..Unit::default()
        };
        let answers = Answers {
            device: Some(unit.identity()),
            attached: Some(unit.identity()),
            ..answers.clone()
        };
        let facts = Facts {
            units: vec![unit],
            serials: vec![PEOPLE[0].serial.into()],
            ..Facts::default()
        };
        report::render(&facts, &answers, Scope::File).into_text()
    }

    fn with(recording: Arc<Recording>) -> Answers {
        Answers {
            recording: Some(recording),
            ..Answers::default()
        }
    }

    fn shown(text: &str, packets: &[Vec<u8>]) -> usize {
        let has = |packet: &&Vec<u8>| {
            let spelling = &corpus::spellings(packet)[1];
            corpus::contains(text.as_bytes(), spelling)
        };
        packets.iter().filter(has).count()
    }

    #[test]
    fn unrecognised_packets_need_the_last_button_and_last_for_one_report() {
        let (mut review, unknown, protected) = review();
        assert!(!unknown.is_empty() && review.available() > 0);
        let safe = report(&with(review.safe.clone()));
        assert_eq!(shown(&safe, &unknown), 0);
        // Samo przeglądanie i zaznaczanie niczego nie dołącza.
        review.offer(true);
        assert_eq!(review.chosen(), review.available());
        assert_eq!(report(&with(review.safe.clone())), safe);
        let answers = with(review.add().unwrap());
        let text = report(&answers);
        assert_eq!(shown(&text, &unknown), unknown.len());
        corpus::assert_absent("report", text.as_bytes(), &protected);
        // Poza formularzem zostaje tylko wersja bezpieczna.
        let wizard = Wizard {
            step: Step::Review(Box::new(review)),
            turn: 1,
            raw: None,
        };
        assert_eq!(report(&kept(&answers, &wizard)), safe);
        let Step::Review(mut review) = wizard.step else {
            unreachable!()
        };
        // Zapisany raport zużywa zgodę także w zapomnianych kopiach.
        answers.recording.as_ref().unwrap().receipt.spend();
        assert_eq!(shown(&report(&answers), &unknown), 0);
        assert!(review.end());
        assert!(review.capture.is_none() && review.add().is_none());
        assert_eq!(report(&with(review.safe.clone())), safe);
    }

    #[test]
    fn pending_save_blocks_undo_and_only_success_spends_the_consent() {
        let (mut review, unknown, _) = review();
        review.offer(true);
        let mut answers = with(review.add().unwrap());
        let (vid, pid) = review.safe.model;
        let unit = Unit {
            usb: Some((vid, pid, 1)),
            ..Unit::default()
        };
        answers.device = Some(unit.identity());
        answers.attached = answers.device.clone();
        let mut form = Form {
            answers,
            facts: Some(Arc::new(Facts {
                units: vec![unit],
                serials: vec![PEOPLE[0].serial.into()],
                ..Facts::default()
            })),
            wizard: Wizard {
                step: Step::Review(Box::new(review)),
                turn: 1,
                raw: None,
            },
            ..Form::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let (epoch, facts, snapshot) = form.begin_save().unwrap();
        assert!(form.begin_save().is_none() && form.undo_consent().is_none());
        assert_eq!(form.answers, snapshot);
        let failed = report::save_to(&facts, &snapshot, || {
            Err(std::io::ErrorKind::PermissionDenied.into())
        });
        assert!(failed.is_err() && form.finish_save(epoch, failed.is_ok()));
        assert!(form.ready());
        assert_eq!(shown(&report(&form.answers), &unknown), unknown.len());
        let (epoch, facts, retry) = form.begin_save().unwrap();
        assert!(form.undo_consent().is_none());
        let file = report::save_to(&facts, &retry, || Ok(dir.path().into())).unwrap();
        assert!(form.finish_save(epoch, true));
        assert_eq!(
            shown(&std::fs::read_to_string(file).unwrap(), &unknown),
            unknown.len()
        );
        assert_eq!(shown(&report(&form.answers), &unknown), 0);
        assert_eq!(shown(&report(&snapshot), &unknown), 0);
        assert!(matches!(form.wizard.step, Step::Review(ref review) if review.capture.is_none()));
    }

    #[test]
    fn a_choice_can_be_narrowed_undone_and_forgotten() {
        let (mut review, unknown, _) = review();
        review.offer(true);
        let all = review.chosen();
        let group = review.groups[0].id;
        let store = review.capture.as_mut().unwrap().store_mut();
        let first = store.items(group).next().unwrap().id;
        store.include(first, false);
        review.refresh();
        assert_eq!(review.chosen(), all - 1);
        // Wyłączenie kasuje wybór, więc nie ma na co się zgodzić.
        review.offer(false);
        assert_eq!(review.chosen(), 0);
        assert!(review.add().is_none());
        review.offer(true);
        assert!(review.add().is_some());
        assert_eq!((review.added, review.chosen()), (all, 0));
        review.undo();
        assert_eq!(shown(&report(&with(review.safe.clone())), &unknown), 0);
        // Bez dołączonych danych zapis raportu niczego nie kończy.
        assert!(!review.end() && review.capture.is_some());
    }

    #[test]
    fn steps_share_the_clock_of_the_recording_and_hide_private_text() {
        let (review, ..) = review();
        let [(at, _)] = &review.safe.steps[..] else {
            panic!("one step");
        };
        assert_eq!(*at, 1_500_000);
        let text = report(&with(review.safe.clone()));
        assert!(text.contains("step 1, at 1.500"));
        assert!(!text.contains(PEOPLE[0].serial));
    }

    #[test]
    fn expiry_clamps_the_page_inside_the_open_group() {
        let (mut review, _, _) = review();
        let id = review.groups[0].id;
        review.groups[0].items = 21;
        review.open = Some((id, 1));
        review.clamp_pages();
        assert_eq!(review.open, Some((id, 1)));
        review.groups[0].items = 20;
        review.clamp_pages();
        assert_eq!(review.open, Some((id, 0)));
        review.groups.clear();
        review.clamp_pages();
        assert_eq!(review.open, None);
    }

    #[test]
    fn selected_packets_are_counted_again_after_listing_and_redaction() {
        for (total, distinct, expected) in [
            (200, 200, 200),
            (201, 201, 200),
            (250, 250, 200),
            (20, 2, 20),
        ] {
            let mut scene = corpus::scenes(&PEOPLE[0]).remove(0);
            scene.model = (0x4321, 0x0110);
            scene.interfaces = vec![corpus::Interface {
                class: [3, 0, 0],
                collections: vec![corpus::vendor(0xff13, 0x61, 0, 32)],
            }];
            scene.steps = (0..total)
                .map(|n| corpus::Step {
                    at: ((n + 1) * 500) as u64 * corpus::MS,
                    interface: 0,
                    act: corpus::Act::Write,
                    data: vec![0, 1, 7, (n % distinct) as u8, 1],
                })
                .collect();
            let file = corpus::pcap(&scene, &PEOPLE[0], Tool::UsbPcap);
            let wanted = Wanted {
                model: scene.model,
                connected: &[],
                serials: &[],
            };
            let capture = usb_record::read(&*file, &wanted).unwrap();
            let mut review = Review::new(capture, Ending::default(), Vec::new());
            review.offer(true);
            let mut answers = with(review.add().unwrap());
            assert_eq!(review.added, total);
            let text = report(&answers);
            assert_eq!(report::included(&text), expected);
            assert!(text.contains(&format!(
                "consent: selected {total}, included {expected}, omitted {}",
                total - expected
            )));
            answers.did = "edited description".repeat(20);
            assert!(report(&answers).len() > text.len());
        }
    }

    #[test]
    fn live_advice_never_suggests_unplugging_or_a_missing_command() {
        let problem = ngine_core::usb_record::Problem::NoDevice(Vec::new());
        let live = trouble_text(&Trouble::Useless(problem.clone()), "Mouse", false);
        assert_eq!(live, t!("diagnostics.live.no_device"));
        assert_ne!(live, recording::advice(&problem, "Mouse"));
        assert_eq!(
            trouble_text(&Trouble::NoPrompt, "Mouse", false),
            t!("diagnostics.live.no_agent")
        );
        assert_eq!(
            trouble_text(&Trouble::NoPrompt, "Mouse", true),
            t!("diagnostics.live.no_prompt")
        );
        assert!(obstacle(Availability::NotPermitted).contains("sudo chown root /dev/usbmonN"));
    }

    #[test]
    fn the_raw_copy_lasts_as_long_as_its_step_and_at_most_half_an_hour() {
        let with_raw = || {
            let mut wizard = Wizard::default();
            wizard.keep_raw(Some(RawCapture::sample()), Some((0x1ca4, 0x0101)));
            wizard
        };
        let mut wizard = with_raw();
        assert!(!wizard.expire_raw() && wizard.raw.is_some());
        wizard.close();
        assert!(wizard.raw.is_none());

        let mut wizard = with_raw();
        let old = Instant::now().checked_sub(RAW_LIFE + Duration::from_secs(1));
        // Świeżo uruchomiony komputer nie ma tak dawnej chwili.
        let Some(old) = old else { return };
        let raw = wizard.raw.as_mut().unwrap();
        (raw.since, raw.saving) = (old, true);
        assert!(!wizard.expire_raw(), "zapis w toku");
        wizard.raw.as_mut().unwrap().saving = false;
        assert!(wizard.expire_raw() && wizard.raw.is_none());
    }

    #[test]
    fn leaving_the_tab_discards_the_choice_and_cancels_the_wizard_turn() {
        let (mut review, unknown, _) = review();
        review.offer(true);
        let mut form = Form {
            answers: with(review.add().unwrap()),
            wizard: Wizard {
                step: Step::Review(Box::new(review)),
                turn: 7,
                raw: None,
            },
            ..Form::default()
        };
        assert!(shown(&report(&form.answers), &unknown) > 0);
        form.leave();
        assert_eq!(shown(&report(&form.answers), &unknown), 0);
        assert_eq!(form.wizard.turn, 8);
        assert!(matches!(form.wizard.step, Step::Closed));
    }

    #[test]
    fn every_obstacle_has_its_own_advice() {
        let troubles = [
            Trouble::StillInUse,
            Trouble::Gone,
            Trouble::NotCovered,
            Trouble::Another,
            Trouble::Refused,
            Trouble::NoAnswer,
            Trouble::NoPrompt,
            Trouble::Driver,
            Trouble::Stranger,
            Trouble::System,
            Trouble::Unavailable(Availability::Missing),
            Trouble::Unavailable(Availability::Inactive),
            Trouble::Unavailable(Availability::HelperMissing),
            Trouble::Unavailable(Availability::NotPermitted),
            Trouble::Unavailable(Availability::Untrusted),
        ];
        let texts = troubles.map(|trouble| trouble_text(&trouble, "Mouse", false));
        for (n, text) in texts.iter().enumerate() {
            assert!(!text.contains("{}") && !texts[..n].contains(text), "{text}");
        }
    }

    #[test]
    fn an_early_end_and_lost_packets_are_shown() {
        let ending = |finish, missing| {
            let finish = Some(finish);
            ending_texts(Ending {
                finish,
                dropped: missing,
                lost: Some(0),
            })
            .len()
        };
        assert_eq!(ending(Finish::Stopped, 0), 0);
        assert_eq!(ending(Finish::Stopped, 3), 1);
        assert_eq!(ending(Finish::Unplugged, 3), 2);
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!(size(0), "0\u{a0}kB");
        assert_eq!(size(1500), "2\u{a0}kB");
        assert_eq!(size(3_200_000), "4\u{a0}MB");
        assert_eq!(clock(Duration::from_secs(605)), "10:05");
        assert_eq!([0, 1, PAGE, PAGE + 1].map(pages), [1, 1, 1, 2]);
    }

    #[test]
    fn the_guide_exists_under_the_linked_heading() {
        let guide = if cfg!(windows) {
            include_str!("../../../../../docs/diagnostics.md")
        } else {
            include_str!("../../../../../docs/linux.md")
        };
        let (_, anchor) = GUIDE.split_once('#').unwrap();
        let mut headings = guide.lines().filter(|line| line.starts_with('#'));
        assert!(headings.any(|line| {
            let heading = line.trim_start_matches('#').trim().to_lowercase();
            heading.replace(' ', "-") == anchor
        }));
    }
}
