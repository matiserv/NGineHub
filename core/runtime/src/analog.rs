//! Continuous switch positions, separate from the selected-key preview.
//! Profiles store only HID usages and calibration, never recorded input.
use crate::{bindings::Device, device::Error};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};
#[cfg(any(windows, test))]
use std::time::{Duration, Instant};

/// -LX, +LX, -LY, +LY, -RX, +RX, -RY, +RY, LT, RT. Zero disables a key.
pub type Keys = [u8; 10];
/// One atomic keyboard report, with each switch scaled to 0..=65535.
pub type Sample = [u16; 10];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub keys: Keys,
    /// Ignored travel at the top and bottom, in percent.
    pub dead: u8,
    pub full: u8,
}

impl Default for Mapping {
    fn default() -> Self {
        Self {
            keys: [4, 7, 22, 26, 0, 0, 0, 0, 0, 0],
            dead: 5,
            full: 95,
        }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub sticks: [i16; 4],
    pub triggers: [u8; 2],
}

impl Mapping {
    pub fn valid(self) -> bool {
        self.dead < self.full
            && self.full <= 100
            && self.keys != [0; 10]
            && self
                .keys
                .iter()
                .enumerate()
                .all(|(i, &k)| k == 0 || ((4..=0xe7).contains(&k) && !self.keys[..i].contains(&k)))
    }

    pub fn supported(self, keys: &[u8]) -> bool {
        self.valid() && self.keys.iter().all(|&k| k == 0 || keys.contains(&k))
    }

    pub fn frame(self, sample: Sample) -> Frame {
        if self.dead >= self.full || self.full > 100 {
            return Frame::default();
        }
        let max = i64::from(u16::MAX);
        let span = i64::from(self.full - self.dead) * max;
        let level = |i: usize| {
            if self.keys[i] == 0 {
                return 0;
            }
            (100 * i64::from(sample[i]) - i64::from(self.dead) * max).clamp(0, span)
        };
        let sticks = std::array::from_fn(|i| {
            // Equal pressure cancels. Scale after subtracting so the neutral
            // position is exact despite XInput's asymmetric signed endpoints.
            let delta = level(i * 2 + 1) - level(i * 2);
            let scale = if delta < 0 { 32768 } else { 32767 };
            (delta.signum() * ((delta.abs() * scale + span / 2) / span)) as i16
        });
        let triggers = std::array::from_fn(|i| ((level(i + 8) * 255 + span / 2) / span) as u8);
        Frame { sticks, triggers }
    }
}

/// A valid all-zero report is different from not receiving a report.
pub trait Reader: Send {
    /// Block for at most a few milliseconds. Never report old data as fresh.
    fn read(&mut self) -> Result<Option<Sample>, Error>;
}

pub trait Source: Send + Sync + 'static {
    fn keys(&self) -> &[u8];
    /// A model-specific prerequisite, resolved in the current UI language.
    fn note(&self) -> Option<&'static str> {
        None
    }
    /// Called off the UI thread, only for the chosen unit.
    fn open(&self, keys: Keys) -> Result<Box<dyn Reader>, Error>;
}

type Sources = HashMap<Device, Arc<dyn Source>>;
static SOURCES: LazyLock<RwLock<Sources>> = LazyLock::new(Default::default);

/// Replace only this provider's snapshot. A repeated identity must never
/// select the first of two indistinguishable keyboards.
pub fn register(provider: &str, keyboards: impl IntoIterator<Item = (String, Arc<dyn Source>)>) {
    let mut found = HashMap::new();
    for (instance, source) in keyboards {
        if !instance.is_empty() {
            found
                .entry(instance)
                .and_modify(|v| *v = None)
                .or_insert(Some(source));
        }
    }
    let mut entries = SOURCES.write().unwrap();
    entries.retain(|d, _| d.provider != provider);
    for (instance, source) in found {
        if let Some(source) = source {
            entries.insert(
                Device {
                    provider: provider.to_owned(),
                    instance,
                    mouse: false,
                },
                source,
            );
        }
    }
}

pub fn source(device: &Device) -> Option<Arc<dyn Source>> {
    SOURCES.read().unwrap().get(device).cloned()
}

#[cfg(windows)]
mod feed;
#[cfg(windows)]
pub use feed::Feed;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Missing,
    NoBus,
    Unavailable,
    Waiting,
    Paused(&'static str, u32),
    Active(&'static str, u32),
}

/// Watchdog for the independent HID reader. Never extrapolate when a keyboard
/// sleeps, the input thread stalls or an old profile stops receiving reports.
#[cfg(any(windows, test))]
#[derive(Default)]
pub(crate) struct Latest(Option<(Instant, Frame)>);

#[cfg(any(windows, test))]
impl Latest {
    pub(crate) fn update(&mut self, time: Instant, frame: Frame) {
        self.0 = Some((time, frame));
    }

    pub(crate) fn current(&self, now: Instant) -> Option<Frame> {
        self.0
            .filter(|(time, _)| now.saturating_duration_since(*time) < Duration::from_millis(100))
            .map(|(_, frame)| frame)
    }
}

#[cfg(all(test, windows))]
mod integration_tests {
    use super::*;
    use std::sync::Mutex;
    use std::{process::Command, sync::mpsc, thread};

    struct Mock(Mutex<Option<mpsc::Receiver<Sample>>>);
    struct Input(mpsc::Receiver<Sample>);
    impl Source for Mock {
        fn keys(&self) -> &[u8] {
            &[4, 7, 22, 26]
        }
        fn open(&self, _: Keys) -> Result<Box<dyn Reader>, Error> {
            let rx = self.0.lock().unwrap().take().ok_or(Error::Unavailable)?;
            Ok(Box::new(Input(rx)))
        }
    }

    impl Reader for Input {
        fn read(&mut self) -> Result<Option<Sample>, Error> {
            // Deliberately stall until the test sends another packet.
            self.0.recv().map(Some).map_err(|_| Error::Unavailable)
        }
    }

    fn wait_until(test: impl Fn() -> bool) {
        let start = Instant::now();
        while !test() {
            assert!(start.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn stalled_reader_expires_before_recovery_and_duplicate_sources_are_refused() {
        let provider = "mock-axis-test";
        let device = Device {
            provider: provider.into(),
            instance: "keyboard".into(),
            mouse: false,
        };
        let (tx, rx) = mpsc::channel();
        let board: Arc<dyn Source> = Arc::new(Mock(Mutex::new(Some(rx))));
        let item = (device.instance.clone(), board);
        register(provider, [item.clone(), item.clone()]);
        assert!(source(&device).is_none());
        register(provider, [item]);
        let input = Feed::start(&device, Mapping::default(), None).unwrap();
        let mut sample = [0; 10];
        sample[0] = 65535;
        tx.send(sample).unwrap();
        wait_until(|| {
            input
                .current()
                .unwrap()
                .is_some_and(|f| f.sticks[0] == i16::MIN)
        });
        wait_until(|| input.current() == Ok(None));
        tx.send([0; 10]).unwrap();
        wait_until(|| input.current() == Ok(Some(Frame::default())));
        drop(tx);
        wait_until(|| input.current() == Err(Error::Unavailable));
        register(provider, []);
    }

    #[test]
    #[ignore = "requires NGinePad or ViGEmBus and one free XInput slot"]
    fn external_xinput_process_observes_travel_and_neutral() {
        let mut pad = ngine_platform::xbox::Pad::attach()
            .expect("NGinePad or ViGEmBus and free slot required");
        println!("{} · XInput {}", pad.backend(), pad.index());
        if let Ok(expected) = std::env::var("NGINE_TEST_PAD") {
            assert_eq!(pad.backend(), expected);
        }
        let probe =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/check_xinput.py");
        let map = Mapping {
            keys: [4, 7, 22, 26, 13, 15, 14, 12, 20, 8],
            ..Default::default()
        };
        for (sample, expected) in [
            (
                [65535, 0, 0, 65535, 0, 65535, 65535, 0, 32768, 65535],
                "-32768,32767,32767,-32768,128,255",
            ),
            ([0; 10], "0,0,0,0,0,0"),
        ] {
            let frame = map.frame(sample);
            pad.send(frame.sticks, frame.triggers).unwrap();
            let result = Command::new("python")
                .args(["-IB"])
                .arg(&probe)
                .arg(format!("--index={}", pad.index()))
                .arg(format!("--expect={expected}"))
                .status()
                .unwrap();
            assert!(result.success());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wasd_centres_opposites_and_respects_both_stops() {
        let map = Mapping::default();
        let mut sample = [0; 10];
        sample[0] = 3000;
        assert_eq!(map.frame(sample), Frame::default());
        sample[0] = 64000;
        sample[3] = 65535;
        assert_eq!(map.frame(sample).sticks, [i16::MIN, i16::MAX, 0, 0]);
        sample[1] = 65535;
        sample[2] = 65535;
        assert_eq!(map.frame(sample), Frame::default());
        sample[1] = 32768;
        assert_eq!(map.frame(sample).sticks[0], -16384);
    }

    #[test]
    fn second_stick_triggers_and_disabled_channels_are_independent() {
        let map = Mapping {
            keys: [0, 0, 0, 0, 13, 15, 14, 12, 20, 8],
            ..Default::default()
        };
        let f = map.frame([65535, 0, 65535, 0, 0, 65535, 65535, 0, 32768, 65535]);
        assert_eq!(f.sticks, [0, 0, 32767, -32768]);
        assert_eq!(f.triggers, [128, 255]);
        assert!(map.valid());
        assert!(!map.supported(&[13, 15, 14, 12, 20]));
        assert!(!Mapping { full: 5, ..map }.valid());
        assert!(
            !Mapping {
                keys: [4; 10],
                ..map
            }
            .valid()
        );
        assert!(
            !Mapping {
                keys: [0; 10],
                ..map
            }
            .valid()
        );
    }

    #[test]
    fn disconnected_unit_centres_without_disturbing_its_twin() {
        let mut a = Latest::default();
        let mut b = Latest::default();
        let time = Instant::now();
        let f = Frame {
            sticks: [3072, 0, 0, 0],
            ..Default::default()
        };
        a.update(time, f);
        b.update(time + Duration::from_millis(50), f);
        let now = time + Duration::from_millis(100);
        assert_eq!(a.current(now).unwrap_or_default(), Frame::default());
        assert_eq!(b.current(now), Some(f));
        b.update(now, Frame::default());
        assert_eq!(b.current(now), Some(Frame::default()));
    }

    #[test]
    fn old_profiles_stay_unmapped_and_mouse_cannot_start_a_pad() {
        let mut p: crate::bindings::Profile =
            serde_json::from_str(r#"{"name":"PC","app":"","bindings":[],"macros":[]}"#).unwrap();
        assert_eq!(p.axes, None);
        assert!(!serde_json::to_string(&p).unwrap().contains("axes"));
        p.axes = Some(Mapping::default());
        assert!(p.validate(false, false).is_ok());
        assert!(p.validate(true, false).is_err());
    }
}
