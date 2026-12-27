//! Urządzenie odtworzone z raportu. Test przepuszcza przez prawdziwy kod marki
//! rozmowę nagraną u zgłaszającego i sprawdza, czy program wyśle to samo.

use std::collections::VecDeque;
use std::fmt::Display;

use super::{Kind, Op, Outcome};

pub struct Replay {
    ops: VecDeque<Op>,
}

// Limity zgodne z nagraniem. Jeden krótki wiersz może opisywać wiele
// powtórzeń raportu z bardzo długim dopełnieniem.
const MAX_OPS: usize = 200_000;
const MAX_BYTES: usize = 32 << 20;

struct Block {
    times: usize,
    lines: usize,
    start: usize,
    bytes: usize,
}

fn expanded(used: usize, size: usize, times: usize, limit: usize) -> Option<usize> {
    let total = used.checked_add(size.checked_mul(times)?)?;
    (total <= limit).then_some(total)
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
        let mut ops = VecDeque::new();
        let mut bytes = 0;
        let mut block: Option<Block> = None;
        for line in section {
            if is_recording && let Some(marker) = line.strip_prefix("repeated ") {
                let (times, lines) = marker.split_once(", lines ")?;
                let times = times.parse().ok()?;
                let lines = lines.parse().ok()?;
                if block.is_some()
                    || !(1..=MAX_OPS).contains(&times)
                    || !(1..=MAX_OPS).contains(&lines)
                {
                    return None;
                }
                block = Some(Block {
                    times,
                    lines,
                    start: ops.len(),
                    bytes,
                });
                continue;
            }
            let Some(mut op) = Op::parse(line) else {
                // Adnotacja o tym, na które pytanie odpowiada raport, nie
                // liczy się do długości bloku. Uciętego bloku nie zgadujemy.
                if block.is_some() && !line.starts_with("answers ") {
                    return None;
                }
                continue;
            };
            if !is_incoming(op.kind) && op.hidden > 0 && op.data.is_empty() {
                return None;
            }
            if !is_recording || !(is_incoming(op.kind) && op.hidden > 0) {
                let repeats = if is_recording {
                    std::mem::replace(&mut op.repeats, 1) as usize
                } else {
                    1
                };
                let size = line.len().checked_add(op.length as usize)?;
                if repeats == 0 {
                    return None;
                }
                expanded(ops.len(), 1, repeats, MAX_OPS)?;
                bytes = expanded(bytes, size, repeats, MAX_BYTES)?;
                ops.extend(std::iter::repeat_n(op, repeats));
            }
            if let Some(group) = &mut block {
                group.lines -= 1;
                if group.lines == 0 {
                    let length = ops.len() - group.start;
                    let count = expanded(group.start, length, group.times, MAX_OPS)?;
                    bytes = expanded(group.bytes, bytes - group.bytes, group.times, MAX_BYTES)?;
                    while ops.len() < count {
                        ops.push_back(ops[ops.len() - length].clone());
                    }
                    block = None;
                }
            }
        }
        (!ops.is_empty() && block.is_none()).then_some(Self { ops })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_block_counts_operations_before_filtering_events() {
        let report = "[recording 046D:C08B if1 usbpcap]\nrepeated 9, lines 3\n\
            1.000 > 0.1 11 22\n1.001 < 0.0 ?20 :input-report\nanswers 1.000\n1.002 < 0.1 11 22 33\n";
        let mut replay = Replay::from_report(report, "046D:C08B").unwrap();
        assert_eq!(replay.left(), 18);
        for _ in 0..9 {
            replay.send(Kind::Write, &[0x11, 0x22]).unwrap();
            assert_eq!(
                replay.receive(Kind::Read).unwrap(),
                Some(vec![0x11, 0x22, 0x33])
            );
        }
        assert_eq!(replay.left(), 0);
    }

    #[test]
    fn replay_refuses_truncated_or_oversized_repetitions() {
        for data in [
            "repeated 9, lines 2\n1 > 0.1 11",
            "repeated 0, lines 1\n1 > 0.1 11",
            "repeated 200000, lines 2\n1 > 0.1 11\n2 < 0.2 11",
            "1 > 0.1 11 x4294967295",
            "1 > 0.1 11 +1000000 x100",
        ] {
            assert!(Replay::from_report(&format!("[recording test]\n{data}"), "test").is_none());
        }
    }
}
