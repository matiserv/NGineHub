//! Raport trafia do publicznego zgłoszenia, więc usuwamy z niego nazwę
//! użytkownika, komputera i numery seryjne.

use std::ops::Range;
use std::sync::OnceLock;

use super::Op;
use crate::privacy::MASK;

/// Minimalna długość dla wyszukiwania wewnątrz surowych danych binarnych.
const LEAST: usize = 4;

struct Names {
    user: Option<String>,
    computer: Option<String>,
}

/// Nazwa konta i komputera.
pub(crate) fn names() -> impl Iterator<Item = &'static str> {
    let names = found_names();
    [&names.user, &names.computer]
        .into_iter()
        .filter_map(|name| name.as_deref())
}

fn found_names() -> &'static Names {
    static NAMES: OnceLock<Names> = OnceLock::new();
    NAMES.get_or_init(|| {
        let read = |keys: [&str; 2]| {
            let mut found = keys.iter().filter_map(|key| std::env::var(key).ok());
            found.find(|name| !name.trim().is_empty())
        };
        Names {
            user: read(["USERNAME", "USER"]),
            computer: read(["COMPUTERNAME", "HOSTNAME"]),
        }
    })
}

/// Tekst bez danych, które wskazują osobę albo egzemplarz sprzętu.
pub fn scrub(text: &str) -> String {
    let names = found_names();
    clean(text, names.user.as_deref(), names.computer.as_deref())
}

fn clean(text: &str, user: Option<&str>, computer: Option<&str>) -> String {
    let mut text = text.to_owned();
    // Podwójne ukośniki są w tekstach błędów i w JSON-ie.
    for folder in ["\\\\Users\\\\", "\\Users\\", "/Users/", "/home/"] {
        text = replace_after(&text, folder, |c| matches!(c, '\\' | '/' | '"' | '\n'), "~");
    }
    // Ścieżka HID: hid#vid_046d&pid_c08b&mi_01#7&1c2f#{klasa}.
    text = after_model(&text);
    if let Some(user) = user {
        text = replace_word(&text, user, "~");
    }
    if let Some(computer) = computer {
        let alias = if computer.eq_ignore_ascii_case("PC") {
            "~"
        } else {
            "PC"
        };
        text = replace_word(&text, computer, alias);
    }
    text
}

fn position(text: &str, wanted: &str, from: usize) -> Option<usize> {
    // Zamiana wielkości samych liter ASCII nie zmienia długości tekstu.
    let (text, wanted) = (text.to_ascii_lowercase(), wanted.to_ascii_lowercase());
    text.get(from..)?.find(&wanted).map(|at| at + from)
}

/// Zastępuje to, co stoi po znaczniku, aż do znaku końca.
fn replace_after(text: &str, mark: &str, ends: impl Fn(char) -> bool, with: &str) -> String {
    let mut result = String::new();
    let mut at = 0;
    while let Some(found) = position(text, mark, at) {
        let start = found + mark.len();
        let rest = &text[start..];
        let length = rest.find(&ends).unwrap_or(rest.len());
        result += &text[at..start];
        if length > 0 {
            result += with;
        }
        at = start + length;
    }
    result + &text[at..]
}

/// W identyfikatorach Windows po modelu jest numer egzemplarza.
fn after_model(text: &str) -> String {
    let mut result = String::new();
    let mut at = 0;
    while let Some(found) = position(text, "vid_", at) {
        let model = &text[found..];
        let end = model.find(['#', '\\']);
        let Some(end) = end.filter(|end| !model[..*end].contains(char::is_whitespace)) else {
            result += &text[at..found + 4];
            at = found + 4;
            continue;
        };
        let start = found + end + 1;
        let rest = &text[start..];
        let length = rest
            .find(|c: char| c == '#' || c == '"' || c.is_whitespace())
            .unwrap_or(rest.len());
        result += &text[at..start];
        result += "*";
        at = start + length;
    }
    result + &text[at..]
}

pub(crate) fn replace_word(text: &str, word: &str, with: &str) -> String {
    let mut result = String::new();
    let mut at = 0;
    let folded = word.to_lowercase();
    if folded.is_empty() {
        return text.into();
    }
    let chars = word.chars().count();
    for (found, first) in text.char_indices() {
        if found < at || !folded.starts_with(first.to_lowercase().next().unwrap_or(first)) {
            continue;
        }
        let inside = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        if inside(text[..found].chars().next_back()) {
            continue;
        }
        let candidate = &text[found..];
        let length = candidate
            .char_indices()
            .nth(chars)
            .map_or(candidate.len(), |(n, _)| n);
        let end = found + length;
        if inside(text[end..].chars().next()) || candidate[..length].to_lowercase() != folded {
            continue;
        }
        // Znany tekst może być również połową VID:PID lub identyfikatora kolekcji.
        let pair = |s: &str| s.len() == 4 && s.bytes().all(|b| b.is_ascii_hexdigit());
        if pair(word)
            && (text[end..]
                .strip_prefix(':')
                .and_then(|s| s.get(..4))
                .is_some_and(pair)
                || text[..found]
                    .strip_suffix(':')
                    .and_then(|s| s.get(s.len().checked_sub(4)?..))
                    .is_some_and(pair))
        {
            continue;
        }
        result += &text[at..found];
        result += with;
        at = end;
    }
    result + &text[at..]
}

/// Krótszy zapis po dwie cyfry w bajcie wypadałby przypadkiem, tak samo jak
/// numer z prawie samych zer, np. `00000001`.
const LEAST_PACKED: usize = 4;
const LEAST_VALUES: usize = 3;

/// Numer z cyfr szesnastkowych po dwie w bajcie, w obu kolejnościach. Numer
/// o nieparzystej długości dostaje zero na początku albo na końcu.
fn packed(serial: &str) -> Vec<Vec<u8>> {
    let digits = serial.chars().filter(|c| !matches!(c, '-' | ' ' | ':'));
    let digits: Option<Vec<u8>> = digits
        .map(|c| c.to_digit(16).map(|digit| digit as u8))
        .collect();
    let Some(digits) = digits.filter(|digits| digits.len() >= 2 * LEAST_PACKED) else {
        return Vec::new();
    };
    let padded = match digits.len() % 2 {
        0 => vec![digits],
        _ => vec![[&[0], &digits[..]].concat(), [&digits[..], &[0]].concat()],
    };
    let mut found = Vec::new();
    for digits in padded {
        let pairs = digits.as_chunks().0.iter();
        let bytes: Vec<u8> = pairs.map(|[high, low]| high << 4 | low).collect();
        let reversed = bytes.iter().rev().copied().collect();
        found.extend([bytes, reversed]);
    }
    let values = |bytes: &Vec<u8>| bytes.iter().filter(|&&byte| byte != 0).count();
    found.retain(|bytes| values(bytes) >= LEAST_VALUES);
    found
}

/// Numer seryjny tak, jak może stać w raporcie HID: zwykły tekst, UTF-16 i cyfry
/// po dwie w bajcie. Bez ostatniego zera, bo dziennik nie zapisuje zer z końca
/// raportu.
pub(crate) fn spellings(serial: &str) -> Vec<Vec<u8>> {
    let serial = serial.trim();
    if serial.len() < LEAST || serial.bytes().all(|byte| byte == b'0') {
        return Vec::new();
    }
    let mut wide: Vec<_> = serial.encode_utf16().flat_map(u16::to_le_bytes).collect();
    wide.pop_if(|byte| *byte == 0);
    let mut found = vec![serial.as_bytes().to_vec(), wide];
    found.extend(packed(serial));
    found
}

pub(crate) fn known(data: &[u8], secrets: &[Vec<u8>]) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        let mut at = 0;
        while let Some(place) = data.get(at..at + secret.len()) {
            if place.eq_ignore_ascii_case(secret) {
                found.push(at..at + secret.len());
                at += secret.len();
            } else {
                at += 1;
            }
        }
    }
    merged(found)
}

/// Ciągi, które wyglądają na numer seryjny: co najmniej osiem liter, cyfr,
/// `-` albo `_` z rzędu, w tym cztery cyfry i dwa różne znaki. Także w UTF-16,
/// gdzie po każdym znaku stoi zero. Urządzenia oddają taki numer zwykłą
/// odpowiedzią, więc nie zawsze znamy go z opisu USB.
///
/// Kolejne liczby od 30 do 39 (szesnastkowo) wyglądają tak samo.
pub(crate) fn lookalikes(data: &[u8]) -> Vec<Range<usize>> {
    let is_letter = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    let mut found = Vec::new();
    for (step, first) in [(1, 0), (2, 0), (2, 1)] {
        let mut at = first;
        while at < data.len() {
            let letters = || data[at..].iter().step_by(step);
            let run = letters().enumerate().take_while(|(n, byte)| {
                let is_joined = step == 1 || *n == 0 || data[at + n * step - 1] == 0;
                is_joined && is_letter(byte)
            });
            let count = run.count();
            let digits = letters().take(count).filter(|byte| byte.is_ascii_digit());
            let is_varied = letters().take(count).any(|byte| *byte != data[at]);
            if count >= 8 && digits.count() >= 4 && is_varied {
                found.push(at..at + (count - 1) * step + 1);
            }
            at += count.max(1) * step;
        }
    }
    merged(found)
}

/// Zakresy po kolei i bez części wspólnych.
pub(crate) fn merged(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_unstable_by_key(|range| range.start);
    let mut result: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match result.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => result.push(range),
        }
    }
    result
}

impl Op {
    /// Usuwa te bajty na dobre. Zostaje ich miejsce i liczba.
    pub(crate) fn mask(&mut self, ranges: &[Range<usize>]) {
        let end = self.data.len();
        let mut masked = std::mem::take(&mut self.masked);
        for range in ranges {
            let range = range.start.min(end)..range.end.min(end);
            if !range.is_empty() {
                self.data[range.clone()].fill(MASK);
                masked.push(range);
            }
        }
        self.masked = merged(masked);
    }

    pub(crate) fn is_masked(&self, at: usize) -> bool {
        self.masked.iter().any(|range| range.contains(&at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_are_matched_only_as_whole_words() {
        assert_eq!(
            clean("JAN on pcx, Janek", Some("Jan"), Some("PCX")),
            "~ on PC, Janek"
        );
        assert_eq!(clean("ŁÓDŹ on pc", Some("Łódź"), Some("PC")), "~ on ~");
    }

    #[test]
    fn people_and_unit_numbers_are_removed_from_text() {
        let clean = |text| clean(text, Some("jankow"), Some("DOM-PC7"));
        assert_eq!(
            clean(r#"open "C:\Users\Jan Kowalski\AppData\x.json" failed"#),
            r#"open "C:\Users\~\AppData\x.json" failed"#
        );
        assert_eq!(clean(r"C:\\Users\\Jan\\x"), r"C:\\Users\\~\\x");
        assert_eq!(clean("/home/jan/.config"), "/home/~/.config");
        assert_eq!(
            clean(r"\\?\hid#vid_046d&pid_c08b&mi_01#7&1c2f3a&0&0000#{4d1e}"),
            r"\\?\hid#vid_046d&pid_c08b&mi_01#*#{4d1e}"
        );
        assert_eq!(
            clean(r"USB\VID_1038&PID_2202\ABC123 gone"),
            r"USB\VID_1038&PID_2202\* gone"
        );
        assert_eq!(clean("JANKOW on dom-pc7: ok"), "~ on PC: ok");
        assert_eq!(clean("jankowski"), "jankowski");
        assert_eq!(clean("vid_046d only, zażółć"), "vid_046d only, zażółć");
    }

    #[test]
    fn a_serial_number_is_found_in_both_spellings() {
        let mut data = b"\x01SN12AB\x00".to_vec();
        data.extend("sn12ab".encode_utf16().flat_map(u16::to_le_bytes));
        let secrets = spellings("SN12AB");
        assert_eq!(known(&data, &secrets), [1..7, 8..19]);
        // Dziennik ucina zera z końca raportu.
        assert_eq!(known(&data[..19], &secrets), [1..7, 8..19]);
        assert!(spellings("000000").is_empty());
        assert!(spellings("7").is_empty());
    }

    fn only(range: Range<usize>) -> Vec<Range<usize>> {
        std::iter::once(range).collect()
    }

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn serial_numbers_in_replies_are_recognised_by_their_look() {
        // Razer: klasa 00, polecenie 82, a po nim 22 znaki.
        let razer = b"\x00\x02\x1f\x00\x00\x00\x16\x00\x82PM2143H04203655\x00\x00\x00\x00";
        assert_eq!(lookalikes(razer), only(9..24));
        let hidpp = b"\x11\xff\x03\x2a2143LZX4ABC8";
        assert_eq!(lookalikes(hidpp), only(4..16));
        let utf16 = [&[0x06, 0x1a, 0x03][..], &wide("2143-LZ_4"), &[0; 4]].concat();
        assert_eq!(lookalikes(&utf16), only(3..20));
        let odd = [&[0x06, 0x1a][..], &wide("2143-LZ_4")].concat();
        assert_eq!(lookalikes(&odd), only(2..19));
        // Numer, który nie mieści się w raporcie, i ucięte zero z UTF-16.
        assert_eq!(lookalikes(b"\x11\x0121430420"), only(2..10));
        assert_eq!(lookalikes(&odd[..odd.len() - 1]), only(2..19));
    }

    #[test]
    fn names_versions_and_binary_data_are_not_serial_numbers() {
        for data in [
            &b"\x11\xff\x05G502 HERO"[..],
            b"\x00G502HERO",
            b"\x00BlackWidow V4 75%",
            b"\x00v1.04.0723",
            b"\x00MPM 27.03.B0010",
            // Siedem znaków, trzy cyfry, jeden znak.
            b"\x001234567\x00",
            b"\x00ABCDE123\x00",
            b"\x000000000000",
            &wide("G502 HERO"),
            // Dane, które tylko wyglądają na przypadkowe.
            &[
                0x31, 0x32, 0xc4, 0x39, 0x35, 0x07, 0x38, 0x33, 0x9f, 0x41, 0x30,
            ],
            &[0x33, 0x34, 0x35, 0x36, 0x01, 0x37, 0x38, 0x39, 0x30, 0x80],
            &[],
        ] {
            assert!(lookalikes(data).is_empty(), "{data:02X?}");
        }
    }
}
