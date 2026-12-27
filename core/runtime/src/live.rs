//! Klatka, którą sterownik właśnie wysłał do urządzenia. Silniki działają
//! w osobnych procesach, więc zostawiają ją we wspólnej pamięci, a podgląd
//! rysuje dokładnie to, co świeci na sprzęcie, zamiast liczyć efekt drugi raz.

use crate::config::Rgb;

/// Kolory jednego urządzenia. Klawiatura podaje kody HID, reszta strefy po kolei.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub keys: Vec<(u8, Rgb)>,
    pub zones: Vec<Rgb>,
}

impl Frame {
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.zones.is_empty()
    }

    pub fn key(&self, hid: u8) -> Option<Rgb> {
        let found = self.keys.iter().find(|(key, _)| *key == hid);
        found.map(|(_, colour)| *colour)
    }
}

const WORDS: usize = 1024;
/// Numer wersji klatki, liczba klawiszy i liczba stref.
const HEAD: usize = 3;
const ROOM: usize = WORDS - HEAD;

fn pack((hid, Rgb(r, g, b)): (u8, Rgb)) -> u32 {
    u32::from_le_bytes([hid, r, g, b])
}

fn unpack(word: u32) -> (u8, Rgb) {
    let [hid, r, g, b] = word.to_le_bytes();
    (hid, Rgb(r, g, b))
}

#[cfg(target_os = "linux")]
mod linux;

#[cfg(windows)]
mod win {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::sync::atomic::AtomicU32;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_ALL_ACCESS, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS,
        MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
    };
    use windows::core::HSTRING;

    pub(super) struct Section {
        handle: HANDLE,
        view: MEMORY_MAPPED_VIEW_ADDRESS,
    }

    // SAFETY: do pamięci sięgamy wyłącznie przez wartości atomowe.
    unsafe impl Send for Section {}

    impl Drop for Section {
        fn drop(&mut self) {
            // SAFETY: widok i uchwyt należą tylko do tej struktury.
            unsafe {
                let _ = UnmapViewOfFile(self.view);
                let _ = CloseHandle(self.handle);
            }
        }
    }

    impl Section {
        fn name(key: &str) -> HSTRING {
            let digest = Sha256::digest(key.as_bytes());
            let id = u128::from_be_bytes(digest[..16].try_into().unwrap());
            format!("Local\\NGineHub.Live.{id:032x}").into()
        }

        fn map(handle: HANDLE, write: bool) -> Option<Self> {
            let access = if write {
                FILE_MAP_ALL_ACCESS
            } else {
                FILE_MAP_READ
            };
            // SAFETY: sekcja ma dokładnie tyle bajtów, ile mapujemy.
            let view = unsafe { MapViewOfFile(handle, access, 0, 0, WORDS * 4) };
            if view.Value.is_null() {
                // SAFETY: uchwyt nie trafił jeszcze do żadnej struktury.
                let _ = unsafe { CloseHandle(handle) };
                return None;
            }
            Some(Self { handle, view })
        }

        pub(super) fn create(key: &str) -> Option<Self> {
            let name = Self::name(key);
            // SAFETY: nazwa żyje do końca wywołania.
            let handle = unsafe {
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    0,
                    (WORDS * 4) as u32,
                    &name,
                )
            };
            Self::map(handle.ok()?, true)
        }

        pub(super) fn open(key: &str) -> Option<Self> {
            let name = Self::name(key);
            // SAFETY: jak wyżej.
            let handle = unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, &name) };
            Self::map(handle.ok()?, false)
        }

        pub(super) fn words(&self) -> &[AtomicU32] {
            // SAFETY: widok jest wyrównany do strony i ma WORDS słów, a obie
            // strony korzystają z nich tylko atomowo.
            unsafe { std::slice::from_raw_parts(self.view.Value.cast(), WORDS) }
        }
    }
}

#[cfg(any(windows, target_os = "linux"))]
mod memory {
    #[cfg(target_os = "linux")]
    use super::linux::Section;
    #[cfg(windows)]
    use super::win::Section;
    use super::*;
    use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
    use std::sync::atomic::fence;

    /// Miejsce na klatki jednego urządzenia. Znika razem ze sterownikiem.
    pub struct Publisher {
        section: Option<Section>,
        shown: Frame,
    }

    impl Publisher {
        pub fn new(key: &str) -> Self {
            Self {
                section: Section::create(key),
                shown: Frame::default(),
            }
        }

        /// Pusta klatka oznacza, że urządzenie świeci samo.
        pub fn publish(&mut self, frame: &Frame) {
            if self.shown == *frame {
                return;
            }
            // Osobno, bo `Frame::clone_from` przydziela pamięć od nowa.
            self.shown.keys.clone_from(&frame.keys);
            self.shown.zones.clone_from(&frame.zones);
            let Some(section) = &self.section else { return };
            let words = section.words();
            let keys = frame.keys.len().min(ROOM);
            let zones = frame.zones.len().min(ROOM - keys);
            let lit = frame.keys[..keys].iter().copied();
            let lit = lit.chain(frame.zones[..zones].iter().map(|colour| (0, *colour)));
            // Nieparzysty numer oznacza klatkę w trakcie zapisu. Kolejność
            // wymuszają dwie bariery, a nie każde słowo z osobna.
            let version = words[0].load(Relaxed) | 1;
            words[0].store(version, Relaxed);
            fence(Release);
            words[1].store(keys as u32, Relaxed);
            words[2].store(zones as u32, Relaxed);
            for (word, colour) in words[HEAD..].iter().zip(lit) {
                word.store(pack(colour), Relaxed);
            }
            words[0].store(version.wrapping_add(1), Release);
        }
    }

    impl Drop for Publisher {
        fn drop(&mut self) {
            self.publish(&Frame::default());
        }
    }

    /// Ostatnia klatka albo nic, gdy nikt nie steruje tym urządzeniem.
    pub fn latest(key: &str) -> Option<Frame> {
        let section = Section::open(key)?;
        let words = section.words();
        for _ in 0..8 {
            let version = words[0].load(Acquire);
            if version % 2 == 1 {
                std::thread::yield_now();
                continue;
            }
            let keys = (words[1].load(Relaxed) as usize).min(ROOM);
            let zones = (words[2].load(Relaxed) as usize).min(ROOM - keys);
            let read = |range: std::ops::Range<usize>| {
                let words = words[range].iter();
                words.map(|word| unpack(word.load(Relaxed)))
            };
            let frame = Frame {
                keys: read(HEAD..HEAD + keys).collect(),
                zones: read(HEAD + keys..HEAD + keys + zones)
                    .map(|(_, colour)| colour)
                    .collect(),
            };
            fence(Acquire);
            if words[0].load(Relaxed) == version {
                return (!frame.is_empty()).then_some(frame);
            }
        }
        None
    }
}

#[cfg(any(windows, target_os = "linux"))]
pub use memory::{Publisher, latest};

#[cfg(not(any(windows, target_os = "linux")))]
pub struct Publisher;

#[cfg(not(any(windows, target_os = "linux")))]
impl Publisher {
    pub fn new(_: &str) -> Self {
        Self
    }

    pub fn publish(&mut self, _: &Frame) {}
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn latest(_: &str) -> Option<Frame> {
    None
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;

    fn key(name: &str) -> String {
        format!("test/{}/{name}", std::process::id())
    }

    #[test]
    fn a_preview_sees_exactly_the_last_frame_sent_to_the_device() {
        let key = key("last");
        assert_eq!(latest(&key), None);
        let mut publisher = Publisher::new(&key);
        let mut frame = Frame {
            keys: vec![(4, Rgb(1, 2, 3)), (231, Rgb(255, 0, 9))],
            zones: vec![Rgb(7, 8, 9)],
        };
        publisher.publish(&frame);
        assert_eq!(latest(&key), Some(frame.clone()));
        frame.keys.pop();
        frame.zones = vec![Rgb(1, 1, 1); 3];
        publisher.publish(&frame);
        assert_eq!(latest(&key), Some(frame));
        publisher.publish(&Frame::default());
        assert_eq!(latest(&key), None);
    }

    #[test]
    fn a_finished_driver_leaves_nothing_behind() {
        let key = key("finished");
        let mut publisher = Publisher::new(&key);
        publisher.publish(&Frame {
            zones: vec![Rgb(1, 2, 3)],
            ..Default::default()
        });
        drop(publisher);
        assert_eq!(latest(&key), None);
    }

    #[test]
    fn a_reader_never_mixes_two_frames() {
        let key = key("torn");
        let mut publisher = Publisher::new(&key);
        let solid = |value: u8| Frame {
            zones: vec![Rgb(value, value, value); 200],
            ..Default::default()
        };
        publisher.publish(&solid(1));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for turn in 0..2000 {
                    publisher.publish(&solid(1 + (turn % 2) as u8));
                }
            });
            for _ in 0..500 {
                if let Some(frame) = latest(&key) {
                    assert!(frame.zones.iter().all(|zone| *zone == frame.zones[0]));
                }
            }
        });
    }
}
