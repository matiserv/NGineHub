//! Urządzenie odtworzone z raportu. Test przepuszcza przez prawdziwy kod marki
//! rozmowę nagraną u zgłaszającego i sprawdza, czy program wyśle to samo.

use std::collections::VecDeque;
use std::fmt::Display;

use super::{Kind, Op, Outcome};

pub struct Replay {
    ops: VecDeque<Op>,
}

impl Replay {
    pub fn new(ops: impl IntoIterator<Item = Op>) -> Self {
        Self {
            ops: ops.into_iter().collect(),
        }
    }

    /// Rozmowa z pierwszej sekcji `[traffic …]` albo `[recording …]`, której
    /// nagłówek zawiera podany tekst, np. `046D:C08B` albo `recording 046D:C08B`.
    /// Klatki świateł są pominięte.
    pub fn from_report(report: &str, device: &str) -> Option<Self> {
        const RECORDING: &str = "[recording ";
        let is_wanted = |line: &str| {
            let is_talk = line.starts_with("[traffic ") || line.starts_with(RECORDING);
            is_talk && line.contains(device)
        };
        let mut lines = report.lines().skip_while(|line| !is_wanted(line));
        let is_recording = lines.next()?.starts_with(RECORDING);
        let section = lines.take_while(|line| !line.starts_with('[') && !line.starts_with('~'));
        let section: Vec<_> = section.collect();
        let mut ops: VecDeque<_> = section.iter().filter_map(|line| Op::parse(line)).collect();
        if is_recording {
            // Zdarzenia bez treści nie odpowiadają na żadne polecenie, a `x3` to
            // trzy osobne raporty, nie jedno długie czekanie.
            ops.retain(|op| !(is_incoming(op.kind) && op.hidden > 0));
            let copies = |op: Op| std::iter::repeat_n(op.clone(), op.repeats as usize);
            ops = ops.into_iter().flat_map(copies).collect();
        }
        // Streszczenie nie ma treści zapytań, więc nie ma czego porównać.
        let is_summary = section.iter().any(|line| {
            let op = Op::parse(line);
            op.is_some_and(|op| !is_incoming(op.kind) && op.hidden > 0 && op.data.is_empty())
        });
        (!ops.is_empty() && !is_summary).then_some(Self { ops })
    }

    /// Ile operacji zostało do końca nagrania.
    pub fn left(&self) -> usize {
        self.ops.len()
    }

    pub(crate) fn send(&mut self, kind: Kind, data: &[u8]) -> Result<(), String> {
        // Program nie musi odebrać każdej odpowiedzi.
        while self.ops.front().is_some_and(|op| is_incoming(op.kind)) {
            self.ops.pop_front();
        }
        let op = self
            .ops
            .pop_front()
            .unwrap_or_else(|| panic!("the recording ended before {}", dump(data)));
        assert!(
            op.kind == kind && is_same(&op, data),
            "recorded {:?} {}, sent {kind:?} {}",
            op.kind,
            dump(&op.report()),
            dump(data)
        );
        failure(op.outcome)
    }

    /// `None` to brak odpowiedzi.
    pub(crate) fn receive(&mut self, kind: Kind) -> Result<Option<Vec<u8>>, String> {
        let next = self.ops.front().filter(|op| op.kind == kind);
        if next.is_none() {
            return Ok(None);
        }
        let op = self.ops.pop_front().expect("checked above");
        let data = op.report();
        // Z samego numeru raportu kod marki niczego nie odczyta.
        let silent = op.outcome != Outcome::Done || (op.hidden > 0 && op.data.len() <= 1);
        failure(op.outcome)?;
        Ok((!silent).then_some(data))
    }
}

/// Ukrytych bajtów nie znamy, więc ich nie porównujemy.
fn is_same(op: &Op, data: &[u8]) -> bool {
    let recorded = op.report();
    let mut pairs = recorded.iter().zip(data).enumerate();
    let is_known = |at| !op.is_masked(at) && (op.hidden == 0 || at < op.data.len());
    recorded.len() == data.len() && pairs.all(|(at, (a, b))| a == b || !is_known(at))
}

fn is_incoming(kind: Kind) -> bool {
    matches!(kind, Kind::Read | Kind::GetFeature)
}

fn failure(outcome: Outcome) -> Result<(), String> {
    match outcome {
        Outcome::Failed(why) => Err(why),
        _ => Ok(()),
    }
}

fn dump(data: &[u8]) -> impl Display {
    let bytes: Vec<_> = data.iter().map(|byte| format!("{byte:02X}")).collect();
    bytes.join(" ")
}
