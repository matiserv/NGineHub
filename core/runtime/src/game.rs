//! Shared game inputs, one event ledger and the live renderer channel.
use crate::config::Rgb;
use serde::{Deserialize, Serialize};
#[cfg(not(windows))]
use std::time::{Duration, Instant};

pub mod chroma;
pub mod identity;
pub mod lightsync;
#[cfg(windows)]
pub mod logi_pipe;
pub mod logitech;
mod native;
mod router;
mod rules;
mod stats;
pub use router::{Action, GameEvent, Input, Payload, Report, Router, game_key, valid_name};
pub use rules::{Diagnostics, Rules, Title, Trigger, executable};
pub use stats::{EventRecord, EventStats, Outcome};

// Only the discovery list is bounded by the size of the shared UI channel.
const MAX_TITLES: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Source {
    Auto,
    #[default]
    GameSense,
    Chroma,
    Lightsync,
    Ngine,
}

impl Source {
    /// A game may publish only a numeric meter. Never replace a live image
    /// from a different adapter with this fallback in automatic mode.
    pub fn allows_level_fallback(self) -> bool {
        matches!(self, Self::Auto | Self::GameSense)
    }

    pub fn supports(self, view: View) -> bool {
        !matches!(view, View::Level | View::Low) || !matches!(self, Self::Chroma | Self::Lightsync)
    }

    pub fn mask(self) -> u8 {
        if self == Self::Auto {
            15
        } else {
            1 << (self as u8 - 1)
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    #[default]
    Level,
    Lighting,
    Action,
    Low,
}

// Keyboard, mouse, mat, headset and speakers, in wire-independent order.
const ZONE_COUNTS: [usize; 5] = [5, 2, 1, 2, 4];
type Zones = [Option<[Rgb; 5]>; 5];

/// Common 22×6 coordinates for GameSense bitmap and per-key handlers.
/// The physical gap before the numeric keypad is not a bitmap column.
pub fn gamesense_position(hid: u8) -> Option<(usize, usize)> {
    const GRID: [Option<(u8, u8)>; 256] = {
        let mut positions = [None; 256];
        let mut i = 0;
        while i < crate::keys::KEYS.len() {
            let key = &crate::keys::KEYS[i];
            let gap = matches!(key.hid, 83..=99) as u8;
            positions[key.hid as usize] = Some((key.x as u8 - gap, key.row));
            i += 1;
        }
        // Optional full-size/ISO keys missing from the base desk layout.
        positions[70] = Some((15, 0));
        positions[71] = Some((16, 0));
        positions[72] = Some((17, 0));
        positions[50] = Some((14, 3));
        positions[101] = Some((12, 5));
        positions
    };
    GRID[hid as usize].map(|(x, y)| (usize::from(x), usize::from(y)))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    width: usize,
    height: usize,
    pixels: std::sync::Arc<[Rgb]>,
    zones: Option<std::sync::Arc<Zones>>,
}

impl Frame {
    pub(crate) fn is_chroma_keyboard(&self) -> bool {
        matches!((self.width, self.height), (22, 6) | (24, 8))
    }

    pub(crate) fn chroma_key(&self, hid: u8) -> Option<Rgb> {
        let (x, y) = chroma::hid_position(hid)?;
        let pad = usize::from(self.width == 24);
        Some(self.pixel(x + pad, y + pad))
    }

    pub fn new(width: usize, height: usize, pixels: Vec<Rgb>) -> anyhow::Result<Self> {
        anyhow::ensure!(
            (1..=24).contains(&width)
                && (1..=9).contains(&height)
                && width * height == pixels.len(),
            "invalid game frame"
        );
        Ok(Self {
            width,
            height,
            pixels: pixels.into(),
            zones: None,
        })
    }

    /// Optional device strips in keyboard, mouse, mat, headset and speaker order.
    pub fn with_zones(mut self, zones: Zones) -> Self {
        self.zones = zones.iter().any(Option::is_some).then(|| zones.into());
        self
    }

    pub(crate) fn zone_color(&self, index: usize, u: f32) -> Option<Rgb> {
        let strip = self.zones.as_ref()?.get(index)?.as_ref()?;
        let count = ZONE_COUNTS[index];
        Some(strip[((u * count as f32) as usize).min(count - 1)])
    }

    pub(crate) fn led_key(&self, hid: u8) -> Option<Rgb> {
        let (x, y) = match (self.width, self.height) {
            (21, 6) => logitech::hid_position(hid)?,
            (22, 6) => gamesense_position(hid)?,
            _ => return None,
        };
        Some(self.pixel(x, y))
    }

    pub fn pixel(&self, x: usize, y: usize) -> Rgb {
        self.pixels[y.min(self.height - 1) * self.width + x.min(self.width - 1)]
    }

    pub fn at(&self, u: f32, v: f32) -> Rgb {
        self.pixel(
            (u * self.width as f32) as usize,
            (v * self.height as f32) as usize,
        )
    }

    pub(crate) fn averaged(&self) -> Self {
        let mut sum = [0u32; 3];
        for &Rgb(r, g, b) in self.pixels.iter() {
            sum[0] += r as u32;
            sum[1] += g as u32;
            sum[2] += b as u32;
        }
        let [r, g, b] = sum.map(|v| (v / self.pixels.len() as u32) as u8);
        Self {
            width: 1,
            height: 1,
            pixels: [Rgb(r, g, b)].into(),
            zones: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Sample {
    pub source: Source,
    pub level: Option<f32>,
    pub frame: Option<Frame>,
    pub event_id: u64,
    pub action: bool,
}

#[cfg(windows)]
pub use bus::{blocked, diagnostics, filtered_sample, publish_live, sample};

#[cfg(not(windows))]
pub fn diagnostics() -> Diagnostics {
    Diagnostics::default()
}

#[cfg(not(windows))]
pub fn filtered_sample(_: Source, _: View, _: Title, _: Trigger) -> Option<Sample> {
    None
}

#[cfg(not(windows))]
pub fn sample(_: Source, _: View) -> Option<Sample> {
    None
}
#[cfg(not(windows))]
pub fn blocked(_: Source) -> bool {
    false
}
#[cfg(not(windows))]
pub fn publish_live(_: &Router, _: u8, _: Instant) {}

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
    include!("game/live.rs");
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
            Self::sized(name, 8)
        }

        fn sized(name: windows::core::PCWSTR, size: usize) -> Option<Self> {
            unsafe {
                let handle = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    0,
                    size as u32,
                    name,
                )
                .ok()?;
                let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, size);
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
