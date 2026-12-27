//! Ustawienia urządzeń (plik obok programu).
//!
//! Zapisujemy tylko to, czego urządzenie samo nie pamięta albo nie potrafi
//! podać. Wyciszenie, charakterystykę czy odsłuch panel zawsze odczytuje.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use ngine_core::lights::Look;

use crate::devices::{Kind, Model};
use crate::memory::Notes;
use crate::migration::{self, OldLights};
use crate::protocol::Motion;

/// Rozdzielczości i częstotliwości, które rozumieją myszy.
pub const DPI: RangeInclusive<u16> = 200..=26000;
pub const RATES: [u16; 4] = [125, 250, 500, 1000];

/// Przedrostek wartości z `Notes`, na przykład `kept.Colour(1)=16711680`.
const KEPT: &str = "kept.";

/// Panel w NGineHub i samodzielny HyperNGine używają tych samych ustawień.
fn sibling(name: &str) -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name(name))
}

/// Ustawienia jednego urządzenia. Resztę pamięta ono samo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// `None`: mysz trzyma się własnych ustawień.
    pub motion: Option<Motion>,
}

/// Dla sprzętu bez numeru seryjnego system wiąże identyfikator z portem.
/// Starsze pliki mają samą nazwę modelu, bez skrótu identyfikatora USB.
pub fn profile_key(model: &Model, instance: &str) -> String {
    if model.has_microphone() || instance.is_empty() {
        model.name.to_owned()
    } else {
        format!("{}@{instance}", model.name)
    }
}

/// Zawartość pliku: ustawienia według modelu i sztuki.
#[derive(Debug, Default, PartialEq)]
pub struct Saved {
    devices: BTreeMap<String, Settings>,
    /// Światła, które czekają na przeniesienie do `lights.json`.
    old_lights: BTreeMap<String, OldLights>,
    /// Do wersji 0.3 plik opisywał jedno podświetlenie, wspólne dla mikrofonów.
    old_microphones: OldLights,
    notes: BTreeMap<String, Notes>,
}

impl Saved {
    #[cfg(test)]
    pub fn get(&self, model: &Model) -> Settings {
        self.profile(model, model.name)
    }

    pub fn profile(&self, model: &Model, key: &str) -> Settings {
        let own = self.devices.get(key);
        let saved = own.or_else(|| self.devices.get(model.name));
        Settings {
            motion: saved
                .and_then(|settings| settings.motion)
                .filter(|motion| motion.valid_for(model)),
        }
    }

    /// Wygląd z czasów, gdy światła trzymał ten plik.
    pub fn old_look(&self, model: &Model, key: &str) -> Option<Look> {
        let shared = (model.kind == Kind::Microphone).then_some(&self.old_microphones);
        let old = self
            .old_lights
            .get(key)
            .or_else(|| self.old_lights.get(model.name))
            .or(shared)?;
        migration::look(old, model)
    }

    /// Wpis wspólny dla modelu zostaje, bo może czekać na drugą sztukę.
    pub fn forget_old_look(&mut self, key: &str) {
        self.old_lights.remove(key);
    }

    pub fn set(&mut self, key: &str, settings: Settings) {
        self.devices.insert(key.into(), settings);
    }

    pub fn notes(&self, key: &str) -> Notes {
        self.notes.get(key).cloned().unwrap_or_default()
    }

    pub fn note(&mut self, key: &str, newer: Notes) {
        self.notes.entry(key.into()).or_default().merge(newer);
    }
}

pub fn load() -> Saved {
    sibling("hyperngine.ini")
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|text| parse(&text))
        .unwrap_or_default()
}

pub fn save(saved: &Saved) {
    if let Some(path) = sibling("hyperngine.ini")
        && let Err(error) = replace(&path, format(saved).as_bytes())
    {
        ngine_core::trace::error("hyper settings", format_args!("not saved: {error}"));
    }
}

/// Stary plik pozostaje czytelny również po przerwaniu zapisu.
fn replace(path: &Path, contents: &[u8]) -> io::Result<()> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let written = file.write_all(contents);
    drop(file);
    let result = written.and_then(|_| ngine_core::atomic_file::replace(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn format(saved: &Saved) -> String {
    let mut text = format_lines(&saved.old_microphones);
    for (name, settings) in &saved.devices {
        text += &format!("\n[{name}]\n");
        if let Some(motion) = settings.motion {
            text += &format!("dpi={}\nrate={}\n", motion.dpi, motion.rate);
        }
        if let Some(lights) = saved.old_lights.get(name) {
            text += &format_lines(lights);
        }
        for (setting, value) in saved.notes.get(name).iter().flat_map(|n| n.entries()) {
            text += &format!("{KEPT}{setting}={value}\n");
        }
    }
    text
}

fn format_lines(lines: &OldLights) -> String {
    lines
        .iter()
        .map(|(key, value)| format!("{key}={value}\n"))
        .collect()
}

pub fn parse(text: &str) -> Saved {
    let mut saved = Saved::default();
    let mut section: Option<&str> = None;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = Some(name);
            saved.devices.entry(name.into()).or_default();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if migration::KEYS.contains(&key) {
            let lights = match section {
                Some(name) => saved.old_lights.entry(name.into()).or_default(),
                None => &mut saved.old_microphones,
            };
            lights.insert(key.into(), value.into());
        } else if let Some(name) = section {
            if let (Some(setting), Ok(value)) = (key.strip_prefix(KEPT), value.parse()) {
                let notes = saved.notes.entry(name.into()).or_default();
                notes.load(setting, value);
            } else {
                read(saved.devices.entry(name.into()).or_default(), key, value);
            }
        }
    }
    saved
}

fn read(settings: &mut Settings, key: &str, value: &str) {
    match key {
        "dpi" => {
            let dpi = value.parse().ok().filter(|dpi| DPI.contains(dpi));
            settings.motion = dpi.map(|dpi| Motion { dpi, rate: 1000 });
        }
        "rate" => {
            let rate = value.parse().ok().filter(|rate| RATES.contains(rate));
            if let (Some(motion), Some(rate)) = (&mut settings.motion, rate) {
                motion.rate = rate;
            }
        }
        _ => {}
    }
}

pub const STARTUP: ngine_core::startup::Startup =
    ngine_core::startup::Startup::new("HyperNGine", "hyperngine.exe", " --tray");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::MODELS;
    use crate::protocol::named;
    use ngine_core::config::Effect;

    #[test]
    fn identical_mice_inherit_old_settings_then_keep_separate_profiles() {
        let model = named("Pulsefire Haste 2");
        let a = profile_key(model, "1234");
        let b = profile_key(model, "5678");
        let mut saved = parse("[Pulsefire Haste 2]\nmode=solid\ncolor=ff0000\ndpi=800\n");
        let second = saved.profile(model, &b);
        assert_eq!(saved.profile(model, &a), second);
        let first = Settings {
            motion: Some(Motion {
                dpi: 1600,
                rate: 500,
            }),
        };
        saved.set(&a, first);
        let restored = parse(&format(&saved));
        assert_eq!(restored.profile(model, &a), first);
        assert_eq!(restored.profile(model, &b), second);
        assert_ne!(first, second);
    }

    #[test]
    fn old_lights_wait_in_the_file_until_their_device_takes_them() {
        let mouse = named("Pulsefire Haste 2");
        let (own, other) = (profile_key(mouse, "a"), profile_key(mouse, "b"));
        let text = format!("[{}]\nmode=desk\n[{own}]\nmode=wave\ndpi=800\n", mouse.name);
        let mut saved = parse(&text);
        let effect = |saved: &Saved, key| saved.old_look(mouse, key).map(|l| l.lighting.effect);
        assert_eq!(effect(&saved, &own), Some(Effect::Wave));
        assert_eq!(effect(&saved, &other), Some(Effect::Desk));
        assert_eq!(parse(&format(&saved)), saved);
        saved.forget_old_look(&own);
        let restored = parse(&format(&saved));
        assert!(!restored.old_lights.contains_key(&own));
        assert_eq!(restored.profile(mouse, &own).motion.unwrap().dpi, 800);
        // Druga sztuka nadal może odziedziczyć światło modelu.
        assert_eq!(effect(&restored, &other), Some(Effect::Desk));
    }

    #[test]
    fn a_device_that_chose_its_own_light_does_not_inherit_the_shared_one() {
        let saved = parse("mode=solid\n[DuoCast]\nmode=device\n");
        assert_eq!(saved.old_look(named("DuoCast"), "DuoCast"), None);
        assert!(saved.old_look(named("QuadCast 2"), "QuadCast 2").is_some());
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let mut saved = Saved::default();
        let motion = Some(Motion {
            dpi: 1650,
            rate: 500,
        });
        saved.set("Mysz 0", Settings::default());
        saved.set("Mysz 1", Settings { motion });
        let mut notes = Notes::default();
        notes.load("Colour(1)", 0xFF8000);
        saved.note("Mysz 0", notes);
        assert_eq!(parse(&format(&saved)), saved);
    }

    #[test]
    fn old_shared_light_applies_to_microphones_only() {
        let saved = parse("last=QuadCast 2\nmode=solid\nbrightness=0.01\nspeed=0.63\n");
        let light = saved.old_look(named("QuadCast 2"), "QuadCast 2").unwrap();
        assert_eq!(light.lighting.brightness, 0.01);
        assert_eq!(saved.old_look(named("Pulsefire Haste 2"), "x"), None);
        assert!(!format(&saved).contains("last"));
        assert_eq!(parse("last=QuadCast 2\n"), Saved::default());
    }

    #[test]
    fn ini_cannot_exceed_sensor_limits() {
        let saved = parse(
            "[Pulsefire FPS Pro]\ndpi=26000\n[Pulsefire Haste 2 Core Wireless]\ndpi=16000\n[Pulsefire Haste 2]\ndpi=26000\n",
        );
        for model in MODELS.iter().filter(|m| m.name == "Pulsefire FPS Pro") {
            assert_eq!(saved.get(model).motion, None);
        }
        assert_eq!(
            saved.get(named("Pulsefire Haste 2 Core Wireless")).motion,
            None
        );
        assert_eq!(
            saved.get(named("Pulsefire Haste 2")).motion.unwrap().dpi,
            26000
        );
    }

    #[test]
    fn replacing_an_existing_file_keeps_the_old_data_on_error() {
        let path = std::env::temp_dir().join(format!("hyperngine-{}.ini", std::process::id()));
        replace(&path, b"one").unwrap();
        replace(&path, b"two").unwrap();
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        let occupied = fs::File::create_new(&temp).unwrap();
        assert!(replace(&path, b"three").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"two");
        drop(occupied);
        fs::remove_file(temp).unwrap();
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn damaged_file_falls_back_to_defaults() {
        let text = "[SoloCast]\nmode=disco\nbrightness=7\nspeed=NaN\ncolor=1234567\n\
                    dpi=9\nrate=3\nśmieci";
        let saved = parse(text);
        assert_eq!(saved.devices["SoloCast"], Settings::default());
        assert_eq!(saved.old_look(named("SoloCast"), "SoloCast"), None);
    }
}
