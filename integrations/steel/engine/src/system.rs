//! To, co silnik wie o komputerze: czas, obciążenie, program na wierzchu.

use std::ffi::c_void;
use std::mem;
use std::time::{Duration, Instant};

use steelngine_core::oled::{Gpu, Stats, Time};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HMODULE};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_ROW2};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::{
    GetLocalTime, GetTickCount, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::{PCSTR, s, w};

use crate::sessions::process_name;

pub fn now() -> Time {
    let t = unsafe { GetLocalTime() };
    Time {
        hour: t.wHour,
        minute: t.wMinute,
        second: t.wSecond,
        day: t.wDay,
        month: t.wMonth,
        weekday: t.wDayOfWeek,
    }
}

/// Od kiedy nikt nie ruszył myszy ani klawiatury.
pub fn idle() -> Duration {
    let mut last = LASTINPUTINFO {
        cbSize: mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    let known = unsafe { GetLastInputInfo(&mut last) }.as_bool();
    let ticks = unsafe { GetTickCount() }.wrapping_sub(last.dwTime);
    Duration::from_millis(if known { ticks as u64 } else { 0 })
}

/// Program, którego okno jest na wierzchu.
pub fn foreground() -> Option<String> {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process)) };
    process_name(process).filter(|_| process != 0)
}

/// Czy działa SteelSeries GG albo Sonar.
pub fn gg_running() -> bool {
    const NAMES: [&str; 3] = [
        "steelseriesgg.exe",
        "steelseriessonar.exe",
        "steelseriesengine.exe",
    ];
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = false;
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more && !found {
            let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase();
            found = NAMES.contains(&name.as_str());
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

pub struct Monitor {
    /// Czas bezczynności i cały czas procesora przy poprzednim odczycie.
    last: (u64, u64),
    /// Bajty pobrane i wysłane przy poprzednim odczycie.
    traffic: Option<(u64, u64, Instant)>,
    nvml: Option<Nvml>,
}

impl Monitor {
    pub fn new() -> Self {
        Self {
            last: cpu_times(),
            traffic: network(),
            nvml: Nvml::load(),
        }
    }

    pub fn read(&mut self) -> Stats {
        let now = cpu_times();
        let (idle, total) = (now.0 - self.last.0, now.1 - self.last.1);
        self.last = now;
        let mut memory = MEMORYSTATUSEX {
            dwLength: mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let _ = unsafe { GlobalMemoryStatusEx(&mut memory) };
        let traffic = network();
        let speed = match (self.traffic, traffic) {
            (Some(old), Some(new)) => {
                let passed = (new.2 - old.2).as_secs_f32().max(0.05);
                // Odłączona karta sieciowa cofa licznik.
                let rate = |a: u64, b: u64| b.saturating_sub(a) as f32 / passed;
                (rate(old.0, new.0), rate(old.1, new.1))
            }
            _ => (0.0, 0.0),
        };
        self.traffic = traffic;
        Stats {
            download: speed.0,
            upload: speed.1,
            cpu: 1.0 - idle as f32 / total.max(1) as f32,
            memory: memory.dwMemoryLoad as f32 / 100.0,
            gpu: self.nvml.as_ref().and_then(Nvml::read),
        }
    }
}

fn cpu_times() -> (u64, u64) {
    let (mut idle, mut kernel, mut user) = <(FILETIME, FILETIME, FILETIME)>::default();
    let _ = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) };
    let ticks = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    // Czas jądra zawiera już bezczynność.
    (ticks(idle), ticks(kernel) + ticks(user))
}

/// Suma liczników prawdziwych kart sieciowych.
fn network() -> Option<(u64, u64, Instant)> {
    const HARDWARE: u8 = 1;
    const FILTER: u8 = 2;
    unsafe {
        let mut table = std::ptr::null_mut();
        GetIfTable2(&mut table).ok().ok()?;
        let rows = (&raw const (*table).Table).cast::<MIB_IF_ROW2>();
        let rows = std::slice::from_raw_parts(rows, (*table).NumEntries as usize);
        // Sterowniki filtrujące powtarzają ruch karty, pod którą są podpięte.
        let real = rows.iter().filter(|row| {
            row.InterfaceAndOperStatusFlags._bitfield & (HARDWARE | FILTER) == HARDWARE
        });
        let (down, up) = real.fold((0, 0), |(down, up), row| {
            (down + row.InOctets, up + row.OutOctets)
        });
        FreeMibTable(table.cast());
        Some((down, up, Instant::now()))
    }
}

/// Biblioteka ze sterownika NVIDIA. Bez niej po prostu nie pokazujemy karty.
struct Nvml {
    device: *mut c_void,
    utilization: unsafe extern "C" fn(*mut c_void, *mut [u32; 2]) -> i32,
    temperature: unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32,
    /// Bajty: cała pamięć, wolna i zajęta.
    memory: unsafe extern "C" fn(*mut c_void, *mut [u64; 3]) -> i32,
}

impl Nvml {
    fn load() -> Option<Self> {
        unsafe {
            let library = LoadLibraryW(w!("nvml.dll")).ok()?;
            let init: unsafe extern "C" fn() -> i32 =
                mem::transmute(address(library, s!("nvmlInit_v2"))?);
            let by_index: unsafe extern "C" fn(u32, *mut *mut c_void) -> i32 =
                mem::transmute(address(library, s!("nvmlDeviceGetHandleByIndex_v2"))?);
            let utilization = address(library, s!("nvmlDeviceGetUtilizationRates"))?;
            let temperature = address(library, s!("nvmlDeviceGetTemperature"))?;
            let memory = address(library, s!("nvmlDeviceGetMemoryInfo"))?;
            let mut device = std::ptr::null_mut();
            if init() != 0 || by_index(0, &mut device) != 0 {
                return None;
            }
            Some(Self {
                device,
                utilization: mem::transmute::<Address, _>(utilization),
                temperature: mem::transmute::<Address, _>(temperature),
                memory: mem::transmute::<Address, _>(memory),
            })
        }
    }

    fn read(&self) -> Option<Gpu> {
        let (mut load, mut temperature, mut memory) = ([0; 2], 0, [0; 3]);
        let ok = unsafe {
            (self.utilization)(self.device, &mut load) == 0
                && (self.temperature)(self.device, 0, &mut temperature) == 0
                && (self.memory)(self.device, &mut memory) == 0
        };
        ok.then_some(Gpu {
            load: load[0] as f32 / 100.0,
            memory: memory[2] as f32 / memory[0].max(1) as f32,
            temperature,
        })
    }
}

type Address = unsafe extern "system" fn() -> isize;

unsafe fn address(library: HMODULE, name: PCSTR) -> Option<Address> {
    unsafe { GetProcAddress(library, name) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_are_plausible() {
        let mut monitor = Monitor::new();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let stats = monitor.read();
        assert!((0.0..=1.0).contains(&stats.cpu), "{stats:?}");
        assert!(stats.memory > 0.01 && stats.memory <= 1.0, "{stats:?}");
        assert!(stats.download < 1e10 && stats.upload < 1e10, "{stats:?}");
        assert!(
            stats.gpu.is_none_or(|g| (0.0..=1.0).contains(&g.memory)),
            "{stats:?}"
        );
        let time = now();
        assert!(time.hour < 24 && (1..=12).contains(&time.month));
        assert!(idle() < Duration::from_secs(60 * 60 * 24 * 40));
    }
}
