//! Lampy dodane przez użytkownika. Wykrywanie sprzętu czyta tylko ten plik i
//! nigdy nie dotyka sieci.

use std::{
    fs::File,
    io::{self, Read, Write},
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
};

use ngine_core::lights::{Shape, Spot};
use serde::{Deserialize, Serialize};

use crate::{e131, grid::Grid, nanoleaf, secret::Secret};

const MOST_BYTES: u64 = 4 * 1024 * 1024;
pub const MOST_LEDS: u32 = 16_384;
const LONGEST_NAME: usize = 48;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Light {
    /// Stały klucz, np. `wled:aabbccddeeff`. Adres może się zmieniać.
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Kind {
    Wled {
        address: IpAddr,
        leds: u32,
        matrix: Option<(u16, u16)>,
    },
    E131(e131::Setup),
    Govee {
        address: IpAddr,
        model: String,
        /// Jeden odcinek to cała lampa w jednym kolorze.
        segments: u8,
    },
    Nanoleaf {
        address: SocketAddr,
        /// Nazwa z obudowy, po której poznajemy panele pod nowym adresem.
        label: String,
        token: Secret,
        layout: nanoleaf::Layout,
    },
    Hue {
        bridge: String,
        area: String,
        /// Miejsca lamp w strefie. Do pierwszego połączenia ułożone w linii.
        spots: Vec<(f32, f32)>,
    },
}

/// Mostek Hue, z którym program jest połączony.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bridge {
    pub id: String,
    pub name: String,
    pub credentials: Secret,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Numer nadawcy E1.31. Odbiorniki rozróżniają po nim programy.
    pub sender: Option<String>,
    pub bridges: Vec<Bridge>,
    pub lights: Vec<Light>,
}

impl Light {
    pub fn shape(&self) -> Shape {
        let at = |spots: &[(f32, f32)]| Shape::zones(spots.iter().map(|(x, y)| Spot::new(*x, *y)));
        match &self.kind {
            Kind::Wled { leds, matrix, .. } => Grid::new(*leds, *matrix).shape(),
            Kind::E131(setup) => Grid::new(setup.leds, None).shape(),
            Kind::Govee { segments, .. } => Grid::new((*segments).into(), None).shape(),
            Kind::Nanoleaf { layout, .. } => at(&layout.spots()),
            Kind::Hue { spots, .. } => at(spots),
        }
    }

    /// Plik mógł zostać poprawiony ręcznie.
    fn is_valid(&self) -> bool {
        let kind = match &self.kind {
            Kind::Wled { leds, .. } => (1..=MOST_LEDS).contains(leds),
            Kind::E131(setup) => setup.check().is_ok(),
            Kind::Govee { segments, .. } => *segments > 0,
            Kind::Nanoleaf { layout, .. } => layout.is_valid(),
            Kind::Hue { spots, .. } => {
                let inside = |(x, y): &(f32, f32)| (0. ..=1.).contains(x) && (0. ..=1.).contains(y);
                !spots.is_empty() && spots.iter().all(inside)
            }
        };
        kind && !self.id.is_empty() && !self.name.trim().is_empty()
    }
}

impl Config {
    pub fn conflict(&self, light: &Light) -> bool {
        let Kind::E131(candidate) = &light.kind else {
            return false;
        };
        self.lights.iter().any(|other| {
            other.id != light.id
                && matches!(&other.kind,Kind::E131(existing) if existing.overlaps(candidate))
        })
    }

    pub fn light(&self, id: &str) -> Option<&Light> {
        self.lights.iter().find(|light| light.id == id)
    }

    pub fn bridge(&self, id: &str) -> Option<&Bridge> {
        self.bridges.iter().find(|bridge| bridge.id == id)
    }

    /// Dodana ponownie lampa zachowuje nazwę, którą nadał jej użytkownik.
    pub fn add(&mut self, light: Light) {
        match self.lights.iter_mut().find(|known| known.id == light.id) {
            Some(known) => known.kind = light.kind,
            None => self.lights.push(light),
        }
    }

    /// Klucz do mostka znika razem z ostatnią strefą, która go używała.
    pub fn remove(&mut self, id: &str) {
        self.lights.retain(|light| light.id != id);
        let lights = &self.lights;
        self.bridges.retain(|known| {
            lights
                .iter()
                .any(|light| matches!(&light.kind, Kind::Hue { bridge, .. } if *bridge == known.id))
        });
    }
}

/// Nazwa z sieci albo od użytkownika: w jednym wierszu i rozsądnej długości.
pub fn tidy_name(name: &str, otherwise: &str) -> String {
    let clean: String = name.chars().filter(|c| !c.is_control()).collect();
    let short: String = clean.trim().chars().take(LONGEST_NAME).collect();
    if short.trim().is_empty() {
        otherwise.to_owned()
    } else {
        short.trim_end().to_owned()
    }
}

pub fn path() -> io::Result<PathBuf> {
    let folder = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(folder.join("NGineHub").join("network.json"))
}

pub fn load() -> io::Result<Config> {
    read(&path()?)
}

/// Okno i wątki świateł zmieniają ten sam plik.
static CHANGES: Mutex<()> = Mutex::new(());

static REVISION: AtomicU64 = AtomicU64::new(0);

/// Rośnie po każdym zapisie. Wątki świateł nie muszą zaglądać do pliku.
pub fn revision() -> u64 {
    REVISION.load(SeqCst)
}

/// Odczyt w sekcji krytycznej może się nie udać, zanim zaczniemy zapis.
#[derive(Debug)]
pub enum ChangeError {
    Read(io::Error),
    Write(io::Error),
}

/// Uszkodzony plik jest błędem i zostaje nietknięty.
pub fn change(change: impl FnOnce(&mut Config)) -> Result<Config, ChangeError> {
    change_in(&path().map_err(ChangeError::Read)?, change)
}

fn change_in(path: &Path, change: impl FnOnce(&mut Config)) -> Result<Config, ChangeError> {
    let _guard = CHANGES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let before = read(path).map_err(ChangeError::Read)?;
    let mut after = before.clone();
    change(&mut after);
    if after != before {
        write(path, &after).map_err(ChangeError::Write)?;
        REVISION.fetch_add(1, SeqCst);
    }
    Ok(after)
}

fn read(path: &Path) -> io::Result<Config> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(error) => return Err(error),
    };
    let mut text = Vec::new();
    file.take(MOST_BYTES).read_to_end(&mut text)?;
    let config: Config = serde_json::from_slice(&text)?;
    if config.lights.iter().all(Light::is_valid) {
        Ok(config)
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

fn write(path: &Path, config: &Config) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(folder)?;
    let mut temp = tempfile::NamedTempFile::new_in(folder)?;
    temp.write_all(&serde_json::to_vec_pretty(config)?)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn wled(id: &str, leds: u32) -> Light {
        Light {
            id: id.into(),
            name: "Biurko".into(),
            kind: Kind::Wled {
                address: "192.168.1.5".parse().unwrap(),
                leds,
                matrix: None,
            },
        }
    }

    fn hue(id: &str, bridge: &str) -> Light {
        Light {
            id: id.into(),
            name: "Salon".into(),
            kind: Kind::Hue {
                bridge: bridge.into(),
                area: "strefa".into(),
                spots: vec![(0.25, 0.5), (0.75, 0.5)],
            },
        }
    }

    fn bridge(id: &str) -> Bridge {
        Bridge {
            id: id.into(),
            name: "Hue".into(),
            credentials: Secret::seal("{}").unwrap(),
        }
    }

    fn every_kind() -> Config {
        let govee = Kind::Govee {
            address: "192.168.1.6".parse().unwrap(),
            model: "H6072".into(),
            segments: 1,
        };
        let nanoleaf = Kind::Nanoleaf {
            address: "192.168.1.7:16021".parse().unwrap(),
            label: "Shapes 1A2B".into(),
            token: Secret::seal("klucz-paneli").unwrap(),
            layout: nanoleaf::tests::layout(),
        };
        let light = |id: &str, kind| Light {
            id: id.into(),
            name: id.into(),
            kind,
        };
        Config {
            sender: Some("0011".into()),
            bridges: vec![bridge("b")],
            lights: vec![
                wled("wled:a", 300),
                light("e131:a", Kind::E131(e131::tests::setup())),
                light("govee:a", govee),
                light("nanoleaf:a", nanoleaf),
                hue("hue:a", "b"),
            ],
        }
    }

    #[test]
    fn every_light_survives_a_round_trip_and_keys_stay_encrypted() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("NGineHub").join("network.json");
        assert_eq!(read(&path).unwrap(), Config::default());
        let config = every_kind();
        change_in(&path, |saved| *saved = config.clone()).unwrap();
        assert_eq!(read(&path).unwrap(), config);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("klucz-paneli"));
        for light in &config.lights {
            assert!(!light.shape().spots().is_empty(), "{}", light.id);
        }
    }

    #[test]
    fn a_broken_file_is_an_error_and_is_never_overwritten() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("network.json");
        let no_leds = serde_json::to_string(&Config {
            lights: vec![wled("wled:a", 0)],
            ..Default::default()
        });
        let unknown = r#"{"lights":[{"id":"a","name":"a","kind":"z przyszłości"}]}"#;
        for text in ["{", unknown, &no_leds.unwrap()] {
            std::fs::write(&path, text).unwrap();
            assert!(read(&path).is_err());
            assert!(matches!(
                change_in(&path, |saved| saved.lights.clear()),
                Err(ChangeError::Read(_))
            ));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        }
    }

    #[test]
    fn independent_outputs_cannot_share_even_one_universe() {
        let light = |setup: e131::Setup| Light {
            id: setup.id(),
            name: "strip".into(),
            kind: Kind::E131(setup),
        };
        for address in [None, e131::tests::setup().address] {
            let mut config = Config::default();
            let first = e131::Setup {
                address,
                leds: 171,
                ..e131::tests::setup()
            };
            config.add(light(first.clone()));
            assert!(!config.conflict(&light(first.clone())));
            for (universe, channel, conflict) in [(1, 510, true), (2, 7, true), (3, 1, false)] {
                let next = e131::Setup {
                    universe,
                    channel,
                    leds: 2,
                    ..first.clone()
                };
                assert_eq!(config.conflict(&light(next.clone())), conflict);
                assert!(!config.conflict(&light(e131::Setup {
                    address: Some("127.0.0.2".parse().unwrap()),
                    ..next
                })));
            }
        }
    }

    #[test]
    fn adding_a_known_light_updates_it_but_keeps_its_name() {
        let mut config = Config::default();
        config.add(wled("wled:a", 30));
        config.lights[0].name = "Moja nazwa".into();
        config.add(wled("wled:a", 60));
        config.add(wled("wled:b", 10));
        assert_eq!(config.lights.len(), 2);
        assert_eq!(config.lights[0].name, "Moja nazwa");
        assert_eq!(config.lights[0].shape().spots().len(), 60);
    }

    #[test]
    fn a_bridge_key_disappears_with_its_last_area() {
        let mut config = Config {
            bridges: vec![bridge("b")],
            lights: vec![hue("one", "b"), hue("two", "b"), wled("wled:a", 1)],
            ..Default::default()
        };
        config.remove("one");
        assert!(config.bridge("b").is_some());
        config.remove("two");
        assert!(config.bridge("b").is_none());
        assert_eq!(config.lights.len(), 1);
    }

    #[test]
    fn names_from_the_network_are_tidied() {
        assert_eq!(tidy_name(" Pa\nsek\u{7} ", "WLED"), "Pasek");
        assert_eq!(tidy_name("\t", "WLED"), "WLED");
        assert_eq!(tidy_name(&"ż".repeat(500), "WLED").chars().count(), 48);
    }
}
