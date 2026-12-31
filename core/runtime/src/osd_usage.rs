//! Foreground game and whole-system resource usage on Windows.
//! Only the worker touches process handles, PDH and DXGI. One outstanding
//! request per sampler, no late replies after foreground or PID changes.
mod gpu;
use crate::telemetry::{FRESH, Metric, Snapshot};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{FILETIME, HANDLE, WAIT_TIMEOUT},
    System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{
            ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetProcessTimes, OpenProcess,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        },
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Resources {
    /// Physical bytes for the system, private working set for the process.
    pub ram: Option<u64>,
    /// Dedicated bytes on the same adapter for both scopes.
    pub vram: Option<u64>,
    /// Percent of all logical processors.
    pub cpu: Option<f64>,
    /// Busiest engine in percent.
    pub gpu: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub pc: Resources,
    pub game: Resources,
    pub total_ram: Option<u64>,
    pub total_vram: Option<u64>,
    pub sampled: Option<Instant>,
}

#[derive(Default)]
pub struct Sampler(Option<Reader>);

struct Reader {
    pid: u32,
    request: mpsc::SyncSender<()>,
    reply: mpsc::Receiver<Usage>,
    latest: Usage,
    next: Instant,
}

impl Sampler {
    /// Non-blocking. Only call while visible. Drop or pass PID zero on
    /// deactivation so the process, PDH query and telemetry demand are freed.
    pub fn sample(&mut self, pid: u32) -> Usage {
        if pid == 0 || self.0.as_ref().is_none_or(|r| r.pid != pid) {
            self.0 = None;
            if pid != 0 {
                self.0 = Reader::open(pid);
            }
        }
        let Some(reader) = self.0.as_mut() else {
            return Usage::default();
        };
        while let Ok(usage) = reader.reply.try_recv() {
            reader.latest = usage;
        }
        let now = Instant::now();
        if now >= reader.next {
            let _ = reader.request.try_send(());
            reader.next = now + Duration::from_millis(900);
        }
        if reader
            .latest
            .sampled
            .is_some_and(|at| now.saturating_duration_since(at) < FRESH)
        {
            reader.latest
        } else {
            Usage::default()
        }
    }
}

impl Reader {
    fn open(pid: u32) -> Option<Self> {
        let (request, work) = mpsc::sync_channel(1);
        let (send, reply) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("ngine-osd-usage".into())
            .spawn(move || {
                // Bound expensive driver calls across rapid foreground changes.
                static BUSY: Mutex<()> = Mutex::new(());
                let mut monitor = Monitor::default();
                while work.recv().is_ok() {
                    let Ok(guard) = BUSY.try_lock() else { continue };
                    let data = monitor.read(pid);
                    drop(guard);
                    if send.send(data).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            pid,
            request,
            reply,
            latest: Usage::default(),
            next: Instant::now(),
        })
    }
}

#[derive(Default)]
struct Monitor {
    graphics: gpu::Graphics,
    process: Option<OwnedHandle>,
    last: Option<(Instant, u64)>,
}

impl Monitor {
    fn read(&mut self, pid: u32) -> Usage {
        let mut data = Usage {
            sampled: Some(Instant::now()),
            ..Default::default()
        };
        // GetSystemTimes, used by the shared sampler, covers only the calling
        // group above 64 processors. Use PDH's _Total on those machines.
        // SAFETY: this queries the number of online logical processors.
        let processors = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
        if (1..=64).contains(&processors) {
            data.pc.cpu = Snapshot::sample([Metric::CpuLoad]).cpu;
        }
        let mut ram = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: the length includes all fields of MEMORYSTATUSEX.
        if unsafe { GlobalMemoryStatusEx(&mut ram) }.is_ok() && ram.ullTotalPhys != 0 {
            data.total_ram = Some(ram.ullTotalPhys);
            data.pc.ram = ram.ullTotalPhys.checked_sub(ram.ullAvailPhys);
        }
        if self.process.is_none() {
            // SAFETY: the limited-query handle has one owner. Keeping the
            // original handle prevents attaching an existing session to a
            // different process which happens to receive the same PID.
            self.process = unsafe {
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                    false,
                    pid,
                )
                .ok()
                .map(|h| OwnedHandle::from_raw_handle(h.0))
            };
        }
        let handle = self.process.as_ref().map(|p| HANDLE(p.as_raw_handle()));
        let alive = || {
            handle.is_some_and(|h| {
                // SAFETY: zero-time liveness query on our owned process handle.
                unsafe { WaitForSingleObject(h, 0) == WAIT_TIMEOUT }
            })
        };
        if let Some(h) = handle.filter(|_| alive()) {
            data.game.ram = private_bytes(h);
            let current = process_ticks(h).map(|ticks| (Instant::now(), ticks));
            data.game.cpu = cpu_percent(self.last, current, processors);
            self.last = current;
        }
        self.graphics.read(pid, processors > 64, &mut data);
        if !alive() {
            data.game = Resources::default();
            self.last = None;
        }
        data
    }
}

fn cpu_percent(
    previous: Option<(Instant, u64)>,
    current: Option<(Instant, u64)>,
    processors: u32,
) -> Option<f64> {
    let (a, t0) = previous?;
    let (b, t1) = current?;
    let span = b.checked_duration_since(a)?;
    if span.is_zero() || span >= FRESH || processors == 0 {
        return None;
    }
    let time = t1.checked_sub(t0)? as f64 / 10_000_000.;
    Some((100. * time / (span.as_secs_f64() * f64::from(processors))).min(100.))
}

fn process_ticks(process: HANDLE) -> Option<u64> {
    let (mut kernel, mut user) = (FILETIME::default(), FILETIME::default());
    // SAFETY: GetProcessTimes returns 100 ns units summed across all threads.
    unsafe {
        GetProcessTimes(
            process,
            &mut FILETIME::default(),
            &mut FILETIME::default(),
            &mut kernel,
            &mut user,
        )
        .ok()?
    }
    let ticks = |v: FILETIME| (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime);
    ticks(kernel).checked_add(ticks(user))
}

fn private_bytes(process: HANDLE) -> Option<u64> {
    // Older builds may understand EX but not EX2. Never substitute commit
    // charge (PrivateUsage) for resident physical pages.
    let mut memory = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        PrivateWorkingSetSize: usize::MAX,
        ..Default::default()
    };
    // SAFETY: the documented EX2 structure starts with the base fields.
    unsafe { GetProcessMemoryInfo(process, (&raw mut memory).cast(), memory.cb).ok()? }
    (memory.cb as usize == size_of::<PROCESS_MEMORY_COUNTERS_EX2>()
        && memory.PrivateWorkingSetSize <= memory.WorkingSetSize)
        .then_some(memory.PrivateWorkingSetSize as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_parallel_and_stale_cpu_samples() {
        let t = Instant::now();
        let base = Some((t, 123));
        let next = |ticks: u64| Some((t + Duration::from_secs(1), 123 + ticks));
        assert_eq!(cpu_percent(None, next(0), 16), None);
        assert_eq!(cpu_percent(base, base, 16), None);
        assert_eq!(cpu_percent(base, next(0), 16), Some(0.));
        assert_eq!(cpu_percent(base, next(10_000_000), 16), Some(6.25));
        assert_eq!(cpu_percent(base, next(40_000_000), 16), Some(25.));
        assert_eq!(cpu_percent(base, Some((t + FRESH, 300)), 8), None);
        assert_eq!(
            cpu_percent(base, Some((t + Duration::from_secs(1), 0)), 8),
            None
        );
    }

    #[test]
    #[ignore = "reads operating system performance counters and the test process"]
    fn own_process_only_and_unchanged_timestamps() {
        let pid = std::process::id();
        let mut sampler = Sampler::default();
        let mut last = Usage::default();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            let data = sampler.sample(pid);
            if data.sampled != last.sampled {
                eprintln!("Windows usage {:?}: {data:?}", start.elapsed());
                assert_eq!(sampler.sample(pid), data);
                last = data;
                if last.game.cpu.is_some()
                    && last.pc.cpu.is_some()
                    && start.elapsed() >= Duration::from_secs(2)
                {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            last.pc
                .ram
                .zip(last.total_ram)
                .is_some_and(|(a, b)| a > 0 && a <= b)
        );
        assert!(last.game.ram.is_some_and(|n| n > 0));
        assert!(last.game.cpu.is_some_and(|v| (0. ..=100.).contains(&v)));
        assert_eq!(sampler.sample(0), Usage::default());
    }
}
