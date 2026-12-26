//! Szukanie lamp na życzenie użytkownika i odświeżanie już dodanych.

use std::{collections::HashSet, io, net::IpAddr, thread};

use crate::{
    config::{self, Bridge, Config, Kind, Light, tidy_name},
    govee, hue, nanoleaf, net,
    secret::Secret,
    trouble::{self, Trouble},
    wled,
};

/// Więcej odpowiedzi to pomyłka albo zalew, a nie domowa sieć.
const MOST_DEVICES: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// Wystarczy dodać.
    Ready(Light),
    /// Panele, które najpierw muszą dać klucz.
    Panels {
        address: IpAddr,
        name: String,
    },
    Bridge(hue::Found),
}

/// Strefa rozrywki z połączonego mostka.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub bridge: String,
    pub area: hue::Area,
}

#[derive(Default)]
pub struct Results {
    pub found: Vec<Found>,
    pub areas: Vec<Area>,
    /// Mostki, z którymi trzeba połączyć się jeszcze raz.
    pub locked: Vec<String>,
    /// Inny program trzyma port, na który odpowiadają lampy Govee.
    pub govee_blocked: bool,
}

/// Trwa około trzech sekund.
pub fn run() -> io::Result<Results> {
    let config = config::load()?;
    let (strips, panels, lamps, bridges) = thread::scope(|scope| {
        let strips = scope.spawn(strips);
        let panels = scope.spawn(panels);
        let lamps = scope.spawn(govee::discover);
        let bridges = scope.spawn(hue::discover);
        (
            strips.join().unwrap_or_default(),
            panels.join().unwrap_or_default(),
            lamps
                .join()
                .unwrap_or_else(|_| Err(io::ErrorKind::Other.into())),
            bridges.join().unwrap_or_default(),
        )
    });
    let govee_blocked = lamps.as_ref().is_err_and(govee::is_port_taken);
    let ready = strips.into_iter().chain(lamps.unwrap_or_default());
    let bridges = bridges.into_iter().filter(|one| net::is_local(one.address));
    let found: Vec<_> = ready
        .map(Found::Ready)
        .chain(panels)
        .chain(bridges.map(Found::Bridge))
        .collect();
    let fresh = refreshed(&config, &found);
    let config = config::change(|saved| {
        for light in &fresh {
            // Między odczytem a zapisem ktoś mógł usunąć lampę.
            if saved.light(&light.id).is_some() {
                saved.add(light.clone());
            }
        }
        for bridge in &mut saved.bridges {
            if let Some(moved) = moved(bridge, &found) {
                bridge.credentials = moved;
            }
        }
    })?;
    let (areas, locked) = areas(&config);
    Ok(Results {
        areas,
        locked,
        found,
        govee_blocked,
    })
}

fn local(service: &str) -> impl Iterator<Item = hue::mdns::Service> {
    let mut seen = HashSet::new();
    hue::mdns::browse(service)
        .into_iter()
        .filter(move |found| net::is_local(found.address) && seen.insert(found.address))
        .take(MOST_DEVICES)
}

/// Każdy pasek odpowiada osobno, więc jeden wolny nie opóźnia reszty.
fn strips() -> Vec<Light> {
    let asked: Vec<_> = local(wled::SERVICE)
        .map(|found| thread::spawn(move || wled::identify(found.address).ok()))
        .collect();
    asked
        .into_iter()
        .filter_map(|asked| asked.join().ok()?)
        .collect()
}

fn panels() -> Vec<Found> {
    local(nanoleaf::SERVICE)
        .map(|found| Found::Panels {
            address: found.address,
            name: tidy_name(&found.name, "Nanoleaf"),
        })
        .collect()
}

/// Dodane lampy z nowym adresem albo układem. Milcząca zostaje bez zmian.
fn refreshed(config: &Config, found: &[Found]) -> Vec<Light> {
    thread::scope(|scope| {
        let asked: Vec<_> = config
            .lights
            .iter()
            .map(|light| scope.spawn(move || refresh(light, found)))
            .collect();
        asked
            .into_iter()
            .filter_map(|asked| asked.join().ok()?)
            .collect()
    })
}

fn refresh(light: &Light, found: &[Found]) -> Option<Light> {
    let same = found.iter().find_map(|one| match one {
        Found::Ready(fresh) if fresh.id == light.id => Some(fresh),
        _ => None,
    });
    let fresh = match (&light.kind, same) {
        (Kind::Wled { .. }, Some(fresh)) => fresh.clone(),
        (Kind::Wled { address, .. }, None) => wled::identify(*address).ok()?,
        (Kind::Govee { segments, .. }, Some(fresh)) => with_segments(fresh.clone(), *segments),
        (
            Kind::Nanoleaf {
                address,
                label,
                token,
                ..
            },
            _,
        ) => {
            let moved = found.iter().find_map(|one| match one {
                Found::Panels { address, name } if name == label => Some(nanoleaf::host(*address)),
                _ => None,
            });
            let answer = nanoleaf::identify(moved.unwrap_or(*address), token);
            if let Err(error) = &answer
                && error.kind() == io::ErrorKind::PermissionDenied
            {
                trouble::set(&light.id, Some(Trouble::Pair));
            }
            answer.ok()?
        }
        _ => return None,
    };
    // Pod starym adresem mogło stanąć inne urządzenie.
    if fresh.id != light.id {
        return None;
    }
    trouble::set(&light.id, None);
    Some(fresh)
}

/// Liczbę odcinków zna tylko użytkownik, więc zostaje jego.
pub fn with_segments(mut light: Light, count: u8) -> Light {
    if let Kind::Govee { segments, .. } = &mut light.kind {
        *segments = count;
    }
    light
}

/// Klucz mostka z nowym adresem, jeśli router go zmienił.
fn moved(bridge: &Bridge, found: &[Found]) -> Option<Secret> {
    let address = found.iter().find_map(|one| match one {
        Found::Bridge(one) if one.id == bridge.id => Some(one.address),
        _ => None,
    })?;
    let mut credentials = open(bridge).ok()?;
    if credentials.address == address {
        return None;
    }
    credentials.address = address;
    seal(&credentials).ok()
}

pub fn seal(credentials: &hue::Credentials) -> io::Result<Secret> {
    Secret::seal(&serde_json::to_string(credentials)?)
}

/// Klucz, którego nie da się odczytać, trzeba zdobyć od nowa.
pub fn open(bridge: &Bridge) -> io::Result<hue::Credentials> {
    let text = bridge.credentials.open();
    let read = text.and_then(|text| Ok(serde_json::from_str(&text)?));
    read.map_err(|_| io::ErrorKind::PermissionDenied.into())
}

/// Strefy ze wszystkich połączonych mostków i numery tych mostków, które nie
/// przyjmują już naszego klucza.
pub fn areas(config: &Config) -> (Vec<Area>, Vec<String>) {
    let (mut all, mut locked) = (Vec::new(), Vec::new());
    for bridge in &config.bridges {
        let found = open(bridge).and_then(|credentials| hue::areas(&credentials));
        for (light, trouble) in verdicts(config, &bridge.id, &found) {
            trouble::set(light, trouble);
        }
        match found {
            Ok(found) => all.extend(found.into_iter().map(|area| Area {
                bridge: bridge.id.clone(),
                area,
            })),
            Err(error) if Trouble::of_bridge(&error) == Trouble::Pair => {
                locked.push(bridge.id.clone());
            }
            Err(_) => {}
        }
    }
    (all, locked)
}

/// Co odpowiedź mostka mówi o dodanych z niego strefach.
fn verdicts<'a>(
    config: &'a Config,
    id: &str,
    found: &io::Result<Vec<hue::Area>>,
) -> Vec<(&'a str, Option<Trouble>)> {
    let mine = config.lights.iter().filter_map(|light| match &light.kind {
        Kind::Hue { bridge, area, .. } if bridge == id => Some((light, area)),
        _ => None,
    });
    mine.map(|(light, area)| {
        let trouble = match found {
            Ok(found) if found.iter().any(|one| one.id == *area) => None,
            Ok(_) => Some(Trouble::Gone),
            Err(error) => Some(Trouble::of_bridge(error)),
        };
        (&*light.id, trouble)
    })
    .collect()
}

impl Area {
    pub fn light(&self) -> Light {
        let count = self.area.channels.max(1);
        // Prawdziwe miejsca lamp poznamy przy pierwszym połączeniu.
        let spots = (0..count).map(|n| ((n as f32 + 0.5) / count as f32, 0.5));
        Light {
            id: format!("hue:{}:{}", self.bridge, self.area.id),
            name: tidy_name(&self.area.name, "Hue"),
            kind: Kind::Hue {
                bridge: self.bridge.clone(),
                area: self.area.id.clone(),
                spots: spots.collect(),
            },
        }
    }
}

/// To, czego użytkownik jeszcze nie dodał.
pub fn is_new(found: &Found, config: &Config) -> bool {
    match found {
        Found::Ready(light) => config.light(&light.id).is_none(),
        Found::Panels { address, name } => !config.lights.iter().any(|light| {
            matches!(&light.kind, Kind::Nanoleaf { address: known, label, .. }
                if known.ip() == *address || label == name)
        }),
        Found::Bridge(bridge) => config.bridge(&bridge.id).is_none(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::wled as strip;

    fn govee(address: &str, segments: u8) -> Light {
        Light {
            id: "govee:a".into(),
            name: "Govee".into(),
            kind: Kind::Govee {
                address: address.parse().unwrap(),
                model: "H1".into(),
                segments,
            },
        }
    }

    #[test]
    fn a_lamp_found_again_gets_its_new_address_and_keeps_its_segments() {
        let found = [
            Found::Ready(govee("10.0.0.9", 1)),
            Found::Ready(strip("wled:a", 60)),
        ];
        assert_eq!(
            refresh(&govee("10.0.0.5", 12), &found),
            Some(govee("10.0.0.9", 12))
        );
        assert_eq!(
            refresh(&strip("wled:a", 30), &found),
            Some(strip("wled:a", 60))
        );
        assert_eq!(refresh(&govee("10.0.0.5", 12), &[]), None);
    }

    #[test]
    fn only_new_devices_are_offered() {
        let config = Config {
            lights: vec![strip("wled:a", 30)],
            ..Default::default()
        };
        assert!(!is_new(&Found::Ready(strip("wled:a", 60)), &config));
        assert!(is_new(&Found::Ready(strip("wled:b", 60)), &config));
        let panels = Found::Panels {
            address: "10.0.0.1".parse().unwrap(),
            name: "Canvas".into(),
        };
        assert!(is_new(&panels, &config));
    }

    #[test]
    fn each_added_area_learns_what_happened_to_it() {
        let area = |id: &str| hue::Area {
            id: id.into(),
            name: "Salon".into(),
            channels: 2,
        };
        let added = |id: &str| {
            let (bridge, area) = ("b".into(), area(id));
            Area { bridge, area }.light()
        };
        let config = Config {
            lights: vec![added("one"), added("two"), strip("wled:a", 5)],
            ..Default::default()
        };
        let of = |found| verdicts(&config, "b", &found);
        assert_eq!(
            of(Ok(vec![area("one")])),
            [("hue:b:one", None), ("hue:b:two", Some(Trouble::Gone))]
        );
        let denied = of(Err(io::ErrorKind::PermissionDenied.into()));
        assert!(denied.len() == 2 && denied.iter().all(|one| one.1 == Some(Trouble::Pair)));
        assert!(verdicts(&config, "other", &Ok(vec![])).is_empty());
    }

    #[test]
    fn an_unreadable_key_means_pairing_again() {
        let bridge = Bridge {
            id: "b".into(),
            name: "Hue".into(),
            credentials: Secret::seal("to nie jest klucz").unwrap(),
        };
        let error = open(&bridge).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn an_area_becomes_a_light_with_a_place_for_every_channel() {
        let area = |channels| Area {
            bridge: "b".into(),
            area: hue::Area {
                id: "c".into(),
                name: " ".into(),
                channels,
            },
        };
        let light = area(3).light();
        assert_eq!((&*light.id, &*light.name), ("hue:b:c", "Hue"));
        assert_eq!(light.shape().spots().len(), 3);
        // Pusta strefa nie może zepsuć zapisu.
        assert_eq!(area(0).light().shape().spots().len(), 1);
    }
}
