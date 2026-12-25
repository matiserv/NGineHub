//! Poziom sygnału udostępniony przez miernik Windows. Nie otwieramy strumienia
//! próbek. Jeden wątek obsługuje wszystkie aktywne wizualizacje w procesie.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub input: bool,
}

const MAX_ID_BYTES: usize = 4096;

fn path() -> io::Result<PathBuf> {
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(dir.join("NGineHub").join("audio-source.txt"))
}

// Windows traktuje identyfikator punktu końcowego jako nieprzezroczysty
// tekst. Nie interpretujemy jego składni i nie używamy go jako ścieżki.
fn valid(id: &str) -> bool {
    id.len() <= MAX_ID_BYTES && !id.chars().any(char::is_control)
}

fn read_from(file: &Path) -> io::Result<String> {
    let file = match std::fs::File::open(file) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => return Err(error),
    };
    let mut id = String::new();
    file.take(MAX_ID_BYTES as u64 + 1).read_to_string(&mut id)?;
    if !valid(&id) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(id)
}

fn save_to(file: &Path, id: &str) -> io::Result<()> {
    if !valid(id) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = file.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(id.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(file).map_err(|error| error.error)?;
    Ok(())
}

/// Pusty identyfikator oznacza domyślne wyjście multimedialne Windows.
pub fn selected() -> String {
    path().and_then(|path| read_from(&path)).unwrap_or_default()
}

/// Zapisuje wybór dla integracji. Nie przełącza systemowego urządzenia.
pub fn select(id: &str) -> io::Result<()> {
    save_to(&path()?, id)?;
    #[cfg(windows)]
    platform::changed();
    Ok(())
}

/// Lista aktywnych wyjść i wejść, pobierana na żądanie z osobnego wątku.
/// Wywołuj poza renderowaniem, np. przy otwieraniu listy źródeł.
#[cfg(windows)]
pub fn sources() -> io::Result<Vec<Source>> {
    std::thread::Builder::new()
        .name("NGineHub Audio Devices".into())
        .spawn(platform::list)?
        .join()
        .map_err(|_| io::Error::other("Audio devices"))?
}

/// Nieblokujący odczyt 0..1. Pierwsze wywołanie uruchamia miernik.
/// Zwraca None przed pierwszym pomiarem lub gdy urządzenie zniknęło.
#[cfg(windows)]
pub fn peak() -> Option<f32> {
    platform::peak()
}

#[cfg(not(windows))]
pub fn sources() -> io::Result<Vec<Source>> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(not(windows))]
pub fn peak() -> Option<f32> {
    None
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::sync::{Mutex, MutexGuard};
    use std::thread;
    use std::time::{Duration, Instant};
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{
        DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture,
        eMultimedia, eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize, STGM_READ,
    };
    use windows::core::HSTRING;

    const INTERVAL: Duration = Duration::from_millis(20);
    const RECHECK: Duration = Duration::from_millis(800);
    const IDLE: Duration = Duration::from_secs(1);

    // COM i wszystkie jego obiekty pozostają na wątku, który je utworzył.
    struct Apartment;

    impl Apartment {
        fn enter() -> io::Result<Self> {
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }.map_err(io::Error::other)?;
            Ok(Self)
        }
    }

    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    fn enumerator() -> io::Result<IMMDeviceEnumerator> {
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(io::Error::other)
    }

    fn endpoint_id(device: &IMMDevice) -> io::Result<String> {
        // SAFETY: GetId przydziela zakończony NUL-em tekst przez alokator COM.
        // Zwalniamy go również po błędzie konwersji UTF-16.
        unsafe {
            let raw = device.GetId().map_err(io::Error::other)?;
            let id = raw.to_string();
            CoTaskMemFree(Some(raw.0.cast()));
            id.map_err(io::Error::other)
        }
    }

    pub(super) fn list() -> io::Result<Vec<Source>> {
        let _apartment = Apartment::enter()?;
        let devices = enumerator()?;
        let mut sources = Vec::new();
        for (flow, input) in [(eRender, false), (eCapture, true)] {
            let endpoints = unsafe { devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) }
                .map_err(io::Error::other)?;
            let count = unsafe { endpoints.GetCount() }.map_err(io::Error::other)?;
            for index in 0..count {
                // Pojedyncze urządzenie mogło zostać odłączone w trakcie odczytu.
                let Ok(device) = (unsafe { endpoints.Item(index) }) else {
                    continue;
                };
                let Ok(id) = endpoint_id(&device) else {
                    continue;
                };
                if id.is_empty() || !valid(&id) {
                    continue;
                }
                let name = unsafe {
                    device
                        .OpenPropertyStore(STGM_READ)
                        .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName))
                }
                .map(|value| value.to_string())
                .unwrap_or_default();
                if !name.is_empty() {
                    sources.push(Source { id, name, input });
                }
            }
        }
        Ok(sources)
    }

    struct Meter {
        id: String,
        meter: IAudioMeterInformation,
    }

    impl Meter {
        fn open(
            devices: &IMMDeviceEnumerator,
            id: &str,
            previous: Option<Self>,
        ) -> io::Result<Self> {
            let device = if id.is_empty() {
                unsafe { devices.GetDefaultAudioEndpoint(eRender, eMultimedia) }
            } else {
                unsafe { devices.GetDevice(&HSTRING::from(id)) }
            }
            .map_err(io::Error::other)?;
            if unsafe { device.GetState() }.map_err(io::Error::other)? != DEVICE_STATE_ACTIVE {
                return Err(io::ErrorKind::NotConnected.into());
            }
            let id = endpoint_id(&device)?;
            if let Some(old) = previous
                && old.id == id
            {
                return Ok(old);
            }
            let meter = unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(io::Error::other)?;
            Ok(Self { id, meter })
        }

        fn read(&self) -> Option<f32> {
            let level = unsafe { self.meter.GetPeakValue() }.ok()?;
            level.is_finite().then(|| level.clamp(0.0, 1.0))
        }
    }

    // Blokada obejmuje wyłącznie żądanie odczytu i ostatnią liczbę.
    // Operacje na dysku i wywołania sterownika wykonujemy poza nią.
    #[derive(Default)]
    struct State {
        last_request: Option<Instant>,
        sample: Option<f32>,
        changed: bool,
    }

    impl State {
        fn active(&mut self, now: Instant) -> bool {
            if self
                .last_request
                .is_some_and(|last| now.duration_since(last) < IDLE)
            {
                return true;
            }
            *self = Self::default();
            false
        }

        fn publish(&mut self, sample: Option<f32>) {
            // Źródło mogło zmienić się w trakcie odczytu starego miernika.
            if !self.changed {
                self.sample = sample;
            }
        }
    }

    fn state() -> MutexGuard<'static, State> {
        static STATE: Mutex<State> = Mutex::new(State {
            last_request: None,
            sample: None,
            changed: false,
        });
        STATE.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(super) fn changed() {
        let mut state = state();
        state.changed = true;
        state.sample = None;
    }

    pub(super) fn peak() -> Option<f32> {
        let mut state = state();
        if state.last_request.is_none() {
            thread::Builder::new()
                .name("NGineHub Audio Meter".into())
                .spawn(run)
                .ok()?;
        }
        state.last_request = Some(Instant::now());
        state.sample
    }

    fn run() {
        let mut apartment = None;
        let mut devices = None;
        let mut meter = None;
        let mut next_check = Instant::now();
        loop {
            let now = Instant::now();
            {
                let mut state = state();
                if !state.active(now) {
                    return;
                }
                if state.changed {
                    next_check = now;
                    state.changed = false;
                }
            }
            if now >= next_check {
                next_check = now + RECHECK;
                if apartment.is_none() {
                    apartment = Apartment::enter().ok();
                }
                if apartment.is_some() && devices.is_none() {
                    devices = enumerator().ok();
                }
                // Odczytujemy ponownie także domyślne wyjście po jego zmianie
                // w Windows. Brak wybranego urządzenia nie przełącza wejść.
                meter = devices.as_ref().and_then(|devices| {
                    let id = path().and_then(|path| read_from(&path)).ok()?;
                    Meter::open(devices, &id, meter.take()).ok()
                });
            }
            let sample = meter.as_ref().and_then(Meter::read);
            if sample.is_none() {
                meter = None;
                devices = None;
            }
            state().publish(sample);
            thread::sleep(INTERVAL);
        }
    }

    #[test]
    fn idle_meter_forgets_its_level_and_a_source_change_discards_the_old_sample() {
        let now = Instant::now();
        let mut state = State {
            last_request: Some(now),
            ..Default::default()
        };
        state.changed = true;
        state.publish(Some(0.9));
        assert_eq!(state.sample, None);
        state.changed = false;
        state.publish(Some(0.2));
        assert!(state.active(now + Duration::from_millis(999)));
        assert_eq!(state.sample, Some(0.2));
        assert!(!state.active(now + IDLE));
        assert!(state.last_request.is_none());
        assert!(state.sample.is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_reset_source_is_the_windows_output() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("NGineHub").join("audio-source.txt");
        assert_eq!(read_from(&file).unwrap(), "");
        let id = "{0.0.0.00000000}.{przykładowy identyfikator}";
        save_to(&file, id).unwrap();
        assert_eq!(read_from(&file).unwrap(), id);
        save_to(&file, "").unwrap();
        assert_eq!(read_from(&file).unwrap(), "");
    }

    #[test]
    fn invalid_source_does_not_replace_a_valid_choice() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("audio-source.txt");
        save_to(&file, "wyjście").unwrap();
        let long = "x".repeat(MAX_ID_BYTES + 1);
        for id in ["one\0two", "one\ntwo", &long] {
            assert_eq!(
                save_to(&file, id).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        assert_eq!(read_from(&file).unwrap(), "wyjście");
        std::fs::write(&file, long).unwrap();
        assert_eq!(
            read_from(&file).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
