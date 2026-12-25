//! Rozpoznanie producenta zgłoszonego przez VBIOS i jednorazowy odczyt sterownika.
//! Zapytania nie ustawiają zegarów, mocy, wentylatorów ani koloru.

use ngine_core::openrgb::Controller;

const GPU: u32 = 2; // OpenRGB DeviceType::GPU
const QUERY: &str = "--query-gpu=pci.sub_device_id,pci.bus_id,temperature.gpu,utilization.gpu,fan.speed,power.draw,memory.used,memory.total,name";
const MAX_OUTPUT: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Gpu {
    /// Kod z PCI SUBSYS. Zmieniony BIOS może wskazywać inną markę niż na karcie.
    pub vendor: &'static str,
    pub name: String,
    pub pci_bus_id: String,
    pub temperature_c: Option<u16>,
    pub utilization_percent: Option<u8>,
    pub fan_percent: Option<u8>,
    pub power_w: Option<f32>,
    pub memory_used_mib: Option<u32>,
    pub memory_total_mib: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetectError {
    Unavailable,
    Timeout,
    Failed,
    InvalidOutput,
}

/// Identyfikator OpenRGB jest niezależny od telemetrii. Sama obecność
/// obsługiwanej karty w komputerze nie uprawnia do zmiany koloru innej.
pub fn matches(controller: &Controller) -> bool {
    if controller.kind != GPU || controller.leds == 0 || controller.name.trim().is_empty() {
        return false;
    }
    let vendor = controller.vendor.trim();
    let first_word = |text: &str| {
        text.split(|c: char| !c.is_alphanumeric())
            .find(|word| !word.is_empty())
            .and_then(|word| {
                ["Gainward", "Palit"]
                    .into_iter()
                    .find(|brand| word.eq_ignore_ascii_case(brand))
            })
    };
    // Sterownik PalitGPUv2 w OpenRGB podaje „Palit” również dla Gainward
    // i PNY. Z tego powodu wymagamy nazwy jednej z obsługiwanych marek.
    first_word(&controller.name).is_some()
        && (first_word(vendor).is_some()
            || vendor.is_empty()
            || vendor.eq_ignore_ascii_case("NVIDIA"))
}

/// Wywoływać poza wątkiem interfejsu. Brak kart obu firm to poprawna, pusta lista.
pub fn detect() -> Result<Vec<Gpu>, DetectError> {
    let bytes = query()?;
    let text = std::str::from_utf8(&bytes).map_err(|_| DetectError::InvalidOutput)?;
    parse(text)
}

#[cfg(windows)]
fn query() -> Result<Vec<u8>, DetectError> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let path = nvidia_smi().ok_or(DetectError::Unavailable)?;
    let mut child = Command::new(path)
        .args([QUERY, "--format=csv,noheader,nounits"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| DetectError::Failed)?;

    // Opróżniamy potok podczas pracy narzędzia. Czekanie najpierw na koniec
    // procesu mogłoby go zablokować przy wielu kartach.
    let stdout = child
        .stdout
        .take()
        .expect("stdout skonfigurowany jako potok");
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout
            .take(MAX_OUTPUT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| DetectError::Failed)?;
        if bytes.len() > MAX_OUTPUT {
            return Err(DetectError::InvalidOutput);
        }
        Ok(bytes)
    });
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(DetectError::Failed),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(40)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(if result.is_err() {
                    DetectError::Failed
                } else {
                    DetectError::Timeout
                });
            }
        }
    }
    reader.join().map_err(|_| DetectError::Failed)?
}

/// Korzystamy z systemowej kopii dostarczonej ze sterownikiem. Nie szukamy
/// narzędzia w katalogu roboczym ani na PATH.
#[cfg(windows)]
fn nvidia_smi() -> Option<std::path::PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    }

    let mut system = [0u16; 260];
    // SAFETY: rozmiar jest liczbą zapisywalnych elementów UTF-16 w buforze.
    let n = unsafe { GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) } as usize;
    if n == 0 || n >= system.len() {
        return None;
    }
    let directory = PathBuf::from(OsString::from_wide(&system[..n]));
    let program = directory.join("nvidia-smi.exe");
    program.is_file().then_some(program)
}

#[cfg(not(windows))]
fn query() -> Result<Vec<u8>, DetectError> {
    Err(DetectError::Unavailable)
}

fn parse(text: &str) -> Result<Vec<Gpu>, DetectError> {
    let mut devices = Vec::new();
    let mut valid = false;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        // Nazwa na końcu może zawierać przecinek. Starsze sterowniki potrafią
        // też wypisać osobny wiersz ostrzeżenia przed właściwymi wynikami.
        let mut fields = line.splitn(9, ',').map(str::trim);
        let [
            Some(subsystem),
            Some(bus),
            Some(temp),
            Some(load),
            Some(fan),
            Some(power),
            Some(used),
            Some(total),
            Some(name),
        ] = std::array::from_fn(|_| fields.next())
        else {
            continue;
        };
        let subsystem = subsystem
            .strip_prefix("0x")
            .or_else(|| subsystem.strip_prefix("0X"))
            .unwrap_or(subsystem);
        let Ok(value) = u32::from_str_radix(subsystem, 16) else {
            continue;
        };
        let name = name.trim_matches('"').trim();
        if subsystem.len() != 8
            || !subsystem.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !valid_bus(bus)
            || name.is_empty()
            || name.chars().any(char::is_control)
        {
            continue;
        }
        valid = true;
        // SUBSYS_ssssvvvv: dolne 16 bitów wskazuje zgłoszonego producenta.
        let vendor = match value as u16 {
            0x10b0 => "Gainward",
            0x1569 => "Palit",
            _ => continue,
        };
        if devices
            .iter()
            .any(|gpu: &Gpu| gpu.pci_bus_id.eq_ignore_ascii_case(bus))
        {
            return Err(DetectError::InvalidOutput);
        }
        let scalar = |field: &str| {
            field
                .parse::<f32>()
                .ok()
                .filter(|x| x.is_finite() && *x >= 0.0)
        };
        let percent = |field| {
            scalar(field)
                .filter(|x| *x <= 100.0)
                .map(|x| x.round() as u8)
        };
        devices.push(Gpu {
            vendor,
            name: name.into(),
            pci_bus_id: bus.into(),
            temperature_c: scalar(temp)
                .filter(|x| *x <= 200.0)
                .map(|x| x.round() as u16),
            utilization_percent: percent(load),
            fan_percent: percent(fan),
            power_w: scalar(power),
            memory_used_mib: used.parse().ok(),
            memory_total_mib: total.parse().ok(),
        });
    }
    if !valid && !text.trim().is_empty() {
        return Err(DetectError::InvalidOutput);
    }
    Ok(devices)
}

fn valid_bus(bus: &str) -> bool {
    let Some((domain, rest)) = bus.split_once(':') else {
        return false;
    };
    let Some((bus, rest)) = rest.split_once(':') else {
        return false;
    };
    let Some((device, function)) = rest.split_once('.') else {
        return false;
    };
    let hex = |s: &str| s.bytes().all(|b| b.is_ascii_hexdigit());
    matches!(domain.len(), 4 | 8)
        && hex(domain)
        && bus.len() == 2
        && hex(bus)
        && device.len() == 2
        && hex(device)
        && u8::from_str_radix(device, 16).is_ok_and(|id| id <= 31)
        && function.len() == 1
        && matches!(function.as_bytes()[0], b'0'..=b'7')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_boards_separate_and_ignores_other_nvidia_partners() {
        let rows = "0x146B10B0, 00000000:01:00.0, 31.52, 4, 30, 39.07, 3687, 8192, NVIDIA GeForce RTX 3070\r\n\
                    0xF3201569, 00000000:07:00.0, 32.42, 0, N/A, 19.3, 812, 16303, NVIDIA GeForce RTX 5070 Ti\r\n\
                    0x10B01458, 00000000:09:00.0, 34, 3, 12, 24.9, 12, 16303, NVIDIA GeForce RTX 5070 Ti";
        let cards = parse(rows).unwrap();
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].vendor, "Gainward");
        assert_eq!(cards[0].temperature_c, Some(32));
        assert_eq!(cards[1].vendor, "Palit");
        assert_eq!(cards[1].utilization_percent, Some(0));
        assert_eq!(cards[1].fan_percent, None);
        assert_eq!(cards[1].memory_total_mib, Some(16303));
    }

    #[test]
    fn missing_metrics_are_not_zero_and_an_invalid_row_is_not_a_board() {
        let row = "0x146b10b0, 0000:01:00.0, N/A, 105, -2, NaN, N/A, 8192, NVIDIA GPU";
        let cards = parse(row).unwrap();
        assert_eq!(cards[0].temperature_c, None);
        assert_eq!(cards[0].utilization_percent, None);
        assert_eq!(cards[0].power_w, None);
        assert_eq!(cards[0].memory_used_mib, None);
        assert_eq!(parse("N/A"), Err(DetectError::InvalidOutput));
        for bad in ["0000.01:00.0", "0000:01:20.0", "0000:01:00.8"] {
            assert_eq!(
                parse(&row.replace("0000:01:00.0", bad)),
                Err(DetectError::InvalidOutput)
            );
        }
        assert_eq!(
            parse(&row.replace("146b10b0", "10b0")),
            Err(DetectError::InvalidOutput)
        );
        assert_eq!(
            parse(&format!("{row}\n{row}")),
            Err(DetectError::InvalidOutput)
        );
        assert!(parse(&row.replace("10b0", "10de")).unwrap().is_empty());
    }

    #[test]
    fn lighting_needs_a_gpu_with_leds_and_a_clear_brand() {
        let mut controller = Controller {
            vendor: "Gainward".into(),
            name: "Gainward GeForce RTX 3070".into(),
            kind: GPU,
            leds: 3,
            ..Controller::default()
        };
        assert!(matches(&controller));
        controller.vendor = "Palit Microsystems".into();
        assert!(matches(&controller));
        controller.name = "PNY GeForce RTX 3070".into();
        assert!(!matches(&controller));
        controller.name = "RTX 3070".into();
        controller.vendor.clear();
        assert!(!matches(&controller));
        controller.name = "Gainwardish GPU".into();
        assert!(!matches(&controller));
        controller.name = "GAINWARD RTX 3070".into();
        assert!(matches(&controller));
        controller.vendor = "Gigabyte".into();
        assert!(!matches(&controller));
        controller.vendor.clear();
        controller.leds = 0;
        assert!(!matches(&controller));
        controller.leds = 3;
        controller.kind = 0;
        assert!(!matches(&controller));
    }
}
