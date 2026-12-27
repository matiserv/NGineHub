//! Zgody programów i ich klucze.

use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const MAX_BYTES: u64 = 64 * 1024;
const MAX_PROGRAMS: usize = 32;
const MAX_WAITING: usize = 3;
const PATIENCE: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    #[default]
    Read,
    Control,
    Screens,
    Chatmix,
    ScreensChatmix,
    Lighting,
    Batteries,
    GameProfiles,
}

impl Access {
    pub fn sdk(self) -> bool {
        !matches!(self, Self::Read | Self::Control)
    }
    pub fn screens(self) -> bool {
        matches!(self, Self::Screens | Self::ScreensChatmix)
    }
    pub fn chatmix(self) -> bool {
        matches!(self, Self::Chatmix | Self::ScreensChatmix)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    pub id: u32,
    pub name: String,
    pub access: Access,
    /// SHA-256 klucza. Samego klucza hub nie zapisuje.
    hash: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Programs {
    pub enabled: bool,
    /// Połączenia z innych urządzeń w sieci domowej.
    pub lan: bool,
    pub list: Vec<Program>,
}

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn new_token() -> io::Result<String> {
    Ok(format!("ngine_{}", hex(&random::<32>()?)))
}

fn hash(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

/// Nazwa widoczna w prośbie o zgodę nie może udawać innego tekstu.
fn clean(name: &str) -> Option<String> {
    let name = name.trim();
    let fits = (1..=60).contains(&name.chars().count());
    let plain = !name.chars().any(|c| {
        c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}')
    });
    (fits && plain).then(|| name.to_owned())
}

impl Programs {
    fn path() -> io::Result<PathBuf> {
        Ok(ngine_platform::data_dir()?.join("api.json"))
    }

    pub fn load() -> io::Result<Self> {
        Self::read(&Self::path()?)
    }

    pub fn save(&self) -> io::Result<()> {
        self.write(&Self::path()?)
    }

    pub(super) fn read(path: &Path) -> io::Result<Self> {
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut text = String::new();
        file.take(MAX_BYTES).read_to_string(&mut text)?;
        serde_json::from_str(&text).map_err(io::Error::other)
    }

    pub(super) fn write(&self, path: &Path) -> io::Result<()> {
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(folder)?;
        let mut temp = tempfile::NamedTempFile::new_in(folder)?;
        temp.write_all(&serde_json::to_vec_pretty(self)?)?;
        temp.persist(path).map_err(|error| error.error)?;
        Ok(())
    }

    pub(super) fn add(&mut self, name: &str, access: Access, token: &str) -> Option<u32> {
        if self.list.len() >= MAX_PROGRAMS {
            return None;
        }
        let id = self
            .list
            .iter()
            .map(|program| program.id)
            .max()
            .unwrap_or(0)
            + 1;
        self.list.push(Program {
            id,
            name: clean(name)?,
            access,
            hash: hash(token),
        });
        Some(id)
    }

    /// Porównujemy skróty, więc czas odpowiedzi nie zdradza klucza.
    pub(super) fn find(&self, token: &str) -> Option<Program> {
        let wanted = hash(token);
        let mut programs = self.list.iter();
        programs.find(|program| program.hash == wanted).cloned()
    }
}

/// Prośba programu o dostęp. Ten sam kod widać w nim i w hubie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub id: String,
    pub code: String,
    pub name: String,
    pub access: Access,
    pub(super) token: Option<String>,
    denied: bool,
    since: Instant,
}

#[derive(Default)]
pub(super) struct Pairings(Vec<Pairing>);

impl Pairings {
    fn forget_old(&mut self, now: Instant) {
        self.0.retain(|pairing| now - pairing.since < PATIENCE);
    }

    pub fn ask(&mut self, name: &str, access: Access, now: Instant) -> io::Result<Option<Pairing>> {
        self.forget_old(now);
        let Some(name) = clean(name) else {
            return Ok(None);
        };
        if self.0.len() >= MAX_WAITING {
            return Ok(None);
        }
        let number = u32::from_le_bytes(random()?) % 1_000_000;
        let pairing = Pairing {
            id: hex(&random::<16>()?),
            code: format!("{:03} {:03}", number / 1000, number % 1000),
            name,
            access,
            token: None,
            denied: false,
            since: now,
        };
        self.0.push(pairing.clone());
        Ok(Some(pairing))
    }

    pub fn waiting(&mut self, now: Instant) -> Vec<Pairing> {
        self.forget_old(now);
        let open = |pairing: &&Pairing| pairing.token.is_none() && !pairing.denied;
        self.0.iter().filter(open).cloned().collect()
    }

    pub fn decide(&mut self, id: &str, allow: bool, now: Instant) -> Option<Pairing> {
        self.forget_old(now);
        let pairing = self.0.iter_mut().find(|pairing| pairing.id == id)?;
        if pairing.token.is_some() || pairing.denied {
            return None;
        }
        if allow {
            pairing.token = Some(new_token().ok()?);
        } else {
            pairing.denied = true;
        }
        Some(pairing.clone())
    }

    /// Odpowiedź dla programu. Klucz można odebrać tylko raz.
    pub fn collect(&mut self, id: &str, now: Instant) -> Option<Value> {
        self.forget_old(now);
        let at = self.0.iter().position(|pairing| pairing.id == id)?;
        let pairing = &self.0[at];
        if pairing.denied {
            self.0.remove(at);
            return Some(json!({"state": "denied"}));
        }
        let Some(token) = pairing.token.clone() else {
            return Some(json!({"state": "waiting"}));
        };
        self.0.remove(at);
        Some(json!({"state": "allowed", "key": token}))
    }
}
