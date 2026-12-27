//! Spis wszystkich kolekcji HID w komputerze, także nieznanych modeli. Bez
//! wysyłania czegokolwiek: długości i numery raportów podaje system.

use std::collections::HashSet;

use hidapi::HidApi;

use super::with_api;
use crate::adapters::usb_instance_for_hid;

/// Długości w bajtach razem z numerem raportu. Zero, gdy system ich nie podaje.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub input: u16,
    pub output: u16,
    pub feature: u16,
    /// Rodzaj (`i`, `o` albo `f`) i numer raportu.
    pub reports: Vec<(char, u8)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Interface {
    /// Tylko do ponownego odczytu. Zawiera numer egzemplarza, więc nigdy nie
    /// trafia do raportu.
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    /// Klucz egzemplarza USB. `None` dla Bluetooth i urządzeń wirtualnych.
    pub instance: Option<String>,
    pub maker: String,
    pub product: String,
    /// Numer wersji, często równy wersji oprogramowania urządzenia.
    pub release: u16,
    pub number: i32,
    pub usage_page: u16,
    pub usage: u16,
    pub shape: Shape,
    /// Pełny opis raportów. Pusty, dopóki nie wczyta go `describe`.
    pub descriptor: Vec<u8>,
}

/// Trwa do kilkuset milisekund, więc nigdy w wątku okna.
pub fn survey() -> Vec<Interface> {
    let list = |api: &HidApi| Ok(api.device_list().cloned().collect::<Vec<_>>());
    let mut found: Vec<Interface> = with_api(true, list)
        .unwrap_or_default()
        .iter()
        .map(|info| {
            let text = |value: Option<&str>| value.unwrap_or_default().trim().to_owned();
            let path = info.path().to_str().unwrap_or_default();
            Interface {
                path: path.to_owned(),
                vid: info.vendor_id(),
                pid: info.product_id(),
                instance: usb_instance_for_hid(path),
                maker: text(info.manufacturer_string()),
                product: text(info.product_string()),
                release: info.release_number(),
                number: info.interface_number(),
                usage_page: info.usage_page(),
                usage: info.usage(),
                shape: super::shape(path).unwrap_or_default(),
                descriptor: Vec::new(),
            }
        })
        .collect();
    found.sort_by(|a, b| {
        let key = |i: &Interface| {
            (
                i.vid,
                i.pid,
                i.instance.clone(),
                i.number,
                i.usage_page,
                i.usage,
            )
        };
        key(a).cmp(&key(b))
    });
    found
}

/// Dopisuje pełne opisy raportów. Potrzebuje ich tylko raport o problemie, więc
/// zwykły spis ich nie czyta. Niczego nie wysyła i nie zostawia śladu
/// w dzienniku, a urządzenie, którego nie da się otworzyć, zostaje bez opisu.
///
/// W Linuksie kilka kolekcji ma wspólną ścieżkę. Opis dostaje pierwsza z nich.
pub fn describe(interfaces: &mut [Interface]) {
    fill(interfaces, |interface| {
        // Linux mógł tymczasem oddać tę ścieżkę innemu urządzeniu.
        let is_same = usb_instance_for_hid(&interface.path) == interface.instance;
        is_same.then(|| super::descriptor(&interface.path))?
    });
}

fn fill(interfaces: &mut [Interface], read: impl Fn(&Interface) -> Option<Vec<u8>>) {
    let known = interfaces.iter().filter(|one| !one.descriptor.is_empty());
    let mut done: HashSet<_> = known.map(|one| one.path.clone()).collect();
    for interface in interfaces {
        if !interface.path.is_empty() && done.insert(interface.path.clone()) {
            interface.descriptor = read(interface).unwrap_or_default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collections_that_share_a_path_are_described_once() {
        let at = |path: &str| Interface {
            path: path.into(),
            ..Interface::default()
        };
        let mut found = [at("a"), at("a"), at("b"), at("")];
        let reads = std::cell::Cell::new(0);
        let read = |one: &Interface| {
            reads.set(reads.get() + 1);
            (one.path == "a").then(|| vec![1])
        };
        fill(&mut found, read);
        let lengths = found.each_ref().map(|one| one.descriptor.len());
        assert_eq!((lengths, reads.get()), ([1, 0, 0, 0], 2));
        // Ponowny odczyt pyta tylko o to, czego brakuje.
        fill(&mut found, read);
        assert_eq!(reads.get(), 3);
    }
}
