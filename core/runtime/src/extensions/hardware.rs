//! Urządzenia opisane samym plikiem. Paczka podaje numer USB, protokół i cechy
//! modelu, a rozmawia z nimi kod huba. Własnych bajtów wysłać nie może.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, PoisonError},
};

use serde::Deserialize;

use super::contract::{identifier, label};
use crate::{
    adapters::UsbDescription,
    device::{Connection, MouseButton},
    protocols::{
        compx::{self, CompxMouse},
        sonix::{self, Layout, SonixKeyboard},
    },
};

const MAX_MODELS: usize = 64;
const MAX_IDS: usize = 16;
/// Tyle rekordów przycisków mieści pamięć myszy Compx.
const BUTTONS: u8 = 16;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    name: String,
    usb: Vec<Usb>,
    protocol: Protocol,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Usb {
    vid: String,
    pid: String,
    /// Dokładne nazwy produktu. Bez nich wystarcza sam numer.
    #[serde(default)]
    names: Vec<String>,
    #[serde(default)]
    receiver: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Protocol {
    Sonix {
        layout: Keys,
        /// Najgłębszy punkt zadziałania w milimetrach.
        magnetic: Option<f32>,
        #[serde(default)]
        white_only: bool,
        #[serde(default = "five")]
        light_levels: u32,
        #[serde(default)]
        key_delay: bool,
    },
    Compx {
        cid: u8,
        mids: Vec<u8>,
        transport: Transport,
        highest_dpi: u32,
        dpi_stages: u8,
        highest_rate: u32,
        #[serde(default)]
        main_lighting: bool,
        #[serde(default)]
        buttons: BTreeMap<String, u8>,
    },
    /// Nazwa i rysunek. Nic nie jest wysyłane.
    Recognised { kind: String },
}

fn five() -> u32 {
    5
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Transport {
    Feature,
    Output,
}

#[derive(Clone, Copy, Debug, Deserialize)]
enum Keys {
    #[serde(rename = "65")]
    P65,
    #[serde(rename = "65-iso")]
    P65Iso,
    #[serde(rename = "65-home")]
    P65Home,
    #[serde(rename = "65-home-iso")]
    P65HomeIso,
    #[serde(rename = "75")]
    P75,
    #[serde(rename = "75-iso")]
    P75Iso,
    #[serde(rename = "81")]
    K81,
    #[serde(rename = "85")]
    K85,
    #[serde(rename = "tkl")]
    Tkl,
    #[serde(rename = "tkl-iso")]
    TklIso,
    #[serde(rename = "full")]
    Full,
    #[serde(rename = "full-iso")]
    FullIso,
}

impl Keys {
    fn layout(self) -> Layout {
        match self {
            Self::P65 => Layout::PERCENT_65,
            Self::P65Iso => Layout::PERCENT_65_ISO,
            Self::P65Home => Layout::PERCENT_65_HOME,
            Self::P65HomeIso => Layout::PERCENT_65_HOME_ISO,
            Self::P75 => Layout::PERCENT_75,
            Self::P75Iso => Layout::PERCENT_75_ISO,
            Self::K81 => Layout::KEYS_81,
            Self::K85 => Layout::KEYS_85,
            Self::Tkl => Layout::TKL,
            Self::TklIso => Layout::TKL_ISO,
            Self::Full => Layout::FULL,
            Self::FullIso => Layout::FULL_ISO,
        }
    }
}

/// Jeden numer USB z paczki, gotowy do porównania z podłączonym sprzętem.
#[derive(Debug)]
pub struct Known {
    vid: u16,
    pid: u16,
    names: &'static [&'static str],
    pub name: String,
    pub kind: String,
    link: Link,
}

#[derive(Debug)]
enum Link {
    Sonix(&'static sonix::Model),
    Compx(&'static [compx::Model]),
    Recognised,
}

impl Known {
    pub fn matches(&self, device: &UsbDescription) -> bool {
        (device.usb.vid, device.usb.pid) == (self.vid, self.pid)
            && (self.names.is_empty() || self.names.contains(&device.product.trim()))
    }

    pub fn connect(&self, instance: &str) -> Option<Arc<dyn Connection>> {
        let id = instance.to_owned();
        Some(match self.link {
            Link::Sonix(model) => Arc::new(SonixKeyboard::new(model, id)),
            Link::Compx(models) => Arc::new(CompxMouse::new(models, self.vid, self.pid, id)),
            Link::Recognised => return None,
        })
    }

    /// Czy pytać o baterię w tle.
    pub fn has_battery(&self) -> bool {
        match self.link {
            Link::Sonix(model) => model.link == sonix::Link::Receiver,
            Link::Compx(_) => true,
            Link::Recognised => false,
        }
    }
}

fn hex(text: &str) -> Option<u16> {
    let plain = text.len() == 4 && text.bytes().all(|b| b.is_ascii_hexdigit());
    plain.then(|| u16::from_str_radix(text, 16).ok()).flatten()
}

impl Entry {
    fn valid(&self) -> bool {
        let named = |usb: &Usb| usb.names.len() <= MAX_IDS && usb.names.iter().all(|n| label(n));
        let ids = (1..=MAX_IDS).contains(&self.usb.len())
            && self.usb.iter().all(|usb| {
                hex(&usb.vid).is_some_and(|vid| vid != 0) && hex(&usb.pid).is_some() && named(usb)
            });
        let protocol = match &self.protocol {
            // Numer Sonix dzielą dziesiątki klawiatur, więc nazwa jest konieczna.
            Protocol::Sonix {
                magnetic,
                light_levels,
                ..
            } => {
                self.usb.iter().all(|usb| !usb.names.is_empty())
                    && magnetic.is_none_or(|depth| (1.0..=4.0).contains(&depth))
                    && (1..=10).contains(light_levels)
            }
            Protocol::Compx {
                mids,
                highest_dpi,
                dpi_stages,
                highest_rate,
                buttons,
                ..
            } => {
                let slots: BTreeSet<_> = buttons.values().collect();
                (1..=32).contains(&mids.len())
                    && (1000..=60_000).contains(highest_dpi)
                    && highest_dpi % 50 == 0
                    && (1..=8).contains(dpi_stages)
                    && matches!(highest_rate, 1000 | 2000 | 4000 | 8000)
                    && slots.len() == buttons.len()
                    && buttons
                        .iter()
                        .all(|(name, at)| *at < BUTTONS && MouseButton::from_name(name).is_some())
            }
            Protocol::Recognised { kind } => identifier(kind),
        };
        label(&self.name) && ids && protocol
    }

    fn known(&self) -> impl Iterator<Item = Known> + '_ {
        let name: &'static str = self.name.clone().leak();
        let family = match &self.protocol {
            Protocol::Compx {
                cid,
                mids,
                transport,
                highest_dpi,
                dpi_stages,
                highest_rate,
                main_lighting,
                buttons,
            } => {
                let named = buttons
                    .iter()
                    .filter_map(|(name, at)| Some((MouseButton::from_name(name)?, *at)));
                let model = compx::Model {
                    name,
                    cid: *cid,
                    mids: mids.clone().leak(),
                    transport: match transport {
                        Transport::Feature => compx::Transport::Feature,
                        Transport::Output => compx::Transport::Output,
                    },
                    highest_dpi: *highest_dpi,
                    dpi_stages: *dpi_stages,
                    highest_rate: *highest_rate,
                    main_lighting: *main_lighting,
                    buttons: named.collect::<Vec<_>>().leak(),
                };
                &*vec![model].leak()
            }
            _ => &[],
        };
        self.usb.iter().filter_map(move |usb| {
            let (vid, pid) = (hex(&usb.vid)?, hex(&usb.pid)?);
            let names = usb.names.iter().map(|name| &*name.clone().leak());
            let names: &'static [&'static str] = names.collect::<Vec<_>>().leak();
            let (kind, link) = match &self.protocol {
                Protocol::Sonix {
                    layout,
                    magnetic,
                    white_only,
                    light_levels,
                    key_delay,
                } => {
                    let model = sonix::Model {
                        name,
                        vid,
                        pid,
                        usb_names: names,
                        layout: layout.layout(),
                        link: if usb.receiver {
                            sonix::Link::Receiver
                        } else {
                            sonix::Link::Cable
                        },
                        magnetic: magnetic.map(|depth| (depth * 100.0).round() as u32),
                        white_only: *white_only,
                        light_levels: *light_levels,
                        key_delay: *key_delay,
                        ..sonix::Model::KEYBOARD
                    };
                    ("keyboard", Link::Sonix(Box::leak(Box::new(model))))
                }
                Protocol::Compx { .. } => ("mouse", Link::Compx(family)),
                Protocol::Recognised { kind } => (kind.as_str(), Link::Recognised),
            };
            // Po tym dopisku hub poznaje, że kabel i odbiornik to jedna sztuka.
            let suffix = if usb.receiver { " (2.4 GHz)" } else { "" };
            Some(Known {
                vid,
                pid,
                names,
                name: format!("{name}{suffix}"),
                kind: kind.to_owned(),
                link,
            })
        })
    }
}

pub(super) fn valid(entries: &[Entry]) -> bool {
    entries.len() <= MAX_MODELS && entries.iter().all(Entry::valid)
}

/// Protokoły biorą modele ze stałych tablic, więc opis zostaje w pamięci na
/// zawsze. Ta sama paczka powstaje tylko raz, choć skanów jest wiele.
pub(super) fn permanent(digest: &str, entries: &[Entry]) -> &'static [Known] {
    static READY: Mutex<BTreeMap<String, &'static [Known]>> = Mutex::new(BTreeMap::new());
    if entries.is_empty() {
        return &[];
    }
    let mut ready = READY.lock().unwrap_or_else(PoisonError::into_inner);
    ready.entry(digest.to_owned()).or_insert_with(|| {
        let known: Vec<_> = entries.iter().flat_map(Entry::known).collect();
        known.leak()
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::adapters::UsbInstance;

    fn entry(value: Value) -> Option<Entry> {
        serde_json::from_value(value).ok().filter(Entry::valid)
    }

    fn keyboard() -> Value {
        json!({
            "name": "Demo 65",
            "usb": [
                {"vid": "0c45", "pid": "80af", "names": ["Demo 65 ISO"]},
                {"vid": "0c45", "pid": "fefe", "names": ["Demo 2.4G"], "receiver": true}
            ],
            "protocol": {"type": "sonix", "layout": "65-iso", "magnetic": 3.2}
        })
    }

    fn mouse() -> Value {
        json!({
            "name": "Demo Mouse",
            "usb": [{"vid": "3554", "pid": "f50f"}],
            "protocol": {
                "type": "compx", "cid": 6, "mids": [1, 2], "transport": "output",
                "highest_dpi": 26000, "dpi_stages": 4, "highest_rate": 1000,
                "buttons": {"left": 0, "right": 1}
            }
        })
    }

    fn with(mut value: Value, path: &str, new: Value) -> Value {
        *value.pointer_mut(path).unwrap() = new;
        value
    }

    fn usb(vid: u16, pid: u16, product: &str) -> UsbDescription {
        UsbDescription {
            usb: UsbInstance {
                vid,
                pid,
                id: "a".into(),
            },
            product: product.into(),
            serial: String::new(),
        }
    }

    #[test]
    fn a_file_alone_describes_a_keyboard_and_its_receiver() {
        let known: Vec<_> = entry(keyboard()).unwrap().known().collect();
        assert_eq!(known[0].name, "Demo 65");
        assert_eq!(known[1].name, "Demo 65 (2.4 GHz)");
        assert!(known[0].matches(&usb(0x0c45, 0x80af, "Demo 65 ISO")));
        // Ten sam numer ma wiele klawiatur różnych marek.
        assert!(!known[0].matches(&usb(0x0c45, 0x80af, "Inna klawiatura")));
        assert!(!known[0].has_battery() && known[1].has_battery());
        let Link::Sonix(model) = known[0].link else {
            panic!("inny protokół")
        };
        assert_eq!(model.magnetic, Some(320));
        assert_eq!(model.layout, Layout::PERCENT_65_ISO);
        assert!(known[0].connect("a").is_some());
    }

    #[test]
    fn values_outside_the_protocol_are_refused() {
        assert!(entry(mouse()).is_some());
        for (path, bad) in [
            ("/usb/0/vid", json!("3554h")),
            ("/usb/0/pid", json!("+50f")),
            ("/usb", json!([])),
            ("/protocol/mids", json!([])),
            ("/protocol/dpi_stages", json!(9)),
            ("/protocol/highest_dpi", json!(26_001)),
            ("/protocol/highest_rate", json!(16_000)),
            ("/protocol/buttons", json!({"left": 16})),
            ("/protocol/buttons", json!({"left": 1, "right": 1})),
            ("/protocol/buttons", json!({"lewy": 1})),
            ("/protocol/type", json!("raw")),
            ("/name", json!("\u{202e}Demo")),
        ] {
            assert!(entry(with(mouse(), path, bad)).is_none(), "{path}");
        }
        assert!(entry(with(keyboard(), "/protocol/magnetic", json!(9.0))).is_none());
        assert!(entry(with(keyboard(), "/usb/0/names", json!([]))).is_none());
    }

    #[test]
    fn the_same_package_is_kept_in_memory_once() {
        let entries = [entry(mouse()).unwrap()];
        let first = permanent("test-once", &entries);
        assert!(std::ptr::eq(first, permanent("test-once", &entries)));
    }

    #[test]
    fn a_recognised_model_has_no_connection() {
        let known = json!({
            "name": "Demo Pad",
            "usb": [{"vid": "1234", "pid": "0001"}],
            "protocol": {"type": "recognised", "kind": "mousepad"}
        });
        let known: Vec<_> = entry(known).unwrap().known().collect();
        assert_eq!(known[0].kind, "mousepad");
        assert!(known[0].connect("a").is_none());
    }
}
