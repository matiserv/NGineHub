//! Philips Hue przez Entertainment API. Opis protokołu i źródła są
//! w `docs/protocols/hue.md`.

mod bridge;
#[cfg(test)]
mod fake;
mod https;
mod lights;
pub(crate) mod mdns;
mod stream;

use std::fmt;
use std::io;
use std::net::IpAddr;

use ngine_core::lights::{Output, Shape};
use serde::{Deserialize, Serialize};

use bridge::{Bridge, HTTPS, Holder};
use lights::{Lights, Session};

/// Mostek znaleziony w sieci lokalnej.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub id: String,
    pub name: String,
    pub address: IpAddr,
}

/// Dostęp do sparowanego mostka. Oba klucze pozwalają sterować lampami, więc
/// nie wolno ich pokazywać ani zapisywać w dzienniku.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Credentials {
    pub bridge: String,
    /// Router może przydzielić mostkowi inny adres. Numer zostaje, więc nowy
    /// adres można wziąć z `discover`, a certyfikat pilnuje, czy to ten sam.
    pub address: IpAddr,
    key: String,
    secret: String,
    /// SHA-256 certyfikatu z chwili parowania.
    certificate: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("bridge", &self.bridge)
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

/// Strefa rozrywki ustawiona w aplikacji Hue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub id: String,
    pub name: String,
    pub channels: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairError {
    /// Trzeba wcisnąć przycisk na mostku i spróbować jeszcze raz.
    PressButton,
    Unreachable,
    Refused,
}

/// Mostki w sieci lokalnej. Trwa około 2,5 sekundy.
pub fn discover() -> io::Result<Vec<Found>> {
    mdns::browse("_hue._tcp.local").map(known)
}

fn known(services: Vec<mdns::Service>) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for service in services {
        let Some(id) = service.text("bridgeid") else {
            continue;
        };
        let id = id.to_ascii_lowercase();
        if found.iter().all(|one| one.id != id) {
            found.push(Found {
                id,
                name: service.name,
                address: service.address,
            });
        }
    }
    found
}

/// Jedna próba parowania. Certyfikat z tego połączenia staje się jedynym,
/// jaki program później przyjmie.
pub fn pair(found: &Found) -> Result<Credentials, PairError> {
    let (key, secret, certificate) = bridge::pair((found.address, HTTPS).into())?;
    Ok(Credentials {
        bridge: found.id.clone(),
        address: found.address,
        key,
        secret,
        certificate,
    })
}

/// `PermissionDenied` oznacza, że mostek trzeba sparować jeszcze raz.
pub fn areas(credentials: &Credentials) -> io::Result<Vec<Area>> {
    let list = Bridge::new(credentials)?.configurations()?;
    Ok(list.into_iter().map(Area::from).collect())
}

/// Nie włącza jeszcze strefy, robi to pierwsza klatka. Oprócz błędów z `areas`
/// zwraca `NotFound`, gdy strefy już nie ma, i `ResourceBusy`, gdy świeci nią
/// inny program.
pub fn open(credentials: &Credentials, area: &str) -> io::Result<(Shape, Box<dyn Output>)> {
    let (shape, lights) = open_on(Bridge::new(credentials)?, area)?;
    Ok((shape, Box::new(lights)))
}

fn open_on(bridge: Bridge, area: &str) -> io::Result<(Shape, Lights)> {
    let configuration = bridge.configuration(area)?;
    let application = bridge.application()?;
    let holder = configuration.holder(&application);
    if holder == Holder::Other {
        return Err(io::ErrorKind::ResourceBusy.into());
    }
    let session = Session {
        bridge,
        application,
        area: area.to_owned(),
        channels: configuration.channels(),
    };
    let lights = Lights::new(session, holder == Holder::Us);
    Ok((configuration.shape(), lights))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fake::Fake;

    #[test]
    fn only_services_with_a_bridge_number_are_listed_once() {
        let service = |text: &str, last| {
            let address = IpAddr::from([192, 168, 1, last]);
            mdns::Service::new("Hue Bridge", address, &[text])
        };
        let found = known(vec![
            service("bridgeid=001788FFFE123456", 2),
            service("bridgeid=001788fffe123456", 3),
            service("model=x", 4),
        ]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "001788fffe123456");
        assert_eq!(found[0].address, IpAddr::from([192, 168, 1, 2]));
    }

    #[test]
    fn pairing_waits_for_the_button_and_pins_the_certificate() {
        let fake = Fake::start();
        let error = bridge::pair(fake.address).unwrap_err();
        assert_eq!(error, PairError::PressButton);
        fake.press();
        let (key, secret, certificate) = bridge::pair(fake.address).unwrap();
        assert_eq!((&*key, &*secret), (fake::KEY, fake::SECRET));
        assert_eq!(certificate, fake.certificate);
    }

    #[test]
    fn another_certificate_never_gets_the_key() {
        let (real, other) = (Fake::start(), Fake::start());
        let mut credentials = real.credentials();
        let ask = |credentials: &Credentials| {
            let stream = real.address;
            Bridge::at(other.address, stream, credentials)
                .unwrap()
                .configurations()
        };
        let refused = ask(&credentials).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(other.requests(), 0);
        credentials.certificate.clone_from(&other.certificate);
        let areas: Vec<Area> = ask(&credentials)
            .unwrap()
            .into_iter()
            .map(Area::from)
            .collect();
        assert_eq!(areas[0].name, "Biurko");
        assert_eq!(other.requests(), 1);
        // Unieważniony klucz też wymaga ponownego parowania.
        credentials.key = "old".into();
        let refused = ask(&credentials).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn credentials_survive_saving_and_never_show_the_keys() {
        let credentials = Fake::start().credentials();
        let text = serde_json::to_string(&credentials).unwrap();
        assert!(serde_json::from_str::<Credentials>(&text).unwrap() == credentials);
        let shown = format!("{credentials:?}");
        assert!(
            !shown.contains(fake::KEY) && !shown.contains(fake::SECRET),
            "{shown}"
        );
    }
}
