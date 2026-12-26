//! Zewnętrzne integracje v1 i v2. Wątek UI odczytuje wyłącznie migawki.
//! Rozpoznanie plików samo w sobie nie uruchamia żadnego programu.
mod contract;
mod drawing;
mod hardware;
mod process;
mod settings;
use crate::config::Rgb;
use crate::device::{self, Battery, Connection, Settings, Storage};
pub use contract::{Control, Device, Manifest, Widget};
pub use drawing::{Drawing, KeyBlock, Mark, Picture, Side};
pub use hardware::Known;
use process::{Process, TIMEOUT};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_PACKAGES: usize = 32;
const MAX_BINARY: u64 = 128 * 1024 * 1024;
/// Opis rysunków może być dłuższy niż cztery pola pierwszej wersji.
const MAX_MANIFEST: u64 = 64 * 1024;
const MAX_CONSENT: u64 = 8192;
/// Odczyt i zapis ustawień to nieraz kilkadziesiąt raportów HID.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct Package {
    pub manifest: Manifest,
    pub digest: String,
    pub enabled: bool,
    pub failed: bool,
    pub devices: Vec<Device>,
    /// Paczka bez programu: tylko opis urządzeń i rysunki.
    pub file_only: bool,
}

impl Package {
    pub fn instance(&self, device: &Device) -> String {
        format!("sdk:{}:{}", self.manifest.id, device.id)
    }

    /// Urządzenia opisane samym plikiem, tylko po zgodzie użytkownika.
    pub fn hardware(&self) -> &'static [Known] {
        if !self.enabled {
            return &[];
        }
        hardware::permanent(&self.digest, &self.manifest.hardware)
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

fn read_small(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    ordinary(path, false)?;
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

struct Candidate {
    manifest: Manifest,
    digest: String,
    /// `None` w paczce z samym opisem.
    program: Option<Program>,
}

struct Program {
    path: PathBuf,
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
        let bytes = read_small(&folder.join("integration.json"), MAX_MANIFEST)?;
        let mut manifest = Manifest::parse(&bytes, id)?;
        let path = folder.join("provider.exe");
        let mut hash = Sha256::new();
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(&bytes);
        let described = !manifest.hardware.is_empty();
        let absent = fs::symlink_metadata(&path).is_err_and(|e| e.kind() == ErrorKind::NotFound);
        if absent && (described || !manifest.artwork.is_empty()) {
            drawing::load(&folder, &mut manifest.artwork, |part| hash.update(part))?;
            return Ok(Self {
                manifest,
                digest: text(hash),
                program: None,
            });
        }
        // Opis sprzętu obok programu mógłby ukryć, że program też działa.
        if described {
            return Err(ErrorKind::InvalidData.into());
        }
        ordinary(&path, false)?;
        let mut file = File::options().read(true).share_mode(1).open(&path)?;
        if !(1..=MAX_BINARY).contains(&file.metadata()?.len()) {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut buffer = [0; 32768];
        loop {
            let count = file.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
        }
        drawing::load(&folder, &mut manifest.artwork, |part| hash.update(part))?;
        Ok(Self {
            manifest,
            digest: text(hash),
            program: Some(Program { path, _lock: file }),
        })
    }
}

fn text(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn approvals(root: &Path) -> PathBuf {
    root.with_file_name("integration-consent.json")
}

fn load_consent(root: &Path) -> io::Result<BTreeMap<String, String>> {
    match read_small(&approvals(root), MAX_CONSENT) {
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
    if data.len() as u64 > MAX_CONSENT {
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
        .call(&request, TIMEOUT);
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
            if let Some(program) = file.program.as_ref().filter(|_| enabled) {
                let existing = self
                    .catalog
                    .packages
                    .iter()
                    .find(|p| p.manifest.id == id && p.digest == file.digest)
                    .and_then(|_| self.clients.get(&id))
                    .filter(|c| c.lock().unwrap().is_some())
                    .cloned();
                let client = existing.or_else(|| {
                    Process::start(&program.path)
                        .ok()
                        .map(|child| Arc::new(Mutex::new(Some(child))))
                });
                let result = client
                    .ok_or_else(|| io::Error::from(ErrorKind::NotConnected))
                    .and_then(|client| {
                        let response = ask(
                            &client,
                            json!({"op":"scan","api":file.manifest.api,"language":crate::i18n::language().code()}),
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
                file_only: file.program.is_none(),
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

/// Paczka i urządzenie, do którego należy klucz egzemplarza.
fn find<'a>(state: &'a Registry, instance: &str) -> Option<(&'a Package, &'a Device)> {
    let (id, device) = instance.strip_prefix("sdk:")?.split_once(':')?;
    let package = state
        .catalog
        .packages
        .iter()
        .find(|p| p.manifest.id == id)?;
    let device = package.devices.iter().find(|d| d.id == device)?;
    Some((package, device))
}

/// Ustawienia urządzenia z paczki v2 za tym samym interfejsem, co w markach
/// wbudowanych. Urządzenie v1 ma tylko światła i własne kontrolki.
pub struct Link {
    instance: String,
}

impl Link {
    pub fn new(instance: String) -> Self {
        Self { instance }
    }

    /// `None`, gdy urządzenie nie zgłosiło tej możliwości.
    fn ask(
        &self,
        op: &str,
        extra: Value,
        offers: impl FnOnce(&Device) -> bool,
    ) -> Result<Option<Value>, device::Error> {
        let (client, mut request) = {
            let state = REGISTRY.lock().unwrap();
            let (package, device) =
                find(&state, &self.instance).ok_or(device::Error::Unavailable)?;
            if !offers(device) {
                return Ok(None);
            }
            let client = state.clients.get(&package.manifest.id).cloned();
            (
                client.ok_or(device::Error::Unavailable)?,
                json!({"op": op, "device": device.id}),
            )
        };
        if let (Some(request), Value::Object(extra)) = (request.as_object_mut(), extra) {
            request.extend(extra);
        }
        let mut process = client.lock().unwrap();
        let running = process.as_mut().ok_or(device::Error::Unavailable)?;
        match running.call(&request, PATIENCE) {
            Ok(reply) if reply["ok"] == true => Ok(Some(reply)),
            Ok(reply) => Err(settings::error(&reply)),
            Err(_) => {
                process.take();
                Err(device::Error::Unavailable)
            }
        }
    }

    fn settings(&self, op: &str, extra: Value) -> Result<Settings, device::Error> {
        match self.ask(op, extra, |device| device.settings)? {
            Some(reply) => settings::parse(reply),
            None => Ok(Settings::new(Storage::Device, device::Origin::Device)),
        }
    }
}

impl Connection for Link {
    fn read(&self) -> Result<Settings, device::Error> {
        self.settings("read", Value::Null)
    }

    fn battery(&self) -> Result<Option<Battery>, device::Error> {
        match self.ask("battery", Value::Null, |device| device.battery)? {
            Some(reply) => settings::battery(reply),
            None => Ok(None),
        }
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, device::Error> {
        let changes = settings::changes(before, after);
        let stored = self.settings("write", json!({"changes": changes}))?;
        stored.confirm(before, after)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, device::Error> {
        self.settings("profile", json!({"number": number}))
    }

    fn restore_factory(&self) -> Result<Settings, device::Error> {
        self.settings("factory", Value::Null)
    }
}

/// Brak diod w poleceniu kończy wspólne sterowanie danym egzemplarzem.
pub fn rgb(instance: &str, colors: &[Rgb]) -> io::Result<()> {
    let (client, device) = {
        let state = REGISTRY.lock().unwrap();
        let (package, device) = find(&state, instance).ok_or(ErrorKind::NotFound)?;
        if device.leds == 0 || (!colors.is_empty() && device.leds != colors.len()) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let client = state.clients.get(&package.manifest.id).cloned();
        (client.ok_or(ErrorKind::NotConnected)?, device.id.clone())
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

    #[test]
    fn a_package_without_a_program_needs_consent_and_starts_nothing() {
        let (_dir, root) = fixture();
        let slot = root.join("sample-device");
        fs::create_dir(&slot).unwrap();
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sdk/sample-device");
        for name in ["integration.json", "keyboard.svg"] {
            fs::copy(demo.join(name), slot.join(name)).unwrap();
        }
        let find = |state: &Registry| -> Option<Package> {
            let mut packages = state.catalog.packages.iter();
            packages.find(|p| p.manifest.id == "sample-device").cloned()
        };
        let state = Registry::default().discover(&root).unwrap();
        let package = find(&state).unwrap();
        assert!(package.file_only && !package.enabled && package.hardware().is_empty());
        change_consent(&root, &package, true).unwrap();
        let state = state.discover(&root).unwrap();
        let package = find(&state).unwrap();
        assert_eq!(package.hardware().len(), 3);
        assert!(!package.failed && state.clients.is_empty());
        // Dołożony później program unieważnia całą paczkę.
        fs::write(slot.join("provider.exe"), b"program").unwrap();
        assert!(find(&state.discover(&root).unwrap()).is_none());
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

    /// Wymaga kompilacji dołączonego przykładu przez sdk/build.ps1.
    #[test]
    #[ignore = "uruchamia lokalnie skompilowany przykład SDK w katalogu tymczasowym"]
    fn the_second_version_has_settings_battery_and_its_own_drawing() {
        let (_dir, root) = fixture();
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/sdk/sample-mouse");
        let slot = root.join("sample-mouse");
        fs::create_dir(&slot).unwrap();
        for name in ["integration.json", "provider.exe", "mouse.svg"] {
            fs::copy(demo.join(name), slot.join(name)).unwrap();
        }
        let find = |state: &Registry| -> Package {
            let mut packages = state.catalog.packages.iter();
            packages
                .find(|package| package.manifest.id == "sample-mouse")
                .unwrap()
                .clone()
        };
        let initial = Registry::default().discover(&root).unwrap();
        let package = find(&initial);
        assert!(package.manifest.artwork[0].buttons().count() == 5);
        change_consent(&root, &package, true).unwrap();
        let active = initial.discover(&root).unwrap();
        let mouse = &find(&active).devices[0];
        assert!(mouse.settings && mouse.battery);
        let shape = mouse.shape(crate::layout::Element::Mouse).unwrap();
        assert_eq!(shape.spots().len(), 2);

        let client = &active.clients["sample-mouse"];
        let talk = |request| ask(client, request).unwrap();
        let before = settings::parse(talk(json!({"op":"read","device":"mouse1"}))).unwrap();
        let mut wanted = before.clone();
        let dpi = device::Setting::DpiStage(1);
        assert!(wanted.set(dpi, device::Value::Number(3200)));
        let changes = settings::changes(&before, &wanted);
        let reply = talk(json!({"op":"write","device":"mouse1","changes":changes}));
        let stored = settings::parse(reply).unwrap().confirm(&before, &wanted);
        assert_eq!(stored.unwrap().number(dpi), Some(3200));
        let battery = settings::battery(talk(json!({"op":"battery","device":"mouse1"})));
        assert_eq!(battery.unwrap().unwrap().percent, 72);

        // Zmieniony rysunek to już inna paczka.
        fs::write(slot.join("mouse.svg"), "<svg viewBox='0 0 1 1'/>").unwrap();
        assert!(!find(&active.discover(&root).unwrap()).enabled);
    }
}
