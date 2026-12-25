//! Ustawienia urządzeń (plik obok programu) i autostart (rejestr).
//!
//! Zapisujemy tylko to, czego urządzenie samo nie pamięta albo nie potrafi
//! podać. Wyciszenie, charakterystykę czy odsłuch panel zawsze odczytuje.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use crate::devices::{Kind, Model};
use crate::lighting::{Color, Lighting, Mode, Zones};
use crate::memory::Notes;
use crate::protocol::Motion;
use ngine_core::config::Tint;

/// Rozdzielczości i częstotliwości, które rozumieją myszy.
pub const DPI: RangeInclusive<u16> = 200..=26000;
pub const RATES: [u16; 4] = [125, 250, 500, 1000];

/// Przedrostek wartości z `Notes`, na przykład `kept.Colour(1)=16711680`.
const KEPT: &str = "kept.";

/// Panel w NGineHub i samodzielny HyperNgine używają tych samych ustawień.
fn sibling(name: &str) -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name(name))
}

/// Ustawienia jednego urządzenia. Resztę pamięta ono samo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Settings {
    pub lighting: Lighting,
    pub zones: Zones,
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
    /// Do wersji 0.3 plik opisywał jedno podświetlenie, wspólne dla mikrofonów.
    microphones: Option<Settings>,
    devices: BTreeMap<String, Settings>,
    notes: BTreeMap<String, Notes>,
}

impl Saved {
    #[cfg(test)]
    pub fn get(&self, model: &Model) -> Settings {
        self.profile(model, model.name)
    }

    pub fn profile(&self, model: &Model, key: &str) -> Settings {
        let shared = self.microphones.filter(|_| model.kind == Kind::Microphone);
        let own = self
            .devices
            .get(key)
            .or_else(|| self.devices.get(model.name))
            .copied();
        let mut settings = own.or(shared).unwrap_or_default();
        settings.motion = settings.motion.filter(|motion| motion.valid_for(model));
        if !model.lights.as_ref().is_some_and(|lights| lights.split()) {
            settings.zones.enabled = false;
            settings.zones.levels = [100; 2];
        }
        if !model.lights.as_ref().is_some_and(|lights| lights.color) {
            settings.zones.tint = Tint::Original;
            settings.zones.second = Zones::default().second;
        }
        settings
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
        eprintln!("nie zapisano {}: {error}", path.display());
    }
}

/// Stary plik pozostaje czytelny również po przerwaniu zapisu.
fn replace(path: &Path, contents: &[u8]) -> io::Result<()> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let written = file.write_all(contents);
    drop(file);
    let result = written.and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Device => "device",
        Mode::Solid => "solid",
        Mode::Breathe => "breathe",
        Mode::Wave => "wave",
        Mode::Desk => "desk",
        Mode::Off => "off",
    }
}

fn format(saved: &Saved) -> String {
    let mut text = String::new();
    if let Some(settings) = &saved.microphones {
        text += &format_settings(settings);
    }
    for (name, settings) in &saved.devices {
        text += &format!("\n[{name}]\n{}", format_settings(settings));
        for (setting, value) in saved.notes.get(name).iter().flat_map(|n| n.entries()) {
            text += &format!("{KEPT}{setting}={value}\n");
        }
    }
    text
}

fn format_settings(settings: &Settings) -> String {
    let lighting = &settings.lighting;
    let [r, g, b] = lighting.color;
    let [br, bg, bb] = lighting.background;
    let mut text = format!(
        "mode={}\nbrightness={:.2}\nspeed={:.2}\ncolor={r:02x}{g:02x}{b:02x}\nbackground={br:02x}{bg:02x}{bb:02x}\n",
        mode_name(lighting.mode),
        lighting.brightness,
        lighting.speed
    );
    if settings.zones != Zones::default() {
        let Zones {
            enabled,
            tint,
            second: [r, g, b],
            levels: [a, z],
        } = settings.zones;
        text +=
            &format!("zones={enabled}\nzone_color={r:02x}{g:02x}{b:02x}\nzone_levels={a},{z}\n");
        match tint {
            Tint::Original => (),
            Tint::Dual => text += "tint=dual\n",
            Tint::Gradient => text += "tint=gradient\n",
        }
    }
    if let Some(motion) = settings.motion {
        text += &format!("dpi={}\nrate={}\n", motion.dpi, motion.rate);
    }
    text
}

fn parse_color(text: &str) -> Option<Color> {
    let value = u32::from_str_radix(text, 16).ok()?;
    let [0, r, g, b] = value.to_be_bytes() else {
        return None;
    };
    (text.len() == 6).then_some([r, g, b])
}

fn parse(text: &str) -> Saved {
    let mut saved = Saved::default();
    let mut section: Option<&str> = None;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = Some(name);
            saved.devices.entry(name.into()).or_default();
        } else if let Some((key, value)) = line.split_once('=') {
            let (key, value) = (key.trim(), value.trim());
            let settings = match section {
                Some(name) => {
                    if let (Some(setting), Ok(value)) = (key.strip_prefix(KEPT), value.parse()) {
                        let notes = saved.notes.entry(name.into()).or_default();
                        notes.load(setting, value);
                        continue;
                    }
                    saved.devices.entry(name.into()).or_default()
                }
                // Starsze wersje zapisywały tu urządzenie pokazane w oknie.
                None if key == "last" => continue,
                None => saved.microphones.get_or_insert_default(),
            };
            read(settings, key, value);
        }
    }
    saved
}

fn read(settings: &mut Settings, key: &str, value: &str) {
    let lighting = &mut settings.lighting;
    let number = |value: &str| value.parse().ok().filter(|v: &f32| (0.0..=1.0).contains(v));
    match key {
        "mode" => {
            if let Some(mode) = Mode::ALL.into_iter().find(|m| mode_name(*m) == value) {
                lighting.mode = mode;
            }
        }
        "brightness" => lighting.brightness = number(value).unwrap_or(lighting.brightness),
        "speed" => lighting.speed = number(value).unwrap_or(lighting.speed),
        "color" => lighting.color = parse_color(value).unwrap_or(lighting.color),
        "background" => lighting.background = parse_color(value).unwrap_or(lighting.background),
        "zones" => settings.zones.enabled = value == "true",
        "tint" => {
            settings.zones.tint = match value {
                "dual" => Tint::Dual,
                "gradient" => Tint::Gradient,
                _ => Tint::Original,
            }
        }
        "zone_color" => settings.zones.second = parse_color(value).unwrap_or(settings.zones.second),
        "zone_levels" => {
            let level = |s: &str| s.trim().parse::<u8>().ok().filter(|v| *v <= 100);
            if let Some((a, b)) = value.split_once(',')
                && let (Some(first), Some(second)) = (level(a), level(b))
            {
                settings.zones.levels = [first, second];
            }
        }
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

pub fn autostart() -> bool {
    STARTUP.enabled()
}

pub fn set_autostart(enabled: bool) {
    let _ = STARTUP.set(enabled);
}

pub const STARTUP: ngine_core::startup::Startup =
    ngine_core::startup::Startup::new("HyperNgine", "hyperngine.exe", " --tray");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::MODELS;
    use crate::protocol::named;

    #[test]
    fn identical_mice_inherit_old_settings_then_keep_separate_profiles() {
        let model = named("Pulsefire Haste 2");
        let a = profile_key(model, "1234");
        let b = profile_key(model, "5678");
        let mut saved = parse("[Pulsefire Haste 2]\nmode=solid\ncolor=ff0000\ndpi=800\n");
        let mut first = saved.profile(model, &a);
        let second = saved.profile(model, &b);
        assert_eq!(first, second);
        first.motion = Some(Motion {
            dpi: 1600,
            rate: 500,
        });
        first.lighting.color = [0, 255, 0];
        first.lighting.background = [0, 0, 255];
        saved.set(&a, first);
        let restored = parse(&format(&saved));
        assert_eq!(restored.profile(model, &a), first);
        assert_eq!(restored.profile(model, &b), second);
        assert_ne!(first, second);
    }

    #[test]
    fn local_zones_round_trip_and_only_apply_to_multi_zone_models() {
        let text = "[QuadCast 2 S]\nmode=solid\nzones=true\nzone_color=02aa77\nzone_levels=25,90\n";
        let saved = parse(text);
        let stored = parse(&format(&saved));
        assert_eq!(stored, saved);
        assert_eq!(
            stored.get(named("QuadCast 2 S")).zones,
            Zones {
                enabled: true,
                second: [2, 170, 119],
                levels: [25, 90],
                ..Default::default()
            }
        );
        let single = parse(&text.replace("QuadCast 2 S", "Pulsefire Haste 2"));
        assert_eq!(
            single.get(named("Pulsefire Haste 2")).zones,
            Zones {
                second: [2, 170, 119],
                ..Default::default()
            }
        );
        let bad = parse("[DuoCast]\nzones=true\nzone_color=bad\nzone_levels=0,101\n");
        assert_eq!(
            bad.get(named("DuoCast")).zones,
            Zones {
                enabled: true,
                ..Default::default()
            }
        );
    }

    #[test]
    fn palettes_survive_single_led_profiles_and_do_not_recolor_red_only_devices() {
        for (name, tint) in [("dual", Tint::Dual), ("gradient", Tint::Gradient)] {
            let text =
                format!("[Pulsefire Haste 2]\nmode=breathe\ntint={name}\nzone_color=123456\n");
            let restored = parse(&format(&parse(&text)));
            let zones = restored.get(named("Pulsefire Haste 2")).zones;
            assert_eq!(zones.tint, tint);
            assert_eq!(zones.second, [0x12, 0x34, 0x56]);
            assert!(!zones.enabled);
            let mono = parse(&text.replace("Pulsefire Haste 2", "QuadCast 2"));
            assert_eq!(mono.get(named("QuadCast 2")).zones.tint, Tint::Original);
        }
        let unknown = parse("[DuoCast]\ntint=unknown\n");
        assert_eq!(unknown.get(named("DuoCast")).zones.tint, Tint::Original);
    }

    #[test]
    fn desk_mode_uses_a_stable_ini_name() {
        let saved = parse("[QuadCast 2]\nmode=desk\n");
        assert_eq!(saved.get(named("QuadCast 2")).lighting.mode, Mode::Desk);
        assert!(format(&saved).contains("mode=desk\n"));
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let mut saved = Saved {
            microphones: Some(Settings::default()),
            ..Default::default()
        };
        let motions = [
            None,
            Some(Motion {
                dpi: 1650,
                rate: 500,
            }),
        ];
        for (index, mode) in Mode::ALL.into_iter().enumerate() {
            let lighting = Lighting {
                mode,
                brightness: 0.25,
                speed: 0.75,
                color: [18, 0, 255],
                background: [0, 119, 40],
            };
            let motion = motions[index % 2];
            let settings = Settings {
                lighting,
                motion,
                ..Default::default()
            };
            saved.devices.insert(format!("Mysz {index}"), settings);
        }
        let mut notes = Notes::default();
        notes.load("Colour(1)", 0xFF8000);
        saved.note("Mysz 0", notes);
        assert_eq!(parse(&format(&saved)), saved);
    }

    #[test]
    fn window_selection_from_older_versions_is_not_a_microphone_profile() {
        let saved = parse("last=QuadCast 2\n[DuoCast]\nmode=solid\n");
        assert_eq!(saved.microphones, None);
        assert_eq!(saved.get(named("DuoCast")).lighting.mode, Mode::Solid);
    }

    #[test]
    fn old_file_applies_to_microphones_only() {
        let mut saved = parse("mode=solid\nbrightness=0.01\nspeed=0.63\ncolor=ff0000\n");
        let microphone = named("QuadCast 2");
        let lighting = saved.get(microphone).lighting;
        assert_eq!(lighting.mode, Mode::Solid);
        assert_eq!(lighting.background, [0; 3]);
        assert_eq!((lighting.brightness, lighting.speed), (0.01, 0.63));
        let mouse = named("Pulsefire Haste 2");
        assert_eq!(saved.get(mouse), Settings::default());

        // Zapis jednego mikrofonu nie zmienia ustawień pozostałych.
        saved.set(microphone.name, Settings::default());
        let saved = parse(&format(&saved));
        assert_eq!(saved.get(microphone), Settings::default());
        assert_eq!(saved.get(named("DuoCast")).lighting, lighting);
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
        assert_eq!(parse(text).devices["SoloCast"], Settings::default());
    }
}
