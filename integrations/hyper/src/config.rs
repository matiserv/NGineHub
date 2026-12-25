//! Ustawienia urządzeń (plik obok programu) i autostart (rejestr).
//!
//! Zapisujemy tylko to, czego urządzenie samo nie pamięta. Wyciszenie,
//! charakterystykę czy odsłuch panel zawsze odczytuje z urządzenia.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::devices::{Kind, Model};
use crate::lighting::{Color, Lighting, Mode};
use crate::protocol::Motion;

/// Rozdzielczości i częstotliwości, które rozumieją myszy.
pub const DPI: RangeInclusive<u16> = 200..=26000;
pub const RATES: [u16; 4] = [125, 250, 500, 1000];

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_VALUE: PCWSTR = w!("HyperNgine");

/// Panel w NGineHub i samodzielny HyperNgine używają tych samych ustawień.
fn sibling(name: &str) -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name(name))
}

/// Ustawienia jednego urządzenia. Resztę pamięta ono samo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Settings {
    pub lighting: Lighting,
    /// `None`: mysz trzyma się własnych ustawień.
    pub motion: Option<Motion>,
}

/// Zawartość pliku: ustawienia urządzeń według nazwy.
#[derive(Debug, Default, PartialEq)]
pub struct Saved {
    /// Urządzenie ostatnio pokazane w oknie.
    pub last: String,
    /// Do wersji 0.3 plik opisywał jedno podświetlenie, wspólne dla mikrofonów.
    microphones: Option<Settings>,
    devices: BTreeMap<String, Settings>,
}

impl Saved {
    pub fn get(&self, model: &Model) -> Settings {
        let shared = self.microphones.filter(|_| model.kind == Kind::Microphone);
        let own = self.devices.get(model.name).copied();
        let mut settings = own.or(shared).unwrap_or_default();
        settings.motion = settings.motion.filter(|motion| motion.valid_for(model));
        settings
    }

    pub fn set(&mut self, model: &Model, settings: Settings) {
        self.devices.insert(model.name.into(), settings);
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
    if !saved.last.is_empty() {
        text += &format!("last={}\n", saved.last);
    }
    if let Some(settings) = &saved.microphones {
        text += &format_settings(settings);
    }
    for (name, settings) in &saved.devices {
        text += &format!("\n[{name}]\n{}", format_settings(settings));
    }
    text
}

fn format_settings(settings: &Settings) -> String {
    let lighting = &settings.lighting;
    let [r, g, b] = lighting.color;
    let mut text = format!(
        "mode={}\nbrightness={:.2}\nspeed={:.2}\ncolor={r:02x}{g:02x}{b:02x}\n",
        mode_name(lighting.mode),
        lighting.brightness,
        lighting.speed
    );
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
                Some(name) => saved.devices.entry(name.into()).or_default(),
                None if key == "last" => {
                    saved.last = value.into();
                    continue;
                }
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

/// Polecenie, które Windows ma uruchomić przy logowaniu.
fn autostart_command() -> Option<String> {
    let exe = sibling("hyperngine.exe")?;
    if !exe.is_file() {
        return None;
    }
    Some(format!("\"{}\" --tray", exe.display()))
}

pub fn autostart() -> bool {
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            RUN_VALUE,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return false;
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    // Wpis prowadzący do innej kopii programu nie uruchomi tej.
    let saved = String::from_utf16_lossy(&buf[..len]);
    autostart_command().is_some_and(|command| command.to_lowercase() == saved.to_lowercase())
}

pub fn set_autostart(enabled: bool) {
    unsafe {
        if !enabled {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
        } else if let Some(command) = autostart_command() {
            let command = HSTRING::from(command);
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                RUN_VALUE,
                REG_SZ.0,
                Some(command.as_ptr().cast()),
                (command.len() as u32 + 1) * 2,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::named;

    #[test]
    fn desk_mode_uses_a_stable_ini_name() {
        let saved = parse("[QuadCast 2]\nmode=desk\n");
        assert_eq!(saved.get(named("QuadCast 2")).lighting.mode, Mode::Desk);
        assert!(format(&saved).contains("mode=desk\n"));
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let mut saved = Saved {
            last: "Pulsefire Haste 2".into(),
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
            };
            let motion = motions[index % 2];
            let settings = Settings { lighting, motion };
            saved.devices.insert(format!("Mysz {index}"), settings);
        }
        assert_eq!(parse(&format(&saved)), saved);
    }

    #[test]
    fn old_file_applies_to_microphones_only() {
        let mut saved = parse("mode=solid\nbrightness=0.01\nspeed=0.63\ncolor=ff0000\n");
        let microphone = named("QuadCast 2");
        let lighting = saved.get(microphone).lighting;
        assert_eq!(lighting.mode, Mode::Solid);
        assert_eq!((lighting.brightness, lighting.speed), (0.01, 0.63));
        let mouse = named("Pulsefire Haste 2");
        assert_eq!(saved.get(mouse), Settings::default());

        // Zapis jednego mikrofonu nie zmienia ustawień pozostałych.
        saved.set(microphone, Settings::default());
        let saved = parse(&format(&saved));
        assert_eq!(saved.get(microphone), Settings::default());
        assert_eq!(saved.get(named("DuoCast")).lighting, lighting);
    }

    #[test]
    fn ini_cannot_exceed_sensor_limits_or_overflow_coarse_dpi() {
        let saved = parse(
            "[Pulsefire Haste Wireless]\ndpi=26000\n[Pulsefire Haste 2 Core Wireless]\ndpi=16000\n[Pulsefire Haste 2]\ndpi=26000\n",
        );
        assert_eq!(saved.get(named("Pulsefire Haste Wireless")).motion, None);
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
