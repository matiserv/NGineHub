//! Nagranie programu producenta w raporcie. Czyta je i czyści z prywatnych
//! danych `ngine_core::usb_record`, a tu powstają tylko sekcje.

use std::path::Path;

use ngine_core::adapters;
use ngine_core::hid;
use ngine_core::privacy::{Class, Quiet, Reason, volume};
use ngine_core::usb_record::{self, Capture, Description, Part, Problem, Recording, Unit, Wanted};

use super::text::{Block, descriptor};
use super::{ANSWER_LIMIT, Answers, Facts};

/// Liczymy rzeczywiste operacje po skróceniu i końcowym filtrze, nie liczbę
/// różnych odcisków w zgodzie ani liczbę wierszy w pliku.
pub(crate) fn included(text: &str) -> usize {
    let mut total = 0usize;
    let mut recording = false;
    let mut repeat = (0usize, 1usize);
    for line in text.lines() {
        if line.starts_with('[') {
            recording = line.starts_with("[recording ");
            repeat = (0, 1);
        }
        if !recording {
            continue;
        }
        if let Some((times, lines)) = line
            .strip_prefix("repeated ")
            .and_then(|line| line.split_once(", lines "))
        {
            repeat = (lines.parse().unwrap_or(0), times.parse().unwrap_or(1));
            continue;
        }
        let Some(op) = ngine_core::trace::Op::parse(line) else {
            continue;
        };
        let scale = if repeat.0 > 0 {
            repeat.0 -= 1;
            repeat.1
        } else {
            1
        };
        if op.hidden == 0 && op.reason == Some(Reason::Unrecognised) {
            total = total.saturating_add(scale.saturating_mul(op.repeats as usize));
        }
    }
    total
}

/// Najwyżej tyle zmian opisanych przez zgłaszającego.
const CHANGES: usize = 50;

/// Trwa do kilku sekund, więc nigdy w wątku okna. Do raportu prowadzi stąd
/// `Capture::finish`.
pub(crate) fn read(path: &Path, unit: &super::Unit) -> Result<Capture, Problem> {
    let model = unit.model().unwrap_or_default();
    let mut connected = unit.interfaces.clone();
    hid::describe(&mut connected);
    let same = adapters::usb_descriptions().into_iter();
    let same = same.filter(|other| (other.usb.vid, other.usb.pid) == model);
    let serials: Vec<_> = same.map(|other| other.serial).collect();
    usb_record::open(
        path,
        &Wanted {
            model,
            connected: &connected,
            serials: &serials,
        },
    )
}

/// Zmiany rozdzielone średnikami, w kolejności podanej przez zgłaszającego.
fn changes(text: &str) -> Vec<String> {
    let text: String = text.chars().take(ANSWER_LIMIT).collect();
    let all = text.split([';', '\n']).map(str::trim);
    let all = all.filter(|change| !change.is_empty()).take(CHANGES);
    all.map(ngine_core::trace::scrub).collect()
}

/// Nagranie dotyczy modelu, więc po wyborze innego urządzenia już tu nie pasuje.
pub(super) fn sections(facts: &Facts, answers: &Answers, written: usize) -> Vec<Block> {
    if !answers.can_export(facts) {
        return Vec::new();
    }
    let chosen = facts.chosen(answers).and_then(|unit| unit.model());
    let recording = answers.recording.as_deref();
    let Some(recording) = recording.filter(|one| Some(one.model) == chosen) else {
        return Vec::new();
    };
    let (vid, pid) = recording.model;
    let model = format!("{vid:04X}:{pid:04X}");
    let mut found = vec![info(&model, recording, &changes(&answers.changes), written)];
    if let Some(live) = answers.live {
        let system = live
            .lost
            .map_or_else(|| "unknown".to_owned(), |count| count.to_string());
        found[0].push(format!(
            "capture: {:?}, queue dropped {}, system lost {system}",
            live.finish, live.dropped
        ));
    }
    for (n, unit) in recording.units.iter().enumerate() {
        // Numer ma sens tylko wtedy, gdy w nagraniu jest kilka takich samych.
        let mark = match recording.units.len() {
            1 => String::new(),
            _ => format!(" unit {}", n + 1),
        };
        for part in &unit.parts {
            let (place, tool) = (part.place.name(), recording.tool);
            let head = format!("[recording {model} {place} {tool}{mark}]");
            found.push(conversation(head, unit, part, n));
        }
    }
    found
}

fn info(model: &str, recording: &Recording, changes: &[String], written: usize) -> Block {
    let mut block = Block::new(format!("[recording-info {model}]"));
    let seconds = recording.length / 1_000_000;
    block.push(format!("tool: {}, seconds {seconds}", recording.tool));
    let tally = &recording.tally;
    block.push(format!(
        "classes: safe {}, unrecognised {}, included {}, protected {}",
        tally.class(Class::Safe),
        tally.class(Class::Conditional),
        written,
        volume(tally.class(Class::Forbidden))
    ));
    let left_out = tally.reasons();
    let left_out: Vec<_> = left_out
        .filter(|(reason, _)| *reason != Reason::Unrecognised)
        .map(|(reason, count)| format!("{} {}", reason.code(), volume(count)))
        .collect();
    if !left_out.is_empty() {
        block.push(format!("left out: {}", left_out.join(", ")));
    }
    let selected = recording.receipt.count();
    if selected > 0 {
        block.push(format!(
            "consent: selected {selected}, included {written}, omitted {}",
            selected.saturating_sub(written)
        ));
    }
    if recording.is_cut {
        block.push("cut: the file is damaged or too long, so the end is missing");
    }
    let count = recording.units.len();
    if count > 1 {
        block.push(format!(
            "identical devices: {count}, each has its own sections"
        ));
    }
    for (n, unit) in recording.units.iter().enumerate() {
        if count > 1 {
            block.push(format!("unit {}", n + 1));
        }
        let index = n;
        for (n, group) in unit.groups.iter().enumerate() {
            let at = group.at as f64 / 1e6;
            let again = if group.is_after_reconnect {
                ", after reconnecting"
            } else {
                ""
            };
            let requests = group.requests;
            block.group(
                index,
                n + 1,
                format!("group {}, at {at:.3}, requests {requests}{again}", n + 1),
            );
        }
    }
    if recording.steps.len() > CHANGES
        || recording
            .steps
            .iter()
            .any(|(_, step)| step.len() > ANSWER_LIMIT)
    {
        block.push("shortened: recording steps exceeded the text limit");
    }
    for (n, (at, step)) in recording.steps.iter().take(CHANGES).enumerate() {
        let step = &step[..step.floor_char_boundary(ANSWER_LIMIT)];
        let at = *at as f64 / 1e6;
        block.push(format!("step {}, at {at:.3}: {step}", n + 1));
    }
    if !changes.is_empty() {
        block.push("changes: in the author's order, they may not match the groups");
    }
    for (n, change) in changes.iter().enumerate() {
        block.push(format!("change {}: {change}", n + 1));
    }
    block
}

fn conversation(head: String, unit: &Unit, part: &Part, index: usize) -> Block {
    let mut block = Block::new(head);
    let mut reports = String::from(match part.description {
        Description::Recording => "reports: described by the recording",
        Description::Connected => "reports: described by the connected device",
        Description::Missing => "reports: no description, so replies are left out",
    });
    // Windows nie mówi, czyj jest punkt końcowy.
    for endpoint in &part.matched {
        reports += &format!(", endpoint {endpoint:02X} matched by its reports");
    }
    block.push(reports);
    if !part.descriptor.is_empty() {
        block.optional(descriptor(&part.descriptor));
    }
    for line in part.quiet.iter().map(Quiet::line) {
        block.optional(line);
    }
    for (number, rows) in &part.groups {
        let at = unit.groups[number - 1].at as f64 / 1e6;
        block.group(index, *number, format!("group {number}, at {at:.3}"));
        for row in rows {
            block.group(index, *number, row.line());
        }
    }
    block
}
