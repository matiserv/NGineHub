//! Read-only optional monitors. Read individual numeric fields with bounded
//! offsets. Never copy the process path in an RTSS application entry.
use super::Snapshot;
use ::windows::{
    Win32::{
        Foundation::CloseHandle,
        System::{
            Memory::{
                FILE_MAP_READ, MEM_COMMIT, MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS,
                MapViewOfFile, OpenFileMappingW, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
                UnmapViewOfFile, VirtualQuery,
            },
            SystemInformation::GetTickCount,
        },
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
    core::w,
};

struct View(MEMORY_MAPPED_VIEW_ADDRESS, usize);
impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.0);
        }
    }
}
impl View {
    fn open(name: ::windows::core::PCWSTR, len: usize) -> Option<Self> {
        if !(20..=64 * 1024 * 1024).contains(&len) {
            return None;
        }
        unsafe {
            let handle = OpenFileMappingW(FILE_MAP_READ.0, false, name).ok()?;
            let address = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, len);
            let _ = CloseHandle(handle);
            if address.Value.is_null() {
                return None;
            }
            let view = Self(address, len);
            // A successful mapping can still contain uncommitted pages.
            let mut cursor = address.Value as usize;
            let end = cursor.checked_add(len)?;
            while cursor < end {
                let mut info = MEMORY_BASIC_INFORMATION::default();
                if VirtualQuery(
                    Some(cursor as *const _),
                    &mut info,
                    size_of::<MEMORY_BASIC_INFORMATION>(),
                ) != size_of::<MEMORY_BASIC_INFORMATION>()
                    || !readable(&info)
                {
                    return None;
                }
                cursor = (info.BaseAddress as usize)
                    .checked_add(info.RegionSize)
                    .filter(|n| *n > cursor)?;
            }
            Some(view)
        }
    }
    fn bytes<const N: usize>(&self, i: usize) -> Option<[u8; N]> {
        if i.checked_add(N)? > self.1 {
            return None;
        }
        // SAFETY: this read-only view covers committed, readable pages. Read
        // individual bytes since the producer may change packed values.
        Some(std::array::from_fn(|j| unsafe {
            self.0.Value.cast::<u8>().add(i + j).read_volatile()
        }))
    }
    fn number(&self, i: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(i)?))
    }
}
fn readable(info: &MEMORY_BASIC_INFORMATION) -> bool {
    info.State == MEM_COMMIT
        && matches!(
            info.Protect,
            PAGE_READONLY | PAGE_READWRITE | PAGE_WRITECOPY
        )
}

fn hwinfo_header(bytes: [u8; 8]) -> bool {
    &bytes[..4] == b"HWiS" && matches!(bytes[4..], [1 | 2, 0, 0, 0])
}
fn extent(start: u32, stride: u32, count: u32, minimum: u32) -> Option<usize> {
    if start < 20 || stride < minimum || !(1..=16_384).contains(&count) {
        return None;
    }
    Some(start.checked_add(stride.checked_mul(count)?)? as usize)
}

fn foreground() -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
    }
    pid
}

pub(super) fn fps() -> Option<f64> {
    foreground_samples(foreground(), None).map(|(value, _, _)| value)
}

type FrameSamples = (f64, u32, Option<(u32, Vec<f64>)>);

/// Scope the shared RTSS reading to the requested foreground process. The
/// measurement end tick lets the graph ignore repeats of the same sample.
pub(crate) fn foreground_samples(pid: u32, previous: Option<u32>) -> Option<FrameSamples> {
    if pid == 0 || pid != foreground() {
        return None;
    }
    let name = w!("RTSSSharedMemoryV2");
    let header = View::open(name, 20)?;
    if header.number(0)? != 0x52545353 || header.number(4)? >> 16 != 2 {
        return None;
    }
    let (stride, start, count) = (header.number(8)?, header.number(12)?, header.number(16)?);
    let data = View::open(name, extent(start, stride, count, 280)?)?;
    let entries = (0..count).map(|i| (start + i * stride) as usize);
    let (value, tick, at) = rtss_entry(pid, entries, |at| data.number(at), unsafe {
        GetTickCount()
    })?;
    let ring = rtss_ring(header.number(4)?, stride, previous, |offset| {
        data.number(at + offset)
    });
    (foreground() == pid && data.number(at)? == pid && data.number(at + 272)? == tick)
        .then_some((value, tick, ring))
}

/// RTSSSharedMemory.h v2.5 added a circular buffer of frame durations in µs.
/// Begin at the current cursor. Never import frames predating the session.
fn rtss_ring(
    version: u32,
    stride: u32,
    previous: Option<u32>,
    mut read: impl FnMut(usize) -> Option<u32>,
) -> Option<(u32, Vec<f64>)> {
    const TIMES: usize = 924;
    const COUNT: u32 = 1024;
    const POSITION: usize = TIMES + COUNT as usize * 4;
    if !(0x20005..0x30000).contains(&version) || stride < (POSITION + 4) as u32 {
        return None;
    }
    let end = read(POSITION)?;
    let mut times = vec![];
    if let Some(start) = previous {
        let n = if end < start && start < COUNT {
            COUNT - start + end
        } else {
            end.wrapping_sub(start)
        };
        if n > COUNT {
            return None;
        }
        for i in 0..n {
            let us = read(TIMES + (start.wrapping_add(i) % COUNT) as usize * 4)?;
            if !(100..=60_000_000).contains(&us) {
                return None;
            }
            times.push(f64::from(us) / 1000.);
        }
    }
    (read(POSITION)? == end).then_some((end, times))
}

fn rtss_entry(
    pid: u32,
    entries: impl Iterator<Item = usize>,
    mut read: impl FnMut(usize) -> Option<u32>,
    now: u32,
) -> Option<(f64, u32, usize)> {
    for at in entries {
        if read(at)? == pid {
            let (a, b, frames) = (read(at + 268)?, read(at + 272)?, read(at + 276)?);
            if read(at)? != pid || read(at + 272)? != b {
                return None;
            }
            return Some((rate(a, b, frames, now)?, b, at));
        }
    }
    None
}

fn rate(a: u32, b: u32, frames: u32, now: u32) -> Option<f64> {
    let dt = b.wrapping_sub(a);
    if !(20..=10_000).contains(&dt)
        || u128::from(now.wrapping_sub(b)) >= crate::telemetry::FRESH.as_millis()
    {
        return None;
    }
    let result = frames as f64 * 1000. / dt as f64;
    (0.0..=10_000.).contains(&result).then_some(result)
}

pub(super) fn sensors(out: &mut Snapshot) -> Option<()> {
    let name = w!(r"Global\HWiNFO_SENS_SM2");
    let header = View::open(name, 44)?;
    if !hwinfo_header(header.bytes(0)?) {
        return None;
    }
    let sampled = u64::from_le_bytes(header.bytes(12)?);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    if now.checked_sub(sampled)? >= crate::telemetry::FRESH.as_secs() {
        return None;
    }
    let (start, stride, count) = (header.number(32)?, header.number(36)?, header.number(40)?);
    let data = View::open(name, extent(start, stride, count, 292)?)?;
    for i in 0..count {
        let at = (start + i * stride) as usize;
        let kind = data.number(at)?;
        if !matches!(kind, 1 | 7) {
            continue;
        }
        let label = data.bytes::<128>(at + 12)?;
        let label = &label[..label.iter().position(|&b| b == 0).unwrap_or(label.len())];
        let value = f64::from_le_bytes(data.bytes(at + 284)?);
        let unit = data.bytes::<16>(at + 268)?;
        let Some(value) = convert(kind, &unit, value) else {
            continue;
        };
        if let Ok(label) = std::str::from_utf8(label) {
            sensor(out, kind, label, value);
        }
    }
    Some(())
}
fn convert(kind: u32, unit: &[u8], value: f64) -> Option<f64> {
    let unit = &unit[..unit.iter().position(|&b| b == 0).unwrap_or(unit.len())];
    match (kind, *unit.last()?) {
        (1, b'C') | (7, b'%') => Some(value),
        (1, b'F') => Some((value - 32.) * 5. / 9.),
        _ => None,
    }
}
fn sensor(out: &mut Snapshot, kind: u32, label: &str, value: f64) {
    if kind == 1 && (-50.0..=160.).contains(&value) {
        match label {
            "CPU Package" | "CPU (Tctl/Tdie)" | "CPU Die (average)" => {
                out.cpu_temp.get_or_insert(value);
            }
            "GPU Temperature" | "GPU Core Temperature" => {
                out.gpu_temp.get_or_insert(value);
            }
            _ => {}
        }
    }
    if kind == 7
        && matches!(label, "GPU Core Load" | "GPU Utilization")
        && (0.0..=100.).contains(&value)
    {
        out.gpu.get_or_insert(value);
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn hwinfo_signature_and_memory_permissions_are_checked_before_reading() {
        assert!(super::hwinfo_header([0x48, 0x57, 0x69, 0x53, 2, 0, 0, 0]));
        assert!(!super::hwinfo_header(*b"SiWH\x02\0\0\0"));
        let mut info = super::MEMORY_BASIC_INFORMATION {
            Protect: super::PAGE_READONLY,
            ..Default::default()
        };
        assert!(!super::readable(&info));
        info.State = super::MEM_COMMIT;
        assert!(super::readable(&info));
        info.Protect = ::windows::Win32::System::Memory::PAGE_GUARD | super::PAGE_READONLY;
        assert!(!super::readable(&info));
    }
    use super::*;
    #[test]
    fn only_a_stable_rtss_frame_buffer_produces_individual_durations() {
        let read = |offset| match offset {
            5020 => Some(1),
            5016 => Some(20000),
            924 => Some(5000),
            _ => None,
        };
        assert_eq!(rtss_ring(0x20005, 5024, None, read), Some((1, vec![])));
        assert_eq!(
            rtss_ring(0x20005, 5024, Some(1023), read),
            Some((1, vec![20., 5.]))
        );
        assert_eq!(rtss_ring(0x20005, 5024, Some(1), read), Some((1, vec![])));
        assert!(rtss_ring(0x20004, 5024, None, read).is_none());
        assert!(rtss_ring(0x20005, 5000, None, read).is_none());
        let mut next = 0u32;
        assert!(
            rtss_ring(0x20005, 5024, None, |_| {
                next += 1;
                Some(next)
            })
            .is_none()
        );
    }

    #[test]
    fn rtss_selects_the_exact_process_and_rejects_replaced_entries() {
        let entries = [20, 320];
        let read = |offset| match offset {
            20 => Some(1),
            320 => Some(2),
            588 => Some(100),
            592 => Some(1100),
            596 => Some(144),
            _ => None,
        };
        assert_eq!(
            rtss_entry(2, entries.into_iter(), read, 1200),
            Some((144., 1100, 320))
        );
        assert_eq!(rtss_entry(3, entries.into_iter(), read, 1200), None);
        assert_eq!(rtss_entry(2, entries.into_iter(), read, 7000), None);
        for changed in [320, 592] {
            let mut first = true;
            let torn = |offset| {
                if offset == changed && !std::mem::take(&mut first) {
                    return Some(7);
                }
                read(offset)
            };
            assert_eq!(rtss_entry(2, entries.into_iter(), torn, 1200), None);
        }
    }

    #[test]
    fn only_fresh_rates_are_used_including_tick_rollover() {
        assert_eq!(rate(100, 1100, 144, 1200), Some(144.));
        assert_eq!(rate(u32::MAX - 499, 500, 60, 510), Some(60.));
        assert_eq!(rate(100, 1100, 144, 9000), None);
        assert_eq!(rate(10, 10, 5, 10), None);
        assert!(extent(200, u32::MAX, 4, 280).is_none());
    }
    #[test]
    fn distinguish_temperature_load_and_unrelated_thermal_limits() {
        assert_eq!(convert(1, b"\xb0F\0", 122.), Some(50.));
        assert_eq!(convert(7, b"MHz\0", 46.), None);
        let mut data = Snapshot::default();
        sensor(&mut data, 1, "CPU Package", 57.);
        sensor(&mut data, 1, "GPU Thermal Limit", 92.);
        sensor(&mut data, 7, "GPU Core Load", 38.);
        sensor(&mut data, 1, "GPU Temperature", f64::NAN);
        assert_eq!(
            (data.cpu_temp, data.gpu, data.gpu_temp),
            (Some(57.), Some(38.), None)
        );
    }
}
