//! Ostatnia kontrola gotowego tekstu raportu. Nie zna drogi, którą powstał:
//! czyta same wiersze i porównuje je z tabelą, zgodą użytkownika i znanymi
//! numerami. Powinna nie mieć nic do roboty, a gdy ma, to jest błąd w programie
//! albo ktoś zmienił plik awarii.

use std::fmt;
use std::ops::Range;

use super::policy::{Models, Protocol, TABLE, Test, Treat};
use super::ruling::{Function, Trust, View};
use super::{Reason, Receipt};
use crate::trace::{Kind, Op, Outcome, known, names, replace_word, scrub, spellings};

/// Krótszego numeru nie da się odróżnić od zwykłej liczby.
const SHORTEST: usize = 6;

/// Co wiadomo o prywatnych danych tego raportu.
#[derive(Default)]
pub struct Guard<'a> {
    /// Numery seryjne wszystkich podłączonych urządzeń.
    pub serials: &'a [String],
    /// `None`, gdy użytkownik niczego nie dołączył.
    pub receipt: Option<&'a Receipt>,
}

/// Tekst, który wolno zapisać do pliku albo schowka. Powstaje tylko w `check`.
pub struct Checked {
    text: String,
    /// Tyle wierszy trzeba było poprawić.
    pub fixes: usize,
}

impl Checked {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn into_text(self) -> String {
        self.text
    }
}

impl fmt::Debug for Checked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Checked({} bytes)", self.text.len())
    }
}

/// Urządzenie, o którym mówi bieżąca część raportu.
#[derive(Clone, Copy)]
struct Place {
    model: (u16, u16),
    /// Tylko strona producenta, bo w Linuksie kolekcja z nagłówka bywa
    /// klawiaturą tego samego interfejsu.
    usage: Option<(u16, u16)>,
}

pub fn check(text: &str, guard: &Guard) -> Checked {
    let serials = guard.serials.iter().flat_map(|serial| spellings(serial));
    let secrets: Vec<_> = serials.chain(names().flat_map(spellings)).collect();
    let mut place = None;
    let mut recording = false;
    let mut fixes = 0;
    let mut result = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (body, end) = match line.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (line, ""),
        };
        if body.starts_with('[') || body.starts_with("traffic ") {
            place = place_in(body);
            recording = recording_header(body);
        }
        let fixed = match is_report(body) {
            true => report(body, place, guard, &secrets),
            false if recording && (body.starts_with('[') || marker(body)) => None,
            false => words(body, guard.serials, &secrets),
        };
        if let Some(fixed) = fixed {
            fixes += 1;
            result += &fixed;
        } else {
            result += body;
        }
        result += end;
    }
    Checked {
        text: result,
        fixes,
    }
}

/// W zapisie do odtwarzania licznik albo nazwa interfejsu może być
/// identyczna z krótkim numerem seryjnym. Nie zwalniamy z kontroli
/// dowolnych wierszy o tym samym prefiksie, zwłaszcza opisów kroków.
fn recording_header(line: &str) -> bool {
    let Some(header) = line
        .strip_prefix("[recording ")
        .and_then(|s| s.strip_suffix(']'))
    else {
        return false;
    };
    let mut fields = header.split(' ');
    let (Some(model), Some(place), Some("usbmon" | "usbpcap" | "mixed")) =
        (fields.next(), fields.next(), fields.next())
    else {
        return false;
    };
    let interface = place
        .strip_prefix("if")
        .is_some_and(|n| n.parse::<u8>().is_ok());
    let endpoint = place
        .strip_prefix("ep")
        .is_some_and(|n| n.len() == 2 && u8::from_str_radix(n, 16).is_ok());
    model.len() == 9
        && pair(model).is_some()
        && (interface || endpoint)
        && match fields.next() {
            None => true,
            Some("unit") => {
                fields.next().is_some_and(|n| n.parse::<u32>().is_ok()) && fields.next().is_none()
            }
            _ => false,
        }
}

fn marker(line: &str) -> bool {
    if let Some((count, lines)) = line
        .strip_prefix("repeated ")
        .and_then(|s| s.split_once(", lines "))
    {
        return count.parse::<u32>().is_ok() && lines.parse::<u32>().is_ok();
    }
    line.strip_prefix("answers ")
        .and_then(|s| s.split_once('.'))
        .is_some_and(|(seconds, millis)| {
            seconds.parse::<u64>().is_ok()
                && millis.len() == 3
                && millis.bytes().all(|n| n.is_ascii_digit())
        })
}

/// `046D:C08B`, także z numerem egzemplarza po kratce.
fn pair(word: &str) -> Option<(u16, u16)> {
    let word = word.trim_end_matches(']');
    let (a, b) = word.split('#').next()?.split_once(':')?;
    let number = |digits: &str| {
        let is_number = digits.len() == 4;
        is_number.then(|| u16::from_str_radix(digits, 16).ok())?
    };
    Some((number(a)?, number(b)?))
}

fn place_in(header: &str) -> Option<Place> {
    let mut pairs = header.split_whitespace().filter_map(pair);
    Some(Place {
        model: pairs.next()?,
        usage: pairs.next().filter(|(page, _)| *page >= 0xff00),
    })
}

const KINDS: [Kind; 4] = [Kind::Write, Kind::SetFeature, Kind::GetFeature, Kind::Read];

/// Wiersz, który zaczyna się tak jak raport HID: czas, kierunek i czas trwania.
fn is_report(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let is_number = |word: Option<&str>| word.is_some_and(|word| word.parse::<f64>().is_ok());
    is_number(words.next())
        && words
            .next()
            .is_some_and(|word| KINDS.iter().any(|kind| kind.symbol() == word))
        && is_number(words.next())
}

/// Poprawiony wiersz raportu HID. `None`, gdy jest w porządku.
fn report(line: &str, place: Option<Place>, guard: &Guard, secrets: &[Vec<u8>]) -> Option<String> {
    let head: Vec<_> = line.split_whitespace().take(3).collect();
    let head = head.join(" ");
    let Some(mut op) = Op::parse(line) else {
        return Some(format!("{head} ?0 :{}", Reason::Unrecognised.code()));
    };
    let allowed = allowed(&op, place, guard);
    let mut is_fixed = allowed < op.data.len();
    if is_fixed {
        op.data.truncate(allowed);
        op.masked.retain(|range| range.end <= allowed);
        op.hidden = op.length - allowed as u32;
        op.reason = op.reason.or(Some(Reason::Unrecognised));
    }
    let found = known(&op.data, secrets);
    if !found.is_empty() {
        op.mask(&found);
        op.reason = op.reason.or(Some(Reason::Serial));
        is_fixed = true;
    }
    if let Outcome::Failed(why) = &mut op.outcome
        && let Some(clean) = words(why, guard.serials, secrets)
    {
        *why = clean;
        is_fixed = true;
    }
    is_fixed.then(|| format!("{head} {}", op.body()))
}

/// Tyle bajtów tego raportu wolno zostawić.
fn allowed(op: &Op, place: Option<Place>, guard: &Guard) -> usize {
    let all = op.data.len();
    // Polecenie zaczyna się od numeru raportu. Odczyt niekoniecznie: bez numeru
    // to już treść, np. klawisz Shift.
    let has_number = op.kind != Kind::Read || op.hidden > 0 || op.outcome != Outcome::Done;
    let number = usize::from(has_number).min(all);
    match op.reason {
        _ if all <= number => all,
        // Wiersz z tym kodem jest w raporcie tylko za zgodą.
        Some(Reason::Unrecognised) if guard.receipt.is_some_and(|r| r.allows(op)) => all,
        Some(Reason::Unrecognised) => number,
        Some(
            Reason::Input
            | Reason::NoRequest
            | Reason::Undescribed
            | Reason::Locks
            | Reason::Stream
            | Reason::Typing
            | Reason::Picture
            | Reason::OtherDevice
            | Reason::Cut
            | Reason::Sound
            | Reason::Transfer
            | Reason::Unmapped
            | Reason::Memory,
        ) => number,
        // Własna klatka świateł: numer raportu i polecenie.
        Some(Reason::Lights) if op.hidden > 0 && all <= 2 => all,
        _ => {
            let protocols = place.into_iter().flat_map(protocols);
            // Bez znanej kolekcji pasuje czasem kilka wpisów, a wybrał `Judge`.
            let shown = protocols.filter_map(|protocol| explained(protocol, op));
            shown.max().unwrap_or(number).min(all)
        }
    }
}

fn protocols(place: Place) -> impl Iterator<Item = &'static Protocol> {
    TABLE.iter().copied().filter(move |protocol| {
        let usages = place.usage.as_slice();
        let trust = protocol.trust(place.model, usages);
        trust.is_some_and(|trust| trust != Trust::Elsewhere)
    })
}

/// Ile bajtów pozwala pokazać ten protokół. `None`, gdy to nie on.
fn explained(protocol: &Protocol, op: &Op) -> Option<usize> {
    let data = op.report();
    let view = View {
        data: &data,
        // `hidapi` nie podaje zera w miejscu numeru, którego raport nie ma.
        has_id: op.kind != Kind::Read || protocol.ids != [0],
        is_whole: op.hidden == 0 && op.masked.is_empty(),
    };
    let is_sent = matches!(op.kind, Kind::Write | Kind::SetFeature);
    let length = data.len() + usize::from(!view.has_id);
    // Taki wpis pasuje do każdego producenta, więc musi zgadzać się wszystko.
    let is_any = matches!(protocol.models, Models::Any);
    if (is_sent || is_any) && protocol.length.is_some_and(|known| known != length) {
        return None;
    }
    if is_sent && !protocol.takes(op.kind, &view) || !is_sent && !protocol.replies_by(op.kind) {
        return None;
    }
    // Funkcji HID++ nie znamy, a odpowiedź nie zawsze powtarza całe polecenie.
    // Takich reguł tu nie sprawdzamy, bo zrobił to już `Judge`.
    let is_echoed = |at| {
        let mut echo = protocol.answers.iter().flat_map(|answer| answer.echo);
        echo.any(|echo| (echo.ask, echo.reply, echo.plus) == (at, at, 0))
    };
    let can_tell = |test: &Test| match test {
        Test::Feature(_) | Test::Unmapped => false,
        _ if is_sent || protocol.is_direct => true,
        Test::Inside(span, ..) | Test::Touches(span, ..) => {
            is_echoed(span.address) && is_echoed(span.address + 1)
        }
        test => test.place().is_some_and(is_echoed),
    };
    let mut rules = protocol.rules.iter();
    let rule = rules.find(|rule| {
        let mut tests = rule.when.iter();
        tests.all(|test| can_tell(test) && test.holds(op.kind, &view, Function::None))
    });
    let is_mapped = protocol.index.is_some();
    let treat = match (rule, is_sent) {
        (Some(rule), true) => rule.ask,
        (Some(rule), false) => rule.reply,
        (None, true) if !is_mapped => protocol.otherwise,
        (None, false) if is_any => return None,
        (None, _) => return Some(op.data.len()),
    };
    match treat {
        // Odpowiedź mogła dotyczyć innego polecenia niż to z reguły.
        Treat::Offer if !is_sent => return Some(op.data.len()),
        Treat::Offer | Treat::Drop(_) => return Some(0),
        _ => {}
    }
    let extent = treat.extent(protocol.sum, &view);
    let hidden = extent.masked.into_iter();
    let mut hidden = hidden.flat_map(|range| view.place(range.start)..view.place(range.end));
    let missed = hidden.find(|&at| at < op.data.len() && !op.is_masked(at));
    Some(missed.unwrap_or_else(|| view.place(extent.shown)))
}

/// Zwykły tekst bez nazw, numerów seryjnych i ich zapisu liczbami.
fn words(line: &str, serials: &[String], secrets: &[Vec<u8>]) -> Option<String> {
    let mut text = scrub(line);
    for serial in serials.iter().map(|serial| serial.trim()) {
        if serial.bytes().any(|byte| byte != b'0') {
            text = if serial.len() < SHORTEST {
                replace_word(&text, serial, "**")
            } else {
                without(&text, serial)
            };
        }
    }
    for radix in [16, 10] {
        let mut hits: Vec<Range<usize>> = Vec::new();
        for run in numbers(&text, radix) {
            let bytes: Vec<u8> = run.iter().map(|(_, byte)| *byte).collect();
            for range in known(&bytes, secrets) {
                hits.push(run[range.start].0.start..run[range.end - 1].0.end);
            }
        }
        for hit in hits.into_iter().rev() {
            text.replace_range(hit, "**");
        }
    }
    (text != line).then_some(text)
}

fn without(text: &str, serial: &str) -> String {
    let (lower, wanted) = (text.to_ascii_lowercase(), serial.to_ascii_lowercase());
    let mut result = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(found) = lower[at..].find(&wanted) {
        result += &text[at..at + found];
        result += "**";
        at += found + wanted.len();
    }
    result + &text[at..]
}

/// Ciągi liczb od 0 do 255: `53 4E`, `534e`, `0x53, 0x4e` albo `[83, 78]`.
fn numbers(text: &str, radix: u32) -> Vec<Vec<(Range<usize>, u8)>> {
    let mut runs = vec![Vec::new()];
    let mut at = 0;
    while let Some(start) = text[at..].find(|c: char| c.is_alphanumeric()) {
        let start = at + start;
        let word = &text[start..];
        let end = word.find(|c: char| !c.is_alphanumeric());
        let word = &word[..end.unwrap_or(word.len())];
        at = start + word.len();
        let marked = word.strip_prefix("0x").filter(|_| radix == 16);
        let digits = marked.unwrap_or(word);
        let start = at - digits.len();
        let last = runs.last_mut().expect("never empty");
        let is_hex =
            digits.len().is_multiple_of(2) && digits.bytes().all(|b| b.is_ascii_hexdigit());
        if let Some(byte) = marked.and_then(|digits| u8::from_str_radix(digits, 16).ok()) {
            last.push((start..at, byte));
        } else if radix == 16 && is_hex && !digits.is_empty() {
            for n in (0..digits.len()).step_by(2) {
                let byte = u8::from_str_radix(&digits[n..n + 2], 16).unwrap_or_default();
                last.push((start + n..start + n + 2, byte));
            }
        } else if let Some(byte) = digits.parse().ok().filter(|_| radix == 10) {
            last.push((start..at, byte));
        } else if !last.is_empty() {
            runs.push(Vec::new());
        }
    }
    runs
}
