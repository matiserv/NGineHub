//! Nieobowiązkowa część formularza: nagranie programu producenta z Wiresharka.
//! Plik zostaje tam, gdzie był. Do raportu trafia tylko to, co zostanie
//! po usunięciu cudzych i prywatnych danych.

use gpui::PathPromptOptions;
use ngine_core::privacy::Class;
use ngine_core::usb_record::{Problem, Recording};

use super::*;

const GUIDE: &str = "https://github.com/matiserv/NGineHub/blob/main/docs/diagnostics.md#record-the-manufacturers-app";

#[derive(Default)]
pub(super) struct Panel {
    /// Rośnie, gdy wynik trwającego odczytu przestaje być potrzebny.
    attempt: u32,
    pub(super) reading: bool,
    problem: Option<Problem>,
}

impl Panel {
    pub(super) fn forget(&mut self) {
        self.attempt += 1;
        self.reading = false;
        self.problem = None;
    }
}

pub(super) fn advice(problem: &Problem, device: &str) -> String {
    match problem {
        Problem::Unreadable => t!("diagnostics.recording.unreadable").into(),
        Problem::TooBig => t!("diagnostics.recording.too_big").into(),
        Problem::NotRecording => t!("diagnostics.recording.other_file").into(),
        Problem::NoUsb => t!("diagnostics.recording.no_usb").into(),
        Problem::NoDevice(_) => t!("diagnostics.recording.no_device", device),
        Problem::NoRequests => t!("diagnostics.recording.no_requests").into(),
    }
}

impl Settings {
    /// Nagranie innego modelu już nie pasuje, a opis raportów nowo wybranego
    /// urządzenia dopiero trzeba odczytać.
    pub(super) fn device_chosen(&mut self, cx: &mut Context<Self>) {
        let form = &mut self.diagnostics;
        let Some(facts) = &form.facts else { return };
        let chosen = facts.chosen(&form.answers);
        let model = chosen.and_then(Unit::model);
        form.recording.forget();
        // Trwające nagranie dotyczy poprzedniego urządzenia.
        if form.wizard.is_busy() {
            form.wizard.close();
        }
        if let Some(recording) = &form.answers.recording
            && Some(recording.model) != model
        {
            self.remove_recording(cx);
        }
        self.describe_chosen(cx);
    }

    /// Opis raportów wybranego urządzenia, o ile raport jeszcze go nie ma.
    pub(super) fn describe_chosen(&mut self, cx: &mut Context<Self>) {
        let form = &self.diagnostics;
        let chosen = form.facts.as_ref().and_then(|f| f.chosen(&form.answers));
        let Some(unit) = chosen.filter(|unit| {
            let mut all = unit.interfaces.iter();
            unit.connected && all.all(|interface| interface.descriptor.is_empty())
        }) else {
            return;
        };
        let mut unit = unit.clone();
        let epoch = form.epoch;
        let attempt = form.recording.attempt;
        cx.spawn(async move |view, cx| {
            let unit = cx
                .background_spawn(async move {
                    report::describe(&mut unit);
                    unit
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                let form = &mut view.diagnostics;
                if form.epoch != epoch || form.recording.attempt != attempt || form.saving {
                    return;
                }
                // Dane mogły tymczasem zostać zebrane od nowa.
                let Some(facts) = &mut form.facts else { return };
                let facts = Arc::make_mut(facts);
                let mut same = facts.units.iter_mut();
                if let Some(same) = same.find(|other| other.identity() == unit.identity()) {
                    same.interfaces = unit.interfaces;
                    form.lines = None;
                    view.measure_report(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn choose_recording(&mut self, cx: &mut Context<Self>) {
        let form = &mut self.diagnostics;
        if form.saving || form.collecting {
            return;
        }
        let chosen = form.facts.as_ref().and_then(|f| f.chosen(&form.answers));
        let Some(unit) = chosen.cloned() else { return };
        form.recording.forget();
        form.recording.reading = true;
        let attempt = form.recording.attempt;
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |view, cx| {
            let path = match answer.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let found = match path {
                Some(path) => {
                    let read = async move { report::read_recording(&path, &unit) };
                    Some(cx.background_spawn(read).await)
                }
                None => None,
            };
            let _ = view.update(cx, |view, cx| {
                let panel = &mut view.diagnostics.recording;
                if panel.attempt != attempt {
                    return;
                }
                panel.reading = false;
                match found {
                    Some(Ok(capture)) => view.review_file(capture, cx),
                    Some(Err(problem)) => panel.problem = Some(problem),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_recording(&mut self, cx: &mut Context<Self>) {
        if self.diagnostics.saving {
            return;
        }
        self.diagnostics.recording.forget();
        self.diagnostics.wizard.close();
        self.answer(cx, Answers::detach);
    }

    /// Nagranie zawsze dotyczy urządzenia USB, więc bez niego nic tu nie ma.
    pub(super) fn recording_questions(
        &self,
        facts: &Facts,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let form = &self.diagnostics;
        let answers = &form.answers;
        if form.facts.is_some() && !answers.can_export(facts) {
            return Some(
                column()
                    .gap_2()
                    .child(warning(t!("diagnostics.recording.detached")))
                    .child(row().child(button_with(
                        "report-recording-remove",
                        Icon::Trash,
                        t!("diagnostics.recording.remove"),
                        !form.saving,
                        cx,
                        Self::remove_recording,
                    ))),
            );
        }
        let unit = facts.chosen(answers).filter(|unit| unit.usb.is_some())?;
        let panel = &form.recording;
        let recording = answers.recording.as_deref();
        // Zdania się zawijają, więc nazwy nie trzeba skracać.
        let device = label(facts, unit, usize::MAX);
        if form.wizard.is_busy() {
            return Some(labeled(
                t!("diagnostics.recording"),
                self.wizard(&device, cx)?,
            ));
        }
        let record = recording.is_none().then(|| {
            button_with(
                "report-live",
                Icon::Record,
                t!("diagnostics.live"),
                unit.connected && !panel.reading && !form.collecting,
                cx,
                Self::ask_to_record,
            )
        });
        let action = if recording.is_some() {
            button_with(
                "report-recording-remove",
                Icon::Trash,
                t!("diagnostics.recording.remove"),
                true,
                cx,
                Self::remove_recording,
            )
        } else {
            button_with(
                "report-recording",
                Icon::Folder,
                t!("diagnostics.recording.choose"),
                !panel.reading && !form.collecting,
                cx,
                Self::choose_recording,
            )
        };
        let guide = button_with(
            "report-recording-guide",
            Icon::External,
            t!("diagnostics.recording.guide"),
            true,
            cx,
            |_, cx| cx.open_url(GUIDE),
        );
        let mut content = column()
            .gap_2()
            .child(hint(t!("diagnostics.recording.hint")))
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .children(record)
                    .child(action)
                    .child(guide),
            );
        if panel.reading {
            content = content.child(hint(t!("diagnostics.recording.reading")));
        }
        if let Some(problem) = &panel.problem {
            content = content.child(warning(advice(problem, &device)));
        }
        if let Some(recording) = recording {
            content = content
                .children(outcome(recording, &device, answers.live.is_some()))
                .children(self.review_notes());
            // Kroki zaznaczone w trakcie mają już swój czas.
            if recording.steps.is_empty() {
                content = content.child(text_field(
                    "report-changes",
                    &answers.changes,
                    t!("diagnostics.recording.changes"),
                    self,
                    cx,
                    |view, text, cx| view.answer(cx, |answers| answers.changes = text),
                ));
            }
            // Na końcu, bo lista pakietów bywa długa.
            content = content.children(self.wizard(&device, cx));
        }
        Some(labeled(t!("diagnostics.recording"), content))
    }
}

/// Jedno zdanie o wyniku i uwagi, z których wynika, co jeszcze zrobić.
fn outcome(recording: &Recording, device: &str, live: bool) -> Vec<gpui::Div> {
    let found = t!("diagnostics.recording.found", device, recording.requests());
    let counts = t!(
        "diagnostics.unknown.counts",
        recording.tally.class(Class::Safe),
        recording.tally.class(Class::Conditional),
        recording.tally.class(Class::Forbidden)
    );
    let mut lines = vec![hint(found).text_color(rgb(GOOD)), hint(counts)];
    if recording.units.len() > 1 {
        let count = recording.units.len();
        lines.push(warning(t!("diagnostics.recording.twins", count)));
    }
    if recording.began_late() {
        lines.push(warning(t!("diagnostics.recording.unmapped")));
    }
    if recording.lacks_replies() {
        lines.push(warning(if live {
            t!("diagnostics.live.no_replies")
        } else {
            t!("diagnostics.recording.no_replies")
        }));
    }
    if recording.is_cut {
        lines.push(warning(t!("diagnostics.recording.cut")));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guide_exists_under_the_linked_heading() {
        let guide = include_str!("../../../../../docs/diagnostics.md");
        let (_, anchor) = GUIDE.split_once('#').unwrap();
        let slug = |heading: &str| {
            let kept = |c: &char| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-');
            let heading: String = heading.to_lowercase().chars().filter(kept).collect();
            heading.replace(' ', "-")
        };
        let mut headings = guide.lines().filter_map(|line| line.strip_prefix("## "));
        assert!(headings.any(|heading| slug(heading) == anchor));
    }

    #[test]
    fn every_problem_says_what_to_do() {
        let problems = [
            Problem::Unreadable,
            Problem::TooBig,
            Problem::NotRecording,
            Problem::NoUsb,
            Problem::NoDevice(vec![(1, 2)]),
            Problem::NoRequests,
        ];
        let texts = problems.map(|problem| advice(&problem, "Mouse"));
        for (n, text) in texts.iter().enumerate() {
            assert!(!text.contains("{}") && !texts[..n].contains(text));
        }
        assert!(texts[4].contains("Mouse"));
    }
}
