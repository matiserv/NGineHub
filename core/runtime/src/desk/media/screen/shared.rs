//! Jeden odczyt pulpitu dla wszystkich programów NGine w sesji użytkownika.
//! Desktop Duplication obsługuje domyślnie tylko cztery procesy naraz, a z tych
//! samych miejsc korzystają też inne programy, np. Sunshine. Limit nie dotyczy
//! pozostałych metod przechwytywania w Windows.
//!
//! Czyta ten, kto trzyma mutex. Po jego śmierci system sam oddaje mutex
//! następnemu. Pytania zbiera wspólne zdarzenie, a mały obraz wspólna pamięć.
//! Te same obiekty bez nazw obsługują program, który musi czytać sam.
use crate::desk::media::{ImageFrame, PIXELS};
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU64, Ordering::*, fence};
use std::time::Duration;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_REVISION_MISMATCH, HANDLE, INVALID_HANDLE_VALUE, WAIT_ABANDONED,
    WAIT_OBJECT_0,
};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READWRITE,
    UnmapViewOfFile,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, ReleaseMutex, SetEvent, WaitForSingleObject,
};
use windows::core::{Error, HSTRING, PCWSTR, Result};

/// Zmień razem z układem `Block`. Program z inną wersją czyta pulpit sam.
const VERSION: u64 = 1;
const STAMP: u64 = VERSION << 32 | size_of::<Block>() as u64;
/// Tyle bajtów ma opis drogi obrazu, z zerami na końcu.
const TEXT: usize = 64;

/// Świeża pamięć to same zera, czyli brak obrazu i jeszcze bez pieczątki.
#[repr(C)]
struct Block {
    stamp: AtomicU64,
    /// Nieparzysty numer oznacza obraz w trakcie zapisu.
    sequence: AtomicU64,
    /// Rośnie po każdym odczycie, także bez zmiany pulpitu.
    beat: AtomicU64,
    /// Kiedy powstał obraz, w jednostkach `trace::now`.
    taken: AtomicU64,
    has_picture: AtomicU64,
    path: [AtomicU64; TEXT / 8],
    pixels: [AtomicU64; PIXELS / 8],
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: uchwyt należy tylko do tej struktury.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub(super) struct Channel {
    asked: Handle,
    owner: Handle,
    /// Bez uchwytu następny program nie znalazłby pamięci po nazwie.
    _memory: Handle,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

// SAFETY: uchwyty działają w każdym wątku, a do pamięci sięgamy tylko atomowo.
unsafe impl Send for Channel {}
// SAFETY: jak wyżej.
unsafe impl Sync for Channel {}

impl Drop for Channel {
    fn drop(&mut self) {
        // SAFETY: widok należy tylko do tej struktury.
        let _ = unsafe { UnmapViewOfFile(self.view) };
    }
}

impl Channel {
    /// Wspólny z innymi programami tego użytkownika. Domyślne uprawnienia
    /// nie wpuszczają innych kont, a `Local` innych sesji.
    pub fn shared(name: &str) -> Result<Self> {
        let name = |part| Some(HSTRING::from(format!("Local\\{name}.{part}")));
        Self::create([name("Asked"), name("Owner"), name("Picture")])
    }

    pub fn private() -> Result<Self> {
        Self::create([const { None }; 3])
    }

    fn create(names: [Option<HSTRING>; 3]) -> Result<Self> {
        let [asked, owner, picture] = names.each_ref().map(|name| {
            name.as_ref()
                .map_or(PCWSTR::null(), |name| PCWSTR(name.as_ptr()))
        });
        let size = size_of::<Block>();
        // SAFETY: nazwy żyją do końca wywołania, a uchwyty i widok od razu
        // trafiają do struktur, które je zwalniają.
        let channel = unsafe {
            let asked = Handle(CreateEventW(None, false, false, asked)?);
            let owner = Handle(CreateMutexW(None, false, owner)?);
            let memory = Handle(CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                size as u32,
                picture,
            )?);
            // Za mała cudza pamięć nie da się tak zmapować.
            let view = MapViewOfFile(memory.0, FILE_MAP_WRITE, 0, 0, size);
            if view.Value.is_null() {
                return Err(Error::from_thread());
            }
            Self {
                asked,
                owner,
                _memory: memory,
                view,
            }
        };
        let stamp = &channel.block().stamp;
        match stamp.compare_exchange(0, STAMP, AcqRel, Acquire) {
            Ok(_) | Err(STAMP) => Ok(channel),
            Err(_) => Err(ERROR_REVISION_MISMATCH.into()),
        }
    }

    fn block(&self) -> &Block {
        // SAFETY: widok jest wyrównany do strony, ma co najmniej tyle bajtów,
        // a wszystkie programy korzystają z niego tylko atomowo.
        unsafe { &*self.view.Value.cast::<Block>() }
    }

    /// Zamawia odczyt u tego, kto teraz czyta. Kilka pytań naraz to jeden odczyt.
    pub fn ask(&self) {
        // SAFETY: uchwyt jest otwarty przez całe życie struktury.
        let _ = unsafe { SetEvent(self.asked.0) };
    }

    pub fn is_asked(&self, patience: Duration) -> bool {
        // SAFETY: jak wyżej.
        unsafe { WaitForSingleObject(self.asked.0, patience.as_millis() as u32) == WAIT_OBJECT_0 }
    }

    /// Prawo do odczytu, gdy nikt inny nie czyta albo właśnie przestał.
    pub fn own(&self, patience: Duration) -> Option<Owner<'_>> {
        // SAFETY: jak wyżej.
        let result = unsafe { WaitForSingleObject(self.owner.0, patience.as_millis() as u32) };
        // Porzucony mutex zostaje po procesie, który zginął w trakcie pracy.
        // `Owner` nie może powstać na próbę, bo przy zwalnianiu oddaje prawo.
        let is_ours = [WAIT_OBJECT_0, WAIT_ABANDONED].contains(&result);
        is_ours.then(|| Owner(self, PhantomData))
    }

    pub fn beat(&self) -> u64 {
        self.block().beat.load(Relaxed)
    }

    /// Spójny odczyt razem z numerem. Nigdy nie czeka: gdy numer jest znany
    /// albo zapis trwa, oddaje `None` i zostaje poprzedni obraz.
    fn read_with<T>(&self, seen: u64, read: impl Fn(&Block) -> T) -> Option<(u64, T)> {
        let block = self.block();
        for _ in 0..4 {
            let sequence = block.sequence.load(Acquire);
            if sequence == seen {
                return None;
            }
            if sequence.is_multiple_of(2) {
                let value = read(block);
                fence(Acquire);
                if block.sequence.load(Relaxed) == sequence {
                    return Some((sequence, value));
                }
            }
            std::hint::spin_loop();
        }
        None
    }

    /// Obraz nowszy niż `seen`. Rozmiar jest stały, z pamięci bierzemy same kolory.
    pub fn read(&self, seen: u64) -> Option<(u64, Option<ImageFrame>)> {
        let (sequence, rgba) = self.read_with(seen, |block| {
            (block.has_picture.load(Relaxed) != 0).then(|| {
                let mut rgba = vec![0; PIXELS];
                for (bytes, word) in rgba.as_chunks_mut().0.iter_mut().zip(&block.pixels) {
                    *bytes = word.load(Relaxed).to_ne_bytes();
                }
                rgba
            })
        })?;
        let picture = rgba.and_then(|rgba| ImageFrame::from_rgba(rgba).ok());
        Some((sequence, picture))
    }

    /// Droga obrazu do dziennika, same drukowalne znaki ASCII.
    pub fn path(&self) -> Option<String> {
        let (_, words) = self.read_with(u64::MAX, |block| {
            block.path.each_ref().map(|word| word.load(Relaxed))
        })?;
        let bytes = words.iter().flat_map(|word| word.to_ne_bytes());
        let text: String = bytes
            .take_while(|byte| (b' '..=b'~').contains(byte))
            .map(char::from)
            .collect();
        (!text.is_empty()).then_some(text)
    }

    /// Mikrosekundy od powstania obrazu.
    #[cfg(test)]
    pub fn age(&self) -> u64 {
        crate::trace::now().saturating_sub(self.block().taken.load(Relaxed))
    }

    #[cfg(test)]
    pub fn is_blank(&self) -> bool {
        self.block()
            .pixels
            .iter()
            .all(|word| word.load(Relaxed) == 0)
    }
}

/// Prawo do odczytu pulpitu. Mutex należy do wątku, więc nie wolno go przenieść.
pub(super) struct Owner<'a>(&'a Channel, PhantomData<*const ()>);

impl Owner<'_> {
    /// `None` oznacza, że obrazu nie da się odczytać.
    pub fn publish(&self, picture: Option<&ImageFrame>, path: &str) {
        let block = self.0.block();
        // Po śmierci w trakcie zapisu numer zostaje nieparzysty.
        let writing = block.sequence.load(Relaxed).wrapping_add(1) | 1;
        block.sequence.store(writing, Relaxed);
        fence(Release);
        block.taken.store(crate::trace::now(), Relaxed);
        block.has_picture.store(picture.is_some().into(), Relaxed);
        let mut text = [0; TEXT];
        for (byte, value) in text.iter_mut().zip(path.bytes()) {
            *byte = value;
        }
        for (word, bytes) in block.path.iter().zip(text.as_chunks().0) {
            word.store(u64::from_ne_bytes(*bytes), Relaxed);
        }
        if let Some(picture) = picture {
            for (word, bytes) in block.pixels.iter().zip(picture.0.as_chunks().0) {
                word.store(u64::from_ne_bytes(*bytes), Relaxed);
            }
        } else {
            // Czyścimy również po przerwanym zapisie poprzedniego właściciela.
            for word in &block.pixels {
                word.store(0, Relaxed);
            }
        }
        block.sequence.store(writing.wrapping_add(1), Release);
    }

    /// Znak dla innych, że odczyt działa, choć pulpit stoi.
    pub fn beat(&self) {
        self.0.block().beat.fetch_add(1, Relaxed);
    }

    /// Program ginie w trakcie zapisu: nic nie sprząta.
    #[cfg(test)]
    pub fn die_while_writing(self) {
        self.0.block().sequence.fetch_or(1, Relaxed);
        std::mem::forget(self);
    }
}

impl Drop for Owner<'_> {
    fn drop(&mut self) {
        // SAFETY: mutex zajął ten sam wątek, bo typu nie da się przenieść.
        let _ = unsafe { ReleaseMutex(self.0.owner.0) };
    }
}

#[cfg(test)]
pub(super) fn occupy(name: &str, size: u32, stamp: u64) -> impl Drop {
    // SAFETY: sekcja ma co najmniej 8 bajtów, a widok zostaje do końca procesu.
    unsafe {
        let name = HSTRING::from(format!("Local\\{name}.Picture"));
        let memory = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, size, &name);
        let memory = Handle(memory.unwrap());
        let view = MapViewOfFile(memory.0, FILE_MAP_WRITE, 0, 0, 8);
        (*view.Value.cast::<AtomicU64>()).store(stamp, SeqCst);
        memory
    }
}
