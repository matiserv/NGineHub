//! Obroty silnika z gier. Gry same udostępniają je w pamięci współdzielonej,
//! więc niczego do nich nie wstrzykujemy.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use lifengine_core::Engine;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Memory::{
    FILE_MAP_READ, MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    OpenFileMappingW, UnmapViewOfFile, VirtualQuery,
};
use windows::core::HSTRING;

use crate::app::Event;
use crate::wheel::Revs;

const EVERY: Duration = Duration::from_millis(16);
const SEARCH: Duration = Duration::from_secs(1);
/// Gra w pauzie albo zamknięta przestaje zmieniać dane.
const STALE: Duration = Duration::from_millis(1500);

/// Skąd brać obroty: pamięć, licznik zmian i miejsca wartości.
struct Source {
    game: &'static str,
    memory: &'static str,
    /// Licznik, który gra podbija przy każdej zmianie.
    counter: usize,
    rpm: Field,
    limit: Limit,
}

enum Field {
    Int(usize),
    Float(usize),
}

enum Limit {
    Same(Field),
    /// Wartość z innego obszaru pamięci.
    Other(&'static str, Field),
}

const SOURCES: [Source; 3] = [
    Source {
        game: "Assetto Corsa",
        memory: r"Local\acpmf_physics",
        counter: 0,
        rpm: Field::Int(20),
        limit: Limit::Other(r"Local\acpmf_static", Field::Int(412)),
    },
    Source {
        game: "Assetto Corsa EVO",
        memory: r"Local\acevo_pmf_physics",
        counter: 0,
        rpm: Field::Int(20),
        limit: Limit::Same(Field::Int(588)),
    },
    Source {
        game: "Euro Truck Simulator 2",
        memory: r"Local\LifeNgine.ETS2",
        counter: 0,
        rpm: Field::Float(4),
        limit: Limit::Same(Field::Float(8)),
    },
];

pub struct Telemetry {
    revs: Revs,
    /// Czy działa gra, w której obroty są potrzebne.
    wanted: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Telemetry {
    pub fn new(events: Sender<Event>) -> Self {
        let revs = Revs::default();
        let wanted = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (revs, wanted, stop) = (revs.clone(), wanted.clone(), stop.clone());
            thread::spawn(move || {
                while !stop.load(Relaxed) {
                    if !wanted.load(Relaxed) {
                        // Poza grą czekamy na zmianę profilu lub wyłączenie programu.
                        thread::park();
                        continue;
                    }
                    if let Some(reader) = SOURCES.iter().find_map(Reader::open) {
                        follow(reader, &revs, &events, &|| {
                            wanted.load(Relaxed) && !stop.load(Relaxed)
                        });
                    }
                    if !stop.load(Relaxed) && wanted.load(Relaxed) {
                        thread::park_timeout(SEARCH);
                    }
                }
            })
        };
        Self {
            revs,
            wanted,
            stop,
            thread: Some(thread),
        }
    }

    pub fn revs(&self) -> Revs {
        self.revs.clone()
    }

    pub fn watch(&self, on: bool) {
        if self.wanted.swap(on, Relaxed) != on
            && let Some(thread) = &self.thread
        {
            thread.thread().unpark();
        }
    }
}

impl Drop for Telemetry {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

/// Podaje obroty, dopóki gra je zmienia.
fn follow(reader: Reader, revs: &Revs, events: &Sender<Event>, go_on: &dyn Fn() -> bool) {
    let mut last = (reader.counter(), Instant::now());
    let mut told = false;
    while go_on() {
        let counter = reader.counter();
        if counter != last.0 {
            last = (counter, Instant::now());
            if !told {
                told = events
                    .send(Event::Telemetry(Some(reader.source.game.into())))
                    .is_ok();
            }
            *revs.lock().unwrap() = reader.engine();
        } else if last.1.elapsed() > STALE {
            break;
        }
        thread::sleep(EVERY);
    }
    *revs.lock().unwrap() = None;
    if told {
        let _ = events.send(Event::Telemetry(None));
    }
}

struct Reader {
    source: &'static Source,
    main: Memory,
    other: Option<Memory>,
}

impl Reader {
    fn open(source: &'static Source) -> Option<Self> {
        let main = Memory::open(source.memory)?;
        let other = match source.limit {
            Limit::Other(name, _) => Some(Memory::open(name)?),
            Limit::Same(_) => None,
        };
        Some(Self {
            source,
            main,
            other,
        })
    }

    fn counter(&self) -> u32 {
        self.main.word(self.source.counter).unwrap_or(0)
    }

    fn engine(&self) -> Option<Engine> {
        let rpm = self.main.number(&self.source.rpm)?;
        let limit = match (&self.source.limit, &self.other) {
            (Limit::Same(field), _) => self.main.number(field)?,
            (Limit::Other(_, field), Some(other)) => other.number(field)?,
            _ => return None,
        };
        // Przed wczytaniem auta gry podają zera albo śmieci.
        let sane = (0.0..=30_000.0).contains(&rpm) && (500.0..=30_000.0).contains(&limit);
        sane.then_some(Engine { rpm, limit })
    }
}

/// Pamięć innego programu, tylko do odczytu.
struct Memory {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    size: usize,
}

// Test nie może zapisywać do pamięci prawdziwej gry uruchomionej obok.
fn mapping_name(name: &str) -> HSTRING {
    if cfg!(test) {
        HSTRING::from(format!("{name}.LifeNgine.test.{}", std::process::id()))
    } else {
        HSTRING::from(name)
    }
}

impl Memory {
    fn open(name: &str) -> Option<Self> {
        unsafe {
            let handle = OpenFileMappingW(FILE_MAP_READ.0, false, &mapping_name(name)).ok()?;
            let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0);
            if view.Value.is_null() {
                let _ = CloseHandle(handle);
                return None;
            }
            let mut info = MEMORY_BASIC_INFORMATION::default();
            VirtualQuery(
                Some(view.Value),
                &mut info,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            );
            Some(Self {
                handle,
                view,
                size: info.RegionSize,
            })
        }
    }

    fn word(&self, at: usize) -> Option<u32> {
        (at + 4 <= self.size).then(|| unsafe {
            // Gra pisze w tym samym czasie, więc odczyt nie może być pominięty.
            self.view
                .Value
                .cast::<u8>()
                .add(at)
                .cast::<u32>()
                .read_volatile()
        })
    }

    fn number(&self, field: &Field) -> Option<f32> {
        match field {
            Field::Int(at) => self.word(*at).map(|word| word as i32 as f32),
            Field::Float(at) => self.word(*at).map(f32::from_bits),
        }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_WRITE, PAGE_READWRITE};

    /// Udaje grę: obszar pamięci o nazwie jak w Assetto Corsa.
    struct Game(MEMORY_MAPPED_VIEW_ADDRESS, HANDLE);

    impl Game {
        fn new(name: &str) -> Self {
            unsafe {
                let name = mapping_name(name);
                let handle =
                    CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, 4096, &name)
                        .unwrap();
                let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, 0);
                assert!(!view.Value.is_null());
                Self(view, handle)
            }
        }

        fn put(&self, at: usize, value: i32) {
            unsafe {
                self.0
                    .Value
                    .cast::<u8>()
                    .add(at)
                    .cast::<i32>()
                    .write_volatile(value)
            };
        }
    }

    impl Drop for Game {
        fn drop(&mut self) {
            unsafe {
                UnmapViewOfFile(self.0).unwrap();
                CloseHandle(self.1).unwrap();
            }
        }
    }

    #[test]
    fn revs_follow_the_game_and_vanish_when_it_stops() {
        let physics = Game::new(SOURCES[0].memory);
        let fixed = Game::new(r"Local\acpmf_static");
        fixed.put(412, 8000);
        physics.put(20, 6000);
        let (events, inbox) = channel();
        let telemetry = Telemetry::new(events);
        telemetry.watch(true);
        let start = Instant::now();
        let mut seen = None;
        while seen.is_none() && start.elapsed() < Duration::from_secs(5) {
            physics.put(0, start.elapsed().as_millis() as i32);
            thread::sleep(Duration::from_millis(10));
            seen = *telemetry.revs.lock().unwrap();
        }
        assert_eq!(
            seen,
            Some(Engine {
                rpm: 6000.0,
                limit: 8000.0
            })
        );
        let next = || inbox.recv_timeout(Duration::from_secs(5));
        assert!(matches!(next(), Ok(Event::Telemetry(Some(game))) if game == "Assetto Corsa"));
        assert!(matches!(next(), Ok(Event::Telemetry(None))));
        assert_eq!(*telemetry.revs.lock().unwrap(), None);
    }
}
