//! Ustawienia: profil podstawowy, profile gier i makra.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use ngine_core::lights::Look;
use serde::{Deserialize, Serialize};

use crate::command::{MAX_RANGE, MIN_RANGE};
use crate::gadget::{Gadget, GadgetSettings};
use crate::lights;
use crate::report::{BUTTONS, Report};

/// Dłuższej przerwy w makrze nie wykonujemy.
pub const MAX_WAIT: u32 = 60_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Działa, gdy nie jest uruchomiona żadna gra z listy.
    pub profile: Profile,
    pub games: Vec<Game>,
    pub macros: Vec<Macro>,
    /// Pozostałe urządzenia, według `Gadget::id`.
    pub gadgets: BTreeMap<String, GadgetSettings>,
    /// To my wyłączyliśmy autostart G HUB, więc przy odinstalowaniu go oddamy.
    pub hub_disabled: bool,
}

pub use ngine_core::config::Rgb;

pub use ngine_core::driving::{
    Action, Axis, Binding, Curves, Game, LINEAR, Leds, Macro, Media, MouseButton, Profile, Repeat,
    Shortcut, Step, curved,
};

/// Maska fizycznych par diod obsługiwanych przez sterownik.
pub trait LedOutput {
    fn mask(self, revs: Option<f32>, lit: bool) -> u8;
}
impl LedOutput for Leds {
    /// Które diody zapalić przy tych obrotach. `lit` to faza migania.
    fn mask(self, revs: Option<f32>, lit: bool) -> u8 {
        match (self, revs) {
            (Self::Fixed(mask), _) => mask & 0x1f,
            (Self::Rpm { first, flash }, Some(revs)) => {
                let (first, flash) = (f32::from(first) / 100.0, f32::from(flash) / 100.0);
                if revs >= flash {
                    return if lit { 0x1f } else { 0 };
                }
                if revs < first {
                    return 0;
                }
                let step = (flash - first) / 5.0;
                let count = ((revs - first) / step) as u32 + 1;
                (1u8 << count.min(5)) - 1
            }
            _ => 0,
        }
    }
}

/// Krzyżak ma cztery kierunki, dopisane za zwykłymi przyciskami.
pub const PRESSABLE: usize = BUTTONS.len() + 4;

pub fn button_name(button: u8) -> &'static str {
    const CROSS: [&str; 4] = [
        "Krzyżak góra",
        "Krzyżak prawo",
        "Krzyżak dół",
        "Krzyżak lewo",
    ];
    let button = usize::from(button);
    let name = BUTTONS
        .get(button)
        .or_else(|| CROSS.get(button.wrapping_sub(BUTTONS.len())));
    name.copied()
        .map(ngine_core::i18n::label)
        .unwrap_or(ngine_core::t!("life.keys.unknown"))
}

/// Wciśnięte przyciski razem z krzyżakiem. Skos to dwa kierunki naraz.
pub fn pressed(report: &Report) -> u32 {
    let cross = report.direction.map_or(0, |direction| {
        let main = u32::from(direction / 2);
        let second = u32::from(direction.div_ceil(2) % 4);
        1 << main | 1 << second
    });
    report.buttons | cross << BUTTONS.len()
}

impl Config {
    pub fn path() -> PathBuf {
        std::env::current_exe()
            .unwrap_or_default()
            .with_file_name("lifengine.json")
    }

    /// Brak pliku daje ustawienia domyślne. Zepsuty plik zostaje pod inną nazwą.
    pub fn load(path: &Path) -> Self {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Self::legacy(path).unwrap_or_default();
            }
            Err(_) => return Self::default(),
        };
        match serde_json::from_str::<Self>(&text) {
            Ok(config) => config.checked(),
            Err(_) => {
                let _ = fs::rename(path, path.with_extension("uszkodzone.json"));
                Self::default()
            }
        }
    }

    /// Starsze wydania LogiNGine i SteelNGine używały tej samej nazwy.
    /// Odczytujemy wyłącznie swój format i pozostawiamy oryginał na dysku.
    pub fn legacy(path: &Path) -> Option<Self> {
        let bytes = fs::read(path.with_file_name("ustawienia.json")).ok()?;
        let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        if !json["profile"]["range"].is_number() || !json["profile"]["spring"].is_number() {
            return None;
        }
        let config: Self = serde_json::from_value(json).ok()?;
        Some(config.checked())
    }

    /// Zapis przez plik tymczasowy, żeby przerwany nie zostawił połowy ustawień.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let temp = path.with_extension("json.tmp");
        fs::write(&temp, serde_json::to_string_pretty(self)?)?;
        fs::rename(&temp, path)?;
        Ok(())
    }

    /// Wartości spoza zakresu nie mogą trafić do kierownicy.
    pub fn checked(mut self) -> Self {
        let games = self.games.iter_mut().map(|g| &mut g.profile);
        for profile in games.chain([&mut self.profile]) {
            profile.range = profile.range.clamp(MIN_RANGE, MAX_RANGE);
            profile.spring = profile.spring.min(100);
            profile.damping = profile.damping.min(100);
            for (axis, _) in Axis::ALL {
                let sensitivity = profile.curves.of_mut(axis);
                *sensitivity = (*sensitivity).min(100);
            }
            if let Leds::Rpm { first, flash } = &mut profile.leds {
                *flash = (*flash).clamp(10, 100);
                *first = (*first).min(*flash - 5);
            }
        }
        self
    }

    /// Starsze wydania zapisywały tylko PID i numer jednostki. Przenosimy
    /// profil jeden raz, wyłącznie przy jednoznacznym numerze jednostki.
    pub fn migrate_gadgets(&mut self, connected: &[Gadget]) -> bool {
        let mut changed = false;
        for gadget in connected {
            let Some(old) = gadget.legacy_id() else {
                continue;
            };
            if self.gadgets.contains_key(&gadget.id) || !self.gadgets.contains_key(old) {
                continue;
            }
            if connected
                .iter()
                .filter(|g| g.legacy_id() == Some(old))
                .count()
                > 1
            {
                // Zapamiętaj kolizję. Odpięcie jednej z myszy nie rozstrzyga,
                // do której należał stary profil.
                self.gadgets
                    .insert(gadget.id.clone(), GadgetSettings::default());
                changed = true;
                continue;
            }
            let prefix = format!("{old}~");
            if self.gadgets.keys().any(|id| id.starts_with(&prefix)) {
                continue;
            }
            if let Some(settings) = self.gadgets.remove(old) {
                self.gadgets.insert(gadget.id.clone(), settings);
                changed = true;
            }
        }
        changed
    }

    /// Raz przenosi światła podłączonych urządzeń do wspólnego zapisu. Gdy
    /// `save` się nie uda, zostają na następną próbę.
    pub fn hand_over_lights(
        &mut self,
        connected: &[Gadget],
        mut save: impl FnMut(&str, &Look) -> bool,
    ) -> bool {
        let mut changed = false;
        for gadget in connected {
            let old = self.gadgets.get_mut(&gadget.id);
            let old = old.filter(|settings| settings.has_old_lights(gadget));
            let (Some(settings), Some(key)) = (old, lights::key(gadget)) else {
                continue;
            };
            if settings.old_look().is_none_or(|look| save(&key, &look)) {
                settings.forget_old_lights();
                changed = true;
            }
        }
        changed
    }

    /// Stare okno nie może zmienić ustawień innej myszy ani nowej sesji
    /// po odłączeniu. Nie przyjmujemy też zduplikowanego identyfikatora.
    pub fn edit_gadget(
        &mut self,
        connected: &[Gadget],
        id: String,
        connection: u64,
        settings: GadgetSettings,
    ) -> bool {
        let mut matches = connected.iter().filter(|device| device.id == id);
        if matches
            .next()
            .is_none_or(|device| device.connection != connection)
            || matches.next().is_some()
            || self.gadgets.get(&id) == Some(&settings)
        {
            return false;
        }
        self.gadgets.insert(id, settings);
        true
    }

    pub fn profile(&self, game: Option<usize>) -> &Profile {
        game.and_then(|n| self.games.get(n))
            .map_or(&self.profile, |g| &g.profile)
    }

    pub fn profile_mut(&mut self, game: Option<usize>) -> &mut Profile {
        match game {
            Some(n) if n < self.games.len() => &mut self.games[n].profile,
            _ => &mut self.profile,
        }
    }

    /// Czy jakiś działający profil zmienia czułość kierownicy.
    pub fn bends_wheel(&self) -> bool {
        let games = self
            .games
            .iter()
            .filter(|game| game.on)
            .map(|game| &game.profile);
        games
            .chain([&self.profile])
            .any(|profile| profile.curves.wheel != LINEAR)
    }

    pub fn new_macro(&mut self) -> u32 {
        let last = self.macros.iter().map(|m| m.id).max().unwrap_or(0);
        let id = last.checked_add(1).unwrap_or_else(|| {
            (1..=u32::MAX)
                .find(|id| self.macros.iter().all(|m| m.id != *id))
                .unwrap()
        });
        self.macros.push(Macro {
            id,
            name: ngine_core::t!("life.macros.default_name"),
            repeat: Repeat::Once,
            steps: Vec::new(),
        });
        id
    }

    /// Usuwa makro razem z przypisaniami, które do niego prowadzą.
    pub fn remove_macro(&mut self, id: u32) {
        self.macros.retain(|m| m.id != id);
        let games = self.games.iter_mut().map(|g| &mut g.profile);
        for profile in games.chain([&mut self.profile]) {
            profile.bindings.retain(|b| b.action != Action::Macro(id));
        }
        for gadget in self.gadgets.values_mut() {
            gadget.forget_macro(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gadget::{Effect, Kind, Light};
    use crate::hidpp::WIRED;

    fn mouse(unit: &str, port: &str, connection: u64) -> Gadget {
        let mut mouse = Gadget {
            id: format!("C08B-{unit}"),
            name: "G502".into(),
            kind: Kind::Mouse,
            ..Default::default()
        };
        mouse.bind(port, WIRED, connection);
        mouse
    }

    #[test]
    fn identical_mice_keep_their_own_dpi_and_lights_across_hotplug() {
        let left = mouse("00000000", "left", 1);
        let right = mouse("00000000", "right", 2);
        let devices = [right.clone(), left.clone()];
        let mut config = Config::default();
        let profile = |dpi, color| GadgetSettings {
            managed: true,
            dpi: Some(dpi),
            light: Some(Light {
                color,
                ..Default::default()
            }),
            ..Default::default()
        };
        let red = profile(400, Rgb(255, 0, 0));
        let blue = profile(1600, Rgb(0, 0, 255));
        assert!(config.edit_gadget(&devices, left.id.clone(), 1, red.clone()));
        assert!(config.edit_gadget(&devices, right.id.clone(), 2, blue.clone()));
        let mut saved: Config =
            serde_json::from_slice(&serde_json::to_vec(&config).unwrap()).unwrap();
        let reconnected = [mouse("00000000", "left", 3), right.clone()];
        assert!(!saved.edit_gadget(&reconnected, left.id.clone(), 1, blue.clone()));
        assert!(!saved.edit_gadget(&reconnected[1..], left.id.clone(), 3, blue.clone()));
        assert_eq!(saved.gadgets[&left.id], red);
        assert_eq!(saved.gadgets[&right.id], blue);
    }

    #[test]
    fn old_lights_are_handed_over_once_and_only_after_a_successful_save() {
        let mut gadget = mouse("00000001", "a", 1);
        gadget.volatile_rgb = true;
        gadget.effects = vec![Effect::Solid];
        let mut config = Config::default();
        let settings = GadgetSettings {
            managed: true,
            dpi: Some(800),
            light: Some(Light::default()),
            ..Default::default()
        };
        config.gadgets.insert(gadget.id.clone(), settings);
        let gadgets = [gadget];
        assert!(!config.hand_over_lights(&gadgets, |_, _| false));
        let mut saved = Vec::new();
        assert!(config.hand_over_lights(&gadgets, |key, look| {
            saved.push((key.to_owned(), look.is_ours()));
            true
        }));
        assert_eq!(saved, [("mouse/a".to_owned(), true)]);
        assert_eq!(config.gadgets[&gadgets[0].id].dpi, Some(800));
        assert!(!config.hand_over_lights(&gadgets, |_, _| panic!("drugi raz")));
    }

    #[test]
    fn legacy_settings_move_once_only_when_the_unit_is_unambiguous() {
        let mut config = Config::default();
        let old = GadgetSettings {
            managed: true,
            dpi: Some(1200),
            ..Default::default()
        };
        config.gadgets.insert("C08B-00000001".into(), old.clone());
        config.gadgets.insert("C08B-00000002".into(), old.clone());
        let one = mouse("00000001", "one", 1);
        let two = mouse("00000002", "two", 2);
        let three = mouse("00000002", "three", 3);
        assert!(config.migrate_gadgets(&[one.clone(), two.clone(), three.clone()]));
        assert_eq!(config.gadgets[&one.id], old);
        assert!(!config.gadgets[&two.id].managed && !config.gadgets[&three.id].managed);
        assert!(!config.migrate_gadgets(std::slice::from_ref(&two)));
        assert!(!config.gadgets[&two.id].managed);
        assert_eq!(config.gadgets["C08B-00000002"], old);
    }

    #[test]
    fn leds_light_up_from_the_outside_and_flash_at_the_limit() {
        let leds = Leds::Rpm {
            first: 50,
            flash: 100,
        };
        let mask = |revs| leds.mask(Some(revs), true);
        assert_eq!(
            [mask(0.4), mask(0.5), mask(0.65), mask(0.95)],
            [0, 1, 3, 0x1f]
        );
        assert_eq!(
            (leds.mask(Some(1.0), true), leds.mask(Some(1.0), false)),
            (0x1f, 0)
        );
        assert_eq!(leds.mask(None, true), 0);
        assert_eq!(Leds::Fixed(0xff).mask(None, false), 0x1f);
    }

    #[test]
    fn diagonal_cross_presses_two_directions() {
        let at = |direction| {
            pressed(&Report {
                direction,
                ..Default::default()
            }) >> BUTTONS.len()
        };
        assert_eq!(at(None), 0);
        assert_eq!(
            [0, 1, 2, 3, 4, 5, 6, 7].map(|d| at(Some(d))),
            [1, 3, 2, 6, 4, 12, 8, 9]
        );
        assert_eq!(button_name(25), ngine_core::t!("life.keys.dpad_up"));
        assert_eq!(button_name(28), ngine_core::t!("life.keys.dpad_left"));
    }

    #[test]
    fn second_layer_falls_back_to_the_first() {
        let mut profile = Profile::default();
        profile.bind(3, false, Some(Action::Media(Media::Mute)));
        profile.bind(3, true, Some(Action::Media(Media::Next)));
        profile.bind(4, false, Some(Action::Shift));
        assert_eq!(profile.action(3, true), Some(&Action::Media(Media::Next)));
        assert_eq!(profile.action(4, true), Some(&Action::Shift));
        profile.bind(26, false, Some(Action::Shift));
        assert_eq!(profile.hidden(BUTTONS.len()), 0b11000);
        profile.bind(3, false, None);
        assert_eq!(profile.action(3, false), None);
    }

    #[test]
    fn curves_keep_the_ends_and_the_middle() {
        for sensitivity in [0, 30, 50, 100] {
            for point in [-1.0, 0.0, 1.0] {
                assert_eq!(curved(point, sensitivity), point);
            }
        }
        assert!((curved(0.3, 50) - 0.3).abs() < 1e-6);
        // Tyle samo zmierzyliśmy za sterownikiem na G29.
        assert!((curved(-0.5, 100) + 0.75).abs() < 1e-6);
        assert!((curved(0.5, 0) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn a_curve_in_any_active_game_counts() {
        let mut config = Config::default();
        assert!(!config.bends_wheel());
        let mut profile = Profile::for_game();
        profile.curves.wheel = 70;
        config.games.push(Game {
            name: "A".into(),
            exe: "a.exe".into(),
            on: true,
            profile,
        });
        assert!(config.bends_wheel());
        config.games[0].on = false;
        assert!(!config.bends_wheel());
    }

    #[test]
    fn dangerous_values_are_corrected() {
        let mut config = Config::default();
        config.profile.range = 5000;
        config.profile.leds = Leds::Rpm {
            first: 99,
            flash: 3,
        };
        let config = config.checked();
        assert_eq!(config.profile.range, 900);
        assert_eq!(
            config.profile.leds,
            Leds::Rpm {
                first: 5,
                flash: 10
            }
        );
    }

    #[test]
    fn a_broken_file_is_kept_aside() {
        let folder = std::env::temp_dir().join(format!("lifengine-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("ustawienia.json");
        let mut config = Config::default();
        let id = config.new_macro();
        config.profile.bind(1, false, Some(Action::Macro(id)));
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path), config);
        fs::write(&path, "{").unwrap();
        assert_eq!(Config::load(&path), Config::default());
        assert_eq!(
            fs::read_to_string(folder.join("ustawienia.uszkodzone.json")).unwrap(),
            "{"
        );
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn legacy_settings_are_read_only_when_they_belong_to_life() {
        let folder = std::env::temp_dir().join(format!("lifengine-legacy-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("lifengine.json");
        let old = folder.join("ustawienia.json");
        let steel = r#"{"mic": {}, "channels": {}, "hub_disabled": true}"#;
        fs::write(&old, steel).unwrap();
        assert_eq!(Config::load(&path), Config::default());
        assert_eq!(fs::read_to_string(&old).unwrap(), steel);
        let mut life = Config::default();
        life.profile.range = 720;
        life.save(&old).unwrap();
        assert_eq!(Config::load(&path), life);
        Config::default().save(&path).unwrap();
        assert_eq!(Config::load(&path), Config::default());
        assert_eq!(Config::load(&old), life);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn removing_a_macro_clears_its_buttons() {
        let mut config = Config::default();
        let id = config.new_macro();
        config.profile.bind(1, true, Some(Action::Macro(id)));
        config.remove_macro(id);
        assert!(config.macros.is_empty() && config.profile.bindings.is_empty());
    }
}
