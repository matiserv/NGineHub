//! Dzieli operacje na egzemplarze i grupy, składa powtórzenia i skraca do
//! rozmiaru, który da się przeczytać.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::filter::{Filter, Session};
use super::{Entry, Group, Part, Place, Route, Row, Unit};
use crate::privacy::Quiet;
use crate::trace::{Kind, Moment, Op};

/// Przerwa między dwiema zmianami w programie producenta.
const PAUSE: Moment = 2_000_000;
/// Częściej powtórzone polecenie to odpytywanie w tle, np. o baterię. Nie
/// zaczyna grupy ani jej nie przedłuża.
const BACKGROUND: usize = 8;
/// Tyle wierszy grupy zostaje z początku i z końca. Na końcu bywa zapis.
const FIRST: usize = 160;
const LAST: usize = 40;
const MAX_ROWS: usize = 4000;
/// Bajty raportów w całym nagraniu. Tekst jest trzy razy dłuższy.
const MAX_BYTES: usize = 128 << 10;
/// Najdłuższy ciąg operacji, którego powtórzenia składamy.
const LONGEST_LOOP: usize = 4;

pub(super) fn units(filter: &Filter) -> Vec<Unit> {
    let sessions = &filter.sessions;
    let found = (0..sessions.len()).filter(|&n| !sessions[n].entries.is_empty());
    let mut room = Room {
        rows: MAX_ROWS,
        bytes: MAX_BYTES,
    };
    let units = join(found.map(|n| vec![n]).collect(), sessions);
    units
        .into_iter()
        .map(|members| unit(filter, &members, &mut room))
        .collect()
}

/// Łączy kolejne podłączenia tego samego egzemplarza. W razie wątpliwości
/// zostają osobno.
fn join(found: Vec<Vec<usize>>, sessions: &[Session]) -> Vec<Vec<usize>> {
    let may_be_same = |a: &Session, b: &Session| {
        let at_once = (a.is_injected && b.is_injected) || (a.first <= b.last && b.first <= a.last);
        let known = matches!(&a.serials[..], [serial] if !serial.trim_matches([' ', '\0']).is_empty() && !serial.contains(char::REPLACEMENT_CHARACTER));
        !at_once
            && known
            && a.serials == b.serials
            && a.source == b.source
            && a.release == b.release
    };
    let mut units: Vec<Vec<usize>> = Vec::new();
    for members in found {
        let new = &sessions[members[0]];
        let fits = |unit: &Vec<usize>| unit.iter().all(|&n| may_be_same(&sessions[n], new));
        let mut matching = (0..units.len()).filter(|&n| fits(&units[n]));
        match (matching.next(), matching.next()) {
            (Some(only), None) => units[only].extend(members),
            _ => units.push(members),
        }
    }
    units
}

struct Room {
    rows: usize,
    bytes: usize,
}

type Asked<'a> = (Place, Kind, &'a [u8], u32, u64);

fn is_request(op: &Op) -> bool {
    matches!(op.kind, Kind::Write | Kind::SetFeature)
}

fn command(entry: &Entry) -> Asked<'_> {
    let op = &entry.op;
    (entry.place, op.kind, &op.data, op.length, entry.print)
}

fn unit(filter: &Filter, members: &[usize], room: &mut Room) -> Unit {
    let sessions = members.iter().map(|&n| &filter.sessions[n]);
    let mut asked: HashMap<Asked, usize> = HashMap::new();
    for entry in sessions.clone().flat_map(|session| &session.entries) {
        if is_request(&entry.op) {
            *asked.entry(command(entry)).or_default() += 1;
        }
    }
    let mut unit = Unit::default();
    let mut places: BTreeMap<Place, Vec<(usize, Vec<&Entry>)>> = BTreeMap::new();
    for (n, session) in sessions.enumerate() {
        // Kiedy ostatnio działo się coś innego niż odpytywanie.
        let mut busy: Option<Moment> = None;
        let mut is_busy = true;
        for (m, entry) in session.entries.iter().enumerate() {
            let at = entry.op.at;
            if is_request(&entry.op) {
                is_busy = asked[&command(entry)] <= BACKGROUND;
            }
            let active = is_busy && (is_request(&entry.op) || entry.op.hidden == 0);
            let paused = busy.is_some_and(|last| at.saturating_sub(last) >= PAUSE);
            if m == 0 || (active && paused) {
                unit.groups.push(Group {
                    at,
                    is_after_reconnect: m == 0 && n > 0,
                    ..Group::default()
                });
            }
            let group = unit.groups.last_mut().expect("added above");
            if active {
                // Odpytywanie przed pierwszą zmianą należy do jej grupy.
                if busy.is_none() {
                    group.at = at;
                }
                busy = Some(at + u64::from(entry.op.took));
            }
            group.requests +=
                usize::from(is_request(&entry.op) || entry.op.kind == Kind::GetFeature);
            let number = unit.groups.len();
            let parts = places.entry(entry.place).or_default();
            match parts.last_mut() {
                Some((last, entries)) if *last == number => entries.push(entry),
                _ => parts.push((number, vec![entry])),
            }
        }
    }
    for (place, groups) in places {
        let descriptor = members.iter().rev().find_map(|&n| match place {
            Place::Interface(number) => filter.sessions[n].reports.get(&number),
            Place::Endpoint(_) => None,
        });
        let last = *members.last().expect("a unit has a session");
        let mut routes = Vec::new();
        let mut quiet: Vec<Quiet> = Vec::new();
        for one in members
            .iter()
            .filter_map(|&n| filter.sessions[n].quiet.get(&place))
        {
            Quiet::join(&mut quiet, one);
        }
        unit.parts.push(Part {
            place,
            quiet,
            descriptor: descriptor.map_or_else(Vec::new, |(bytes, _)| bytes.clone()),
            description: filter.description(last, place),
            matched: matched(members.iter().map(|&n| &filter.sessions[n]), place),
            groups: groups
                .into_iter()
                .map(|(number, entries)| (number, rows(&entries, &mut routes, room)))
                .collect(),
        });
    }
    unit
}

fn matched<'a>(sessions: impl Iterator<Item = &'a Session>, place: Place) -> Vec<u8> {
    let Place::Interface(number) = place else {
        return Vec::new();
    };
    let all = sessions.flat_map(|session| session.endpoints.matched(number));
    let all: BTreeSet<u8> = all.collect();
    all.into_iter().collect()
}

/// Operacja z odnośnikiem do polecenia, gdy nie jest nim najbliższe wcześniejsze.
struct Line<'a> {
    entry: &'a Entry,
    answers: Option<Moment>,
}

fn link<'a>(entries: &[&'a Entry]) -> Vec<Line<'a>> {
    let mut nearest = None;
    let mut lines = Vec::with_capacity(entries.len());
    for &entry in entries {
        lines.push(Line {
            entry,
            answers: entry.answers.filter(|_| entry.answers != nearest),
        });
        if is_request(&entry.op) {
            nearest = Some(entry.op.at);
        }
    }
    lines
}

/// Ta sama treść tą samą drogą. Czas się nie liczy, dlatego odnośnik do innego
/// polecenia wyklucza powtórzenie.
fn is_same(a: &Line, b: &Line) -> bool {
    let content = |line: &Line| {
        let entry = line.entry;
        (entry.op.kind, entry.route, entry.op.length)
    };
    let is_linked = a.answers.is_some() || b.answers.is_some();
    let (one, other) = (&a.entry.op, &b.entry.op);
    !is_linked
        && content(a) == content(b)
        && (&one.data, one.hidden, one.reason) == (&other.data, other.hidden, other.reason)
        && one.outcome == other.outcome
}

/// Długość powtarzanego ciągu i liczba powtórzeń od początku listy.
fn repeats(lines: &[Line]) -> (usize, usize) {
    let mut best = (1, 1);
    for length in 1..=LONGEST_LOOP.min(lines.len()) {
        let pattern = &lines[..length];
        // Wiersz z drogą stoi przed całym ciągiem.
        let has_two_routes = pattern.iter().any(|a| {
            let mut others = pattern.iter();
            others.any(|b| a.entry.op.kind == b.entry.op.kind && a.entry.route != b.entry.route)
        });
        if has_two_routes {
            break;
        }
        let same = |chunk: &&[Line]| {
            let mut pairs = chunk.iter().zip(pattern);
            chunk.len() == length && pairs.all(|(a, b)| is_same(a, b))
        };
        let times = lines[length..].chunks(length).take_while(same).count() + 1;
        if times > 1 && length * times > best.0 * best.1 {
            best = (length, times);
        }
    }
    best
}

fn rows(entries: &[&Entry], routes: &mut Vec<(Kind, Route)>, room: &mut Room) -> Vec<Row> {
    let lines = link(entries);
    let mut blocks: Vec<(&[Line], usize)> = Vec::new();
    let mut rest = &lines[..];
    while !rest.is_empty() {
        let (length, times) = repeats(rest);
        blocks.push((&rest[..length], times));
        rest = &rest[length * times..];
    }
    let mut rows = Vec::new();
    let mut skipped = 0;
    let end = blocks.len().saturating_sub(LAST).max(FIRST);
    for (n, (block, times)) in blocks.into_iter().enumerate() {
        let bytes: usize = block.iter().map(|line| line.entry.op.data.len()).sum();
        let fits = room.rows >= block.len() && room.bytes >= bytes;
        if !fits || (FIRST..end).contains(&n) {
            skipped += block.len() * times;
            continue;
        }
        room.rows -= block.len();
        room.bytes -= bytes;
        if skipped > 0 {
            rows.push(Row::Skipped(std::mem::take(&mut skipped)));
        }
        for Line { entry, .. } in block {
            let kind = entry.op.kind;
            match routes.iter_mut().find(|(known, _)| *known == kind) {
                Some((_, route)) if *route == entry.route => continue,
                Some((_, route)) => *route = entry.route,
                None => routes.push((kind, entry.route)),
            }
            rows.push(Row::Route(kind, entry.route));
        }
        if block.len() > 1 {
            rows.push(Row::Repeated {
                times,
                lines: block.len(),
            });
        }
        for line in block {
            rows.extend(line.answers.map(Row::Answers));
            let mut op = line.entry.op.clone();
            if block.len() == 1 {
                op.repeats = u32::try_from(times).unwrap_or(u32::MAX);
            }
            rows.push(Row::Op(op));
        }
    }
    if skipped > 0 {
        rows.push(Row::Skipped(skipped));
    }
    rows
}
