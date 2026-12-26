//! Jedna wartość gry dla wszystkich silników. Integracja interpretuje
//! zdarzenie SDK. Hub udostępnia poziom i czas ważności bez nazwy gry,
//! treści zdarzeń ani zapisu klatek na dysk.
#[cfg(not(windows))]
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Signal {
    Offline,
    Waiting,
    Blocked,
    Level(f32),
}

impl Signal {
    pub fn level(self) -> Option<f32> {
        if let Self::Level(v) = self {
            Some(v)
        } else {
            None
        }
    }

    #[cfg(any(windows, test))]
    fn encode(self, until: u64) -> u64 {
        let value = match self {
            Self::Offline => 0,
            Self::Waiting => 1,
            Self::Blocked => 2,
            Self::Level(v) => 3 + (v.clamp(0., 1.) * 10_000.).round() as u64,
        };
        (until << 16) | value
    }

    #[cfg(any(windows, test))]
    fn decode(word: u64, now: u64) -> Self {
        if word >> 16 <= now {
            return Self::Offline;
        }
        match word as u16 {
            1 => Self::Waiting,
            2 => Self::Blocked,
            v @ 3..=10_003 => Self::Level((v - 3) as f32 / 10_000.),
            _ => Self::Offline,
        }
    }
}

#[cfg(windows)]
mod bus {
    use std::sync::atomic::{AtomicU64, Ordering};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
        PAGE_READWRITE, UnmapViewOfFile,
    };
    use windows::Win32::System::SystemInformation::GetTickCount64;
    use windows::core::w;

    // Trzymamy także uchwyt. Po jego zamknięciu sam widok nie wystarcza,
    // żeby później uruchomiony proces odnalazł tę samą sekcję po nazwie.
    struct Mapping {
        handle: HANDLE,
        view: MEMORY_MAPPED_VIEW_ADDRESS,
    }

    impl Mapping {
        fn open(name: windows::core::PCWSTR) -> Option<Self> {
            unsafe {
                let handle =
                    CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, 8, name)
                        .ok()?;
                let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, size_of::<AtomicU64>());
                if view.Value.is_null() {
                    let _ = CloseHandle(handle);
                    None
                } else {
                    Some(Self { handle, view })
                }
            }
        }

        fn word(&self) -> &AtomicU64 {
            // MapViewOfFile wyrównuje adres do strony, rozmiar sprawdzamy przy mapowaniu.
            unsafe { &*self.view.Value.cast::<AtomicU64>() }
        }
    }

    impl Drop for Mapping {
        fn drop(&mut self) {
            unsafe {
                let _ = UnmapViewOfFile(self.view);
                let _ = CloseHandle(self.handle);
            }
        }
    }

    thread_local! {
        static SLOT: Option<Mapping> = Mapping::open(w!("Local\\NGineHub.Game.Level.v1"));
    }

    #[test]
    fn level_reaches_another_process() {
        use super::Signal;
        use std::{env, process};
        use windows::core::{HSTRING, PCWSTR};

        // Nazwa testu jest osobna nawet przy działającym hubie.
        const CHILD: &str = "NGINEHUB_TEST_GAME_PARENT";
        let parent = env::var(CHILD).ok().and_then(|v| v.parse::<u32>().ok());
        let pid = parent.unwrap_or_else(process::id);
        let name = HSTRING::from(format!("Local\\NGineHub.test.game.{pid}"));
        let view = Mapping::open(PCWSTR(name.as_ptr())).unwrap();
        let value = Signal::Level(0.75);
        if parent.is_some() {
            view.word().store(value.encode(200), Ordering::Release);
            return;
        }
        let output = process::Command::new(env::current_exe().unwrap())
            .args(["--exact", "game::bus::level_reaches_another_process"])
            .env(CHILD, pid.to_string())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let word = view.word().load(Ordering::Acquire);
        assert_eq!(Signal::decode(word, 100), value);
        assert_eq!(Signal::decode(word, 200), Signal::Offline);
    }

    pub fn publish(signal: super::Signal, ttl: std::time::Duration) {
        let now = unsafe { GetTickCount64() };
        let until = now + ttl.as_millis().min(60_000) as u64;
        SLOT.with(|slot| {
            if let Some(view) = slot {
                view.word().store(signal.encode(until), Ordering::Release);
            }
        });
    }

    pub fn current() -> super::Signal {
        let raw = SLOT.with(|slot| {
            slot.as_ref()
                .map_or(0, |v| v.word().load(Ordering::Acquire))
        });
        super::Signal::decode(raw, unsafe { GetTickCount64() })
    }
}

#[cfg(windows)]
pub use bus::{current, publish};
#[cfg(not(windows))]
pub fn current() -> Signal {
    Signal::Offline
}
#[cfg(not(windows))]
pub fn publish(_: Signal, _: Duration) {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_health_is_distinct_from_no_session_and_stale_values_expire() {
        let start = 6_000_000_000;
        for signal in [
            Signal::Waiting,
            Signal::Blocked,
            Signal::Level(0.),
            Signal::Level(0.75),
            Signal::Level(1.),
        ] {
            let word = signal.encode(start + 300);
            assert_eq!(Signal::decode(word, start), signal);
            assert_eq!(Signal::decode(word, start + 300), Signal::Offline);
        }
    }
}
