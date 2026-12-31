//! Klient lokalnego OpenRGB SDK: kolory diod, wbudowane efekty i rozmiary złączy
//! prywatnej sesji. Jasność trybu i jego zapis w urządzeniu istnieją od wersji 3.
//! Zostajemy przy 5, bo wersja 6 zmienia numerację urządzeń i opis kontrolera.
//! https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Documentation/OpenRGBSDK.md

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::config::Rgb;

const DEFAULT_PORT: u16 = 6742;
const TIMEOUT: Duration = Duration::from_secs(2);
const MAX_CONTROLLERS: u32 = 64;
const MAX_LEDS: usize = 8192;
const MAX_PACKET: usize = 1024 * 1024;
const MAX_TOTAL: usize = 4 * MAX_PACKET;
const VERSION: u32 = 5;

// Jedyny obsługiwany podzbiór poleceń OpenRGB.
const COUNT: u32 = 0;
const DESCRIPTION: u32 = 1;
const NEGOTIATE: u32 = 40;
const CLIENT_NAME: u32 = 50;
const LIST_CHANGED: u32 = 100;
const RESIZE_ZONE: u32 = 1000;
const UPDATE_LEDS: u32 = 1050;
const CUSTOM_MODE: u32 = 1100;
const UPDATE_MODE: u32 = 1101;
const SAVE_MODE: u32 = 1102;

/// Flaga strefy: długość dotyczy wbudowanych efektów, a klient steruje nią jak
/// jedną diodą.
const SIZE_FOR_EFFECTS_ONLY: u32 = 1 << 0;

/// Indeksy w SDK są zmienne, dlatego nie przechowujemy ich między połączeniami.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Controller {
    pub vendor: String,
    pub name: String,
    pub location: String,
    pub kind: u32,
    pub leds: usize,
}

/// Strefę można adresować jedynie w układzie, w którym ją odczytano.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedZone {
    pub name: String,
    pub start: usize,
    pub count: usize,
}

pub type Positions = Vec<Option<(f32, f32)>>;

/// Kontroler z jednego skanu i to, co można na nim ustawić.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub device: Controller,
    pub zones: Vec<LedZone>,
    /// Obejmuje także wyjścia ARGB o długości zero, których nie ma w buforze LED.
    pub digital: Option<digital::Digital>,
    /// Miejsca diod w strefach z mapą, w kolejności pakietu SDK. Pusta lista
    /// oznacza brak mapy. Pojedyncze None to np. dioda logo.
    pub positions: Positions,
    /// Przyjmuje kolory diod. Pozostałe kontrolery mają tylko własne efekty.
    pub paintable: bool,
    pub has_effects: bool,
}

pub mod digital;
mod effects;
pub use effects::Effects;
#[cfg(windows)]
mod foreign;
#[cfg(target_os = "linux")]
#[path = "openrgb/linux.rs"]
mod foreign;
mod managed;
mod modes;
mod msi;
mod release;
use modes::Mode;
pub use msi::{has_msi_rgb_board, msi_761, msi_board_ids, msi_graphics_cards, msi_motherboards};
#[cfg(windows)]
mod package;
#[cfg(target_os = "linux")]
#[path = "openrgb/linux_package.rs"]
mod package;
pub use package::package_ready;
#[cfg(windows)]
pub use package::remove_bundled_lighting;
#[cfg(windows)]
pub mod pawnio;
pub mod razer_strip;
pub mod usb;
mod zones;
pub use zones::{has_usb_rgb_board, usb_rgb_board_present};

/// OpenRGB, którego nie uruchomił NGineHub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Running {
    Nobody,
    /// Program użytkownika z włączonym serwerem SDK i numer jego procesu.
    Server(u32),
    /// Działa bez serwera SDK.
    Unreachable,
    /// Port serwera zajął inny program albo systemu nie da się zapytać.
    Occupied,
}

impl Running {
    fn is_openrgb(self) -> bool {
        matches!(self, Self::Server(_) | Self::Unreachable)
    }
}

/// Tylko odczyt listy procesów i portów. Wywoływać poza wątkiem okna.
pub fn running() -> Running {
    #[cfg(any(windows, target_os = "linux"))]
    {
        // Gdy systemu nie da się zapytać, nie wolno ryzykować drugiego serwera.
        foreign::find().unwrap_or(Running::Occupied)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    Running::Nobody
}

/// Native HID controllers yield even when a foreign process has no SDK.
/// A single worker refreshes the sample. No process enumeration or socket
/// inspection runs under the lock shared by the animation threads.
#[derive(Default)]
struct External {
    sample: Option<(std::time::Instant, bool)>,
    checking: bool,
    refused: bool,
    /// Ostatnie sprawdzenie naprawdę znalazło OpenRGB.
    is_openrgb: bool,
}

static EXTERNAL: LazyLock<Mutex<External>> = LazyLock::new(Mutex::default);

fn external() -> MutexGuard<'static, External> {
    EXTERNAL.lock().unwrap_or_else(|e| e.into_inner())
}

impl External {
    fn cached(&self) -> bool {
        // Fail closed on startup or if the worker has stalled.
        self.sample.is_none_or(|(time, active)| {
            active || time.elapsed() >= std::time::Duration::from_secs(2)
        })
    }
    fn publish(&mut self, active: bool) -> bool {
        let resume = !active && (self.refused || self.sample.is_some_and(|(_, previous)| previous));
        self.refused = false;
        self.sample = Some((Instant::now(), active));
        self.checking = active;
        resume
    }
    fn begin(&mut self) -> bool {
        if self.checking
            || self
                .sample
                .is_some_and(|(time, _)| time.elapsed() < std::time::Duration::from_secs(1))
        {
            return false;
        }
        self.checking = true;
        true
    }
}

/// Czy światła wstrzymuje OpenRGB użytkownika. Zajęty port i brak świeżego
/// wyniku też je wstrzymują, ale wtedy nie wiadomo, kto nimi steruje.
pub fn external_seen() -> bool {
    external().is_openrgb
}

pub fn external_active() -> bool {
    let mut last = external();
    if !last.begin() {
        let paused = last.cached();
        last.refused |= paused;
        return paused;
    }
    let initial = last.sample.is_none()
        || last
            .sample
            .is_some_and(|(at, _)| at.elapsed() >= Duration::from_secs(2));
    drop(last);
    let refresh = || {
        let found = std::panic::catch_unwind(running).unwrap_or(Running::Occupied);
        let active = found != Running::Nobody;
        let mut last = external();
        last.is_openrgb = found.is_openrgb();
        let resume = last.publish(active);
        drop(last);
        if resume {
            crate::lights::watch::owner_released();
        }
        active
    };
    if initial && !refresh() {
        return false;
    }
    // Even a completely static desk has to notice the foreign owner's exit.
    if std::thread::Builder::new()
        .name("OpenRGB owner".into())
        .spawn(move || {
            if initial {
                std::thread::sleep(Duration::from_secs(1));
            }
            while refresh() {
                std::thread::sleep(Duration::from_secs(1));
            }
        })
        .is_err()
    {
        let mut last = external();
        last.checking = false;
        last.sample = None;
    }
    external().cached()
}

#[test]
fn an_inflight_check_has_one_owner_and_a_bounded_cache_lifetime() {
    let mut state = External::default();
    assert!(state.begin());
    assert!(state.cached());
    assert!(!state.begin());
    state.sample = Some((std::time::Instant::now(), false));
    assert!(!state.cached());
    state.sample = Some((
        std::time::Instant::now() - std::time::Duration::from_secs(3),
        false,
    ));
    assert!(state.cached());
    assert!(!state.publish(true));
    assert!(!state.publish(true));
    assert!(state.publish(false));
    assert!(!state.publish(false));
}

thread_local! {
    static NATIVE_LIGHTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Scope only the direct lighting worker. Profile, audio and input threads
/// never inherit this policy, and a normal release can restore the old look.
pub fn with_native_lights<T>(run: impl FnOnce() -> T) -> T {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            NATIVE_LIGHTS.set(self.0);
        }
    }
    let _reset = Reset(NATIVE_LIGHTS.replace(true));
    run()
}

pub(crate) fn native_write_blocked() -> bool {
    NATIVE_LIGHTS.get() && external_active()
}

fn changes_lighting(command: u32) -> bool {
    matches!(
        command,
        RESIZE_ZONE | UPDATE_LEDS | CUSTOM_MODE | UPDATE_MODE | SAVE_MODE
    )
}

/// Przygotuj i sprawdź pakiet bez otwierania kontrolerów. Każde uruchomienie serwera
/// niezależnie weryfikuje pliki, również po udanym sprawdzeniu z poziomu UI.
pub fn prepare_package() -> Result<(), String> {
    package::install()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Gigabyte,
    Gainward,
    Razer,
    Asus,
    Msi,
    CoolerMaster,
    RgbNgine,
}

impl Family {
    pub const COUNT: usize = 7;

    fn has_digital_ports(self) -> bool {
        matches!(
            self,
            Self::Gigabyte | Self::Msi | Self::CoolerMaster | Self::Asus
        )
    }

    /// Płyty główne, karty graficzne i pamięć.
    pub fn has_parts(self) -> bool {
        self != Self::Razer
    }

    /// Myszy, klawiatury i inne urządzenia USB na wspólnej mapie.
    pub fn has_usb(self) -> bool {
        self != Self::Gainward
    }
}

#[derive(Clone, Copy)]
struct Endpoint {
    address: SocketAddr,
    pid: u32,
    /// Serwer należy do użytkownika. Tylko on może używać domyślnego portu.
    foreign: bool,
}

/// Tryb i kolory kontrolera sprzed pierwszej naszej klatki.
#[derive(Clone)]
struct Original {
    index: usize,
    mode: Mode,
    colors: Vec<u8>,
}

type Originals = Arc<Mutex<Vec<(Controller, Original)>>>;

fn find_original(originals: &Originals, device: &Controller) -> Option<Original> {
    let originals = originals.lock().unwrap();
    let entry = originals.iter().find(|(other, _)| other == device)?;
    Some(entry.1.clone())
}

/// Prywatny proces ze zweryfikowanej paczki NGineHub, osobny dla każdej rodziny.
pub struct Session {
    endpoint: Endpoint,
    family: Family,
    originals: Originals,
    // Panel i wspólne RGB mogą używać tej samej sesji jednocześnie. Zmiana
    // długości taśmy lub efektu nie może przeplatać się z klatkami.
    lock: Arc<Mutex<()>>,
    /// Efekty zapisane w urządzeniach w trakcie tej sesji.
    saved: Mutex<Vec<(Controller, effects::Look)>>,
    server: Mutex<Option<managed::Server>>,
}

#[derive(Debug)]
pub enum StartError {
    Package,
    Server,
    NoMatch,
    Access,
}

impl Session {
    /// Uruchamia jedynie prywatną, zweryfikowaną kopię.
    pub fn open(family: Family) -> Result<Self, StartError> {
        Self::open_for(family, &[])
    }

    /// Keep the dedicated sessions' detectors out of the fallback server.
    pub fn open_for(family: Family, dedicated: &[Family]) -> Result<Self, StartError> {
        if running() != Running::Nobody {
            return Err(StartError::Server);
        }
        {
            if family == Family::RgbNgine && !usb::enabled() {
                return Err(StartError::NoMatch);
            }
            let path = package::executable().map_err(|why| {
                crate::trace::error("openrgb", format_args!("package: {why}"));
                StartError::Package
            })?;
            let (endpoint, server) = managed::start(&path, Some(family), false, dedicated)
                .map_err(|why| {
                    crate::trace::error("openrgb", format_args!("server for {family:?}: {why}"));
                    StartError::Server
                })?;
            if family.has_digital_ports() {
                if family == Family::Gigabyte
                    && let Err(why) = digital::scan_gen2(endpoint)
                {
                    crate::trace::error("openrgb", format_args!("Gen2 scan: {why}"));
                }
                #[cfg(windows)]
                zones::restore_private_sizes(endpoint).map_err(|why| {
                    crate::trace::error("openrgb", format_args!("zone sizes: {why}"));
                    StartError::Server
                })?;
                if let Err(why) = digital::restore(endpoint) {
                    crate::trace::error("openrgb", format_args!("Digital LED: {why}"));
                }
            }
            Ok(Self {
                endpoint,
                family,
                originals: Arc::default(),
                lock: Arc::default(),
                saved: Mutex::default(),
                server: Mutex::new(Some(server)),
            })
        }
    }

    pub fn attached(&self) -> bool {
        self.endpoint.foreign
    }

    /// Liczba kontrolerów na serwerze. Błąd oznacza, że serwer nie odpowiada.
    pub fn probe(&self) -> io::Result<u32> {
        {
            let mut server = self.server.lock().unwrap();
            if !server.as_mut().is_some_and(managed::Server::running) {
                return Err(ErrorKind::NotConnected.into());
            }
        }
        Client::connect(self.endpoint)?.number(COUNT, &[])
    }

    /// Kończy własny serwer, nawet gdy otwarty panel trzyma jeszcze sesję.
    /// OpenRGB użytkownika działa dalej.
    pub fn close(&self) {
        {
            let server = self.server.lock().unwrap().take();
            // Czekanie na koniec procesu nie może trzymać blokady.
            drop(server);
        }
    }

    fn details(&self) -> io::Result<Vec<Details>> {
        let strips = self.family == Family::Razer && !self.attached();
        let _guard = strips.then(|| self.lock.lock().unwrap());
        query_at(self.endpoint, |client| {
            if self.attached() {
                return client.permitted(self.family);
            }
            let mut list = client
                .indices()?
                .map(|id| client.details(id))
                .collect::<io::Result<Vec<_>>>()?;
            if strips {
                razer_strip::restore(client, &mut list)?;
            }
            Ok(list)
        })
    }

    /// Pobiera strefy i możliwości w tym samym skanie co identyfikatory.
    pub fn survey(&self) -> io::Result<Vec<Found>> {
        if self.family == Family::RgbNgine {
            // A malformed descriptor from one driver must not hide every
            // other controller on a mixed bus.
            return query_at(self.endpoint, |client| {
                Ok(client
                    .lenient()?
                    .into_iter()
                    .flatten()
                    .map(usb::found)
                    .collect())
            });
        }
        Ok(self.details()?.into_iter().map(Details::found).collect())
    }

    fn saved_look(&self, device: &Controller) -> Option<effects::Look> {
        let saved = self.saved.lock().unwrap();
        let entry = saved.iter().find(|(other, _)| other == device)?;
        Some(entry.1.clone())
    }

    fn remember_look(&self, device: &Controller, look: effects::Look) {
        let mut saved = self.saved.lock().unwrap();
        saved.retain(|(other, _)| other != device);
        saved.push((device.clone(), look));
    }

    /// Otwiera jedno połączenie na czas animacji. Właściciel musi zachować sesję.
    /// Po błędzie strumień zamykamy i wymagamy ponownego wyboru kontrolera.
    pub fn stream(&self, device: &Controller) -> io::Result<ColorStream> {
        self.stream_for(device, None)
    }

    pub fn stream_for(
        &self,
        device: &Controller,
        instance: Option<&str>,
    ) -> io::Result<ColorStream> {
        let generic = self.family == Family::RgbNgine;
        if generic
            && (!usb::enabled()
                || instance.is_none()
                || usb::identify(device).as_deref() != instance)
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let shared = self.family.has_parts() || razer_strip::is_argb(device);
        let lock = shared.then(|| self.lock.clone());
        let _guard = lock.as_ref().map(|lock| lock.lock().unwrap());
        let mut stream = Client::connect(self.endpoint)?.stream(device)?;
        if generic {
            stream.instance = instance.map(str::to_owned);
        }
        stream.lock = lock.clone();
        stream.originals = self.originals.clone();
        Ok(stream)
    }

    /// Czy kontroler nadal pokazuje naszą klatkę i trzeba go oddać.
    pub fn holds(&self, device: &Controller) -> bool {
        find_original(&self.originals, device).is_some()
    }

    /// Oddaje światła nowym połączeniem, gdy poprzedni strumień się zerwał.
    pub fn release(&self, device: &Controller) -> io::Result<()> {
        if self.holds(device) {
            self.stream(device)?.release()?;
        }
        Ok(())
    }
}

/// Marki, z którymi NGineHub rozmawia sam, bez OpenRGB: SteelSeries, Logitech
/// i HyperX (Kingston oraz HP).
const OWN_ENGINES: [(&str, &[u16]); 3] = [
    ("steelseries", &[0x1038]),
    ("logitech", &[0x046d]),
    ("hyperx", &[0x0951, 0x03f0]),
];

/// Czy wolno sterować kontrolerem z OpenRGB użytkownika. We własnej sesji to
/// samo zapewnia lista detektorów.
fn permitted(family: Family, device: &Controller) -> bool {
    let text = |value: &str| value.to_ascii_lowercase();
    let (vendor, name) = (text(&device.vendor), text(&device.name));
    let location = text(&device.location);
    let native = OWN_ENGINES.iter().any(|(brand, vendors)| {
        vendor.contains(brand)
            || name.starts_with(brand)
            || vendors
                .iter()
                .any(|vid| location.contains(&format!("vid_{vid:04x}")))
    });
    // Aura na SMBus lub w ACPI, układ SuperIO płyt MSI i obudowy dysków ROG są
    // poza własną sesją z tego samego powodu: pomyłka może tam uszkodzić sprzęt.
    const GPU: u32 = 2;
    const STORAGE: u32 = 10;
    let risky = matches!(family, Family::Asus | Family::Msi)
        && device.kind != GPU
        && (device.kind == STORAGE || !location.starts_with("hid"));
    !native && !risky
}

fn discover_at(endpoint: Endpoint) -> io::Result<Vec<Controller>> {
    query_at(endpoint, Client::discover)
}

fn query_at<T>(endpoint: Endpoint, query: impl Fn(&mut Client) -> io::Result<T>) -> io::Result<T> {
    for attempt in 0..3 {
        match Client::connect(endpoint).and_then(|mut client| query(&mut client)) {
            Err(error) if error.kind() == ErrorKind::Interrupted && attempt < 2 => {
                std::thread::sleep(Duration::from_millis(80));
            }
            result => return result,
        }
    }
    Err(io::Error::from(ErrorKind::Interrupted))
}

/// Jeden wybór urządzenia i przełączenie trybu na całą animację. Protokół
/// nadaje zmienne indeksy, więc weryfikujemy wybrany kontroler przed każdą klatką.
pub struct ColorStream {
    client: Client,
    instance: Option<String>,
    layout: Vec<zones::Zone>,
    id: u32,
    device: Controller,
    lock: Option<Arc<Mutex<()>>>,
    strip_lengths: Option<razer_strip::Lengths>,
    digital: Option<digital::Digital>,
    originals: Originals,
    packet: Vec<u8>,
    first: bool,
    failed: bool,
}

impl ColorStream {
    fn validate(&self, current: &Details) -> io::Result<()> {
        if current.device != self.device {
            return Err(ErrorKind::NotFound.into());
        }
        if let Some(expected) = &self.instance
            && (!usb::current(&current.device, expected)
                || self.layout != current.zones
                || !usb::can_stream(current))
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    /// `ResourceBusy` oznacza, że ktoś inny wybrał w tym czasie własny efekt.
    pub fn set_colors(&mut self, colors: &[Rgb]) -> io::Result<()> {
        if colors.len() != self.device.leds {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        }
        if self.failed {
            return Err(io::Error::from(ErrorKind::NotConnected));
        }
        for (pixel, Rgb(r, g, b)) in self.packet[6..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(colors)
        {
            pixel.copy_from_slice(&[*r, *g, *b, 0]);
        }
        let result = self.write_frame();
        self.failed = result.is_err();
        result
    }

    /// Przywraca to, co kontroler pokazywał przed pierwszą naszą klatką. Bez
    /// zapisu w urządzeniu, a po świeżym starcie serwera zostaje ostatni kolor.
    /// Po błędzie można spróbować ponownie przez `Session::release`.
    pub fn release(mut self) -> io::Result<()> {
        let Some(original) = find_original(&self.originals, &self.device) else {
            return Ok(());
        };
        let Original {
            index,
            mut mode,
            colors,
        } = original;
        let _guard = self.lock.as_ref().map(|lock| lock.lock().unwrap());
        self.client.renew();
        let current = self.client.details(self.id)?;
        self.validate(&current)?;
        if self
            .digital
            .as_ref()
            .is_some_and(|known| !known.matches(&current))
        {
            return Err(io::Error::from(ErrorKind::NotFound));
        }
        // Gdy ktoś zdążył wybrać efekt, światła już nie należą do nas.
        if current.direct {
            let painted = colors.iter().any(|&byte| byte != 0);
            if index != current.active && !mode.saves_itself() {
                mode.fit();
                self.client
                    .send(self.id, UPDATE_MODE, &mode.packet(index))?;
            }
            if mode.uses_led_colors() && painted && !mode.saves_itself() {
                self.packet[6..].copy_from_slice(&colors);
                self.client.send(self.id, UPDATE_LEDS, &self.packet)?;
            }
            self.client.details(self.id)?;
        }
        self.forget();
        Ok(())
    }

    fn forget(&self) {
        let mut originals = self.originals.lock().unwrap();
        originals.retain(|(device, _)| *device != self.device);
    }

    fn write_frame(&mut self) -> io::Result<()> {
        let _guard = self.lock.as_ref().map(|lock| lock.lock().unwrap());
        self.client.renew();
        let before = self.client.details(self.id)?;
        self.validate(&before)?;
        // Po przeniesieniu taśmy na inne złącze suma diod może pozostać taka sama.
        if let Some(expected) = self.strip_lengths
            && expected != razer_strip::Lengths::from_details(&before)?
        {
            return Err(io::Error::from(ErrorKind::Interrupted));
        }
        if self
            .digital
            .as_ref()
            .is_some_and(|known| !known.matches(&before))
        {
            return Err(io::Error::from(ErrorKind::Interrupted));
        }
        if self.first {
            self.remember(&before);
        }
        if !before.direct {
            if !self.first {
                // Inny klient przejął sterowanie. Nie walczymy o tryb urządzenia
                // i nie wrócimy do efektu starszego niż jego wybór.
                self.forget();
                return Err(io::Error::from(ErrorKind::ResourceBusy));
            }
            self.client.send(self.id, CUSTOM_MODE, &[])?;
            let mode = self.client.details(self.id)?;
            self.validate(&mode)?;
            if !mode.direct {
                return Err(io::Error::from(ErrorKind::Unsupported));
            }
            if self.strip_lengths.is_some() && mode.led_zones() != before.led_zones() {
                return Err(io::Error::from(ErrorKind::Interrupted));
            }
        }
        self.client.send(self.id, UPDATE_LEDS, &self.packet)?;
        // W OpenRGB 1.1 aktualizacje trafiają do kolejki kontrolera. Odczyt
        // tym samym połączeniem sprawdza ich obsługę przed zamknięciem gniazda.
        if self.first {
            let after = self.client.details(self.id)?;
            self.validate(&after)?;
            if after.device != self.device || !after.direct || after.colors != self.packet[6..] {
                return Err(invalid());
            }
            self.first = false;
        }
        Ok(())
    }

    /// Po zerwanym połączeniu kontroler pokazuje już naszą klatkę, więc liczy
    /// się poprzedni odczyt. Inny tryb oznacza nowszy wybór użytkownika.
    fn remember(&self, before: &Details) {
        let mut originals = self.originals.lock().unwrap();
        let known = originals.iter().any(|(device, _)| *device == self.device);
        if let Some(mode) = before.modes.get(before.active)
            && !(known && before.direct)
        {
            originals.retain(|(device, _)| *device != self.device);
            let original = Original {
                index: before.active,
                mode: mode.clone(),
                colors: before.colors.clone(),
            };
            originals.push((self.device.clone(), original));
        }
    }
}

#[derive(Default)]
struct Details {
    device: Controller,
    positions: Positions,
    modes: Vec<Mode>,
    active: usize,
    direct: bool,
    colors: Vec<u8>,
    zones: Vec<zones::Zone>,
}

impl Details {
    fn found(self) -> Found {
        Found {
            digital: digital::Digital::read(&self),
            zones: self.led_zones(),
            positions: self.positions,
            paintable: modes::streams_colors(&self.device.vendor, &self.modes),
            has_effects: self.modes.len() > 1 || self.modes.iter().any(Mode::has_brightness),
            device: self.device,
        }
    }

    fn led_zones(&self) -> Vec<LedZone> {
        let mut start = 0usize;
        let mut zones = Vec::new();
        for zone in &self.zones {
            let count = zone.count as usize;
            if count == 0 {
                continue;
            }
            if count > self.device.leds - start {
                return Vec::new();
            }
            zones.push(LedZone {
                name: zone.name.clone(),
                start,
                count,
            });
            start += count;
        }
        if start != self.device.leds {
            return Vec::new();
        }
        zones
    }
}

struct Client {
    socket: TcpStream,
    deadline: Instant,
    bytes_left: usize,
    conflicting_session: fn() -> bool,
}

impl Client {
    fn connect(endpoint: Endpoint) -> io::Result<Self> {
        let address = endpoint.address;
        if address.ip() != Ipv4Addr::LOCALHOST
            || address.port() == 0
            || endpoint.foreign
            || address.port() == DEFAULT_PORT
            || endpoint.pid == 0
        {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        }
        let deadline = Instant::now() + TIMEOUT;
        let socket = TcpStream::connect_timeout(&address, Duration::from_millis(500))?;
        #[cfg(windows)]
        managed::verify_peer(&socket, endpoint.pid)?;
        #[cfg(target_os = "linux")]
        foreign::verify_peer(&socket, endpoint.pid)?;
        socket.set_nodelay(true)?;
        let mut client = Self {
            socket,
            deadline,
            bytes_left: MAX_TOTAL,
            conflicting_session: external_active,
        };
        let version = client.number(NEGOTIATE, &VERSION.to_le_bytes())?;
        if version < VERSION {
            return Err(io::Error::from(ErrorKind::Unsupported));
        }
        client.send(0, CLIENT_NAME, b"NGineHub\0")?;
        Ok(client)
    }

    fn indices(&mut self) -> io::Result<std::ops::Range<u32>> {
        let count = self.number(COUNT, &[])?;
        if count > MAX_CONTROLLERS {
            return Err(invalid());
        }
        Ok(0..count)
    }

    fn discover(&mut self) -> io::Result<Vec<Controller>> {
        self.indices()?
            .map(|id| Ok(self.details(id)?.device))
            .collect()
    }

    /// Na serwerze użytkownika są też kontrolery innych marek. Pomijamy te,
    /// którymi nie sterujemy, i te, których opisu nie rozumiemy.
    fn permitted(&mut self, family: Family) -> io::Result<Vec<Details>> {
        let known = self.lenient()?.into_iter().flatten();
        Ok(known.filter(|d| permitted(family, &d.device)).collect())
    }

    fn lenient(&mut self) -> io::Result<Vec<Option<Details>>> {
        self.indices()?
            .map(|id| {
                self.renew();
                let data = self.request(id, DESCRIPTION, &VERSION.to_le_bytes())?;
                Ok(parse_controller(&data, VERSION).ok())
            })
            .collect()
    }

    fn details(&mut self, id: u32) -> io::Result<Details> {
        let data = self.request(id, DESCRIPTION, &VERSION.to_le_bytes())?;
        parse_controller(&data, VERSION)
    }

    /// Nowy budżet czasu i danych na kolejną operację tym samym połączeniem.
    fn renew(&mut self) {
        self.deadline = Instant::now() + TIMEOUT;
        self.bytes_left = MAX_TOTAL;
    }

    // SDK odpowiada opisem na kolejne zapytanie, samo ResizeZone nie ma odpowiedzi.
    fn resize_zone(&mut self, id: u32, zone: usize, count: u32) -> io::Result<Details> {
        let mut payload = [0u8; 8];
        payload[..4].copy_from_slice(&(zone as u32).to_le_bytes());
        payload[4..].copy_from_slice(&count.to_le_bytes());
        self.send(id, RESIZE_ZONE, &payload)?;
        self.details(id)
    }

    /// Szuka dokładnie tego kontrolera, razem z jego położeniem.
    fn locate(&mut self, device: &Controller) -> io::Result<(u32, Details)> {
        let mut selected = None;
        for id in self.indices()? {
            let data = self.request(id, DESCRIPTION, &VERSION.to_le_bytes())?;
            // Nieczytelny opis nie może należeć do kontrolera, który już znamy.
            let Ok(details) = parse_controller(&data, VERSION) else {
                continue;
            };
            if details.device == *device {
                // Identyczne urządzenia bez rozróżnialnej lokalizacji są niejednoznaczne.
                if selected.is_some() {
                    return Err(io::Error::from(ErrorKind::AlreadyExists));
                }
                selected = Some((id, details));
            }
        }
        selected.ok_or_else(|| io::Error::from(ErrorKind::NotFound))
    }

    fn stream(mut self, device: &Controller) -> io::Result<ColorStream> {
        if !(1..=MAX_LEDS).contains(&device.leds) || device.name.trim().is_empty() {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        }
        let (id, details) = self.locate(device)?;
        let strip_lengths = razer_strip::is_argb(device)
            .then(|| razer_strip::Lengths::from_details(&details))
            .transpose()?;
        Ok(ColorStream {
            client: self,
            instance: None,
            layout: details.zones.clone(),
            id,
            device: device.clone(),
            lock: None,
            strip_lengths,
            digital: digital::Digital::read(&details),
            originals: Arc::default(),
            packet: led_packet(&vec![Rgb::default(); device.leds]),
            first: true,
            failed: false,
        })
    }

    fn number(&mut self, command: u32, payload: &[u8]) -> io::Result<u32> {
        let reply = self.request(0, command, payload)?;
        Ok(u32::from_le_bytes(reply.try_into().map_err(|_| invalid())?))
    }

    fn request(&mut self, id: u32, command: u32, payload: &[u8]) -> io::Result<Vec<u8>> {
        self.send(id, command, payload)?;
        loop {
            let (reply_id, reply, data) = self.receive()?;
            if reply == command {
                return if reply_id == id {
                    Ok(data)
                } else {
                    Err(invalid())
                };
            }
            // Serwer 1.1 może wysłać nieproszone wiadomości o profilach. Limit
            // czasu i danych całej operacji ogranicza ich liczbę.
        }
    }

    fn receive(&mut self) -> io::Result<(u32, u32, Vec<u8>)> {
        let mut header = [0; 16];
        self.read(&mut header)?;
        let mut fields = Data(&header);
        if fields.take(4)? != b"ORGB" {
            return Err(invalid());
        }
        let reply_id = fields.u32()?;
        let reply = fields.u32()?;
        if reply == LIST_CHANGED {
            return Err(io::Error::from(ErrorKind::Interrupted));
        }
        let size = fields.u32()? as usize;
        if size > MAX_PACKET || size > self.bytes_left {
            return Err(invalid());
        }
        self.bytes_left -= size;
        let mut response = vec![0; size];
        self.read(&mut response)?;
        Ok((reply_id, reply, response))
    }

    // Jeden budżet czasu na całą operację, również dla odpowiedzi w kawałkach.
    fn remaining(&self) -> io::Result<Duration> {
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|time| !time.is_zero())
            .ok_or_else(|| io::Error::from(ErrorKind::TimedOut))
    }

    fn read(&mut self, mut bytes: &mut [u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            self.socket.set_read_timeout(Some(self.remaining()?))?;
            let read = self.socket.read(bytes)?;
            if read == 0 {
                return Err(io::Error::from(ErrorKind::UnexpectedEof));
            }
            bytes = &mut bytes[read..];
        }
        Ok(())
    }

    fn send(&mut self, id: u32, command: u32, payload: &[u8]) -> io::Result<()> {
        // The supervisor also retires the server, but an already opened
        // stream or panel can still hold its connection during that handoff.
        if changes_lighting(command) && (self.conflicting_session)() {
            // ResourceBusy means an explicit user effect change and must
            // yield indefinitely. A foreign process is a temporary outage.
            return Err(ErrorKind::WouldBlock.into());
        }
        let mut packet = Vec::with_capacity(16 + payload.len());
        packet.extend(b"ORGB");
        packet.extend(id.to_le_bytes());
        packet.extend(command.to_le_bytes());
        packet.extend((payload.len() as u32).to_le_bytes());
        packet.extend(payload);
        let mut bytes = &packet[..];
        while !bytes.is_empty() {
            self.socket.set_write_timeout(Some(self.remaining()?))?;
            let written = self.socket.write(bytes)?;
            if written == 0 {
                return Err(io::Error::from(ErrorKind::WriteZero));
            }
            bytes = &bytes[written..];
        }
        Ok(())
    }
}

/// Kolory w SDK zajmują po cztery bajty: R, G, B i zero.
fn colors(bytes: &[u8]) -> Vec<Rgb> {
    let (pixels, _) = bytes.as_chunks::<4>();
    pixels.iter().map(|[r, g, b, _]| Rgb(*r, *g, *b)).collect()
}

fn led_packet(leds: &[Rgb]) -> Vec<u8> {
    let size = 6 + 4 * leds.len();
    let mut packet = Vec::with_capacity(size);
    packet.extend((size as u32).to_le_bytes());
    packet.extend((leds.len() as u16).to_le_bytes());
    for Rgb(r, g, b) in leds {
        packet.extend([*r, *g, *b, 0]);
    }
    packet
}

fn invalid() -> io::Error {
    io::Error::from(ErrorKind::InvalidData)
}

/// Czytnik pól o rozmiarach podanych przez serwer. Pomijane pola nie wymagają alokacji.
struct Data<'a>(&'a [u8]);

impl<'a> Data<'a> {
    fn take(&mut self, bytes: usize) -> io::Result<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(bytes).ok_or_else(invalid)?;
        self.0 = rest;
        Ok(part)
    }

    fn count(&mut self) -> io::Result<usize> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().map_err(|_| invalid())?) as usize)
    }

    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().map_err(|_| invalid())?,
        ))
    }

    fn string(&mut self) -> io::Result<&'a str> {
        let size = self.count()?;
        let text = self.take(size)?.strip_suffix(&[0]).ok_or_else(invalid)?;
        if text.contains(&0) || text.len() > 4096 {
            return Err(invalid());
        }
        std::str::from_utf8(text).map_err(|_| invalid())
    }
}

// Opisy w starszym sizes.ors mają ten sam układ co odpowiedzi SDK w wersjach 1–5.
fn parse_controller(payload: &[u8], version: u32) -> io::Result<Details> {
    let mut data = Data(payload);
    if data.u32()? as usize != payload.len() {
        return Err(invalid());
    }
    let kind = data.u32()?;
    let name = data.string()?.to_owned();
    let vendor = data.string()?.to_owned();
    data.string()?; // opis
    data.string()?; // wersja
    let serial = data.string()?.trim();
    let mut location = data.string()?.to_owned();
    // Some network and virtual devices only expose a serial. Never store
    // the raw serial in a profile or publish it in the label.
    if location.trim().is_empty() && !serial.is_empty() {
        location = format!("SDK: {}", crate::adapters::interface_key(serial));
    }

    let mode_count = data.count()?;
    let active = data.u32()? as usize;
    let modes = (0..mode_count)
        .map(|_| Mode::parse(&mut data, version))
        .collect::<io::Result<Vec<_>>>()?;
    let mut zones = Vec::new();
    let mut matrices = Vec::new();
    let mut first_led = 0usize;
    let zone_count = data.count()?;
    if zone_count > 1024 {
        return Err(invalid());
    }
    for _ in 0..zone_count {
        let mut zone = zones::Zone {
            name: data.string()?.to_owned(),
            kind: data.u32()?,
            min: data.u32()?,
            max: data.u32()?,
            count: data.u32()?,
            segmented: false,
        };
        let matrix_bytes = data.count()?;
        let matrix = data.take(matrix_bytes)?;
        if version >= 4 {
            let segments = data.count()?;
            zone.segmented = segments > 0;
            for _ in 0..segments {
                data.string()?;
                data.take(3 * 4)?;
            }
        }
        if version >= 5 && data.u32()? & SIZE_FOR_EFFECTS_ONLY != 0 {
            zone.shrink_to_one_led();
        }
        let end = first_led.saturating_add(zone.count as usize);
        if zone.kind == 2 && !matrix.is_empty() {
            matrices.push((first_led..end, matrix));
        }
        first_led = end;
        zones.push(zone);
    }
    let leds = data.count()?;
    if leds > MAX_LEDS {
        return Err(invalid());
    }
    let mut positions = Positions::new();
    for (range, matrix) in matrices {
        positions.resize(leds, None);
        let slots = positions.get_mut(range);
        // Mapa wpływa tylko na wygląd, więc błędna nie blokuje kontrolera.
        if slots.is_none_or(|slots| map_zone(matrix, slots).is_err()) {
            positions.clear();
            break;
        }
    }
    for _ in 0..leds {
        data.string()?;
        data.u32()?;
    }
    if data.count()? != leds {
        return Err(invalid());
    }
    let colors = data.take(leds * 4)?.to_vec();
    if version >= 5 {
        for _ in 0..data.count()? {
            data.string()?;
        }
        data.u32()?; // flagi kontrolera
    }
    if !data.0.is_empty() {
        return Err(invalid());
    }
    Ok(Details {
        device: Controller {
            vendor,
            name,
            location,
            kind,
            leds,
        },
        positions,
        direct: modes.get(active).is_some_and(Mode::is_custom),
        modes,
        active,
        colors,
        zones,
    })
}

// https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Documentation/OpenRGBSDK.md#matrix-map-data
// https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Documentation/RGBControllerAPI.md#L166-172
// Wiersze od góry, indeksy diod lokalne dla strefy. Puste komórki nie mają diody.
fn map_zone(bytes: &[u8], slots: &mut [Option<(f32, f32)>]) -> io::Result<()> {
    fn coordinate(index: usize, count: usize) -> f32 {
        if count == 1 {
            0.5
        } else {
            index as f32 / (count - 1) as f32
        }
    }

    let mut data = Data(bytes);
    let height = data.u32()? as usize;
    let width = data.u32()? as usize;
    let cells = width.checked_mul(height).ok_or_else(invalid)?;
    if cells == 0 || cells.checked_mul(4) != Some(data.0.len()) {
        return Err(invalid());
    }
    for cell in 0..cells {
        let index = data.u32()?;
        if index != u32::MAX {
            let slot = slots.get_mut(index as usize).ok_or_else(invalid)?;
            *slot = Some((
                coordinate(cell % width, width),
                coordinate(cell / width, height),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    pub fn example() -> Controller {
        Controller {
            vendor: "Gigabyte".into(),
            name: "Board".into(),
            location: "USB: 1".into(),
            kind: 0,
            leds: 2,
        }
    }

    fn text(packet: &mut Vec<u8>, value: &str) {
        packet.extend(((value.len() + 1) as u16).to_le_bytes());
        packet.extend(value.bytes());
        packet.push(0);
    }

    fn description(device: &Controller) -> Vec<u8> {
        describe_zones(device, &[("Strip", 1, device.leds as u32, &[])])
    }

    fn describe_zones(device: &Controller, zones: &[(&str, u32, u32, &[u32])]) -> Vec<u8> {
        let direct = [0, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]; // MODE_COLORS_PER_LED
        let direct = modes::tests::wire("Direct", direct, &[[8, 7, 6, 0]]);
        describe(device, &[direct], 0, zones)
    }

    /// Układ odpowiedzi SDK w wersji 5.
    pub fn describe(
        device: &Controller,
        modes: &[Vec<u8>],
        active: u32,
        zones: &[(&str, u32, u32, &[u32])],
    ) -> Vec<u8> {
        let mut data = vec![0; 4];
        data.extend(device.kind.to_le_bytes());
        for value in [
            &device.name[..],
            &device.vendor,
            "",
            "1",
            "serial",
            &device.location,
        ] {
            text(&mut data, value);
        }
        data.extend((modes.len() as u16).to_le_bytes());
        data.extend(active.to_le_bytes());
        data.extend(modes.concat());
        data.extend((zones.len() as u16).to_le_bytes());
        for &(name, kind, count, matrix) in zones {
            text(&mut data, name);
            let (min, max) = if razer_strip::is_argb(device) {
                (0, 80)
            } else if name.starts_with("D_LED") && count == 0 {
                (0, 1024)
            } else {
                (count, count)
            };
            for value in [kind, min, max, count] {
                data.extend(value.to_le_bytes());
            }
            data.extend((size_of_val(matrix) as u16).to_le_bytes());
            for value in matrix {
                data.extend(value.to_le_bytes());
            }
            // Jeden segment i flagi strefy.
            data.extend(1u16.to_le_bytes());
            text(&mut data, "Segment");
            data.extend([0; 12]);
            data.extend(0u32.to_le_bytes());
        }
        data.extend((device.leds as u16).to_le_bytes());
        for i in 0..device.leds {
            text(&mut data, "LED");
            data.extend((i as u32).to_le_bytes());
        }
        data.extend((device.leds as u16).to_le_bytes());
        data.extend(vec![0; 4 * device.leds]);
        data.extend([0; AFTER_COLORS]);
        let size = data.len() as u32;
        data[..4].copy_from_slice(&size.to_le_bytes());
        data
    }

    /// Lista alternatywnych nazw diod i flagi kontrolera.
    const AFTER_COLORS: usize = 6;

    /// Ten sam opis z innymi kolorami diod.
    pub fn recolor(description: &[u8], colors: &[u8]) -> Vec<u8> {
        let mut data = description.to_vec();
        let end = data.len() - AFTER_COLORS;
        data[end - colors.len()..end].copy_from_slice(colors);
        data
    }

    pub fn frame(id: u32, command: u32, payload: &[u8]) -> Vec<u8> {
        let mut bytes = b"ORGB".to_vec();
        for field in [id, command, payload.len() as u32] {
            bytes.extend(field.to_le_bytes());
        }
        bytes.extend(payload);
        bytes
    }

    pub fn expect(socket: &mut TcpStream, id: u32, command: u32, payload: &[u8]) {
        let expected = frame(id, command, payload);
        let mut actual = vec![0; expected.len()];
        socket.read_exact(&mut actual).unwrap();
        assert_eq!(actual, expected);
    }

    pub fn server(
        script: impl FnOnce(&mut TcpStream) + Send + 'static,
    ) -> (Client, thread::JoinHandle<()>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let job = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(TIMEOUT)).unwrap();
            socket.set_write_timeout(Some(TIMEOUT)).unwrap();
            expect(&mut socket, 0, 40, &[5, 0, 0, 0]);
            socket.write_all(&frame(0, 40, &[6, 0, 0, 0])).unwrap();
            expect(&mut socket, 0, 50, b"NGineHub\0");
            script(&mut socket);
        });
        let endpoint = Endpoint {
            address,
            pid: std::process::id(),
            foreign: false,
        };
        // The socket belongs to the test process. Simulate the session
        // state explicitly, independent of programs on the developer's PC.
        let mut client = Client::connect(endpoint).unwrap();
        client.conflicting_session = || false;
        (client, job)
    }

    fn report(socket: &mut TcpStream, id: u32, device: &Controller) {
        report_data(socket, id, &description(device));
    }

    pub fn report_data(socket: &mut TcpStream, id: u32, data: &[u8]) {
        expect(socket, id, 1, &[5, 0, 0, 0]);
        socket.write_all(&frame(id, 1, data)).unwrap();
    }

    #[test]
    fn argb_resize_uses_the_sdk_layout_and_stale_stream_rejects_moved_strip() {
        let board = Controller {
            vendor: "Razer".into(),
            name: format!("Razer {}", razer_strip::NAME),
            location: r"HID: \\?\hid#vid_1532&pid_0f1f&mi_00#board".into(),
            kind: 4,
            leds: 12,
        };
        let describe = |first, last| {
            describe_zones(
                &board,
                &[
                    ("Channel 1", 1, first, &[]),
                    ("Channel 2", 1, 0, &[]),
                    ("Channel 3", 1, 0, &[]),
                    ("Channel 4", 1, 0, &[]),
                    ("Channel 5", 1, 0, &[]),
                    ("Channel 6", 1, last, &[]),
                ],
            )
        };
        let configured = describe(0, 12);
        let moved = describe(12, 0);
        let (mut client, job) = server(move |socket| {
            expect(socket, 0, 1000, &[5, 0, 0, 0, 12, 0, 0, 0]);
            report_data(socket, 0, &configured);
            expect(socket, 0, COUNT, &[]);
            socket
                .write_all(&frame(0, COUNT, &1u32.to_le_bytes()))
                .unwrap();
            report_data(socket, 0, &configured);
            report_data(socket, 0, &moved);
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        });
        let details = client.resize_zone(0, 5, 12).unwrap();
        assert_eq!(details.led_zones()[0].name, "Channel 6");
        let mut stream = client.stream(&board).unwrap();
        assert_eq!(
            stream.set_colors(&[Rgb(1, 2, 3); 12]).unwrap_err().kind(),
            ErrorKind::Interrupted
        );
        drop(stream);
        job.join().unwrap();
    }

    #[test]
    fn disallows_default_port_and_non_local_addresses() {
        for (address, foreign) in [
            (SocketAddr::from((Ipv4Addr::LOCALHOST, DEFAULT_PORT)), false),
            (SocketAddr::from((Ipv4Addr::LOCALHOST, DEFAULT_PORT)), true),
            (SocketAddr::from((Ipv4Addr::LOCALHOST, 15300)), true),
            (SocketAddr::from((Ipv4Addr::UNSPECIFIED, 15300)), false),
        ] {
            let result = Client::connect(Endpoint {
                address,
                pid: std::process::id(),
                foreign,
            });
            assert_eq!(result.err().unwrap().kind(), ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn zones_are_listed_only_when_they_cover_every_led() {
        let device = Controller {
            leds: 5,
            ..example()
        };
        let desc = describe_zones(
            &device,
            &[
                ("Logo", 0, 1, &[]),
                ("Header", 1, 3, &[]),
                ("Rear", 0, 1, &[]),
            ],
        );
        let mut details = parse_controller(&desc, VERSION).unwrap();
        let header = details.led_zones()[1].clone();
        assert_eq!((header.start, header.count), (1, 3));
        details.zones[1].count = 0;
        assert!(details.led_zones().is_empty());
        details.zones[1].count = u32::MAX;
        assert!(details.led_zones().is_empty());
    }

    #[test]
    fn releasing_restores_the_effect_from_before_the_first_frame_without_saving() {
        let wire = modes::tests::wire;
        let direct = wire("Direct", [0, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], &[]);
        // Tryb z ręcznym zapisem i własnym kolorem.
        let breathing = wire(
            "Breathing",
            [1, 0x140, 0, 0, 0, 0, 1, 1, 0, 0, 0, 2],
            &[[9, 8, 7, 0]],
        );
        let modes = [direct, breathing.clone()];
        let shown = move |active| describe(&example(), &modes, active, &[("Strip", 1, 2, &[])]);
        let (client, job) = server(move |socket| {
            expect(socket, 0, COUNT, &[]);
            socket.write_all(&frame(0, COUNT, &[1, 0, 0, 0])).unwrap();
            report_data(socket, 0, &shown(1));
            report_data(socket, 0, &shown(1));
            expect(socket, 0, CUSTOM_MODE, &[]);
            report_data(socket, 0, &shown(0));
            let packet = [14, 0, 0, 0, 2, 0, 1, 2, 3, 0, 1, 2, 3, 0];
            expect(socket, 0, UPDATE_LEDS, &packet);
            let ours = recolor(&shown(0), &packet[6..]);
            report_data(socket, 0, &ours);
            report_data(socket, 0, &ours);
            let mut mode = (breathing.len() as u32 + 8).to_le_bytes().to_vec();
            mode.extend(1u32.to_le_bytes());
            mode.extend(&breathing);
            expect(socket, 0, UPDATE_MODE, &mode);
            report_data(socket, 0, &shown(1));
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        });
        let mut stream = client.stream(&example()).unwrap();
        stream.set_colors(&[Rgb(1, 2, 3); 2]).unwrap();
        stream.release().unwrap();
        job.join().unwrap();
    }

    /// Kontroler z trybem na żywo (0) i dwoma własnymi efektami (1, 2).
    fn with_own_effects(active: u32) -> (Vec<u8>, Vec<u8>) {
        let wire = modes::tests::wire;
        let direct = wire("Direct", [0, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], &[]);
        let own = |name| {
            let fields = [1, 0x140, 0, 0, 0, 0, 1, 1, 0, 0, 0, 2];
            wire(name, fields, &[[9, 8, 7, 0]])
        };
        let modes = [direct, own("Breathing"), own("Pulse")];
        let mut packet = (modes[1].len() as u32 + 8).to_le_bytes().to_vec();
        packet.extend(1u32.to_le_bytes());
        packet.extend(&modes[1]);
        let data = describe(&example(), &modes, active, &[("Strip", 1, 2, &[])]);
        (data, packet)
    }

    fn found(socket: &mut TcpStream, active: u32) {
        expect(socket, 0, COUNT, &[]);
        socket.write_all(&frame(0, COUNT, &[1, 0, 0, 0])).unwrap();
        report_data(socket, 0, &with_own_effects(active).0);
    }

    #[test]
    fn lights_taken_by_a_broken_first_frame_are_given_back_by_a_new_connection() {
        let (client, job) = server(|socket| {
            found(socket, 1);
            report_data(socket, 0, &with_own_effects(1).0);
            // Tryb już się zmienił, ale odpowiedź nie dochodzi.
            expect(socket, 0, CUSTOM_MODE, &[]);
        });
        let mut stream = client.stream(&example()).unwrap();
        assert!(stream.set_colors(&[Rgb(1, 2, 3); 2]).is_err());
        job.join().unwrap();
        let originals = stream.originals.clone();
        assert!(stream.release().is_err());
        assert!(find_original(&originals, &example()).is_some());

        let (client, job) = server(|socket| {
            found(socket, 0);
            report_data(socket, 0, &with_own_effects(0).0);
            expect(socket, 0, UPDATE_MODE, &with_own_effects(0).1);
            report_data(socket, 0, &with_own_effects(1).0);
        });
        let mut stream = client.stream(&example()).unwrap();
        stream.originals = originals.clone();
        stream.release().unwrap();
        job.join().unwrap();
        assert!(find_original(&originals, &example()).is_none());
    }

    #[test]
    fn a_newer_choice_of_the_user_replaces_the_remembered_effect() {
        let painted = [1, 2, 3, 0, 1, 2, 3, 0];
        let (client, job) = server(move |socket| {
            found(socket, 1);
            report_data(socket, 0, &with_own_effects(1).0);
            expect(socket, 0, CUSTOM_MODE, &[]);
            report_data(socket, 0, &with_own_effects(0).0);
            let packet = [&[14, 0, 0, 0, 2, 0][..], &painted].concat();
            expect(socket, 0, UPDATE_LEDS, &packet);
            report_data(socket, 0, &recolor(&with_own_effects(0).0, &painted));
            // Ktoś wybrał inny efekt, więc nic więcej nie wysyłamy.
            report_data(socket, 0, &with_own_effects(2).0);
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        });
        let mut stream = client.stream(&example()).unwrap();
        stream.set_colors(&[Rgb(1, 2, 3); 2]).unwrap();
        let originals = stream.originals.clone();
        let error = stream.set_colors(&[Rgb(1, 2, 3); 2]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ResourceBusy);
        assert!(find_original(&originals, &example()).is_none());

        // Ta sama zmiana zauważona dopiero po zerwanym połączeniu.
        let parse = |active| parse_controller(&with_own_effects(active).0, VERSION).unwrap();
        let remembered = || find_original(&originals, &example()).unwrap().index;
        stream.remember(&parse(1));
        stream.remember(&parse(0));
        assert_eq!(remembered(), 1);
        stream.remember(&parse(2));
        assert_eq!(remembered(), 2);
        drop(stream);
        job.join().unwrap();
    }

    #[test]
    fn a_users_server_lends_only_controllers_without_another_owner() {
        let device = |vendor: &str, name: &str, location: &str, kind| Controller {
            vendor: vendor.into(),
            name: name.into(),
            location: location.into(),
            kind,
            leds: 1,
        };
        let gigabyte = |d: &Controller| permitted(Family::Gigabyte, d);
        assert!(gigabyte(&device("Gigabyte", "B550", "HID: x", 0)));
        assert!(!gigabyte(&device("SteelSeries", "Apex 7", "HID: x", 5)));
        assert!(!gigabyte(&device("Logitech", "G502", "HID: x", 6)));
        let hidden = device("", "Mouse", r"HID: \\?\hid#VID_0951&PID_16DE#a", 6);
        assert!(!gigabyte(&hidden));
        let asus = |d: &Controller| permitted(Family::Asus, d);
        assert!(asus(&device("ASUS", "Aura", "HID: x", 0)));
        assert!(asus(&device("ASUS", "TUF RTX", "I2C: 1", 2)));
        assert!(!asus(&device("ASUS", "PRIME", "I2C: 1", 0)));
        assert!(!asus(&device("ASUS", "ROG Arion", "HID: x", 10)));
        let msi = |d: &Controller| permitted(Family::Msi, d);
        assert!(msi(&device("MSI", "B550 TOMAHAWK", "HID: x", 0)));
        assert!(msi(&device("MSI", "RTX 3080 Suprim X", "I2C: 1", 2)));
        assert!(!msi(&device("MSI", "MSI-RGB", "0x4E", 0)));
        assert!(!msi(&device("SteelSeries", "MSI Laptop", "HID: x", 5)));
    }

    #[test]
    fn foreign_session_blocks_mutations_and_not_discovery() {
        let (mut client, job) = server(|socket| {
            expect(socket, 0, COUNT, &[]);
            socket
                .write_all(&frame(0, COUNT, &0u32.to_le_bytes()))
                .unwrap();
        });
        client.conflicting_session = || true;
        for id in [
            RESIZE_ZONE,
            UPDATE_LEDS,
            CUSTOM_MODE,
            UPDATE_MODE,
            SAVE_MODE,
        ] {
            assert_eq!(
                client.send(0, id, &[]).unwrap_err().kind(),
                ErrorKind::WouldBlock
            );
        }
        assert!(client.indices().unwrap().is_empty());
        job.join().unwrap();
        for id in [COUNT, DESCRIPTION, NEGOTIATE, CLIENT_NAME, LIST_CHANGED] {
            assert!(!changes_lighting(id));
        }
        assert!(!NATIVE_LIGHTS.get());
        with_native_lights(|| {
            with_native_lights(|| assert!(NATIVE_LIGHTS.get()));
            assert!(NATIVE_LIGHTS.get());
            assert!(!std::thread::spawn(|| NATIVE_LIGHTS.get()).join().unwrap());
        });
        assert!(!NATIVE_LIGHTS.get());
    }

    #[test]
    fn matrix_offsets_match_led_order_and_do_not_need_extra_sdk_requests() {
        let keyboard = Controller {
            vendor: "Razer".into(),
            name: "Keyboard".into(),
            kind: 5,
            leds: 4,
            ..example()
        };
        // Logo ma osobną strefę. Układ klawiszy nie pokrywa się z numerami LED.
        let matrix = [2, 3, 2, u32::MAX, 0, u32::MAX, 1, u32::MAX];
        let data = describe_zones(&keyboard, &[("Logo", 0, 1, &[]), ("Keys", 2, 3, &matrix)]);
        let places = [None, Some((1., 0.)), Some((0.5, 1.)), Some((0., 0.))];
        let found = parse_controller(&data, VERSION).unwrap().found();
        assert_eq!(found.positions, places);
        let (client, job) = server(move |socket| {
            expect(socket, 0, COUNT, &[]);
            socket
                .write_all(&frame(0, COUNT, &1u32.to_le_bytes()))
                .unwrap();
            report_data(socket, 0, &data);
            report_data(socket, 0, &data);
            let packet = [
                22, 0, 0, 0, 4, 0, 1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0, 10, 11, 12, 0,
            ];
            expect(socket, 0, UPDATE_LEDS, &packet);
            report_data(socket, 0, &recolor(&data, &packet[6..]));
            // Zmiana urządzenia po udanej klatce przerywa strumień przed zapisem.
            report(socket, 0, &example());
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        });
        let mut stream = client.stream(&keyboard).unwrap();
        let colors = [Rgb(1, 2, 3), Rgb(4, 5, 6), Rgb(7, 8, 9), Rgb(10, 11, 12)];
        assert_eq!(
            stream.set_colors(&colors[..3]).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        stream.set_colors(&colors).unwrap();
        assert_eq!(
            stream.set_colors(&colors).unwrap_err().kind(),
            ErrorKind::NotFound
        );
        assert_eq!(
            stream.set_colors(&colors).unwrap_err().kind(),
            ErrorKind::NotConnected
        );
        drop(stream);
        job.join().unwrap();
    }

    #[test]
    fn a_broken_matrix_is_ignored_and_a_single_row_is_centred() {
        let device = example();
        let parse = |matrix: &[u32]| {
            let data = describe_zones(&device, &[("Keys", 2, 2, matrix)]);
            parse_controller(&data, VERSION).unwrap().positions
        };
        assert_eq!(parse(&[1, 2, 0, 1]), [Some((0., 0.5)), Some((1., 0.5))]);
        assert!(parse(&[u32::MAX, u32::MAX, 1]).is_empty());
        assert!(parse(&[2, 2, 0, 1]).is_empty());
        assert!(parse(&[1, 2, 0, 2]).is_empty());
        assert!(parse(&[0, 1]).is_empty());
    }

    #[test]
    fn rechecks_identity_and_writes_only_the_selected_controller() {
        let (client, job) = server(|socket| {
            expect(socket, 0, 0, &[]);
            socket.write_all(&frame(0, 0, &[2, 0, 0, 0])).unwrap();
            report(
                socket,
                0,
                &Controller {
                    location: "USB: 2".into(),
                    ..example()
                },
            );
            report(socket, 1, &example());
            let mut off = description(&example());
            let index = off.windows(6).position(|name| name == b"Direct").unwrap();
            off[index..index + 6].copy_from_slice(b"Effect");
            report_data(socket, 1, &off);
            expect(socket, 1, 1100, &[]);
            report(socket, 1, &example());
            expect(
                socket,
                1,
                1050,
                &[14, 0, 0, 0, 2, 0, 23, 45, 67, 0, 23, 45, 67, 0],
            );
            let updated = recolor(&description(&example()), &[23, 45, 67, 0].repeat(2));
            report_data(socket, 1, &updated);
            // Następna klatka tym samym gniazdem, bez ponownego ustawienia trybu.
            report_data(socket, 1, &updated);
            expect(
                socket,
                1,
                1050,
                &[14, 0, 0, 0, 2, 0, 1, 2, 3, 0, 1, 2, 3, 0],
            );
            expect(socket, 1, 1, &[5, 0, 0, 0]);
            socket.write_all(&frame(0, 100, &[])).unwrap();
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        });
        let mut stream = client.stream(&example()).unwrap();
        stream.set_colors(&[Rgb(23, 45, 67); 2]).unwrap();
        stream.set_colors(&[Rgb(1, 2, 3); 2]).unwrap();
        assert_eq!(
            stream.set_colors(&[Rgb(4, 5, 6); 2]).unwrap_err().kind(),
            ErrorKind::Interrupted
        );
        assert!(stream.set_colors(&[Rgb(4, 5, 6); 2]).is_err());
        drop(stream);
        job.join().unwrap();
    }

    #[test]
    fn does_not_report_success_when_the_server_ignored_the_first_color() {
        let (client, job) = server(|socket| {
            expect(socket, 0, 0, &[]);
            socket.write_all(&frame(0, 0, &[1, 0, 0, 0])).unwrap();
            report(socket, 0, &example());
            report(socket, 0, &example());
            expect(
                socket,
                0,
                1050,
                &[14, 0, 0, 0, 2, 0, 1, 2, 3, 0, 1, 2, 3, 0],
            );
            report(socket, 0, &example());
        });
        let mut stream = client.stream(&example()).unwrap();
        assert!(stream.set_colors(&[Rgb(1, 2, 3); 2]).is_err());
        job.join().unwrap();
    }

    #[test]
    fn duplicate_or_changed_identity_prevents_both_write_commands() {
        for duplicate in [false, true] {
            let (client, job) = server(move |socket| {
                expect(socket, 0, 0, &[]);
                let count = if duplicate { 2 } else { 1 };
                socket.write_all(&frame(0, 0, &[count, 0, 0, 0])).unwrap();
                report(socket, 0, &example());
                if duplicate {
                    report(socket, 1, &example());
                } else {
                    report(
                        socket,
                        0,
                        &Controller {
                            leds: 3,
                            ..example()
                        },
                    );
                }
                assert_eq!(socket.read(&mut [0]).unwrap(), 0);
            });
            let sent = client
                .stream(&example())
                .and_then(|mut s| s.set_colors(&[Rgb(1, 2, 3); 2]));
            assert!(sent.is_err());
            job.join().unwrap();
        }
    }

    #[test]
    fn rejects_bad_headers_changes_and_oversized_packets_before_reading_payload() {
        let mut oversized = frame(0, 0, &[]);
        oversized[12..].copy_from_slice(&u32::MAX.to_le_bytes());
        for packet in [
            oversized,
            vec![0; 16],
            frame(0, 100, &[]),
            frame(0, 0, &[65, 0, 0, 0]),
        ] {
            let (mut client, job) = server(move |socket| {
                expect(socket, 0, 0, &[]);
                socket.write_all(&packet).unwrap();
            });
            assert!(client.discover().is_err());
            job.join().unwrap();
        }
    }

    #[test]
    fn unsolicited_profile_messages_are_skipped() {
        let (mut client, job) = server(|socket| {
            expect(socket, 0, COUNT, &[]);
            socket.write_all(&frame(0, 157, &[1, 2, 3])).unwrap();
            socket.write_all(&frame(0, COUNT, &[2, 0, 0, 0])).unwrap();
            expect(socket, 0, COUNT, &[]);
            // Odpowiedź dla innego kontrolera nadal jest błędem.
            socket.write_all(&frame(1, COUNT, &[2, 0, 0, 0])).unwrap();
        });
        assert_eq!(client.indices().unwrap(), 0..2);
        assert_eq!(client.indices().unwrap_err().kind(), ErrorKind::InvalidData);
        job.join().unwrap();
    }

    #[test]
    fn effects_only_zone_is_one_led_like_in_older_sdk_versions() {
        let data = describe_zones(&example(), &[("Strip", 1, 2, &[])]);
        let flags = data
            .windows(8)
            .position(|name| name == b"Segment\0")
            .unwrap()
            + 8
            + 12;
        let zone = |flag| {
            let mut data = data.clone();
            data[flags] = flag;
            let zone = parse_controller(&data, VERSION).unwrap().zones.remove(0);
            (zone.min, zone.max, zone.count)
        };
        assert_eq!(zone(0), (2, 2, 2));
        assert_eq!(zone(1), (1, 1, 1));
    }

    #[test]
    fn every_truncation_of_controller_data_is_rejected() {
        let mut data = description(&example());
        assert_eq!(parse_controller(&data, VERSION).unwrap().device, example());
        for len in 4..data.len() {
            data[..4].copy_from_slice(&(len as u32).to_le_bytes());
            assert!(
                parse_controller(&data[..len], VERSION).is_err(),
                "offset {len}"
            );
        }
    }
}
