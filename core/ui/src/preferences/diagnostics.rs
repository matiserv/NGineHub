//! Formularz zgłoszenia problemu i zdarzenia okna w dzienniku. Zbieranie danych
//! i zapis pliku należą do `crate::report`.

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

use gpui::SharedString;
use ngine_core::openrgb::StartError;
use ngine_core::trace;

use super::*;
use crate::Inventory;
use crate::field::{text_area, text_field};
use crate::report::{self, Answers, Facts, Problem, Scope, Unit, findings, on_off};

mod recording;
mod wizard;

/// Raport jest plikiem, więc w adresie nie ma z niego niczego.
const ISSUE_FORM: &str = "https://github.com/matiserv/NGineHub/issues/new?template=app_report.yml";
/// Wysokość wiersza podglądu i szerokość znaku przy tym rozmiarze pisma.
const LINE: f32 = 16.;
const LETTER: f32 = if cfg!(windows) { 6.6 } else { 7.3 };

/// Wykorzystujemy istniejące powiadomienia GPUI, bez timera i ponownych skanów.
pub(crate) fn monitor(cx: &mut App) {
    let mut last = String::new();
    cx.observe_global::<Inventory>(move |cx| {
        let inventory = cx.global::<Inventory>();
        if !inventory.scanned || inventory.scanning {
            return;
        }
        let text = roster(inventory);
        if text != last {
            trace::note("scan", &text);
            last = text;
        }
    })
    .detach();
    cx.observe_global::<OpenRgbPackage>(|cx| {
        let package = OpenRgbPackage::current(cx);
        let text = format!("package {package:?}").to_lowercase();
        if package == OpenRgbPackage::Failed {
            trace::error("openrgb", text);
        } else {
            trace::note("openrgb", text);
        }
    })
    .detach();
}

/// Lista urządzeń po skanie, np. `1 devices: lifengine: G502 HERO (mouse)`.
fn roster(inventory: &Inventory) -> String {
    let names: Vec<_> = inventory
        .reports
        .iter()
        .map(|found| {
            let name = report::public_name(found.entry.id, &found.device);
            format!("{}: {name} ({})", found.entry.id, found.device.kind.id())
        })
        .collect();
    let end = if names.is_empty() { "" } else { ": " };
    format!("{} devices{end}{}", names.len(), names.join(", "))
}

pub(crate) fn sync_changed(enabled: bool, pc: bool) {
    let (shared, pc) = (on_off(enabled), on_off(pc));
    trace::note("rgb", format_args!("shared {shared}, computer lights {pc}"));
}

pub(crate) fn openrgb_session(error: Option<&StartError>) {
    match error {
        Some(error) => {
            let error = format!("{error:?}").to_lowercase();
            trace::error("openrgb", format_args!("no session, problem with {error}"));
        }
        None => trace::note("openrgb", "session ready"),
    }
}

pub(crate) fn sync_error(support: RgbSupport, error: Status) {
    let what = match support {
        RgbSupport::Controller(hardware) => format!("{:?} controller", hardware.family),
        RgbSupport::Engine(_) => "engine".into(),
        RgbSupport::Embedded => "embedded driver".into(),
        RgbSupport::Direct(_) | RgbSupport::Yielding(..) => "device".into(),
    };
    match error {
        Status::Missing => trace::error("rgb", format_args!("{what}: nothing to light")),
        Status::Failed => trace::error("rgb", format_args!("{what}: failed")),
        // Błąd pakietu zgłosiła już sesja OpenRGB.
        Status::Starting
        | Status::Active
        | Status::Paused
        | Status::Yielding(_)
        | Status::Package => {}
    }
}

fn status_name(status: Option<Status>) -> Cow<'static, str> {
    let name = match status {
        None => "idle",
        Some(Status::Starting) => "starting",
        Some(Status::Active) => "active",
        Some(Status::Paused) => "paused by another lighting owner or recording",
        Some(Status::Yielding(name)) => return format!("paused while {name} is running").into(),
        Some(Status::Missing) => "nothing to light",
        Some(Status::Package) => "no openrgb package",
        Some(Status::Failed) => "failed",
    };
    name.into()
}

enum Notice {
    Saved(String),
    Failed,
    Copied,
    Cleared,
}

#[derive(Default)]
pub(super) struct Form {
    epoch: u64,
    revision: u64,
    answers: Answers,
    facts: Option<Arc<Facts>>,
    collecting: bool,
    /// Zgoda jest na jeden plik, więc w trakcie zapisu nie zaczynamy drugiego
    /// ani niczego do niej nie dodajemy.
    saving: bool,
    /// Prośba w trakcie zbierania danych.
    again: bool,
    preview: bool,
    /// Wiersze podglądu i liczba znaków, do której są zawinięte.
    lines: Option<(usize, Rc<[SharedString]>)>,
    notice: Option<Notice>,
    recording: recording::Panel,
    wizard: wizard::Wizard,
}

impl Form {
    pub fn draft(&self) -> Answers {
        kept(&self.answers, &self.wizard)
    }

    fn invalidate(&mut self) {
        self.epoch += 1;
        self.revision += 1;
        self.facts = None;
        self.lines = None;
        self.preview = false;
        self.again = false;
    }

    pub fn leave(&mut self) {
        self.answers = self.draft();
        self.recording.forget();
        self.wizard.close();
        self.invalidate();
    }

    fn ready(&self) -> bool {
        !self.saving
            && !self.collecting
            && !self.recording.reading
            && !self.wizard.is_busy()
            && self
                .facts
                .as_ref()
                .is_some_and(|facts| self.answers.can_export(facts))
    }

    fn begin_save(&mut self) -> Option<(u64, Arc<Facts>, Answers)> {
        if !self.ready() {
            return None;
        }
        let facts = self.facts.clone()?;
        self.saving = true;
        self.lines = None;
        self.revision += 1;
        Some((self.epoch, facts, self.answers.clone()))
    }

    fn finish_save(&mut self, epoch: u64, success: bool) -> bool {
        self.saving = false;
        if epoch != self.epoch {
            return false;
        }
        if success {
            self.end_consent();
        }
        true
    }

    fn clear(&mut self) {
        self.invalidate();
        self.notice = Some(Notice::Cleared);
    }

    pub fn restore(cx: &App) -> Self {
        Self {
            answers: cx.try_global::<Answers>().cloned().unwrap_or_default(),
            ..Self::default()
        }
    }
}

/// Odpowiedzi przeżywają zamknięcie strony, a zgoda na nierozpoznane dane kończy
/// się razem z kreatorem.
fn kept(answers: &Answers, wizard: &wizard::Wizard) -> Answers {
    let mut kept = answers.clone();
    if kept
        .recording
        .as_ref()
        .is_some_and(|r| r.receipt.count() != 0)
    {
        if let Some(safe) = wizard.safe() {
            kept.recording = Some(safe);
        } else {
            kept.detach();
        }
    }
    kept
}

/// Zawija do szerokości podglądu, w miarę możliwości po spacji. Dalszy ciąg
/// wiersza ma wcięcie.
fn wrap(text: &str, columns: usize) -> Vec<SharedString> {
    const INDENT: &str = "        ";
    let mut lines = Vec::new();
    for line in text.lines() {
        let mut rest = line;
        let mut indent = "";
        loop {
            let room = columns.saturating_sub(indent.len()).max(1);
            let end = rest.char_indices().nth(room).map(|(at, _)| at);
            // Odstępy na początku wiersza należą do formatu raportu.
            let start = rest.len() - rest.trim_start().len();
            let space = end.and_then(|end| rest[..end].rfind(' '));
            let space = space.map(|at| at + 1).filter(|at| *at > start);
            let (part, next) = rest.split_at(space.or(end).unwrap_or(rest.len()));
            lines.push(format!("{indent}{part}").into());
            if next.is_empty() {
                break;
            }
            (rest, indent) = (next, INDENT);
        }
    }
    lines
}

/// Nazwa urządzenia. Numer USB dodajemy tylko tam, gdzie bez niego nie wiadomo,
/// o którą sztukę chodzi.
fn label(facts: &Facts, unit: &Unit, longest: usize) -> String {
    let name = unit.name();
    if name.is_empty() {
        return unit.mark();
    }
    let short = |name: &str| {
        if name.chars().count() <= longest {
            return name.to_owned();
        }
        let visible: String = name.chars().take(longest.saturating_sub(1)).collect();
        format!("{}…", visible.trim_end())
    };
    let visible = short(name);
    let same = facts
        .units
        .iter()
        .filter(|other| short(other.name()) == visible);
    let number = if unit.usb.is_some() && same.count() > 1 {
        format!(" · {}", unit.mark())
    } else {
        String::new()
    };
    let room = longest.saturating_sub(number.chars().count());
    if name.chars().count() <= room {
        return format!("{name}{number}");
    }
    let start: String = name.chars().take(room.saturating_sub(1)).collect();
    format!("{}…{number}", start.trim_end())
}

/// Nazwa na liście wyboru. Dłuższa nie mieści się w rozwiniętej liście.
fn option(facts: &Facts, unit: &Unit) -> SharedString {
    let name = label(facts, unit, 42);
    if unit.owners.is_empty() {
        t!("diagnostics.device.unknown", name).into()
    } else {
        name.into()
    }
}

impl Settings {
    /// To, co wie tylko wątek okna.
    fn report_state(&self, cx: &App) -> Vec<(String, String)> {
        // Kopia w edytorze odświeża się dopiero po otwarciu strony RGB.
        let applied = ngine_core::desk::SyncProfile::load();
        let applied = applied.as_ref().unwrap_or(&self.current);
        let mut state = vec![
            ("shared rgb".into(), on_off(applied.enabled)),
            ("computer lights".into(), on_off(applied.pc)),
        ];
        if let Some(inventory) = cx.try_global::<Inventory>() {
            let lit = inventory.reports.iter().filter(|r| r.device.shared_rgb);
            let count = format!(
                "{} devices, {} with rgb",
                inventory.reports.len(),
                lit.count()
            );
            let scanning = !inventory.scanned || inventory.scanning;
            let scan = if scanning {
                "in progress".into()
            } else {
                count
            };
            state.push(("scan".into(), scan));
        }
        if let Some(package) = cx.try_global::<OpenRgbPackage>() {
            state.push(("openrgb".into(), format!("{package:?}").to_lowercase()));
        }
        let Some(services) = cx.try_global::<Services>() else {
            return state;
        };
        for entry in self
            .entries
            .iter()
            .filter(|entry| self.present(entry.id, cx))
        {
            let Some(support) = entry.rgb else { continue };
            let status = status_name(services.status(entry.id));
            let text = match support {
                RgbSupport::Controller(hardware) => {
                    let link = services.sessions.link(hardware.family);
                    format!("{status}, openrgb {}", format!("{link:?}").to_lowercase())
                }
                _ => status.into_owned(),
            };
            state.push((format!("rgb {}", entry.id), text));
        }
        state
    }

    pub(super) fn collect_report(&mut self, cx: &mut Context<Self>) {
        if self.diagnostics.saving
            || self.diagnostics.wizard.is_busy()
            || self.diagnostics.recording.reading
        {
            return;
        }
        if self.diagnostics.collecting {
            self.diagnostics.again = true;
            return;
        }
        self.diagnostics.collecting = true;
        let epoch = self.diagnostics.epoch;
        let (entries, state) = (self.entries, self.report_state(cx));
        let place = if crate::in_hub(cx) {
            report::Place::Hub
        } else {
            report::Place::Brand
        };
        cx.spawn(async move |view, cx| {
            let facts = cx
                .background_spawn(async move { report::gather(entries, place, state) })
                .await;
            let _ = view.update(cx, |view, cx| {
                let form = &mut view.diagnostics;
                form.collecting = false;
                if std::mem::take(&mut form.again) {
                    view.collect_report(cx);
                    return;
                }
                if form.epoch != epoch {
                    return;
                }
                form.facts = Some(Arc::new(facts));
                form.lines = None;
                view.measure_report(cx);
                view.describe_chosen(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Rysowanie strony tylko czyta gotowe wiersze.
    pub(super) fn wrap_report(&mut self, window: &Window) {
        let form = &mut self.diagnostics;
        let Some(facts) = form.facts.as_ref().filter(|_| form.preview && form.ready()) else {
            return;
        };
        // Menu z boku, odstępy strony i ramki oraz pasek przewijania.
        let width = window.viewport_size().width / px(1.) - SIDEBAR_WIDTH - 48. - 38. - 24. - 12.;
        let columns = ((width / LETTER) as usize).max(40);
        if form.lines.as_ref().is_none_or(|(old, _)| *old != columns) {
            let text = report::render(facts, &form.answers, Scope::File);
            form.lines = Some((columns, wrap(text.text(), columns).into()));
        }
    }

    fn answer(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Answers)) {
        let form = &mut self.diagnostics;
        if form.saving {
            return;
        }
        change(&mut form.answers);
        form.lines = None;
        form.notice = None;
        cx.set_global(kept(&form.answers, &form.wizard));
        self.measure_report(cx);
    }

    /// Zapisujemy to, co widać w podglądzie, bez ponownego zbierania.
    fn save_report(&mut self, cx: &mut Context<Self>) {
        let Some((epoch, facts, answers)) = self.diagnostics.begin_save() else {
            return;
        };
        self.field = None;
        self.menu = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let saved = cx
                .background_spawn(async move { report::save(&facts, &answers) })
                .await;
            let _ = view.update(cx, |view, cx| {
                if !view.diagnostics.finish_save(epoch, saved.is_ok()) {
                    if let Ok(path) = saved {
                        cx.reveal_path(&path);
                    }
                    if view.tab == Tab::About {
                        view.collect_report(cx);
                    }
                    cx.notify();
                    return;
                }
                view.diagnostics.notice = Some(match saved {
                    Ok(path) => {
                        cx.reveal_path(&path);
                        let name = path.file_name().unwrap_or_default();
                        Notice::Saved(name.to_string_lossy().into_owned())
                    }
                    Err(error) => {
                        trace::error("report", format_args!("not saved: {error}"));
                        // Początek zapisu unieważnił także pomiar w toku.
                        view.measure_report(cx);
                        Notice::Failed
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_summary(&mut self, cx: &mut Context<Self>) {
        let form = &mut self.diagnostics;
        if !form.ready() {
            return;
        }
        if let Some(facts) = &form.facts {
            let text = report::render(facts, &form.answers, Scope::Summary);
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.into_text()));
            form.notice = Some(Notice::Copied);
        }
    }

    pub(super) fn diagnostics_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let form = &self.diagnostics;
        let refresh = icon_button(
            "report-refresh",
            Icon::Refresh,
            t!("diagnostics.refresh"),
            !form.saving && !form.collecting && !form.wizard.is_busy() && !form.recording.reading,
            cx,
            Self::collect_report,
        );
        // W nagłówku napis nie przesuwa formularza, gdy się pojawia i znika.
        let collecting = form.collecting.then(|| hint(t!("diagnostics.collecting")));
        let refresh = row().gap_2().children(collecting).child(refresh);
        let mut page = card_with(t!("diagnostics.title"), refresh)
            .child(hint(t!("diagnostics.summary")))
            .child(if form.saving {
                hint(t!("diagnostics.saving"))
            } else {
                self.report_questions(cx)
            });
        if let Some(facts) = &form.facts {
            page = page.children(causes(facts, &form.answers));
        }
        // Wynik obok przycisków, bo podgląd zajmuje cały ekran.
        let notice = form.notice.as_ref().map(|notice| match notice {
            Notice::Saved(name) => hint(t!("diagnostics.saved", name)).text_color(rgb(GOOD)),
            Notice::Failed => warning(t!("diagnostics.failed")),
            Notice::Copied => hint(t!("diagnostics.copied")).text_color(rgb(GOOD)),
            Notice::Cleared => hint(t!("diagnostics.cleared")),
        });
        page = page.child(self.report_actions(cx)).children(notice);
        if let Some((_, lines)) = form.lines.as_ref().filter(|_| form.preview && form.ready()) {
            page = page.child(
                div()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(BACKGROUND))
                    .font_family(MONO_FONT)
                    .text_xs()
                    .child(crate::spatial::Lines {
                        id: "report-lines".into(),
                        text: lines.clone(),
                        line: px(LINE),
                        visible: 24,
                    }),
            );
        }
        // Czyszczenie nie jest krokiem zgłoszenia, więc stoi osobno.
        let clear = button_with(
            "report-clear",
            Icon::Trash,
            t!("diagnostics.clear"),
            !form.saving && !form.wizard.is_busy() && !form.recording.reading,
            cx,
            |view, cx| {
                if view.diagnostics.saving
                    || view.diagnostics.wizard.is_busy()
                    || view.diagnostics.recording.reading
                {
                    return;
                }
                view.diagnostics.clear();
                trace::clear();
                view.collect_report(cx);
            },
        );
        page.child(divider()).child(
            row()
                .justify_between()
                .gap_4()
                .child(hint(t!("diagnostics.privacy")).min_w_0())
                .child(clear),
        )
    }

    fn report_questions(&self, cx: &mut Context<Self>) -> gpui::Div {
        let form = &self.diagnostics;
        let answers = &form.answers;
        let kinds = [
            (Problem::Missing, t!("diagnostics.kind.missing")),
            (Problem::Settings, t!("diagnostics.kind.settings")),
            (Problem::Lighting, t!("diagnostics.kind.lighting")),
            (Problem::Crash, t!("diagnostics.kind.crash")),
            (Problem::Other, t!("diagnostics.kind.other")),
        ]
        .map(|(kind, name)| (Some(kind), name));
        let kind = tiles(
            "report-kind",
            answers.problem,
            &kinds,
            cx,
            |view, kind, cx| view.answer(cx, |answers| answers.problem = kind),
        );
        // Przed zebraniem danych lista jest pusta, ale pola stoją już na miejscu.
        let empty = Facts::default();
        let facts = form.facts.as_deref().unwrap_or(&empty);
        column()
            .gap_4()
            .child(labeled(t!("diagnostics.kind"), kind))
            .child(self.report_device(facts, cx))
            .child(labeled(
                t!("diagnostics.did"),
                text_area(
                    "report-did",
                    &answers.did,
                    t!("diagnostics.did.example"),
                    self,
                    cx,
                    |view, text, cx| view.answer(cx, |answers| answers.did = text),
                ),
            ))
            .child(labeled(
                t!("diagnostics.happened"),
                text_area(
                    "report-happened",
                    &answers.happened,
                    t!("diagnostics.happened.example"),
                    self,
                    cx,
                    |view, text, cx| view.answer(cx, |answers| answers.happened = text),
                ),
            ))
            .child(labeled(
                t!("diagnostics.expected"),
                text_area(
                    "report-expected",
                    &answers.expected,
                    t!("diagnostics.expected.example"),
                    self,
                    cx,
                    |view, text, cx| view.answer(cx, |answers| answers.expected = text),
                ),
            ))
            .children(self.recording_questions(facts, cx))
    }

    /// Lista urządzeń i zgoda na dołączenie rozmowy z wybranym.
    fn report_device(&self, facts: &Facts, cx: &mut Context<Self>) -> gpui::Div {
        let answers = &self.diagnostics.answers;
        let none = SharedString::from(t!("diagnostics.device.none"));
        let chosen = facts.chosen(answers);
        // Rozpoznane na początku. Kolejność w grupach jest taka jak w raporcie.
        let mut units: Vec<_> = facts.units.iter().collect();
        units.sort_by_key(|unit| unit.owners.is_empty());
        let ids: Vec<_> = units.iter().map(|unit| unit.identity()).collect();
        let selected = ids
            .iter()
            .position(|id| Some(id) == answers.device.as_ref())
            .map_or(0, |i| i + 1);
        let options = std::iter::once(none.clone())
            .chain(units.into_iter().map(|unit| option(facts, unit)))
            .collect();
        let on = answers.conversation;
        column()
            .gap_4()
            .child(crate::widgets::select_marked(
                "report-device",
                t!("diagnostics.device"),
                (
                    chosen.map_or(none, |unit| option(facts, unit)),
                    Some(selected),
                ),
                options,
                self,
                cx,
                move |view, index, cx| {
                    let id = index.checked_sub(1).and_then(|n| ids.get(n)).cloned();
                    if view.diagnostics.saving || id == view.diagnostics.answers.device {
                        return;
                    }
                    view.diagnostics.wizard.close();
                    view.answer(cx, |answers| {
                        answers.detach();
                        answers.device = id;
                    });
                    view.device_chosen(cx);
                },
            ))
            .when(chosen.is_some_and(|unit| unit.usb.is_some()), |v| {
                v.child(switch(
                    "report-conversation",
                    t!("diagnostics.conversation"),
                    t!("diagnostics.conversation_hint"),
                    on,
                    cx,
                    move |view, cx| view.answer(cx, |answers| answers.conversation = !on),
                ))
            })
    }

    fn report_actions(&self, cx: &mut Context<Self>) -> gpui::Div {
        let form = &self.diagnostics;
        let ready = form.ready();
        let save = if ready {
            primary(
                "report-save",
                Icon::Save,
                t!("diagnostics.save"),
                cx,
                Self::save_report,
            )
        } else {
            button_with(
                "report-save",
                Icon::Save,
                t!("diagnostics.save"),
                false,
                cx,
                Self::save_report,
            )
        };
        let (symbol, preview) = if form.preview {
            (Icon::Minus, t!("diagnostics.hide"))
        } else {
            (Icon::Text, t!("diagnostics.preview"))
        };
        // Kolejność kroków, a podgląd na końcu, tuż nad swoją treścią.
        row()
            .gap_2()
            .flex_wrap()
            .child(save)
            .child(button_with(
                "report-copy",
                Icon::Copy,
                t!("diagnostics.copy"),
                ready,
                cx,
                Self::copy_summary,
            ))
            .child(button_with(
                "report-issue",
                Icon::External,
                t!("diagnostics.issue"),
                true,
                cx,
                |_, cx| cx.open_url(ISSUE_FORM),
            ))
            .child(button_with(
                "report-preview",
                symbol,
                preview,
                ready,
                cx,
                |view, _| view.diagnostics.preview = !view.diagnostics.preview,
            ))
    }
}

/// Zamienia oznaczenia z raportu na te same nazwy, które są na liście urządzeń.
fn with_names(facts: &Facts, advice: String) -> String {
    facts.units.iter().fold(advice, |text, unit| {
        text.replace(&unit.title(), &label(facts, unit, usize::MAX))
    })
}

/// Przyczyny, które program zauważył sam. Bez nich nie ma tu niczego.
fn causes(facts: &Facts, answers: &Answers) -> Option<gpui::Div> {
    let found = findings(facts, answers);
    if found.is_empty() {
        return None;
    }
    let rows = found.iter().map(|finding| {
        row()
            .items_start()
            .gap_3()
            // Środek ikony w połowie pierwszego wiersza.
            .child(
                div()
                    .flex_none()
                    .pt(px(3.))
                    .child(icon(Icon::Info, 17., WARNING)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(with_names(facts, finding.advice())),
            )
    });
    let rows = column().gap_3().children(rows);
    Some(labeled(t!("diagnostics.findings"), rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_issue_form_never_carries_the_report_in_its_address() {
        assert!(ISSUE_FORM.ends_with("/issues/new?template=app_report.yml"));
        assert!(!ISSUE_FORM.contains('&'));
    }

    #[test]
    fn long_lines_are_wrapped_without_losing_a_character() {
        let line = "zażółć ".repeat(30);
        let lines = wrap(&format!("[state]\n\n{line}"), 50);
        assert_eq!((&*lines[0], &*lines[1]), ("[state]", ""));
        assert!(lines.iter().all(|line| line.chars().count() <= 50));
        let joined: String = lines[2..].iter().map(|line| line.trim_start()).collect();
        assert_eq!(joined.replace(' ', ""), line.replace(' ', ""));
        // Słowa zostają całe, a dzieli się tylko to, co samo jest za długie.
        assert!(lines[2..].iter().all(|line| line.ends_with(' ')));
        assert_eq!(wrap(&"a".repeat(60), 50).len(), 2);
        assert_eq!(wrap(&format!("  {}", "a".repeat(60)), 50)[0].len(), 50);
    }

    fn usb(number: u32, product: &str) -> Unit {
        Unit {
            usb: Some((0x1234, 0x5678, number)),
            product: product.into(),
            ..Unit::default()
        }
    }

    #[test]
    fn usb_numbers_are_shown_only_to_tell_the_same_devices_apart() {
        let facts = Facts {
            units: vec![
                usb(1, "Keyboard"),
                usb(2, "Keyboard"),
                usb(3, "Mouse"),
                usb(4, ""),
            ],
            ..Facts::default()
        };
        let names = [0, 1, 2, 3].map(|n| label(&facts, &facts.units[n], 42));
        assert_eq!(
            names,
            [
                "Keyboard · 1234:5678#1",
                "Keyboard · 1234:5678#2",
                "Mouse",
                "1234:5678#4"
            ]
        );
        let advice = "1234:5678#3 Mouse, 1234:5678#2 Keyboard, 1234:5678";
        assert_eq!(
            with_names(&facts, advice.into()),
            "Mouse, Keyboard · 1234:5678#2, 1234:5678"
        );
    }

    #[test]
    fn clearing_and_leaving_invalidate_in_flight_collection_and_preview() {
        let mut form = Form {
            facts: Some(Arc::new(Facts::default())),
            lines: Some((80, vec!["private".into()].into())),
            preview: true,
            collecting: true,
            ..Default::default()
        };
        let epoch = form.epoch;
        form.clear();
        assert_ne!(form.epoch, epoch);
        assert!(!form.ready() && form.lines.is_none() && form.facts.is_none() && !form.preview);
        form.collecting = false;
        form.facts = Some(Arc::new(Facts::default()));
        assert!(form.ready());
        let (epoch, _, _) = form.begin_save().unwrap();
        assert!(!form.ready());
        form.leave();
        assert_ne!(epoch, form.epoch);
        assert!(form.saving && !form.ready());
        assert!(!form.finish_save(epoch, true));
        assert!(!form.saving && !form.ready());
    }

    #[test]
    fn distinct_unicode_names_that_truncate_alike_keep_the_instance_mark() {
        let prefix = "Światło🟡".repeat(9);
        let facts = Facts {
            units: vec![
                usb(1, &format!("{prefix} A")),
                usb(2, &format!("{prefix} B")),
            ],
            ..Facts::default()
        };
        let labels = [0, 1].map(|i| label(&facts, &facts.units[i], 42));
        assert_ne!(labels[0], labels[1]);
        for (i, name) in labels.iter().enumerate() {
            assert!(name.ends_with(&format!("1234:5678#{}", i + 1)) && name.chars().count() <= 42);
        }
    }

    #[test]
    fn a_long_name_keeps_its_usb_number() {
        let name = "Zażółć ".repeat(12);
        let facts = Facts {
            units: vec![usb(1, &name), usb(2, &name)],
            ..Facts::default()
        };
        let label = label(&facts, &facts.units[1], 42);
        assert!(label.chars().count() <= 42);
        assert!(label.ends_with("… · 1234:5678#2"));
    }
}
