use super::{Kind, Snapshot};
use std::fs;

pub(super) fn clock() -> Option<[u16; 6]> {
    // SAFETY: localtime_r writes to the provided stack object. It returns
    // null on conversion failure and does not use a shared static buffer.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut time = std::mem::MaybeUninit::uninit();
        if libc::localtime_r(&now, time.as_mut_ptr()).is_null() {
            return None;
        }
        let t = time.assume_init();
        Some(
            [
                t.tm_year + 1900,
                t.tm_mon + 1,
                t.tm_mday,
                t.tm_hour,
                t.tm_min,
                t.tm_sec,
            ]
            .map(|n| n as u16),
        )
    }
}
#[derive(Default)]
pub(super) struct Monitor {
    previous: Option<(u64, u64)>,
}
impl Monitor {
    pub fn sample(&mut self, need: impl Fn(Kind) -> bool) -> Snapshot {
        let mut data = Snapshot::default();
        if need(Kind::CpuLoad) {
            data.cpu = fs::read_to_string("/proc/stat")
                .ok()
                .and_then(|s| times(&s))
                .and_then(|pair| super::cpu(&mut self.previous, pair));
        }
        if need(Kind::Ram) {
            data.ram = fs::read_to_string("/proc/meminfo")
                .ok()
                .and_then(|s| memory(&s));
        }
        if need(Kind::CpuTemp) || need(Kind::GpuLoad) || need(Kind::GpuTemp) {
            sensors(&mut data);
        }
        if need(Kind::Track) {
            track(&mut data);
        }
        data
    }
}
fn times(s: &str) -> Option<(u64, u64)> {
    let mut fields = s.lines().next()?.split_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    // Guest time is already counted in user time.
    let values = fields
        .take(8)
        .map(|a| a.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    let total = values.iter().try_fold(0u64, |sum, n| sum.checked_add(*n))?;
    Some((
        values
            .get(3)?
            .checked_add(values.get(4).copied().unwrap_or_default())?,
        total,
    ))
}
fn memory(s: &str) -> Option<f64> {
    let value = |name: &str| {
        s.lines()
            .find_map(|l| l.strip_prefix(name))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()
    };
    let total = value("MemTotal:")?;
    let used = total.checked_sub(value("MemAvailable:")?)?;
    (total > 0).then(|| 100. * used as f64 / total as f64)
}
fn sensors(data: &mut Snapshot) {
    let Ok(chips) = fs::read_dir("/sys/class/hwmon") else {
        return;
    };
    for chip in chips.flatten() {
        let dir = chip.path();
        let name = fs::read_to_string(dir.join("name")).unwrap_or_default();
        let read = |file: &str| {
            fs::read_to_string(dir.join(file))
                .ok()?
                .trim()
                .parse::<f64>()
                .ok()
        };
        let degrees = || {
            read("temp1_input")
                .map(|n| n / 1000.)
                .filter(|n| (-50.0..=160.).contains(n))
        };
        match name.trim() {
            "coretemp" | "k10temp" | "zenpower" | "cpu_thermal" => {
                if data.cpu_temp.is_none() {
                    data.cpu_temp = degrees();
                }
            }
            "amdgpu" | "nouveau" | "i915" | "xe" => {
                if data.gpu_temp.is_none() {
                    data.gpu_temp = degrees();
                }
                if data.gpu.is_none() {
                    data.gpu = read("device/gpu_busy_percent").filter(|n| (0.0..=100.).contains(n));
                }
            }
            _ => {}
        }
    }
}
fn track(data: &mut Snapshot) -> Option<()> {
    use std::process::{Command, Stdio};
    // A fixed query to the optional desktop MPRIS client, without a shell.
    let mut child = Command::new("/usr/bin/playerctl")
        .args([
            "metadata",
            "--format",
            "{{status}}\t{{position}}\t{{mpris:length}}\t{{artist}}\t{{title}}",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let end = std::time::Instant::now() + std::time::Duration::from_millis(500);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < end => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let answer = child.wait_with_output().ok()?;
    if !answer.status.success() {
        return None;
    }
    let line = std::str::from_utf8(&answer.stdout)
        .ok()?
        .trim_end()
        .strip_prefix("Playing\t")?;
    let mut fields = line.splitn(4, '\t');
    let seconds = |s: &str| s.parse::<u64>().ok().map(|n| n as f64 / 1e6);
    let pos = seconds(fields.next()?);
    let length = seconds(fields.next()?);
    let artist = fields.next()?;
    let title = fields.next()?;
    data.song(title, artist, pos, length);
    Some(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn procfs_fields_use_available_memory_and_do_not_double_count_guests() {
        assert_eq!(super::times("cpu  10 5 1 40 4 2 3 2 9 2"), Some((44, 67)));
        assert_eq!(
            super::memory("MemTotal: 400 kB\nMemFree: 80 kB\nMemAvailable: 100 kB"),
            Some(75.)
        );
    }
}
