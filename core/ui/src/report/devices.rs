//! Łączy cztery spisy sprzętu: kolekcje HID, opisy USB, rozpoznania integracji
//! i rozmowy z dziennika. Wspólny jest dla nich klucz egzemplarza USB, którego
//! nigdy nie pokazujemy. W raporcie zastępuje go kolejny numer: `046D:C08B#1`.

use std::collections::BTreeMap;

use ngine_core::adapters::UsbDescription;
use ngine_core::hid::Interface;
use ngine_core::trace;

use super::programs;
use crate::{DetectedDevice, DeviceKind};

/// Rozpoznanie urządzenia przez jedną integrację.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Owner {
    pub id: &'static str,
    pub kind: DeviceKind,
    pub name: String,
    /// `false`, gdy hub oddał urządzenie integracji, która zna je pewniej.
    pub shown: bool,
}

pub(crate) struct Claim {
    pub owner: Owner,
    pub instance: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Unit {
    /// Numery USB i kolejny numer takiego samego modelu. Brak dla części
    /// komputera i lamp sieciowych.
    pub usb: Option<(u16, u16, u32)>,
    /// Pusty dla Bluetooth.
    pub key: String,
    pub product: String,
    pub interfaces: Vec<Interface>,
    pub owners: Vec<Owner>,
    /// Integracja i nazwa modelu, który umiemy tylko nazwać. Bez własnej karty,
    /// bo np. stacja ładująca należy do karty myszy.
    pub known: Option<String>,
    /// `false`, gdy urządzenie zostało już tylko w dzienniku.
    pub connected: bool,
}

impl Unit {
    /// `046D:C08B#1`, a dla części komputera nazwa integracji.
    pub fn mark(&self) -> String {
        match (self.usb, self.owners.first()) {
            (Some((vid, pid, number)), _) => format!("{vid:04X}:{pid:04X}#{number}"),
            (None, Some(owner)) => owner.id.to_owned(),
            (None, None) => String::new(),
        }
    }

    pub fn name(&self) -> &str {
        let owner = self.owners.iter().find(|owner| owner.shown);
        let owner = owner.or(self.owners.first());
        owner.map_or(self.product.as_str(), |owner| owner.name.as_str())
    }

    /// `046D:C08B#1 G502 HERO`
    pub fn title(&self) -> String {
        format!("{} {}", self.mark(), self.name()).trim_end().into()
    }

    pub fn model(&self) -> Option<(u16, u16)> {
        self.usb.map(|(vid, pid, _)| (vid, pid))
    }

    /// Wybór w formularzu ma przetrwać ponowne zebranie danych, a numer mógłby
    /// się zmienić po podłączeniu drugiej takiej samej sztuki.
    pub fn identity(&self) -> String {
        match self.usb {
            Some((vid, pid, _)) => format!("{vid:04X}:{pid:04X}/{}", self.key),
            None => self.title(),
        }
    }

    pub fn is_at(&self, place: &trace::Place) -> bool {
        self.model() == Some((place.vid, place.pid)) && self.key == place.instance
    }
}

/// Klucz egzemplarza USB to skrót z 32 cyfr.
pub(super) fn is_usb_key(word: &str) -> bool {
    word.len() == 32 && word.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Wpis do dziennika. Klucz USB zamieniamy na numer dopiero w raporcie, a adresów
/// lamp sieciowych i miejsc na płycie głównej nie zapisujemy wcale.
pub(crate) fn address(instance: &str, kind: DeviceKind) -> &str {
    let port = instance.split(':').next().unwrap_or_default();
    if is_usb_key(port) {
        instance
    } else {
        kind.id()
    }
}

/// Lampy sieciowe nazwał użytkownik, np. od pokoju. Wystarczy ich rodzaj.
pub(crate) fn public_name(integration: &str, device: &DetectedDevice) -> String {
    // External packages and Windows can supply arbitrary names, including
    // account, room and PC names. The report already identifies VID:PID.
    if matches!(integration, "external-sdk" | "windows-lighting") {
        return device.kind.id().to_owned();
    }
    if integration != "network" {
        return device.name.clone();
    }
    let instance = device.instance.as_deref().unwrap_or_default();
    let family = instance.split_once(':').map_or("", |(family, _)| family);
    format!("{family} light").trim_start().to_owned()
}

/// Sztuki bez klucza stoją za tymi, które go mają.
type Units = BTreeMap<(u16, u16, bool, String), Unit>;

fn unit<'a>(units: &'a mut Units, (vid, pid): (u16, u16), key: &str) -> &'a mut Unit {
    let place = (vid, pid, key.is_empty(), key.to_owned());
    units.entry(place).or_insert_with(|| Unit {
        usb: Some((vid, pid, 0)),
        key: key.to_owned(),
        ..Unit::default()
    })
}

pub(crate) fn arrange(
    survey: Vec<Interface>,
    usb: &[UsbDescription],
    claims: Vec<Claim>,
    places: &[trace::Place],
) -> Vec<Unit> {
    // Urządzenie za odbiornikiem Logitech ma klucz odbiornika i własny numer.
    let port = |claim: &Claim| {
        let instance = claim.instance.as_deref().unwrap_or_default();
        instance
            .strip_prefix("lamp-array/")
            .unwrap_or(instance)
            .split(':')
            .next()
            .unwrap_or_default()
            .to_owned()
    };
    let claimed: Vec<_> = claims.iter().map(port).collect();
    let mut found = Units::new();
    for interface in survey {
        let key = interface.instance.clone().unwrap_or_default();
        let unit = unit(&mut found, (interface.vid, interface.pid), &key);
        unit.connected = true;
        if unit.product.is_empty() {
            unit.product.clone_from(&interface.product);
        }
        unit.interfaces.push(interface);
    }
    for place in places {
        unit(&mut found, (place.vid, place.pid), &place.instance);
    }
    for device in usb {
        let (model, key) = ((device.usb.vid, device.usb.pid), &device.usb.id);
        // Bez HID pokazujemy tylko sprzęt, który nas dotyczy: pendrive ani
        // kamera niczego tu nie wyjaśnią.
        let is_ours = programs::brand_of(model.0, &device.product).is_some();
        let is_listed = found.values().any(|unit| unit.key == *key);
        if is_ours || is_listed || claimed.contains(key) {
            let unit = unit(&mut found, model, key);
            unit.connected = true;
            if !device.product.trim().is_empty() {
                unit.product.clone_from(&device.product);
            }
        }
    }

    let mut units: Vec<_> = found.into_values().collect();
    let mut parts = Vec::new();
    for (claim, key) in claims.into_iter().zip(claimed) {
        let known = units.iter_mut().find(|u| !key.is_empty() && u.key == key);
        match known {
            Some(unit) if unit.owners.contains(&claim.owner) => {}
            Some(unit) => unit.owners.push(claim.owner),
            None => parts.push(Unit {
                owners: vec![claim.owner],
                connected: true,
                ..Unit::default()
            }),
        }
    }
    let mut last = (0, 0, 0);
    for (vid, pid, number) in units.iter_mut().filter_map(|unit| unit.usb.as_mut()) {
        let twins = (last.0, last.1) == (*vid, *pid);
        *number = if twins { last.2 + 1 } else { 1 };
        last = (*vid, *pid, *number);
    }
    units.extend(parts);
    units
}
