//! Read-only optional monitors. Read individual numeric fields with bounded
//! offsets. Never copy the process path in an RTSS application entry.
use super::Snapshot;
use ::windows::{
    Win32::{
        Foundation::CloseHandle,
        System::{
            Memory::{
                FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW,
                UnmapViewOfFile,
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
            (!address.Value.is_null()).then(|| Self(address, len))
        }
    }
    fn bytes<const N: usize>(&self, i: usize) -> Option<[u8; N]> {
        if i.checked_add(N)? > self.1 {
            return None;
        }
        // SAFETY: MapViewOfFile succeeded for this entire interval. Read
        // individual bytes since the producer may change packed values.
        Some(std::array::from_fn(|j| unsafe {
            self.0.Value.cast::<u8>().add(i + j).read_volatile()
        }))
    }
    fn number(&self, i: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(i)?))
    }
}
fn extent(start: u32, stride: u32, count: u32, minimum: u32) -> Option<usize> {
    if start < 20 || stride < minimum || !(1..=16_384).contains(&count) {
        return None;
    }
    Some(start.checked_add(stride.checked_mul(count)?)? as usize)
}

pub(super) fn fps() -> Option<f64> {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
    }
    if pid == 0 {
        return None;
    }
    let name = w!("RTSSSharedMemoryV2");
    let header = View::open(name, 20)?;
    if header.number(0)? != 0x52545353 || header.number(4)? >> 16 != 2 {
        return None;
    }
    let (stride, start, count) = (header.number(8)?, header.number(12)?, header.number(16)?);
    let data = View::open(name, extent(start, stride, count, 280)?)?;
    for i in 0..count {
        let at = (start + i * stride) as usize;
        if data.number(at)? == pid {
            let (a, b, frames) = (
                data.number(at + 268)?,
                data.number(at + 272)?,
                data.number(at + 276)?,
            );
            if data.number(at)? != pid || data.number(at + 272)? != b {
                return None;
            }
            return rate(a, b, frames, unsafe { GetTickCount() });
        }
    }
    None
}

fn rate(a: u32, b: u32, frames: u32, now: u32) -> Option<f64> {
    let dt = b.wrapping_sub(a);
    if !(20..=10_000).contains(&dt) || now.wrapping_sub(b) > 5000 {
        return None;
    }
    let result = frames as f64 * 1000. / dt as f64;
    (0.0..=10_000.).contains(&result).then_some(result)
}

pub(super) fn sensors(out: &mut Snapshot) -> Option<()> {
    let name = w!(r"Global\HWiNFO_SENS_SM2");
    let header = View::open(name, 44)?;
    if header.number(0)? != 0x48576953 || !matches!(header.number(4)?, 1 | 2) {
        return None;
    }
    let sampled = u64::from_le_bytes(header.bytes(12)?);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    if now.abs_diff(sampled) > 30 {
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
    use super::*;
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
