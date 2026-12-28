//! To, co silnik wie o komputerze: czas, obciążenie, program na wierzchu.

use std::mem;
use std::time::{Duration, Instant};

use ngine_core::telemetry::{Metric, Snapshot};
use steelngine_core::oled::{Gpu, Stats, Time};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_ROW2};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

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
    /// Bajty pobrane i wysłane przy poprzednim odczycie.
    traffic: Option<(u64, u64, Instant)>,
}

impl Monitor {
    pub fn new() -> Self {
        Self { traffic: network() }
    }

    pub fn read(&mut self, gpu: bool) -> Option<(Stats, Instant)> {
        const ALL: [Metric; 4] = [
            Metric::CpuLoad,
            Metric::Ram,
            Metric::GpuLoad,
            Metric::GpuTemp,
        ];
        let wanted = if gpu { &ALL[..] } else { &ALL[..2] };
        let data = Snapshot::sample(wanted.iter().copied());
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
        legacy(&data, speed)
    }
}

/// Zapis OLED przechowuje ułamki, wspólne pomiary są procentami. Nie
/// odświeżamy znacznika czasu, gdy silnik widzi tę samą próbkę drugi raz.
fn legacy(data: &Snapshot, (download, upload): (f32, f32)) -> Option<(Stats, Instant)> {
    let fraction = |value: Option<f64>| {
        value
            .filter(|v| (0.0..=100.0).contains(v))
            .map(|v| (v / 100.) as f32)
    };
    let gpu = || {
        Some(Gpu {
            load: fraction(data.gpu)?,
            memory: fraction(data.gpu_memory)?,
            temperature: data.gpu_temp.filter(|v| v.is_finite() && *v >= 0.)?.round() as u32,
        })
    };
    let stats = Stats {
        cpu: fraction(data.cpu)?,
        memory: fraction(data.ram)?,
        gpu: gpu(),
        download,
        upload,
    };
    Some((stats, data.sampled?))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_sample_is_not_idle_cpu() {
        let mut data = Snapshot::default();
        assert_eq!(legacy(&data, (0., 0.)), None);
        let at = Instant::now();
        data.sampled = Some(at);
        data.ram = Some(25.);
        assert_eq!(legacy(&data, (0., 0.)), None);
        data.cpu = Some(0.);
        data.gpu = Some(10.);
        data.gpu_temp = Some(68.);
        let (stats, measured) = legacy(&data, (45., 20.)).unwrap();
        assert_eq!(measured, at);
        assert_eq!(stats.cpu, 0.);
        assert_eq!(stats.memory, 0.25);
        assert_eq!(stats.gpu, None);
        data.gpu_memory = Some(75.);
        let (stats, _) = legacy(&data, (45., 20.)).unwrap();
        assert_eq!(
            stats.gpu,
            Some(Gpu {
                load: 0.1,
                memory: 0.75,
                temperature: 68
            })
        );
        assert_eq!((stats.download, stats.upload), (45., 20.));
    }

    #[test]
    fn readings_are_plausible() {
        let mut monitor = Monitor::new();
        // Wątek próbkowania rozpoczyna pracę dopiero po pierwszym żądaniu.
        let deadline = Instant::now() + Duration::from_secs(8);
        let (stats, measured) = loop {
            if let Some(data) = monitor.read(true) {
                break data;
            }
            assert!(Instant::now() < deadline, "no CPU/RAM measurement");
            std::thread::sleep(Duration::from_millis(100));
        };
        assert!(measured.elapsed() < Duration::from_secs(5));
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
