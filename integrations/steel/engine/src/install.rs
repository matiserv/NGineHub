//! Wpina efekty w słuchawki i mikrofon i wypina je bez śladu. Wymaga praw administratora,
//! więc działa w osobnym, krótkim uruchomieniu tego programu.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use std::{env, fs, thread};

use anyhow::{Context, Result, bail, ensure};
use steelngine_effect::apo::FLAGS;
use steelngine_effect::{Role, share};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_CREATE_SUB_KEY, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD,
    REG_MULTI_SZ, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RRF_RT_ANY, RRF_RT_REG_DWORD,
    RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW,
    RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::core::HSTRING;

const LIBRARY: &str = "steelngine_effect.dll";
const DEVICES: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio";
const AUDIO: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Audio";
const CLASSES: &str = r"SOFTWARE\Classes";
const OWN: &str = r"SOFTWARE\SteelNGine";
/// Zwykłe przetwarzanie dźwięku, w odróżnieniu od „surowego”.
const DEFAULT_MODE: &str = "{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}";
const UNSIGNED: &str = "DisableProtectedAudioDG";

/// Rejestr, a w testach jego kopia w bezpiecznym miejscu.
struct Registry {
    root: HKEY,
    base: String,
}

impl Registry {
    fn system() -> Self {
        Self {
            root: HKEY_LOCAL_MACHINE,
            base: String::new(),
        }
    }

    fn path(&self, key: &str) -> HSTRING {
        HSTRING::from(format!("{}{key}", self.base))
    }

    // Pytamy tylko o obecność wpisu. Lista sterownika może być dłuższa niż
    // bufor list(), a błąd odczytu nie oznacza, że miejsce jest wolne.
    fn driver_effects(&self, role: Role, device: &str) -> Result<bool> {
        let key = self.path(&fx_key(role, device)?);
        let name = HSTRING::from(place(role).composite);
        let mut size = 0;
        let result = unsafe {
            RegGetValueW(
                self.root,
                &key,
                &name,
                RRF_RT_ANY,
                None,
                None,
                Some(&mut size),
            )
        };
        if result == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        result
            .ok()
            .context("nie udało się sprawdzić efektów sterownika")?;
        Ok(true)
    }

    fn check_effect_slot(&self, role: Role, device: &str) -> Result<()> {
        if self.driver_effects(role, device)? {
            match role {
                Role::Channels => bail!(
                    "sterownik wyjścia ma własny zestaw efektów. Wybierz inne wyjście w zakładce Miks. ChatMix działa bez osobnych korektorów"
                ),
                Role::Voice => bail!(
                    "sterownik mikrofonu ma własny zestaw efektów. Wybierz inny mikrofon lub użyj wirtualnego kabla"
                ),
            }
        }
        Ok(())
    }

    fn text(&self, key: &str, name: &str) -> Option<String> {
        let mut text = [0u16; 512];
        let mut size = size_of_val(&text) as u32;
        let out = Some(text.as_mut_ptr().cast());
        let (key, name) = (self.path(key), HSTRING::from(name));
        unsafe {
            RegGetValueW(
                self.root,
                &key,
                &name,
                RRF_RT_REG_SZ,
                None,
                out,
                Some(&mut size),
            )
        }
        .ok()
        .ok()?;
        let end = (size as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&text[..end]))
    }

    /// Lista tekstów, rozdzielona i zakończona zerami.
    fn list(&self, key: &str, name: &str) -> Option<String> {
        let mut text = [0u16; 1024];
        let mut size = size_of_val(&text) as u32;
        let out = Some(text.as_mut_ptr().cast());
        let (key, name) = (self.path(key), HSTRING::from(name));
        let kind = RRF_RT_REG_MULTI_SZ;
        unsafe { RegGetValueW(self.root, &key, &name, kind, None, out, Some(&mut size)) }
            .ok()
            .ok()?;
        let text = String::from_utf16_lossy(&text[..size as usize / 2]);
        Some(text.trim_end_matches('\0').replace('\0', ";"))
    }

    fn set_list(&self, key: &str, name: &str, value: &str) -> Result<()> {
        let bytes: Vec<u8> = value
            .replace(';', "\0")
            .encode_utf16()
            .chain([0, 0])
            .flat_map(u16::to_le_bytes)
            .collect();
        self.write(key, name, REG_MULTI_SZ, &bytes)
    }

    fn number(&self, key: &str, name: &str) -> Option<u32> {
        let (mut value, mut size) = (0u32, 4u32);
        let out = Some((&raw mut value).cast());
        let (key, name) = (self.path(key), HSTRING::from(name));
        unsafe {
            RegGetValueW(
                self.root,
                &key,
                &name,
                RRF_RT_REG_DWORD,
                None,
                out,
                Some(&mut size),
            )
        }
        .ok()
        .ok()?;
        Some(value)
    }

    fn write(&self, key: &str, name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) -> Result<()> {
        let (path, name) = (self.path(key), HSTRING::from(name));
        let mut handle = HKEY::default();
        unsafe {
            // Klucz efektów należy do Windows i pozwala tylko zmieniać wartości.
            if RegOpenKeyExW(self.root, &path, None, KEY_SET_VALUE, &mut handle).is_err() {
                RegCreateKeyExW(
                    self.root,
                    &path,
                    None,
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE | KEY_CREATE_SUB_KEY,
                    None,
                    &mut handle,
                    None,
                )
                .ok()
                .with_context(|| format!("nie mogę utworzyć klucza {path}"))?;
            }
            let result = RegSetValueExW(handle, &name, None, kind, Some(bytes));
            let _ = RegCloseKey(handle);
            result
                .ok()
                .with_context(|| format!("nie mogę zapisać {path}"))
        }
    }

    fn set_text(&self, key: &str, name: &str, value: &str) -> Result<()> {
        let bytes: Vec<u8> = value
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        self.write(key, name, REG_SZ, &bytes)
    }

    fn set_number(&self, key: &str, name: &str, value: u32) -> Result<()> {
        self.write(key, name, REG_DWORD, &value.to_le_bytes())
    }

    fn remove_value(&self, key: &str, name: &str) -> Result<()> {
        let (path, name) = (self.path(key), HSTRING::from(name));
        let mut handle = HKEY::default();
        unsafe {
            let access = KEY_SET_VALUE | KEY_QUERY_VALUE;
            RegOpenKeyExW(self.root, &path, None, access, &mut handle).ok()?;
            let result = RegDeleteValueW(handle, &name);
            let _ = RegCloseKey(handle);
            if result == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            Ok(result.ok()?)
        }
    }

    fn remove_tree(&self, key: &str) -> Result<()> {
        let result = unsafe { RegDeleteTreeW(self.root, &self.path(key)) };
        if result == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        result
            .ok()
            .with_context(|| format!("nie mogę usunąć {key}"))
    }
}

/// Miejsce w ustawieniach urządzenia, w które wchodzi efekt.
struct Place {
    flow: &'static str,
    effect: &'static str,
    modes: &'static str,
    /// Nowszy spis efektów w tym samym miejscu.
    composite: &'static str,
}

fn place(role: Role) -> Place {
    match role {
        // Osobno dla każdego strumienia.
        Role::Channels => Place {
            flow: "Render",
            effect: "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},5",
            modes: "{d3993a3f-99c2-4402-b5ec-a92a0367664b},5",
            composite: "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},13",
        },
        // Raz na mikrofon, zanim dźwięk rozejdzie się do programów.
        Role::Voice => Place {
            flow: "Capture",
            effect: "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},7",
            modes: "{d3993a3f-99c2-4402-b5ec-a92a0367664b},7",
            composite: "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},15",
        },
    }
}

fn ours(role: Role) -> String {
    format!("{{{:?}}}", role.class())
}

fn class_key(role: Role) -> String {
    format!(r"{CLASSES}\CLSID\{}", ours(role))
}

fn effect_key(role: Role) -> String {
    format!(
        r"{CLASSES}\AudioEngine\AudioProcessingObjects\{}",
        ours(role)
    )
}

/// `{0.0.0.00000000}.{guid}` → klucz efektów tego urządzenia.
fn fx_key(role: Role, device: &str) -> Result<String> {
    let id = device.rsplit('.').next().unwrap_or_default();
    ensure!(
        id.len() == 38 && steelngine_effect::apo::parse_guid(id).is_some(),
        "nieznane urządzenie: {device}"
    );
    Ok(format!(r"{DEVICES}\{}\{id}\FxProperties", place(role).flow))
}

fn is_ours(role: Role, value: Option<&String>) -> bool {
    value.is_some_and(|value| value.eq_ignore_ascii_case(&ours(role)))
}

/// Czy efekt jest wpięty w to urządzenie. Wystarczą zwykłe prawa.
pub fn is_on(role: Role, device: &str) -> bool {
    let current = fx_key(role, device).ok();
    let current = current.and_then(|key| Registry::system().text(&key, place(role).effect));
    is_ours(role, current.as_ref())
}

/// Odczyt w tle podczas wykrywania urządzeń. Instalator z własnymi
/// uprawnieniami sprawdza jeszcze raz przed zatrzymaniem dźwięku.
pub fn has_driver_effects(role: Role, device: &str) -> bool {
    Registry::system()
        .driver_effects(role, device)
        .unwrap_or(false)
}

/// Wpisy w rejestrze. Poprzedni efekt zapamiętujemy, zanim cokolwiek zmienimy.
fn plug_in(registry: &Registry, role: Role, device: &str, library: &Path) -> Result<()> {
    let (fx, place, notes) = (fx_key(role, device)?, place(role), role.notes());
    registry.check_effect_slot(role, device)?;
    if registry
        .text(notes, "Wyjscie")
        .is_some_and(|known| known != device)
    {
        release(registry, role)?;
    }
    let current = registry.text(&fx, place.effect);
    if !is_ours(role, current.as_ref()) {
        let modes = registry.list(&fx, place.modes);
        registry.set_text(notes, "Poprzedni", current.as_deref().unwrap_or_default())?;
        registry.set_text(notes, "Tryby", modes.as_deref().unwrap_or_default())?;
        registry.set_text(notes, "Wyjscie", device)?;
    }
    let class = class_key(role);
    registry.set_text(&class, "", role.name())?;
    let server = format!(r"{class}\InprocServer32");
    registry.set_text(&server, "", &library.to_string_lossy())?;
    registry.set_text(&server, "ThreadingModel", "Both")?;

    let effect = effect_key(role);
    registry.set_text(&effect, "FriendlyName", role.name())?;
    registry.set_text(&effect, "Copyright", "SteelNGine")?;
    let numbers = [
        ("MajorVersion", 1),
        ("MinorVersion", 0),
        ("Flags", FLAGS.0 as u32),
        ("MinInputConnections", 1),
        ("MaxInputConnections", 1),
        ("MinOutputConnections", 1),
        ("MaxOutputConnections", 1),
        ("MaxInstances", u32::MAX),
        ("NumAPOInterfaces", 1),
    ];
    for (name, value) in numbers {
        registry.set_number(&effect, name, value)?;
    }
    let interface = "{FD7F2B29-24D0-4B5C-B177-592C39F9CA10}";
    registry.set_text(&effect, "APOInterface0", interface)?;
    // Bez listy trybów Windows nie wie, kiedy efektu użyć.
    if registry
        .list(&fx, place.modes)
        .is_none_or(|modes| modes.is_empty())
    {
        registry.set_list(&fx, place.modes, DEFAULT_MODE)?;
    }
    // Na końcu, bo od tej chwili Windows będzie szukał naszej biblioteki.
    registry.set_text(&fx, place.effect, &ours(role))
}

/// Oddaje urządzeniu jego poprzedni efekt.
fn release(registry: &Registry, role: Role) -> Result<()> {
    let (place, notes) = (place(role), role.notes());
    if let Some(device) = registry.text(notes, "Wyjscie") {
        let fx = fx_key(role, &device)?;
        // Sterownik mógł w międzyczasie wpisać tu coś swojego.
        if is_ours(role, registry.text(&fx, place.effect).as_ref()) {
            match registry
                .text(notes, "Poprzedni")
                .filter(|text| !text.is_empty())
            {
                Some(previous) => registry.set_text(&fx, place.effect, &previous)?,
                None => registry.remove_value(&fx, place.effect)?,
            }
            // Starsze instalacje nie dotykały trybów i nie mają tego wpisu.
            if registry
                .text(notes, "Tryby")
                .is_some_and(|modes| modes.is_empty())
            {
                registry.remove_value(&fx, place.modes)?;
            }
        }
    }
    registry.remove_tree(notes)
}

/// Zwraca, czy nie został już żaden efekt.
fn unplug(registry: &Registry, role: Role) -> Result<bool> {
    release(registry, role)?;
    registry.remove_tree(&effect_key(role))?;
    registry.remove_tree(&class_key(role))?;
    let last = Role::ALL
        .iter()
        .all(|role| registry.text(role.notes(), "Wyjscie").is_none());
    if last {
        if registry.number(OWN, "Zezwolono") == Some(1) {
            registry.remove_value(AUDIO, UNSIGNED)?;
        }
        registry.remove_tree(OWN)?;
    }
    Ok(last)
}

fn program_folder() -> PathBuf {
    let root = env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
    PathBuf::from(root).join("SteelNGine")
}

fn system_tool(program: &str) -> Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buffer = [0; 1024];
    let count = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    ensure!(
        count > 0 && count < buffer.len(),
        "nie znam katalogu systemowego Windows"
    );
    let folder = std::ffi::OsString::from_wide(&buffer[..count]);
    Ok(PathBuf::from(folder).join(format!("{program}.exe")))
}

/// Konto, które wyraziło zgodę na instalację efektu.
fn account_sid() -> Result<String> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::PWSTR;

    let mut token = HANDLE::default();
    // TOKEN_USER i następujący po nim SID muszą zachować wyrównanie wskaźnika.
    let mut data = [0usize; 64];
    let mut length = 0;
    let mut sid = PWSTR::null();
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let result = GetTokenInformation(
            token,
            TokenUser,
            Some(data.as_mut_ptr().cast()),
            size_of_val(&data) as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        result?;
        let user = &*data.as_ptr().cast::<TOKEN_USER>();
        ConvertSidToStringSidW(user.User.Sid, &mut sid)?;
        let text = sid.to_string();
        LocalFree(Some(HLOCAL(sid.0.cast())));
        Ok(text?)
    }
}

fn quiet(program: &str, args: &[&str]) -> Result<bool> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Instalator działa jako administrator. Nie szukamy programów w PATH.
    let mut command = Command::new(system_tool(program)?);
    let output = command.args(args).creation_flags(CREATE_NO_WINDOW).output();
    Ok(output
        .with_context(|| format!("nie działa {program}"))?
        .status
        .success())
}

/// Robi swoje przy zatrzymanym dźwięku, a potem zawsze włącza go z powrotem.
fn with_audio_stopped(body: impl FnOnce() -> Result<()>) -> Result<()> {
    quiet("net", &["stop", "AudioEndpointBuilder", "/y"])?;
    let result = body();
    if !quiet("net", &["start", "Audiosrv"])? && !quiet("net", &["start", "Audiosrv"])? {
        bail!("usługa Windows Audio nie wstała, więc uruchom komputer ponownie");
    }
    result
}

fn put_files(sid: &str, mut source: fs::File) -> Result<PathBuf> {
    use std::io::Seek;
    let library = program_folder().join(LIBRARY);
    fs::create_dir_all(program_folder())?;

    // Proces dźwięku kończy się chwilę po usłudze i do tego czasu trzyma plik.
    let copied = (0..20).any(|attempt| {
        thread::sleep(Duration::from_millis(if attempt == 0 { 0 } else { 250 }));
        let copy = || -> std::io::Result<()> {
            source.rewind()?;
            let mut out = fs::File::create(&library)?;
            std::io::copy(&mut source, &mut out)?;
            out.sync_all()
        };
        let mut copy = copy;
        copy().is_ok()
    });
    ensure!(copied, "nie mogę zapisać {}", library.display());

    fs::create_dir_all(share::folder())?;
    share::prepare(&share::path(), sid).context("nie mogę przygotować pliku wymiany efektu")?;
    Ok(library)
}

fn remove_files() {
    // Silnik może jeszcze trzymać plik wspólny, a wtedy zostaje on do następnego razu.
    for folder in [program_folder(), share::folder()] {
        for name in [LIBRARY, "efekt.bin"] {
            let _ = fs::remove_file(folder.join(name));
        }
        let _ = fs::remove_dir(folder);
    }
}

// Zatrzymanie AudioEndpointBuilder przerywa także rozmowę na niezależnym
// mikrofonie. Przy konflikcie nie wolno zatrzymać usług ani uruchomić
// wycofywania instalacji, która jeszcze się nie rozpoczęła.
fn install_if_compatible(
    registry: &Registry,
    role: Role,
    device: &str,
    install: impl FnOnce() -> Result<()>,
) -> Result<()> {
    registry.check_effect_slot(role, device)?;
    install()
}

pub fn run(args: &[&str]) -> Result<()> {
    let registry = Registry::system();
    let install = |role, device: &str| {
        install_if_compatible(&registry, role, device, || {
            let source = ngine_core::install_file::verified(
                &env::current_exe()?.with_file_name(LIBRARY),
                option_env!("NGINE_EFFECT_SHA256"),
            )
            .context("AudioNGine package integrity")?;
            let sid = account_sid()?;
            with_audio_stopped(|| {
                let done = put_files(&sid, source).and_then(|library| {
                    plug_in(&registry, role, device, &library)?;
                    registry.set_text(role.notes(), "SID", &sid)
                });
                // Efekt w innym, wcześniejszym urządzeniu zostaje.
                let known = registry.text(role.notes(), "Wyjscie");
                let ours = known.is_none_or(|known| known == device);
                if done.is_err() && ours && unplug(&registry, role).is_ok_and(|last| last) {
                    remove_files();
                }
                done
            })
        })
    };
    let remove = |role| {
        with_audio_stopped(|| {
            if unplug(&registry, role)? {
                remove_files();
            }
            Ok(())
        })
    };
    let result = match *args {
        ["--efekt-wlacz", device] => install(Role::Channels, device),
        ["--glos-wlacz", device] => install(Role::Voice, device),
        ["--efekt-usun"] => remove(Role::Channels),
        ["--glos-usun"] => remove(Role::Voice),
        _ => bail!("nieznane polecenie: {}", args.join(" ")),
    };
    if let Err(error) = &result {
        let text = ngine_core::t!("steel.audio.install_failed", format_args!("{error:#}"));
        ngine_platform::show_error("AudioNGine", &text);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;

    const DEVICE: &str = "{0.0.0.00000000}.{6a787996-fca3-477d-a918-826ca29e0d17}";
    const MIC: &str = "{0.0.1.00000000}.{40f68ba3-8647-423d-a488-3885b3ba5d79}";
    const MICROSOFT: &str = "{C9453E73-8C5C-4463-9984-AF8BAB2F5447}";
    const OUT: Role = Role::Channels;
    const STREAM_EFFECT: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},5";

    struct Copy(Registry);

    impl Copy {
        fn new(name: &str) -> Self {
            let base = format!(r"Software\SteelNGine-test-{name}-{}\", std::process::id());
            Self(Registry {
                root: HKEY_CURRENT_USER,
                base,
            })
        }
    }

    impl Drop for Copy {
        fn drop(&mut self) {
            let _ = self.0.remove_tree("");
            let path = HSTRING::from(self.0.base.trim_end_matches('\\'));
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &path);
            }
        }
    }

    #[test]
    fn account_and_system_tools_come_from_windows() {
        let sid = account_sid().unwrap();
        assert!(sid.starts_with("S-1-"));
        let system = system_tool("net").unwrap();
        assert!(system.is_absolute() && system.ends_with("net.exe"));
        let file = std::env::temp_dir().join(format!("steelngine-acl-{}.bin", std::process::id()));
        share::prepare(&file, &sid).unwrap();
        assert!(steelngine_effect::Share::open(&file).is_some());
        share::prepare(&file, &sid).unwrap();
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn removing_brings_back_the_previous_effect() {
        let copy = Copy::new("powrot");
        let (registry, fx, notes) = (&copy.0, fx_key(OUT, DEVICE).unwrap(), OUT.notes());
        let modes = place(OUT).modes;
        registry.set_text(&fx, STREAM_EFFECT, MICROSOFT).unwrap();
        registry.set_list(&fx, modes, DEFAULT_MODE).unwrap();
        plug_in(registry, OUT, DEVICE, Path::new(r"C:\x\efekt.dll")).unwrap();
        assert!(is_ours(OUT, registry.text(&fx, STREAM_EFFECT).as_ref()));
        assert_eq!(registry.text(notes, "Poprzedni").unwrap(), MICROSOFT);
        assert_eq!(
            steelngine_effect::apo::parse_guid(&ours(OUT)),
            Some(OUT.class())
        );
        let server = format!(r"{}\InprocServer32", class_key(OUT));
        assert_eq!(registry.text(&server, "").unwrap(), r"C:\x\efekt.dll");

        // Ponowna instalacja nie może zapamiętać nas jako poprzednika.
        plug_in(registry, OUT, DEVICE, Path::new(r"C:\x\efekt.dll")).unwrap();
        assert_eq!(registry.text(notes, "Poprzedni").unwrap(), MICROSOFT);

        // Sprzątanie pozostałości po wcześniejszej wersji.
        registry.set_number(OWN, "Zezwolono", 1).unwrap();
        registry.set_number(AUDIO, UNSIGNED, 1).unwrap();
        assert!(unplug(registry, OUT).unwrap());
        assert_eq!(registry.text(&fx, STREAM_EFFECT).unwrap(), MICROSOFT);
        assert_eq!(registry.list(&fx, modes).unwrap(), DEFAULT_MODE);
        assert_eq!(registry.number(AUDIO, UNSIGNED), None);
        assert_eq!(registry.text(&server, ""), None);
        assert_eq!(registry.text(notes, "Wyjscie"), None);
    }

    #[test]
    fn foreign_settings_stay_untouched() {
        let copy = Copy::new("obce");
        let (registry, fx) = (&copy.0, fx_key(OUT, DEVICE).unwrap());
        // Ktoś już wcześniej zezwolił na niepodpisane efekty, a tu nie było nic.
        registry.set_number(AUDIO, UNSIGNED, 1).unwrap();
        registry.set_text(&fx, "inne", "zostaje").unwrap();
        plug_in(registry, OUT, DEVICE, Path::new(r"C:\x\efekt.dll")).unwrap();
        unplug(registry, OUT).unwrap();
        assert_eq!(registry.number(AUDIO, UNSIGNED), Some(1));
        assert_eq!(registry.text(&fx, STREAM_EFFECT), None);
        assert_eq!(registry.text(&fx, "inne").unwrap(), "zostaje");
        // Odinstalowanie bez instalacji niczego nie psuje.
        unplug(registry, OUT).unwrap();
        assert!(plug_in(registry, OUT, "bzdura", Path::new("x")).is_err());
    }

    #[test]
    fn driver_conflict_never_enters_audio_shutdown_or_touches_the_other_effect() {
        let copy = Copy::new("konflikt");
        let registry = &copy.0;
        for (blocked, id, active, other) in [
            (OUT, DEVICE, Role::Voice, MIC),
            (Role::Voice, MIC, OUT, DEVICE),
        ] {
            let library = Path::new(r"C:\test\effect.dll");
            plug_in(registry, active, other, library).unwrap();
            let active_key = fx_key(active, other).unwrap();
            let blocked_key = fx_key(blocked, id).unwrap();
            let list = place(blocked).composite;
            registry.set_list(&blocked_key, list, MICROSOFT).unwrap();
            let attempt = || {
                install_if_compatible(registry, blocked, id, || {
                    panic!("audio service must remain running")
                })
            };
            assert!(attempt().is_err());
            assert_eq!(
                registry.list(&blocked_key, list).as_deref(),
                Some(MICROSOFT)
            );
            assert_eq!(registry.text(blocked.notes(), "Wyjscie"), None);
            assert_eq!(
                registry.text(active.notes(), "Wyjscie").as_deref(),
                Some(other)
            );
            assert!(is_ours(
                active,
                registry.text(&active_key, place(active).effect).as_ref()
            ));
            // A long driver chain must not look like a free slot.
            registry
                .set_list(&blocked_key, list, &vec![MICROSOFT; 50].join(";"))
                .unwrap();
            assert!(attempt().is_err());
            registry.remove_value(&blocked_key, list).unwrap();
            let mut ran = false;
            install_if_compatible(registry, blocked, id, || {
                ran = true;
                Ok(())
            })
            .unwrap();
            assert!(ran);
            unplug(registry, active).unwrap();
        }
    }

    #[test]
    fn microphone_and_headphones_are_independent() {
        let copy = Copy::new("dwa");
        let (registry, library) = (&copy.0, Path::new(r"C:\x\efekt.dll"));
        let (fx, mic) = (
            fx_key(OUT, DEVICE).unwrap(),
            fx_key(Role::Voice, MIC).unwrap(),
        );
        let voice = place(Role::Voice);
        registry.set_text(&mic, "inne", "zostaje").unwrap();
        // Tak wygląda instalacja sprzed obsługi mikrofonu.
        plug_in(registry, OUT, DEVICE, library).unwrap();
        registry.remove_value(OUT.notes(), "Tryby").unwrap();
        plug_in(registry, Role::Voice, MIC, library).unwrap();
        assert!(is_ours(
            Role::Voice,
            registry.text(&mic, voice.effect).as_ref()
        ));
        assert_eq!(registry.list(&mic, voice.modes).unwrap(), DEFAULT_MODE);

        assert!(!unplug(registry, Role::Voice).unwrap());
        assert_eq!(registry.text(&mic, voice.effect), None);
        assert_eq!(registry.list(&mic, voice.modes), None);
        assert_eq!(registry.text(&mic, "inne").unwrap(), "zostaje");
        assert!(is_ours(OUT, registry.text(&fx, STREAM_EFFECT).as_ref()));
        assert!(unplug(registry, OUT).unwrap());
        assert_eq!(registry.text(&fx, STREAM_EFFECT), None);
    }

    #[test]
    fn changing_the_microphone_moves_the_effect() {
        let copy = Copy::new("zmiana");
        let (registry, library) = (&copy.0, Path::new(r"C:\x\efekt.dll"));
        let other = MIC.replace("40f68ba3", "27a7398c");
        let voice = place(Role::Voice);
        plug_in(registry, Role::Voice, MIC, library).unwrap();
        plug_in(registry, Role::Voice, &other, library).unwrap();
        let (old, new) = (
            fx_key(Role::Voice, MIC).unwrap(),
            fx_key(Role::Voice, &other).unwrap(),
        );
        assert_eq!(registry.text(&old, voice.effect), None);
        assert!(is_ours(
            Role::Voice,
            registry.text(&new, voice.effect).as_ref()
        ));

        // Cudzego zestawu efektów nie ruszamy.
        let third = fx_key(Role::Voice, &MIC.replace("40f68ba3", "aaaaaaaa")).unwrap();
        registry
            .set_list(&third, voice.composite, MICROSOFT)
            .unwrap();
        let third = MIC.replace("40f68ba3", "aaaaaaaa");
        assert!(plug_in(registry, Role::Voice, &third, library).is_err());
        assert!(is_ours(
            Role::Voice,
            registry.text(&new, voice.effect).as_ref()
        ));
    }
}
