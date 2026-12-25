//! Pamięć wspólna silnika i efektu. Efekt żyje w procesie `audiodg.exe`,
//! więc rozmawiają przez plik zmapowany do pamięci: bez blokad i bez czekania.
//!
//! Plik wymiany korektora ma ograniczone prawa. Obie strony i tak
//! sprawdzają odczytywane liczby. Głos ma osobny kanał w module voice.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::*, fence};

use steelngine_core::config::{BANDS, Band, BandKind};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileSizeEx,
    OPEN_EXISTING,
};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    PAGE_READWRITE, UnmapViewOfFile,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::core::HSTRING;

/// Zmienia się razem z układem pamięci.
const MAGIC: u32 = 0x5354_4501;
pub const SLOTS: usize = 32;
pub const HISTORY: usize = 64;
/// Po tylu milisekundach ciszy od silnika efekt przestaje zmieniać dźwięk.
const SILENCE: u32 = 2000;
/// Po tylu milisekundach bez dźwięku miejsce może zająć inny strumień.
const ABANDONED: u32 = 60_000;

/// Do kogo należy strumień.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Route {
    /// Jeszcze nie wiadomo, więc nic z nim nie robimy.
    #[default]
    Unknown,
    Game,
    Chat,
    /// Własny dźwięk SteelNgine, który ma już korektor.
    Bypass,
}

impl From<u32> for Route {
    fn from(value: u32) -> Self {
        match value {
            1 => Self::Game,
            2 => Self::Chat,
            3 => Self::Bypass,
            _ => Self::Unknown,
        }
    }
}

/// Korektor jednego kanału. Wyłączony ma wzmocnienie 1.0 i same puste pasma.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub gain: f32,
    pub bands: [Band; BANDS],
}

impl Default for Shape {
    fn default() -> Self {
        let band = Band {
            on: false,
            kind: BandKind::Peak,
            freq: 1000.0,
            gain: 0.0,
            q: 1.0,
        };
        Self {
            gain: 1.0,
            bands: [band; BANDS],
        }
    }
}

#[repr(C)]
struct RawShape {
    gain: AtomicU32,
    bands: [[AtomicU32; 5]; BANDS],
}

const KINDS: [BandKind; 6] = [
    BandKind::Peak,
    BandKind::LowShelf,
    BandKind::HighShelf,
    BandKind::LowPass,
    BandKind::HighPass,
    BandKind::Notch,
];

fn number(cell: &AtomicU32, low: f32, high: f32, fallback: f32) -> f32 {
    let value = f32::from_bits(cell.load(Relaxed));
    if value.is_finite() {
        value.clamp(low, high)
    } else {
        fallback
    }
}

impl RawShape {
    fn write(&self, shape: &Shape) {
        self.gain.store(shape.gain.to_bits(), Relaxed);
        for (raw, band) in self.bands.iter().zip(&shape.bands) {
            let kind = KINDS.iter().position(|k| *k == band.kind).unwrap_or(0);
            let values = [
                band.on as u32,
                kind as u32,
                band.freq.to_bits(),
                band.gain.to_bits(),
                band.q.to_bits(),
            ];
            for (cell, value) in raw.iter().zip(values) {
                cell.store(value, Relaxed);
            }
        }
    }

    fn read(&self) -> Shape {
        let mut shape = Shape {
            gain: number(&self.gain, 0.0, 16.0, 1.0),
            ..Shape::default()
        };
        for (raw, band) in self.bands.iter().zip(&mut shape.bands) {
            *band = Band {
                on: raw[0].load(Relaxed) == 1,
                kind: KINDS[(raw[1].load(Relaxed) as usize).min(KINDS.len() - 1)],
                freq: number(&raw[2], 10.0, 23_000.0, 1000.0),
                gain: number(&raw[3], -24.0, 24.0, 0.0),
                q: number(&raw[4], 0.05, 20.0, 1.0),
            };
        }
        shape
    }
}

/// Miejsce jednego strumienia, czyli jednego egzemplarza efektu.
#[repr(C)]
struct Slot {
    owner: AtomicU32,
    route: AtomicU32,
    /// Ile szczytów zapisano od zajęcia miejsca.
    count: AtomicU32,
    /// Kiedy ostatnio płynął dźwięk.
    beat: AtomicU32,
    /// Szczyty kolejnych porcji dźwięku: przed korektorem i po nim.
    peaks: [[AtomicU32; 2]; HISTORY],
}

#[repr(C)]
struct Block {
    magic: AtomicU32,
    engine: AtomicU32,
    /// Nieparzysta w trakcie zapisu korektorów.
    version: AtomicU32,
    owners: AtomicU32,
    shapes: [RawShape; 2],
    slots: [Slot; SLOTS],
}

pub const SIZE: usize = size_of::<Block>();

/// Strumień widziany przez silnik.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stream {
    pub slot: usize,
    pub owner: u32,
    pub count: u32,
}

pub struct Share {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

// Wszystkie pola bloku są atomowe.
unsafe impl Send for Share {}
unsafe impl Sync for Share {}

impl Drop for Share {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
        }
    }
}

fn now() -> u32 {
    unsafe { GetTickCount64() as u32 }
}

pub fn folder() -> PathBuf {
    PathBuf::from(r"C:\ProgramData\SteelNgine")
}

pub fn path() -> PathBuf {
    folder().join("efekt.bin")
}

/// Pusty plik właściwej wielkości. Zakłada go instalator.
pub fn create(path: &Path) -> std::io::Result<()> {
    let mut bytes = vec![0u8; SIZE];
    bytes[..4].copy_from_slice(&MAGIC.to_le_bytes());
    std::fs::write(path, bytes)
}

/// Ogranicza też uprawnienia nadawane przez poprzednie wersje instalatora.
/// Zapis i zmiana praw dotyczą tego samego, sprawdzonego uchwytu.
pub fn prepare(path: &Path, sid: &str) -> std::io::Result<()> {
    use std::fs::OpenOptions;
    use std::io::{Error, Write};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::{
        DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, SetKernelObjectSecurity,
    };
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
        GetFileInformationByHandle, WRITE_DAC,
    };

    let access = crate::access::Access::for_user(sid).map_err(Error::other)?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .access_mode((GENERIC_READ | GENERIC_WRITE).0 | WRITE_DAC.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    let handle = HANDLE(file.as_raw_handle());
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(handle, &mut info) }.map_err(Error::other)?;
    if info.nNumberOfLinks != 1 || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(Error::other("plik wymiany nie może być dowiązaniem"));
    }
    unsafe {
        SetKernelObjectSecurity(
            handle,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            access.0,
        )
    }
    .map_err(Error::other)?;
    if Share::open(path).is_none() {
        file.set_len(0)?;
        file.set_len(SIZE as u64)?;
        file.write_all(&MAGIC.to_le_bytes())?;
    }
    Ok(())
}

impl Share {
    pub fn open(path: &Path) -> Option<Self> {
        unsafe {
            let file = CreateFileW(
                &HSTRING::from(path),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .ok()?;
            let mut size = 0;
            let mapping = match GetFileSizeEx(file, &mut size) {
                Ok(()) if size as usize == SIZE => {
                    CreateFileMappingW(file, None, PAGE_READWRITE, 0, 0, None).ok()
                }
                _ => None,
            };
            let _ = CloseHandle(file);
            let mapping = mapping?;
            let view = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, SIZE);
            let _ = CloseHandle(mapping);
            if view.Value.is_null() {
                return None;
            }
            let share = Self { view };
            (share.block().magic.load(Relaxed) == MAGIC).then_some(share)
        }
    }

    fn block(&self) -> &Block {
        // Widok ma dokładnie `SIZE` bajtów, jest wyrównany do strony, a każdy
        // układ bitów jest poprawną wartością atomową.
        unsafe { &*self.view.Value.cast() }
    }

    // --- strona silnika ---

    pub fn set_shapes(&self, game: &Shape, chat: &Shape) {
        let block = self.block();
        // Po awarii silnika mogła tu zostać liczba nieparzysta.
        let version = block.version.load(Relaxed) | 1;
        block.version.store(version, Relaxed);
        fence(SeqCst);
        block.shapes[0].write(game);
        block.shapes[1].write(chat);
        block.version.store(version.wrapping_add(1), Release);
    }

    /// Trzeba powtarzać: bez tego efekt uzna, że silnika nie ma.
    pub fn engine_is_alive(&self) {
        self.block().engine.store(now(), Relaxed);
    }

    /// Od razu wyłącza korektory w efekcie.
    pub fn engine_leaves(&self) {
        let long_ago = now().wrapping_sub(SILENCE * 2);
        self.block().engine.store(long_ago, Relaxed);
    }

    /// Strumienie, w których w ostatniej sekundzie płynął dźwięk.
    pub fn streams(&self) -> impl Iterator<Item = Stream> + '_ {
        let now = now();
        self.block()
            .slots
            .iter()
            .enumerate()
            .filter_map(move |(index, slot)| {
                let owner = slot.owner.load(Acquire);
                let age = now.wrapping_sub(slot.beat.load(Relaxed));
                // Znacznik mógł powstać tuż po naszym odczycie zegara.
                let fresh = !(1000..u32::MAX - 1000).contains(&age);
                (owner != 0 && fresh).then(|| Stream {
                    slot: index,
                    owner,
                    count: slot.count.load(Acquire),
                })
            })
    }

    /// Szczyty porcji o danym numerze: przed korektorem i po nim.
    pub fn peaks(&self, slot: usize, number: u32) -> [f32; 2] {
        let cells = &self.block().slots[slot].peaks[number as usize % HISTORY];
        [&cells[0], &cells[1]].map(|cell| number_or_zero(cell))
    }

    pub fn route(&self, stream: &Stream) -> Route {
        self.block().slots[stream.slot].route.load(Relaxed).into()
    }

    pub fn set_route(&self, stream: &Stream, route: Route) {
        let slot = &self.block().slots[stream.slot];
        if slot.owner.load(Acquire) == stream.owner {
            slot.route.store(route as u32, Relaxed);
        }
    }

    // --- strona efektu ---

    pub(crate) fn engine_present(&self) -> bool {
        let age = now().wrapping_sub(self.block().engine.load(Relaxed));
        !(SILENCE..u32::MAX - SILENCE).contains(&age)
    }

    pub(crate) fn version(&self) -> u32 {
        self.block().version.load(Acquire)
    }

    /// `None`, gdy silnik właśnie zapisuje. Następna porcja spróbuje znowu.
    pub(crate) fn shapes(&self) -> Option<(u32, [Shape; 2])> {
        let block = self.block();
        let before = block.version.load(Acquire);
        let shapes = [block.shapes[0].read(), block.shapes[1].read()];
        fence(Acquire);
        let after = block.version.load(Relaxed);
        (before == after && before.is_multiple_of(2)).then_some((before, shapes))
    }

    pub(crate) fn claim(&self) -> Option<Seat> {
        let block = self.block();
        let now = now();
        // Zero oznacza wolne miejsce, więc nie może być numerem właściciela.
        let id = block.owners.fetch_add(1, Relaxed).wrapping_add(1).max(1);
        block.slots.iter().enumerate().find_map(|(index, slot)| {
            let owner = slot.owner.load(Relaxed);
            let age = now.wrapping_sub(slot.beat.load(Relaxed));
            let abandoned = (ABANDONED..u32::MAX - ABANDONED).contains(&age);
            if owner != 0 && !abandoned {
                return None;
            }
            slot.owner
                .compare_exchange(owner, id, AcqRel, Relaxed)
                .ok()?;
            slot.route.store(0, Relaxed);
            slot.count.store(0, Relaxed);
            slot.beat.store(now, Relaxed);
            Some(Seat { index, id })
        })
    }

    pub(crate) fn release(&self, seat: Seat) {
        let slot = &self.block().slots[seat.index];
        let _ = slot.owner.compare_exchange(seat.id, 0, AcqRel, Relaxed);
    }

    /// Zapisuje szczyty porcji i oddaje, czyj to strumień. `None`: miejsce
    /// przejął ktoś inny, bo długo było cicho.
    pub(crate) fn note(&self, seat: Seat, peaks: [f32; 2]) -> Option<Route> {
        let slot = &self.block().slots[seat.index];
        if slot.owner.load(Relaxed) != seat.id {
            return None;
        }
        let count = slot.count.load(Relaxed);
        for (cell, peak) in slot.peaks[count as usize % HISTORY].iter().zip(peaks) {
            cell.store(peak.to_bits(), Relaxed);
        }
        slot.count.store(count.wrapping_add(1), Release);
        slot.beat.store(now(), Relaxed);
        Some(slot.route.load(Relaxed).into())
    }
}

fn number_or_zero(cell: &AtomicU32) -> f32 {
    number(cell, 0.0, 1000.0, 0.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seat {
    index: usize,
    id: u32,
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub struct TestFile(pub PathBuf);

    impl TestFile {
        pub fn new(name: &str) -> Self {
            let name = format!("steelngine-efekt-{name}-{}.bin", std::process::id());
            let path = std::env::temp_dir().join(name);
            create(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn both_sides_see_the_same_settings() {
        let file = TestFile::new("ustawienia");
        let (engine, effect) = (Share::open(&file.0).unwrap(), Share::open(&file.0).unwrap());
        let mut chat = Shape {
            gain: 2.0,
            ..Shape::default()
        };
        chat.bands[3] = Band {
            on: true,
            kind: BandKind::Notch,
            freq: 440.0,
            gain: 0.0,
            q: 4.0,
        };
        let before = effect.version();
        engine.set_shapes(&Shape::default(), &chat);
        assert_ne!(effect.version(), before);
        assert_eq!(effect.shapes().unwrap().1, [Shape::default(), chat]);

        assert!(!effect.engine_present());
        engine.engine_is_alive();
        assert!(effect.engine_present());
        engine.engine_leaves();
        assert!(!effect.engine_present());
    }

    #[test]
    fn nonsense_in_the_file_is_harmless() {
        let file = TestFile::new("smieci");
        let share = Share::open(&file.0).unwrap();
        let raw = &share.block().shapes[0];
        raw.gain.store(f32::NAN.to_bits(), Relaxed);
        for cell in raw.bands.iter().flatten() {
            cell.store(u32::MAX, Relaxed);
        }
        let shape = share.block().shapes[0].read();
        assert_eq!(shape.gain, 1.0);
        assert!(shape.bands.iter().all(|b| b.freq.is_finite() && b.q > 0.0));
        // Plik o złej wielkości albo bez znacznika odrzucamy w całości.
        std::fs::write(file.0.with_extension("zly"), [0u8; 100]).unwrap();
        assert!(Share::open(&file.0.with_extension("zly")).is_none());
        std::fs::remove_file(file.0.with_extension("zly")).unwrap();
    }

    #[test]
    fn streams_get_their_own_places() {
        let file = TestFile::new("miejsca");
        let share = Share::open(&file.0).unwrap();
        let seats: Vec<_> = (0..SLOTS).map(|_| share.claim().unwrap()).collect();
        assert!(share.claim().is_none());
        share.release(seats[5]);
        let new = share.claim().unwrap();
        assert_eq!(new.index, 5);
        // Stary właściciel nie zapisze już nic w cudzym miejscu.
        assert!(share.note(seats[5], [1.0; 2]).is_none());
        assert_eq!(share.note(new, [0.5, 0.25]), Some(Route::Unknown));
        let stream = share.streams().find(|s| s.slot == 5).unwrap();
        assert_eq!((stream.count, share.peaks(5, 0)), (1, [0.5, 0.25]));
        share.set_route(&stream, Route::Chat);
        assert_eq!(share.note(new, [0.5, 0.25]), Some(Route::Chat));
    }
}
