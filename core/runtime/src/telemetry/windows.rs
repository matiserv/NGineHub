use super::{Kind, Snapshot};
use ::windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Sessions,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::{
        Foundation::FILETIME,
        System::{
            SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::GetSystemTimes,
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        },
    },
};
mod nvidia;
mod sensors;
mod shared;
pub(crate) use shared::foreground_samples;

pub(super) fn clock() -> Option<[u16; 6]> {
    let t = unsafe { GetLocalTime() };
    Some([t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond])
}

#[derive(Default)]
pub(super) struct Monitor {
    previous: Option<(u64, u64)>,
    nvidia: Option<nvidia::Nvml>,
    retry_gpu: Option<std::time::Instant>,
    media: Option<Player>,
    temperature: sensors::Query,
}
impl Monitor {
    pub fn sample(&mut self, need: impl Fn(Kind) -> bool) -> Snapshot {
        let mut data = Snapshot::default();
        if need(Kind::CpuLoad) {
            let mut idle = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            let ticks =
                |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
            if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }
                .is_ok()
            {
                data.cpu = super::cpu(
                    &mut self.previous,
                    (ticks(idle), ticks(kernel) + ticks(user)),
                );
            }
        }
        if need(Kind::Ram) {
            let mut ram = MEMORYSTATUSEX {
                dwLength: size_of::<MEMORYSTATUSEX>() as u32,
                ..Default::default()
            };
            if unsafe { GlobalMemoryStatusEx(&mut ram) }.is_ok() {
                data.ram = Some(ram.dwMemoryLoad as f64);
            }
        }
        let gpu = need(Kind::GpuLoad) || need(Kind::GpuTemp);
        if need(Kind::CpuTemp) || gpu {
            shared::sensors(&mut data);
        }
        if need(Kind::CpuTemp) && data.cpu_temp.is_none() {
            data.cpu_temp = self.temperature.read();
        }
        if gpu
            && (data.gpu.is_none() || data.gpu_temp.is_none() || data.gpu_memory.is_none())
            && self
                .retry_gpu
                .is_none_or(|t| std::time::Instant::now() >= t)
        {
            if self.nvidia.is_none() {
                self.nvidia = nvidia::Nvml::open();
            }
            if !self
                .nvidia
                .as_ref()
                .is_some_and(|api| api.sample(&mut data))
            {
                self.nvidia = None;
                self.retry_gpu =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
            } else {
                self.retry_gpu = None;
            }
        }
        if need(Kind::Fps) {
            data.fps = shared::fps();
        }
        if need(Kind::Track) {
            if self.media.is_none() {
                self.media = Player::open();
            }
            if let Some(player) = &self.media {
                player.track(&mut data);
            }
        } else {
            self.media = None;
        }
        data
    }
}

struct Player(Option<Sessions>);
// Wait only while WinRT reports Started. Avoid an unbounded join when
// an application stops responding to metadata queries.
macro_rules! bounded {
    ($call:expr) => {{
        let task = $call.ok()?;
        let end = std::time::Instant::now() + std::time::Duration::from_millis(500);
        while task.Status().ok()?.0 == 0 {
            if std::time::Instant::now() >= end {
                let _ = task.Cancel();
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        task.GetResults().ok()?
    }};
}
impl Player {
    fn open() -> Option<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
        let mut player = Player(None);
        player.0 = Some(bounded!(Sessions::RequestAsync()));
        Some(player)
    }
    fn track(&self, data: &mut Snapshot) -> Option<()> {
        let session = self.0.as_ref()?.GetCurrentSession().ok()?;
        if session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? != Status::Playing {
            return None;
        }
        let info = bounded!(session.TryGetMediaPropertiesAsync());
        let artist = info.Artist().map(|s| s.to_string()).unwrap_or_default();
        let title = info.Title().map(|s| s.to_string()).unwrap_or_default();
        let timeline = session.GetTimelineProperties().ok();
        let seconds = |ticks: i64| ticks as f64 / 10_000_000.;
        let length = timeline
            .as_ref()
            .and_then(|t| Some(seconds(t.EndTime().ok()?.Duration)));
        let position = timeline.as_ref().and_then(|t| {
            let pos = seconds(t.Position().ok()?.Duration);
            // Uwzględnij zegar odtwarzacza, który wysyła pozycję tylko
            // kilka razy na minutę. Nie ekstrapoluj starych zdarzeń.
            let stamp = seconds(t.LastUpdatedTime().ok()?.UniversalTime);
            let elapsed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_secs_f64()
                + 11_644_473_600.
                - stamp;
            let position = pos
                + if (0.0..60.).contains(&elapsed) {
                    elapsed
                } else {
                    0.
                };
            (pos >= 0. && (length.is_some_and(|s| s > 0.) || pos > 0.)).then_some(position)
        });
        data.song(&title, &artist, position, length);
        Some(())
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        drop(self.0.take());
        unsafe { RoUninitialize() }
    }
}
