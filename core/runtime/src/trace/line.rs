//! Raport HID jako wiersz tekstu. Ten sam zapis czyta odtwarzanie w testach
//! i `scripts/report.py`.

use super::{Event, Kind, Moment, Op, Outcome};
use crate::privacy::{MASK, Reason};

impl Kind {
    const SYMBOLS: [(Self, &'static str); 4] = [
        (Self::Write, ">"),
        (Self::SetFeature, ">f"),
        (Self::GetFeature, "<f"),
        (Self::Read, "<"),
    ];

    pub(crate) fn symbol(self) -> &'static str {
        let mut all = Self::SYMBOLS.iter();
        all.find(|(kind, _)| *kind == self).map_or("", |(_, s)| s)
    }
}

/// Sekundy przed utworzeniem raportu.
fn age(at: Moment, now: Moment) -> f64 {
    (at as f64 - now as f64) / 1e6
}

fn repeats(count: u32) -> String {
    match count {
        0 | 1 => String::new(),
        count => format!(" x{count}"),
    }
}

impl Event {
    /// `-12.345 ! openrgb: text x3`
    pub fn line(&self, now: Moment) -> String {
        let mark = if self.is_error { "! " } else { "" };
        let text = self.text.replace(['\r', '\n'], " ");
        let (age, area) = (age(self.at, now), &self.area);
        format!("{age:.3} {mark}{area}: {text}{}", repeats(self.repeats))
    }
}

impl Op {
    /// `-12.345 > 0.8 10 FF 00 +4`: czas, kierunek, milisekundy, bajty i liczba
    /// zer na końcu. `-` to brak odpowiedzi, `?8` ukryta treść ośmiu bajtów,
    /// `11 ?20` raport o długości 20, z którego widać tylko początek, `**` jeden
    /// ukryty bajt, `:macro` powód ukrycia, a po `!` jest opis błędu.
    pub fn line(&self, now: Moment) -> String {
        let (age, symbol) = (age(self.at, now), self.kind.symbol());
        let took = f64::from(self.took) / 1000.;
        format!("{age:.3} {symbol} {took:.1} {}", self.body())
    }

    /// Wiersz bez czasu i kierunku.
    pub(crate) fn body(&self) -> String {
        let mut body = match &self.outcome {
            Outcome::Silent => "-".into(),
            _ => self.contents(),
        };
        if let Some(reason) = self.reason {
            body += " :";
            body += reason.code();
        }
        if let Outcome::Failed(why) = &self.outcome {
            body += " ! ";
            body += &why.replace(['\r', '\n'], " ");
        }
        body + &repeats(self.repeats)
    }

    /// Bajty raportu i liczba tych, których tu nie ma.
    pub(crate) fn contents(&self) -> String {
        let zeros = (self.length as usize).saturating_sub(self.data.len());
        let digits = self.digits();
        match (self.hidden > 0, self.data.is_empty(), zeros) {
            (true, true, _) => format!("?{}", self.length),
            (true, false, _) => format!("{digits} ?{}", self.length),
            (false, true, _) => format!("+{zeros}"),
            (false, false, 0) => digits,
            (false, false, _) => format!("{digits} +{zeros}"),
        }
    }

    fn digits(&self) -> String {
        let bytes = self.data.iter().enumerate();
        let digits: Vec<_> = bytes
            .map(|(at, byte)| match self.is_masked(at) {
                true => "**".to_owned(),
                false => format!("{byte:02X}"),
            })
            .collect();
        digits.join(" ")
    }

    /// Odwrotność `line`. Czas jest liczony od utworzenia raportu, więc `at`
    /// zostaje zerem.
    pub fn parse(line: &str) -> Option<Self> {
        let mut words = line.split_whitespace();
        words.next()?.parse::<f64>().ok()?;
        let symbol = words.next()?;
        let kind = Kind::SYMBOLS.iter().find(|(_, s)| *s == symbol)?.0;
        let took = (words.next()?.parse::<f64>().ok()? * 1000.) as u32;
        let mut op = Self {
            at: 0,
            took,
            kind,
            data: Vec::new(),
            masked: Vec::new(),
            length: 0,
            hidden: 0,
            reason: None,
            outcome: Outcome::Done,
            repeats: 1,
        };
        while let Some(word) = words.next() {
            if word == "-" {
                op.outcome = Outcome::Silent;
            } else if word == "!" {
                let mut why: Vec<_> = words.by_ref().collect();
                let count = why
                    .last()
                    .and_then(|word| word.strip_prefix('x')?.parse().ok());
                if let Some(count) = count {
                    op.repeats = count;
                    why.pop();
                }
                op.outcome = Outcome::Failed(why.join(" "));
            } else if let Some(length) = word.strip_prefix('?') {
                op.length = length.parse().ok()?;
                op.hidden = op.length.checked_sub(op.data.len() as u32)?;
            } else if let Some(code) = word.strip_prefix(':') {
                op.reason = Some(Reason::from_code(code)?);
            } else if let Some(zeros) = word.strip_prefix('+') {
                op.length = (op.data.len() as u32).checked_add(zeros.parse::<u32>().ok()?)?;
            } else if let Some(count) = word.strip_prefix('x') {
                op.repeats = count.parse().ok()?;
            } else if word == "**" {
                let at = op.data.len();
                match op.masked.last_mut() {
                    Some(last) if last.end == at => last.end += 1,
                    _ => op.masked.push(at..at + 1),
                }
                op.data.push(MASK);
                op.length = op.data.len() as u32;
            } else if word.len() == 2 {
                op.data.push(u8::from_str_radix(word, 16).ok()?);
                op.length = op.data.len() as u32;
            } else {
                return None;
            }
        }
        Some(op)
    }

    /// Cały raport razem z zerami na końcu.
    pub fn report(&self) -> Vec<u8> {
        let mut data = self.data.clone();
        data.resize(self.length as usize, 0);
        data
    }
}

/// Tablica liczb w JSON-ie byłaby dwa razy dłuższa.
pub(super) mod hex {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(data: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        let text: String = data.iter().map(|byte| format!("{byte:02x}")).collect();
        serializer.serialize_str(&text)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        let digits = text.as_bytes();
        if !digits.len().is_multiple_of(2) {
            return Err(D::Error::custom("hex"));
        }
        let byte = |pair: &[u8]| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok();
        let bytes: Option<_> = digits.chunks(2).map(byte).collect();
        bytes.ok_or_else(|| D::Error::custom("hex"))
    }
}
