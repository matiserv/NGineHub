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

pub(super) fn clock() -> Option<[u16; 6]> {
    let t = unsafe { GetLocalTime() };
    Some([t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond])
}

#[derive(Default)]
pub(super) struct Monitor {
    previous: Option<(u64, u64)>,
    nvidia: Option<Option<nvidia::Nvml>>,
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
        if gpu && (data.gpu.is_none() || data.gpu_temp.is_none()) {
            if let Some(api) = self.nvidia.get_or_insert_with(nvidia::Nvml::open) {
                api.sample(&mut data);
            }
        }
        if need(Kind::Fps) {
            data.fps = shared::fps();
        }
        if need(Kind::Track) {
            if self.media.is_none() {
                self.media = Player::open();
            }
            data.track = self.media.as_ref().and_then(Player::track);
        } else {
            self.media = None;
        }
        data
    }
}

struct Player(Option<Sessions>);
impl Player {
    fn open() -> Option<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
        let mut player = Player(None);
        player.0 = Some(Sessions::RequestAsync().ok()?.join().ok()?);
        Some(player)
    }
    fn track(&self) -> Option<String> {
        let session = self.0.as_ref()?.GetCurrentSession().ok()?;
        if session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? != Status::Playing {
            return None;
        }
        let info = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let artist = info.Artist().ok()?.to_string();
        let title = info.Title().ok()?.to_string();
        let text = if artist.is_empty() {
            title
        } else {
            format!("{artist} – {title}")
        };
        (!text.trim().is_empty()).then(|| text.chars().take(240).collect())
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        drop(self.0.take());
        unsafe { RoUninitialize() }
    }
}
