//! Zapis raportu. Czysta funkcja zwykłych danych, więc ten sam wynik widać
//! w podglądzie, w pliku i w teście.

use ngine_core::hid::Interface;
use ngine_core::privacy::{Checked, Guard, Quiet, check};
use ngine_core::trace::{self, Event, Link, Moment, Op, Outcome, Stats};

use super::devices::is_usb_key;
use super::{ANSWER_LIMIT, Answers, Engine, Facts, HUB, Unit, findings, pace, recording};

/// Zgłoszenie na GitHubie przyjmuje większe pliki, ale nikt ich nie przeczyta.
const FILE_LIMIT: usize = 1_000_000;
/// GitHub ucina treść zgłoszenia po 65 536 znakach.
const SUMMARY_LIMIT: usize = 60_000;
/// Miejsce na wiersz, który mówi, że coś pominięto.
const NOTE: usize = 100;
/// Najdłuższy znany opis raportów ma niecałe półtora kilobajta.
const DESCRIPTOR_LIMIT: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    File,
    /// Do wklejenia w zgłoszeniu: bez treści rozmowy z urządzeniem.
    Summary,
}

impl Scope {
    fn limit(self) -> usize {
        match self {
            Self::File => FILE_LIMIT,
            Self::Summary => SUMMARY_LIMIT,
        }
    }
}

/// Kolejność pomijania, gdy raport jest za długi. Najpierw najmniejsze.
type Rank = (Part, u64);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Traffic,
    Descriptor,
    Crash,
    Event,
    Recording,
}

pub(super) struct Block {
    head: String,
    lines: Vec<(String, Option<Rank>)>,
}

impl Block {
    pub fn new(head: impl Into<String>) -> Self {
        Self {
            head: head.into(),
            lines: Vec::new(),
        }
    }

    /// Każdy wiersz przechodzi tędy, dlatego cudzy tekst nie zacznie nowego
    /// wiersza ani sekcji.
    fn add(&mut self, text: impl AsRef<str>, rank: Option<Rank>) {
        let mut text = flat(text.as_ref());
        if text.starts_with('[') {
            text.insert(0, ' ');
        }
        self.lines.push((text, rank));
    }

    pub fn push(&mut self, text: impl AsRef<str>) {
        self.add(text, None);
    }

    pub(super) fn group(&mut self, unit: usize, number: usize, text: impl AsRef<str>) {
        // Metadane, trasy i powtórzenia tej samej grupy usuwamy razem,
        // zaczynając od końca, aby nie zgubić tras wcześniejszych grup.
        let key = ((unit as u64) << 32) | number as u64;
        self.add(text, Some((Part::Recording, u64::MAX - key)));
    }

    pub(super) fn optional(&mut self, text: impl AsRef<str>) {
        self.add(text, Some((Part::Descriptor, 0)));
    }
}

/// Python kończy wiersz także na znakach, które nie są znakami sterującymi.
fn flat(text: &str) -> String {
    text.replace(
        |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'),
        " ",
    )
}

/// Jedyna droga tekstu do pliku, schowka i podglądu.
pub(crate) fn render(facts: &Facts, answers: &Answers, scope: Scope) -> Checked {
    let recording = answers
        .recording
        .as_deref()
        .filter(|_| scope == Scope::File && answers.can_export(facts));
    let guard = Guard {
        serials: &facts.serials,
        receipt: recording.map(|recording| &recording.receipt),
    };
    let mut budget = scope.limit();
    let mut written = recording.map_or(0, |r| r.receipt.count());
    loop {
        let text = compose(facts, answers, scope, budget, written);
        let checked = check(&text, &guard);
        if checked.text().len() <= scope.limit() {
            if recording.is_some() {
                let count = recording::included(checked.text());
                if count < written {
                    // Rezerwujemy rozmiar poprzedniej wersji licznika, żeby
                    // zmiana długości liczby nie przywróciła usuniętej grupy.
                    written = count;
                    budget = budget.saturating_sub(32);
                    continue;
                }
            }
            return checked;
        }
        // Zastąpienie krótkiego identyfikatora może powiększyć wynik.
        if budget <= NOTE {
            return check("[report]\nshortened: report too large\n", &Guard::default());
        }
        budget = budget
            .saturating_sub(checked.text().len() - scope.limit() + NOTE)
            .min(budget * 3 / 4);
    }
}

fn compose(
    facts: &Facts,
    answers: &Answers,
    scope: Scope,
    budget: usize,
    written: usize,
) -> String {
    let open = facts
        .chosen(answers)
        .filter(|_| scope == Scope::File && answers.conversation);
    let mut blocks = vec![
        header(facts),
        problem(facts, answers),
        found(facts, answers),
        computer(facts),
        devices(facts, facts.chosen(answers)),
        programs(facts),
        state(facts),
        pace::section(facts),
        events(facts),
    ];
    blocks.extend(traffic(facts, open));
    if scope == Scope::File {
        blocks.extend(recording::sections(facts, answers, written));
    }
    blocks.extend(crashes(facts));
    blocks.retain(|block| !block.lines.is_empty());
    let omitted = shorten(&mut blocks, budget);
    if omitted > 0 {
        blocks[0].push(format!(
            "shortened: {omitted} lines left out, the oldest reports first"
        ));
    }
    let sections: Vec<_> = blocks
        .into_iter()
        .map(|block| {
            let lines = block.lines.into_iter().map(|(line, _)| line + "\n");
            block.head + "\n" + &lines.collect::<String>()
        })
        .collect();
    sections.join("\n")
}

/// Zwraca liczbę pominiętych wierszy.
fn shorten(blocks: &mut [Block], limit: usize) -> usize {
    let length = |block: &Block| {
        let lines: usize = block.lines.iter().map(|(line, _)| line.len() + 1).sum();
        block.head.len() + 2 + lines
    };
    let mut size: usize = blocks.iter().map(length).sum();
    if size <= limit {
        return 0;
    }
    let mut order = Vec::new();
    for (n, block) in blocks.iter().enumerate() {
        for (m, (_, rank)) in block.lines.iter().enumerate() {
            order.extend(rank.map(|rank| (rank, n, m)));
        }
    }
    order.sort_unstable();
    let mut omitted = std::collections::HashSet::new();
    let mut previous = None;
    for (rank, n, m) in order {
        if size + NOTE <= limit && !(rank.0 == Part::Recording && previous == Some(rank)) {
            break;
        }
        previous = Some(rank);
        size -= blocks[n].lines[m].0.len() + 1;
        omitted.insert((n, m));
    }
    for (n, block) in blocks.iter_mut().enumerate() {
        let mut m = 0;
        block.lines.retain(|_| {
            m += 1;
            !omitted.contains(&(n, m - 1))
        });
    }
    let mut count = omitted.len();
    // Nawet pola obowiązkowe mogą być większe od budżetu przy bardzo dużej
    // liczbie urządzeń. Na tym etapie nie pozostały już żadne grupy USB.
    for block in blocks.iter_mut().rev() {
        while size + NOTE > limit {
            let Some((line, _)) = block.lines.pop() else {
                break;
            };
            count += 1;
            size -= line.len() + 1;
        }
    }
    count
}

fn header(facts: &Facts) -> Block {
    let mut block = Block::new("NGineHub report 2");
    let [year, month, day, hour, minute, second] = utc(facts.now);
    block.push(format!(
        "created: {year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"
    ));
    block.push(format!("app: {}", facts.app));
    if let Some(commit) = &facts.commit {
        block.push(format!("commit: {commit}"));
    }
    block.push(format!("system: {}", facts.system));
    if let Some(journal) = facts.journals.first() {
        block.push(format!("uptime: {}", journal.uptime));
    }
    block
}

fn problem(facts: &Facts, answers: &Answers) -> Block {
    let mut block = Block::new("[problem]");
    if let Some(problem) = answers.problem {
        block.push(format!("kind: {}", problem.id()));
    }
    if let Some(unit) = facts.chosen(answers) {
        block.push(format!("device: {}", unit.title()));
    }
    for (name, text) in [
        ("did", &answers.did),
        ("happened", &answers.happened),
        ("expected", &answers.expected),
    ] {
        let text: String = flat(text).trim().chars().take(ANSWER_LIMIT).collect();
        if !text.is_empty() {
            block.push(format!("{name}: {}", trace::scrub(&text)));
        }
    }
    block
}

fn found(facts: &Facts, answers: &Answers) -> Block {
    let mut block = Block::new("[findings]");
    for finding in findings(facts, answers) {
        let text = facts.name_devices(&finding.text());
        block.push(format!("{}: {text}", finding.code()));
    }
    block
}

fn computer(facts: &Facts) -> Block {
    let mut block = Block::new("[computer]");
    if let Some((maker, model)) = &facts.board {
        block.push(format!("board: {maker} | {model}"));
    }
    for card in &facts.gpus {
        block.push(format!(
            "gpu: {:04X}:{:04X} {:08X} {}",
            card.vendor, card.device, card.subsystem, card.name
        ));
    }
    // Sekcja [devices] ma tylko urządzenia z numerami USB.
    for unit in facts.units.iter().filter(|unit| unit.usb.is_none()) {
        for owner in &unit.owners {
            let (id, name, kind) = (owner.id, &owner.name, owner.kind.id());
            block.push(format!("recognised: {id}: {name} ({kind})"));
        }
    }
    block
}

fn devices(facts: &Facts, chosen: Option<&Unit>) -> Block {
    let mut block = Block::new("[devices]");
    for unit in facts.units.iter().filter(|unit| unit.usb.is_some()) {
        let product = unit.product.replace('"', "'");
        let owners: Vec<_> = unit
            .owners
            .iter()
            .map(|owner| format!("{}: {} ({})", owner.id, owner.name, owner.kind.id()))
            .collect();
        let owners = match (owners.is_empty(), unit.connected) {
            (false, _) => owners.join(" | "),
            (true, true) => super::findings::whole(facts, unit).map_or_else(
                || match &unit.known {
                    Some(known) => format!("known, without its own page, {known}"),
                    None => "not recognised".into(),
                },
                |known| format!("part of {}", known.mark()),
            ),
            (true, false) => "no longer connected".into(),
        };
        block.push(format!("{} \"{product}\" | {owners}", unit.mark()));
        // Znane modele mamy w źródłach, więc ich opisy tylko wydłużałyby plik.
        let is_chosen = chosen == Some(unit);
        let is_described = is_chosen || unit.owners.is_empty();
        for interface in &unit.interfaces {
            block.push(collection(interface));
            if is_described && !interface.descriptor.is_empty() {
                let line = format!("    {}", descriptor(&interface.descriptor));
                block.add(line, Some((Part::Descriptor, is_chosen.into())));
            }
        }
    }
    block
}

fn collection(interface: &Interface) -> String {
    let shape = &interface.shape;
    let mut line = format!(
        "  if{} {:04X}:{:04X} release {:04X} in {} out {} feature {}",
        interface.number,
        interface.usage_page,
        interface.usage,
        interface.release,
        shape.input,
        shape.output,
        shape.feature
    );
    if !shape.reports.is_empty() {
        line += " reports";
    }
    for (kind, id) in &shape.reports {
        line += &format!(" {kind}{id:02X}");
    }
    line
}

/// `descriptor 05 01 09 06`, a po `?` liczba pominiętych bajtów.
pub(super) fn descriptor(bytes: &[u8]) -> String {
    let shown = &bytes[..bytes.len().min(DESCRIPTOR_LIMIT)];
    let mut line = "descriptor".to_owned();
    for byte in shown {
        line += &format!(" {byte:02X}");
    }
    if shown.len() < bytes.len() {
        line += &format!(" ?{}", bytes.len() - shown.len());
    }
    line
}

fn programs(facts: &Facts) -> Block {
    let mut block = Block::new("[programs]");
    for program in &facts.programs {
        block.push(format!("{} {}", program.file, program.name));
    }
    block
}

fn state(facts: &Facts) -> Block {
    let mut block = Block::new("[state]");
    for (name, value) in &facts.state {
        block.push(format!("{name}: {value}"));
    }
    for (program, engine) in &facts.engines {
        let name = match *program {
            HUB => "hub".to_owned(),
            program => format!("engine {program}"),
        };
        block.push(match engine {
            Engine::Running { version, uptime } => format!("{name}: {version}, up {uptime}"),
            Engine::Stopped => format!("{name}: not running"),
            Engine::Silent => format!("{name}: not responding"),
        });
    }
    block
}

/// Dzienniki wszystkich programów na jednej osi czasu.
fn events(facts: &Facts) -> Block {
    let mut found: Vec<(Moment, String)> = Vec::new();
    for (n, journal) in facts.journals.iter().enumerate() {
        for event in &journal.events {
            let line = match n {
                0 => event.line(facts.now),
                _ => {
                    let area = format!("{}/{}", journal.program, event.area);
                    let text = event.text.clone();
                    Event {
                        area,
                        text,
                        ..*event
                    }
                    .line(facts.now)
                }
            };
            found.push((event.at, facts.name_devices(&line)));
        }
    }
    found.sort_by_key(|(at, _)| *at);
    let mut block = Block::new("[events]");
    for (at, line) in found {
        block.add(line, Some((Part::Event, at)));
    }
    block
}

impl Facts {
    /// Klucze egzemplarzy zamienia na `046D:C08B#1`. Nieznane zasłania.
    pub(super) fn name_devices(&self, text: &str) -> String {
        let mut result = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find(|c: char| c.is_ascii_alphanumeric()) {
            let (before, word) = rest.split_at(start);
            let end = word.find(|c: char| !c.is_ascii_alphanumeric());
            let (word, after) = word.split_at(end.unwrap_or(word.len()));
            result += before;
            if is_usb_key(word) {
                let unit = self.units.iter().find(|unit| unit.key == word);
                result += &unit.map_or_else(|| "*".into(), Unit::mark);
            } else {
                result += word;
            }
            rest = after;
        }
        result + rest
    }
}

fn traffic(facts: &Facts, open: Option<&Unit>) -> Vec<Block> {
    let mut found = Vec::new();
    for journal in &facts.journals {
        for link in &journal.links {
            if link.stats == Stats::default() && link.talk.is_empty() && link.stream.is_empty() {
                continue;
            }
            let unit = facts.units.iter().position(|unit| unit.is_at(&link.place));
            let is_open = open.is_some_and(|unit| unit.is_at(&link.place));
            let mark = unit.map_or_else(
                || format!("{:04X}:{:04X}", link.place.vid, link.place.pid),
                |n| facts.units[n].mark(),
            );
            let place = &link.place;
            let mut block = Block::new(format!(
                "[traffic {mark} if{} {:04X}:{:04X} {}]",
                place.interface, place.usage_page, place.usage, journal.program
            ));
            conversation(&mut block, link, facts.now, is_open);
            // `Replay::from_report` bierze pierwszą sekcję danego modelu.
            found.push(((!is_open, link.talk.is_empty(), unit), block));
        }
    }
    found.sort_by_key(|(place, _)| *place);
    found.into_iter().map(|(_, block)| block).collect()
}

fn conversation(block: &mut Block, link: &Link, now: Moment, is_open: bool) {
    let milliseconds = |micros: f64| micros / 1000.;
    let stats = &link.stats;
    block.push(format!(
        "opened {}, sent {}, received {}, silent {}, failed {}, slowest {:.1}",
        stats.opened,
        stats.sent,
        stats.received,
        stats.silent,
        stats.failed,
        milliseconds(stats.slowest.into())
    ));
    if stats.frames > 0 {
        block.push(format!(
            "frames {}, rate {:.1}, average {:.1}, slowest {:.1}",
            stats.frames,
            stats.rate().unwrap_or_default(),
            milliseconds(stats.frames_took as f64 / stats.frames as f64),
            milliseconds(stats.slowest_frame.into())
        ));
    }
    let rank = |op: &Op| Some((Part::Traffic, op.at));
    if !is_open {
        for op in link.talk.iter().chain(&link.stream) {
            if let Some(line) = without_bytes(&op.line(now)) {
                block.add(line, rank(op));
            }
        }
        return;
    }
    for line in link.quiet.iter().map(Quiet::line) {
        block.push(line);
    }
    for op in &link.talk {
        block.add(op.line(now), rank(op));
    }
    if !link.stream.is_empty() {
        block.push("~ lights");
    }
    for op in &link.stream {
        block.add(op.line(now), rank(op));
    }
}

/// Z cudzej rozmowy zostają same błędy: czas, kierunek, długość i opis.
fn without_bytes(line: &str) -> Option<String> {
    let op = Op::parse(line)?;
    let Outcome::Failed(why) = op.outcome else {
        return None;
    };
    let head: Vec<_> = line.split_whitespace().take(3).collect();
    Some(format!("{} ?{} ! {why}", head.join(" "), op.length))
}

fn crashes(facts: &Facts) -> Vec<Block> {
    let mut blocks = Vec::new();
    for (n, crash) in facts.crashes.iter().enumerate() {
        let mut block = Block::new(flat(&format!("[crash {}]", crash.program)));
        let when = crash.when.duration_since(std::time::UNIX_EPOCH);
        let [year, month, day, hour, minute, second] =
            utc(when.map_or(0, |time| time.as_micros() as Moment));
        block.push(format!(
            "when: {year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"
        ));
        for (m, line) in crash.text.lines().enumerate() {
            // Stary zapis awarii zna model, ale nie egzemplarz.
            let line = if Op::parse(line).is_none() {
                line.to_owned()
            } else if let Some(line) = without_bytes(line) {
                line
            } else {
                continue;
            };
            // Najważniejszy jest początek ostatniej awarii.
            let rank = u64::MAX - ((n as u64) << 32 | m as u64);
            block.add(facts.name_devices(&line), Some((Part::Crash, rank)));
        }
        blocks.push(block);
    }
    blocks
}

/// `NGineHub-report-20261227-123105.txt`, czas UTC jak w nagłówku.
pub(super) fn file_name(at: Moment) -> String {
    let [year, month, day, hour, minute, second] = utc(at);
    format!("NGineHub-report-{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}.txt")
}

/// Rok, miesiąc, dzień, godzina, minuta i sekunda.
/// https://howardhinnant.github.io/date_algorithms.html#civil_from_days
fn utc(at: Moment) -> [u64; 6] {
    let seconds = at / 1_000_000;
    let (days, time) = (seconds / 86_400 + 719_468, seconds % 86_400);
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    // Rok zaczyna się tu w marcu, więc dzień przestępny jest ostatni.
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = era * 400 + year + u64::from(month <= 2);
    [year, month, day, time / 3600, time / 60 % 60, time % 60]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_right_around_leap_days_and_new_years() {
        let at = |seconds: u64| utc(seconds * 1_000_000);
        assert_eq!(at(0), [1970, 1, 1, 0, 0, 0]);
        assert_eq!(at(951_782_400), [2000, 2, 29, 0, 0, 0]);
        assert_eq!(at(1_709_251_199), [2024, 2, 29, 23, 59, 59]);
        assert_eq!(at(1_735_689_600), [2025, 1, 1, 0, 0, 0]);
        assert_eq!(
            file_name(1_798_374_665_000_000),
            "NGineHub-report-20261227-123105.txt"
        );
    }
}
