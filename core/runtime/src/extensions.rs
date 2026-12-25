//! Zewnętrzne integracje v1. Wątek UI odczytuje wyłącznie migawki.
//! Rozpoznanie plików samo w sobie nie uruchamia żadnego programu.
mod contract;
mod process;
use crate::config::Rgb;
pub use contract::{Control, Device, Manifest, Widget};
use process::Process;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_PACKAGES: usize = 32;
const MAX_BINARY: u64 = 128 * 1024 * 1024;

#[derive(Clone)]
pub struct Package {
    pub manifest: Manifest,
    pub digest: String,
    pub enabled: bool,
    pub failed: bool,
    pub devices: Vec<Device>,
}

impl Package {
    pub fn instance(&self, device: &Device) -> String {
        format!("sdk:{}:{}", self.manifest.id, device.id)
    }
}

#[derive(Clone, Default)]
pub struct Catalog {
    pub packages: Vec<Package>,
    pub invalid: usize,
}

type Client = Arc<Mutex<Option<Process>>>;

#[derive(Default)]
struct Registry {
    catalog: Arc<Catalog>,
    clients: BTreeMap<String, Client>,
}

static REGISTRY: std::sync::LazyLock<Mutex<Registry>> = std::sync::LazyLock::new(Default::default);
// Tylko operacje wykonywane w tle. Zwykła wymiana klatek nie wymaga tego zamka.
static SCAN: Mutex<()> = Mutex::new(());

pub fn catalog() -> Arc<Catalog> {
    REGISTRY.lock().unwrap().catalog.clone()
}

pub fn directory() -> io::Result<PathBuf> {
    let path = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(ErrorKind::NotFound)?;
    Ok(path.join("NGineHub").join("integrations"))
}

fn ordinary(path: &Path, folder: bool) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_attributes() & 0x400 != 0
        || (if folder {
            !meta.is_dir()
        } else {
            !meta.is_file()
        })
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(())
}

fn read_small(path: &Path) -> io::Result<Vec<u8>> {
    ordinary(path, false)?;
    let mut bytes = Vec::new();
    File::open(path)?.take(8193).read_to_end(&mut bytes)?;
    if bytes.len() > 8192 {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

struct Candidate {
    manifest: Manifest,
    path: PathBuf,
    digest: String,
    // Na czas porównania i startu nie pozwalamy podmienić EXE.
    _lock: File,
}

impl Candidate {
    fn read(root: &Path, id: &str) -> io::Result<Self> {
        if !contract::identifier(id) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let folder = root.join(id);
        ordinary(root, true)?;
        ordinary(&folder, true)?;
        let bytes = read_small(&folder.join("integration.json"))?;
        let manifest = Manifest::parse(&bytes, id)?;
        let path = folder.join("provider.exe");
        ordinary(&path, false)?;
        let mut file = File::options().read(true).share_mode(1).open(&path)?;
        if !(1..=MAX_BINARY).contains(&file.metadata()?.len()) {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut hash = Sha256::new();
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(&bytes);
        let mut buffer = [0; 32768];
        loop {
            let count = file.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
        }
        let digest = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        Ok(Self {
            manifest,
            path,
            digest,
            _lock: file,
        })
    }
}

fn approvals(root: &Path) -> PathBuf {
    root.with_file_name("integration-consent.json")
}

fn load_consent(root: &Path) -> io::Result<BTreeMap<String, String>> {
    match read_small(&approvals(root)) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(BTreeMap::new()),
        bytes => Ok(serde_json::from_slice(&bytes?)?),
    }
}

/// Zgoda dotyczy konkretnej wersji z widocznej karty, również po F5.
pub fn authorize(package: &Package, enabled: bool) -> io::Result<()> {
    let _guard = SCAN.lock().unwrap();
    change_consent(&directory()?, package, enabled)
}

fn change_consent(root: &Path, package: &Package, enabled: bool) -> io::Result<()> {
    let mut approved = load_consent(root)?;
    let id = &package.manifest.id;
    if enabled {
        let candidate = Candidate::read(root, id)?;
        if candidate.digest != package.digest {
            return Err(ErrorKind::Interrupted.into());
        }
        approved.insert(id.clone(), candidate.digest);
    } else {
        approved.remove(id);
    }
    let path = approvals(root);
    let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or(ErrorKind::InvalidInput)?)?;
    let data = serde_json::to_vec_pretty(&approved)?;
    if data.len() > 8192 {
        return Err(ErrorKind::InvalidData.into());
    }
    file.write_all(&data)?;
    file.persist(path).map_err(|why| why.error)?;
    Ok(())
}

fn ask(client: &Client, request: Value) -> io::Result<Value> {
    let mut process = client.lock().unwrap();
    let result = process
        .as_mut()
        .ok_or(ErrorKind::NotConnected)?
        .call(&request);
    match result {
        Ok(reply) if reply.get("ok").and_then(Value::as_bool) == Some(true) => Ok(reply),
        Ok(_) => Err(ErrorKind::InvalidData.into()),
        Err(error) => {
            process.take();
            Err(error)
        }
    }
}

impl Registry {
    fn discover(&self, root: &Path) -> io::Result<Self> {
        let folders = match fs::read_dir(root) {
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            result => result?,
        };
        ordinary(root, true)?;
        let mut catalog = Catalog::default();
        let approved = load_consent(root).unwrap_or_else(|_| {
            catalog.invalid += 1;
            BTreeMap::new()
        });
        let mut clients = BTreeMap::new();
        for folder in folders
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .take(MAX_PACKAGES + 1)
        {
            let id = folder.file_name().to_string_lossy().into_owned();
            let Ok(file) = Candidate::read(root, &id) else {
                catalog.invalid += 1;
                continue;
            };
            if catalog.packages.len() >= MAX_PACKAGES {
                catalog.invalid += 1;
                break;
            }
            let enabled = approved.get(&id) == Some(&file.digest);
            let mut devices = Vec::new();
            let mut failed = false;
            if enabled {
                let existing = self
                    .catalog
                    .packages
                    .iter()
                    .find(|p| p.manifest.id == id && p.digest == file.digest)
                    .and_then(|_| self.clients.get(&id))
                    .filter(|c| c.lock().unwrap().is_some())
                    .cloned();
                let client = existing.or_else(|| {
                    Process::start(&file.path)
                        .ok()
                        .map(|child| Arc::new(Mutex::new(Some(child))))
                });
                let result = client
                    .ok_or_else(|| io::Error::from(ErrorKind::NotConnected))
                    .and_then(|client| {
                        let response = ask(
                            &client,
                            json!({"op":"scan","api":1,"language":crate::i18n::language().code()}),
                        )?;
                        let list = contract::devices(response)?;
                        clients.insert(id, client);
                        Ok(list)
                    });
                match result {
                    Ok(list) => devices = list,
                    Err(_) => failed = true,
                }
            }
            catalog.packages.push(Package {
                manifest: file.manifest,
                digest: file.digest,
                enabled,
                failed,
                devices,
            });
        }
        catalog
            .packages
            .sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        Ok(Self {
            catalog: Arc::new(catalog),
            clients,
        })
    }
}

/// Skan lub zatwierdzenie zmiany odbywa się poza wątkiem okna. Podmiana
/// gotowego katalogu jest krótka, nawet jeśli dostawca nie odpowiedział.
pub fn scan() -> Arc<Catalog> {
    let _guard = SCAN.lock().unwrap();
    let current = {
        let state = REGISTRY.lock().unwrap();
        Registry {
            catalog: state.catalog.clone(),
            clients: state.clients.clone(),
        }
    };
    let next = directory()
        .and_then(|root| current.discover(&root))
        .unwrap_or_else(|_| Registry {
            catalog: Arc::new(Catalog {
                invalid: 1,
                ..Default::default()
            }),
            ..Default::default()
        });
    let result = next.catalog.clone();
    *REGISTRY.lock().unwrap() = next;
    result
}

pub fn set(package: &Package, device: &str, control: &str, value: Value) -> io::Result<()> {
    let id = &package.manifest.id;
    let client = {
        let state = REGISTRY.lock().unwrap();
        let ui = state
            .catalog
            .packages
            .iter()
            .find(|p| p.manifest.id == *id && p.digest == package.digest)
            .and_then(|p| p.devices.iter().find(|d| d.id == device))
            .and_then(|d| d.controls.iter().find(|c| c.id == control))
            .ok_or(ErrorKind::NotFound)?;
        if !ui.widget.accepts(&value) {
            return Err(ErrorKind::InvalidInput.into());
        }
        state
            .clients
            .get(id)
            .cloned()
            .ok_or(ErrorKind::NotConnected)?
    };
    ask(
        &client,
        json!({"op":"set", "device":device, "control":control, "value":value}),
    )
    .map(|_| ())
}

/// Brak diod w poleceniu kończy wspólne sterowanie danym egzemplarzem.
pub fn rgb(instance: &str, colors: &[Rgb]) -> io::Result<()> {
    let (id, device) = instance
        .strip_prefix("sdk:")
        .and_then(|id| id.split_once(':'))
        .ok_or(ErrorKind::InvalidInput)?;
    let client = {
        let state = REGISTRY.lock().unwrap();
        let d = state
            .catalog
            .packages
            .iter()
            .find(|p| p.manifest.id == id)
            .and_then(|p| p.devices.iter().find(|d| d.id == device))
            .ok_or(ErrorKind::NotFound)?;
        if d.leds == 0 || (!colors.is_empty() && d.leds != colors.len()) {
            return Err(ErrorKind::InvalidInput.into());
        }
        state
            .clients
            .get(id)
            .cloned()
            .ok_or(ErrorKind::NotConnected)?
    };
    ask(
        &client,
        json!({"op":"rgb", "device":device, "colors":colors}),
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("integrations");
        let sample = root.join("sample-light");
        fs::create_dir_all(&sample).unwrap();
        fs::write(
            sample.join("integration.json"),
            br#"{"api":1,"id":"sample-light","name":"Demo","vendor":"Test"}"#,
        )
        .unwrap();
        fs::write(sample.join("provider.exe"), b"fixture").unwrap();
        (dir, root)
    }

    #[test]
    fn new_changed_and_revoked_providers_never_start_during_discovery() {
        let (_dir, root) = fixture();
        let state = Registry::default().discover(&root).unwrap();
        let card = &state.catalog.packages[0];
        assert!(!card.enabled && !card.failed && state.clients.is_empty());
        change_consent(&root, card, true).unwrap();
        fs::write(root.join("sample-light/provider.exe"), b"other").unwrap();
        assert!(change_consent(&root, card, true).is_err());
        let next = state.discover(&root).unwrap();
        assert!(!next.catalog.packages[0].enabled && next.clients.is_empty());
        change_consent(&root, card, false).unwrap();
        assert!(load_consent(&root).unwrap().is_empty());
    }

    /// Wymaga kompilacji dołączonego przykładu przez sdk/build.ps1.
    #[test]
    #[ignore = "uruchamia lokalnie skompilowany przykład SDK w katalogu tymczasowym"]
    fn sdk_provider_roundtrip() {
        let (_dir, root) = fixture();
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/sdk/sample-light");
        for name in ["integration.json", "provider.exe"] {
            fs::copy(demo.join(name), root.join("sample-light").join(name)).unwrap();
        }
        let initial = Registry::default().discover(&root).unwrap();
        let package = &initial.catalog.packages[0];
        assert!(!package.enabled && initial.clients.is_empty());
        change_consent(&root, package, true).unwrap();
        let active = initial.discover(&root).unwrap();
        let package = &active.catalog.packages[0];
        assert!(package.enabled && !package.failed);
        let pad = &package.devices[0];
        assert_eq!(package.instance(pad), "sdk:sample-light:pad1");
        assert_eq!(pad.leds, 8);
        let client = &active.clients["sample-light"];
        let scan = || {
            contract::devices(ask(client, json!({"op":"scan","api":1,"language":"en"})).unwrap())
                .unwrap()
        };
        ask(
            client,
            json!({"op":"set","device":"pad1","control":"brightness","value":35}),
        )
        .unwrap();
        assert!(matches!(
            scan()[0].controls[1].widget,
            Widget::Slider { value: 35, .. }
        ));
        ask(
            client,
            json!({"op":"rgb","device":"pad1","colors":vec![Rgb(255,0,0);8]}),
        )
        .unwrap();
        assert!(
            matches!(&scan()[0].controls[3].widget, Widget::Text {value} if value.contains("#FF0000"))
        );
        ask(client, json!({"op":"rgb","device":"pad1","colors":[]})).unwrap();
        assert!(matches!(&scan()[0].controls[3].widget, Widget::Text {value} if value=="Online"));
        change_consent(&root, package, false).unwrap();
        assert!(active.discover(&root).unwrap().clients.is_empty());
    }
}
