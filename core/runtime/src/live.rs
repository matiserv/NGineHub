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

// Format v2. Pełny pasek E1.31 oraz wszystkie możliwe kody HID.
const WORDS: usize = HEAD + 4096 + 256;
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
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use std::sync::atomic::AtomicU32;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_ALL_ACCESS, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS,
        MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
    };
    use windows::Win32::System::Threading::{
        CreateEventW, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE,
    };
    use windows::core::HSTRING;

    pub(crate) struct Section {
        handle: HANDLE,
        view: MEMORY_MAPPED_VIEW_ADDRESS,
        owner: Option<OwnedHandle>,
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

    #[test]
    fn retained_mapping_without_writer_does_not_show_the_previous_frame() {
        use std::sync::atomic::Ordering::Release;
        let key = format!("retained/{}", std::process::id());
        let writer = Section::create(&key).unwrap();
        writer.words()[2].store(1, Release);
        let retained = Section::open(&key).unwrap();
        let mut reader = Reader::new(&key);
        let mut frame = Frame::default();
        assert!(reader.read_into(&mut frame));
        assert_eq!(latest(&key).unwrap().zones.len(), 1);
        drop(writer);
        assert!(!reader.read_into(&mut frame));
        assert!(frame.is_empty());
        assert!(latest(&key).is_none());
        let _next = Publisher::try_new(&key).unwrap();
        assert!(latest(&key).is_none());
        drop(retained);
    }

    impl Section {
        fn name(key: &str) -> HSTRING {
            let digest = Sha256::digest(key.as_bytes());
            let id = u128::from_be_bytes(digest[..16].try_into().unwrap());
            format!("Local\\NGineHub.Live.v2.{id:032x}").into()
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
            Some(Self {
                handle,
                view,
                owner: None,
            })
        }

        pub(crate) fn create(key: &str) -> Option<Self> {
            let name = Self::name(key);
            // Czytelnik może nadal trzymać mapę poprzedniego nadawcy.
            // Tylko nadawca utrzymuje osobny, nazwany obiekt właściciela.
            let lock = HSTRING::from(format!("{name}.writer"));
            // SAFETY: nazwa żyje do końca wywołania, uchwyt przekazujemy raz.
            let owner = unsafe {
                let event = CreateEventW(None, true, false, &lock).ok()?;
                let exists = GetLastError() == ERROR_ALREADY_EXISTS;
                let owner = OwnedHandle::from_raw_handle(event.0);
                if exists {
                    return None;
                }
                owner
            };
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
            let mut section = Self::map(handle.ok()?, true)?;
            section.owner = Some(owner);
            Some(section)
        }

        pub(crate) fn open(key: &str) -> Option<Self> {
            let name = Self::name(key);
            let section = Self::open_named(&name)?;
            Self::check_writer(&format!("{name}.writer").into())?;
            Some(section)
        }

        fn open_named(name: &HSTRING) -> Option<Self> {
            // SAFETY: jak wyżej.
            let handle = unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, name) };
            Self::map(handle.ok()?, false)
        }

        fn check_writer(lock: &HSTRING) -> Option<()> {
            // Po awarii nadawcy wcześniejszy czytelnik może nadal trzymać
            // widok. Samo istnienie mapy nie wystarcza do pokazania koloru.
            // SAFETY: nazwa żyje do końca wywołania. Nie przechowujemy uchwytu
            // w widoku, aby czytelnik nie utrzymywał znaku po odejściu nadawcy.
            unsafe {
                let event = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, lock).ok()?;
                drop(OwnedHandle::from_raw_handle(event.0));
            }
            Some(())
        }

        pub(crate) fn words(&self) -> &[AtomicU32] {
            // SAFETY: widok jest wyrównany do strony i ma WORDS słów, a obie
            // strony korzystają z nich tylko atomowo.
            unsafe { std::slice::from_raw_parts(self.view.Value.cast(), WORDS) }
        }
    }

    /// Otwarty panel może zachować widok sekcji Windows pomiędzy klatkami.
    /// Nigdy nie zachowuje uchwytu sygnalizującego obecność sterownika.
    pub struct Reader {
        name: HSTRING,
        writer: HSTRING,
        section: Option<Section>,
    }

    impl Reader {
        pub fn new(key: &str) -> Self {
            let name = Section::name(key);
            Self {
                writer: format!("{name}.writer").into(),
                name,
                section: None,
            }
        }

        pub(crate) fn shared(&mut self) -> Option<&Section> {
            if self.section.is_none() {
                self.section = Section::open_named(&self.name);
            }
            if self.section.is_some() && Section::check_writer(&self.writer).is_none() {
                self.section = None;
            }
            self.section.as_ref()
        }

        pub fn read_into(&mut self, frame: &mut Frame) -> bool {
            memory::read_into(self.shared(), frame)
        }
    }
}

// Shared memory transport. Telemetry uses a separate key namespace and
// payload, with the same single-writer / live-owner contract as RGB.
#[cfg(target_os = "linux")]
pub(crate) use linux::Section as SharedSection;
#[cfg(windows)]
pub(crate) use win::Section as SharedSection;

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
        /// Brak podglądu nie zatrzymuje samego sterownika.
        pub fn new(key: &str) -> Self {
            Self::try_new(key).unwrap_or_else(|| {
                crate::trace::error("Preview", "Unavailable or already owned");
                Self {
                    section: None,
                    shown: Frame::default(),
                }
            })
        }

        pub fn try_new(key: &str) -> Option<Self> {
            use std::sync::atomic::Ordering::SeqCst;
            let section = Section::create(key)?;
            // Po awarii poprzednika czytelnik mógł zachować mapowanie.
            let words = section.words();
            let version = words[0].load(SeqCst) | 1;
            words[0].store(version, SeqCst);
            words[1].store(0, SeqCst);
            words[2].store(0, SeqCst);
            words[0].store(version.wrapping_add(1), SeqCst);
            Some(Self {
                section: Some(section),
                shown: Frame::default(),
            })
        }

        /// Pusta klatka oznacza, że urządzenie świeci samo. Przy przepełnieniu
        /// czyścimy nieaktualny podgląd zamiast pokazywać fragment klatki.
        pub fn publish(&mut self, frame: &Frame) -> bool {
            let Some(section) = &self.section else {
                return false;
            };
            if frame.keys.len().saturating_add(frame.zones.len()) > ROOM {
                self.publish(&Frame::default());
                return false;
            }
            if self.shown == *frame {
                return true;
            }
            // Osobno, bo `Frame::clone_from` przydziela pamięć od nowa.
            self.shown.keys.clone_from(&frame.keys);
            self.shown.zones.clone_from(&frame.zones);
            let words = section.words();
            let keys = frame.keys.len();
            let zones = frame.zones.len();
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
            true
        }
    }

    impl Drop for Publisher {
        fn drop(&mut self) {
            self.publish(&Frame::default());
        }
    }

    /// Ostatnia klatka albo nic, gdy nikt nie steruje tym urządzeniem.
    pub fn latest(key: &str) -> Option<Frame> {
        let mut frame = Frame::default();
        read_into(Section::open(key).as_ref(), &mut frame).then_some(frame)
    }

    pub(super) fn read_into(section: Option<&Section>, frame: &mut Frame) -> bool {
        frame.keys.clear();
        frame.zones.clear();
        let Some(section) = section else {
            return false;
        };
        let words = section.words();
        for _ in 0..8 {
            let version = words[0].load(Acquire);
            if version % 2 == 1 {
                std::thread::yield_now();
                continue;
            }
            let keys = words[1].load(Relaxed) as usize;
            let zones = words[2].load(Relaxed) as usize;
            if keys.saturating_add(zones) > ROOM {
                continue;
            }
            let read = |range: std::ops::Range<usize>| {
                let words = words[range].iter();
                words.map(|word| unpack(word.load(Relaxed)))
            };
            frame.keys.extend(read(HEAD..HEAD + keys));
            frame
                .zones
                .extend(read(HEAD + keys..HEAD + keys + zones).map(|(_, colour)| colour));
            fence(Acquire);
            if words[0].load(Relaxed) == version {
                return !frame.is_empty();
            }
            frame.keys.clear();
            frame.zones.clear();
        }
        false
    }
}

#[cfg(windows)]
pub use win::Reader;

#[cfg(not(windows))]
pub struct Reader(String);

#[cfg(not(windows))]
impl Reader {
    pub fn new(key: &str) -> Self {
        Self(key.to_owned())
    }

    pub fn read_into(&mut self, frame: &mut Frame) -> bool {
        // Po restarcie na Linuksie plik może mieć nowy inode.
        #[cfg(target_os = "linux")]
        return memory::read_into(SharedSection::open(&self.0).as_ref(), frame);
        #[cfg(not(target_os = "linux"))]
        {
            *frame = latest(&self.0).unwrap_or_default();
            !frame.is_empty()
        }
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

    pub fn publish(&mut self, _: &Frame) -> bool {
        false
    }
    pub fn try_new(_: &str) -> Option<Self> {
        None
    }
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
    fn preview_reuses_zone_storage_and_follows_driver_restarts() {
        let key = key("stream");
        let mut reader = Reader::new(&key);
        let mut frame = Frame::default();
        assert!(!reader.read_into(&mut frame));
        let mut writer = Publisher::try_new(&key).unwrap();
        for value in [7, 8] {
            let next = Frame {
                zones: vec![Rgb(value, 2, 3); 10],
                ..Default::default()
            };
            assert!(writer.publish(&next));
            let previous = frame.zones.as_ptr();
            assert!(reader.read_into(&mut frame));
            assert_eq!(frame, next);
            if value == 8 {
                assert_eq!(frame.zones.as_ptr(), previous);
            }
        }
        drop(writer);
        assert!(!reader.read_into(&mut frame));
        assert!(frame.is_empty());
        let mut next = Publisher::try_new(&key).unwrap();
        assert!(!reader.read_into(&mut frame));
        let color = Rgb(5, 6, 7);
        assert!(next.publish(&Frame {
            zones: vec![color],
            ..Default::default()
        }));
        assert!(reader.read_into(&mut frame));
        assert_eq!(frame.zones, [color]);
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
    fn preview_keeps_every_zone_or_explicitly_fails() {
        let key = key("capacity");
        let mut writer = Publisher::try_new(&key).unwrap();
        for count in [1020, 1021, 1022, 4096] {
            for keys in [vec![], (0..=255).map(|k| (k, Rgb(k, 0, 0))).collect()] {
                let mut frame = Frame {
                    keys,
                    zones: vec![Rgb(1, 2, 3); count],
                };
                frame.zones[count - 1] = Rgb(9, 8, 7);
                assert!(writer.publish(&frame));
                assert_eq!(latest(&key), Some(frame));
            }
        }
        let huge = Frame {
            zones: vec![Rgb(1, 2, 3); ROOM + 1],
            ..Default::default()
        };
        assert!(!writer.publish(&huge));
        assert_eq!(latest(&key), None);
    }

    #[test]
    fn only_the_owner_can_clear_a_static_preview() {
        const CHILD: &str = "NGINE_TEST_PREVIEW_WRITER";
        let frame = Frame {
            zones: vec![Rgb(4, 5, 6); 4096],
            ..Default::default()
        };
        if let Ok(key) = std::env::var(CHILD) {
            assert!(Publisher::try_new(&key).is_none());
            assert_eq!(latest(&key), Some(frame.clone()));
            let mut orphan = Publisher::try_new(&format!("{key}/abrupt")).unwrap();
            assert!(orphan.publish(&frame));
            std::mem::forget(orphan);
            return;
        }
        let key = key("owner");
        let mut owner = Publisher::try_new(&key).unwrap();
        assert!(owner.publish(&frame));
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "live::tests::only_the_owner_can_clear_a_static_preview",
            ])
            .env(CHILD, &key)
            .output()
            .unwrap();
        assert!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
            "{result:?}"
        );
        assert!(owner.publish(&frame));
        assert_eq!(latest(&key), Some(frame.clone()));
        let mut rejected = Publisher::new(&key);
        assert!(!rejected.publish(&frame));
        drop(owner);
        let mut next = Publisher::try_new(&key).unwrap();
        assert!(next.publish(&frame));
        drop(rejected);
        assert_eq!(latest(&key), Some(frame.clone()));
        let key = format!("{key}/abrupt");
        assert_eq!(latest(&key), None);
        let mut after = Publisher::try_new(&key).unwrap();
        assert_eq!(latest(&key), None);
        assert!(after.publish(&frame));
        assert_eq!(latest(&key), Some(frame));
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
