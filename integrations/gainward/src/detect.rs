//! Rozpoznanie producenta zgłoszonego przez VBIOS i jednorazowy odczyt sterownika.
//! Zapytania nie ustawiają zegarów, mocy, wentylatorów ani koloru.

use ngine_core::adapters::{Adapter, adapters};
use ngine_core::openrgb::Controller;

const GPU: u32 = 2; // OpenRGB DeviceType::GPU
const NVIDIA: u32 = 0x10de;
const RTX_5070_TI: u32 = 0x2c05;

/// Kolumny zapytania nvidia-smi. Nazwa karty jest ostatnia, bo może zawierać
/// przecinek.
struct Query {
    argument: &'static str,
    columns: usize,
}

const BASIC_COLUMNS: usize = 9;
const BASIC: Query = Query {
    argument: "--query-gpu=pci.device_id,pci.sub_device_id,pci.bus_id,temperature.gpu,utilization.gpu,fan.speed,power.draw,memory.used,memory.total,name",
    columns: BASIC_COLUMNS + 1,
};
/// nvidia-smi odrzuca całe zapytanie z nieznaną kolumną, więc starszy
/// sterownik dostaje po błędzie krótszą wersję.
const FULL: Query = Query {
    argument: "--query-gpu=pci.device_id,pci.sub_device_id,pci.bus_id,temperature.gpu,utilization.gpu,fan.speed,power.draw,memory.used,memory.total,temperature.memory,power.limit,clocks.current.graphics,clocks.current.memory,clocks_throttle_reasons.sw_power_cap,clocks_throttle_reasons.sw_thermal_slowdown,clocks_throttle_reasons.hw_thermal_slowdown,clocks_throttle_reasons.hw_power_brake_slowdown,name",
    columns: BASIC_COLUMNS + 9,
};
const MAX_OUTPUT: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Gpu {
    /// Kod z PCI SUBSYS. Zmieniony BIOS może wskazywać inną markę niż na karcie.
    pub vendor: &'static str,
    pub adapter: Adapter,
    pub pci_bus_id: Option<String>,
    pub temperature_c: Option<u16>,
    pub utilization_percent: Option<u8>,
    pub fan_percent: Option<u8>,
    pub power_w: Option<f32>,
    pub memory_used_mib: Option<u32>,
    pub memory_total_mib: Option<u32>,
    /// Większość kart GeForce nie podaje tej temperatury.
    pub memory_temperature_c: Option<u16>,
    pub power_limit_w: Option<f32>,
    pub core_clock_mhz: Option<u32>,
    pub memory_clock_mhz: Option<u32>,
    /// Co właśnie obniża zegary. Pusta lista to normalna praca.
    pub limited_by: Vec<Limit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Power,
    Heat,
    /// Zewnętrzny sygnał, np. z zasilacza.
    PowerSupply,
}

impl Gpu {
    pub(super) fn from_adapter(adapter: Adapter) -> Option<Self> {
        if adapter.vendor != NVIDIA {
            return None;
        }
        let vendor = match adapter.subsystem_vendor() {
            0x10b0 => "Gainward",
            0x1569 => "Palit",
            _ => return None,
        };
        Some(Self {
            vendor,
            adapter,
            pci_bus_id: None,
            temperature_c: None,
            utilization_percent: None,
            fan_percent: None,
            power_w: None,
            memory_used_mib: None,
            memory_total_mib: None,
            memory_temperature_c: None,
            power_limit_w: None,
            core_clock_mhz: None,
            memory_clock_mhz: None,
            limited_by: Vec::new(),
        })
    }

    /// Nazwa profilu zgłaszanego przez VBIOS według tabeli PCI OpenRGB.
    /// Ten sam SUBSYS bywa używany przez różne układy, np. 5070 Ti i 5080.
    /// Etykieta nie służy do wybierania kontrolera ani protokołu RGB.
    pub fn bios_profile(&self) -> &'static str {
        match (self.adapter.device, self.adapter.subsystem) {
            (RTX_5070_TI, 0xf320_1569) => "Palit GameRock",
            (RTX_5070_TI, 0xf322_1569) => "Palit GamingPro",
            (RTX_5070_TI, 0xf332_1569) => "Palit GamingPro-S",
            (RTX_5070_TI, 0xf323_10b0) => "Gainward Phoenix",
            (RTX_5070_TI, 0xf333_10b0) => "Gainward Phoenix-S",
            _ => self.vendor,
        }
    }

    /// Kolumny, których nie ma w zapytaniu `BASIC`.
    fn add_details(&mut self, fields: &[&str]) {
        let [
            memory_temperature,
            limit,
            core,
            memory,
            power,
            heat,
            hot_chip,
            supply,
        ] = fields
        else {
            return;
        };
        self.memory_temperature_c = temperature(memory_temperature);
        self.power_limit_w = scalar(limit);
        self.core_clock_mhz = core.parse().ok();
        self.memory_clock_mhz = memory.parse().ok();
        let active = |field: &str| field == "Active";
        for (on, reason) in [
            (active(power), Limit::Power),
            (active(heat) || active(hot_chip), Limit::Heat),
            (active(supply), Limit::PowerSupply),
        ] {
            if on {
                self.limited_by.push(reason);
            }
        }
    }

    pub fn palit_5070_ti(&self) -> bool {
        self.adapter.device == RTX_5070_TI && self.vendor == "Palit"
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetectError {
    Unavailable,
    Timeout,
    Failed,
    InvalidOutput,
}

/// Karty Palit, które sterownik PalitGPUv2 zgłasza pod nazwą układu.
/// https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/PalitGPUController/PalitGPUControllerDetect.cpp
const NVIDIA_NAMED_PALIT: [&str; 2] = [
    "NVIDIA GeForce RTX 2060 SUPER",
    "NVIDIA GeForce RTX 2080 SUPER",
];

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
    if vendor == "Palit" && NVIDIA_NAMED_PALIT.contains(&controller.name.as_str()) {
        return true;
    }
    first_word(&controller.name).is_some()
        && (first_word(vendor).is_some()
            || vendor.is_empty()
            || vendor.eq_ignore_ascii_case("NVIDIA"))
}

/// Wywoływać poza wątkiem interfejsu. Brak kart obu firm to poprawna, pusta lista.
pub fn detect() -> Result<Vec<Gpu>, DetectError> {
    let report = match ask(&FULL) {
        Err(DetectError::Failed) => ask(&BASIC),
        report => report,
    };
    inventory(report, adapters)
}

fn ask(columns: &Query) -> Result<Vec<Gpu>, DetectError> {
    let bytes = run(columns)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| DetectError::InvalidOutput)?;
    parse(text, columns)
}

/// DXGI identyfikuje kartę także bez narzędzi NVIDIA. Nie próbujemy łączyć
/// danych z dwóch źródeł według kolejności kart na komputerze.
fn inventory(
    report: Result<Vec<Gpu>, DetectError>,
    fallback: impl FnOnce() -> Vec<Adapter>,
) -> Result<Vec<Gpu>, DetectError> {
    if report.as_ref().is_ok_and(|cards| !cards.is_empty()) {
        return report;
    }
    let cards: Vec<_> = fallback()
        .into_iter()
        .filter_map(Gpu::from_adapter)
        .collect();
    if cards.is_empty() { report } else { Ok(cards) }
}

fn run(query: &Query) -> Result<Vec<u8>, DetectError> {
    use std::io::Read;
    #[cfg(windows)]
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    #[cfg(windows)]
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let path = nvidia_smi().ok_or(DetectError::Unavailable)?;
    let mut command = Command::new(path);
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    let mut child = command
        .args([query.argument, "--format=csv,noheader,nounits"])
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

#[cfg(target_os = "linux")]
fn nvidia_smi() -> Option<std::path::PathBuf> {
    let path = std::path::PathBuf::from("/usr/bin/nvidia-smi");
    path.is_file().then_some(path)
}

fn pci_id(field: &str) -> Option<u32> {
    let hex = field
        .strip_prefix("0x")
        .or_else(|| field.strip_prefix("0X"))
        .unwrap_or(field);
    if hex.len() != 8 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

fn parse(text: &str, query: &Query) -> Result<Vec<Gpu>, DetectError> {
    let mut devices = Vec::new();
    let mut valid = false;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        // Starsze sterowniki potrafią wypisać osobny wiersz ostrzeżenia
        // przed właściwymi wynikami.
        let fields: Vec<_> = line.splitn(query.columns, ',').map(str::trim).collect();
        if fields.len() != query.columns {
            continue;
        }
        let [
            device,
            subsystem,
            bus,
            temp,
            load,
            fan,
            power,
            used,
            total,
            details @ ..,
            name,
        ] = &fields[..]
        else {
            continue;
        };
        let (Some(device), Some(subsystem)) = (pci_id(device), pci_id(subsystem)) else {
            continue;
        };
        let name = name.trim_matches('"').trim();
        if !valid_bus(bus) || name.is_empty() || name.chars().any(char::is_control) {
            continue;
        }
        valid = true;
        let Some(mut gpu) = Gpu::from_adapter(Adapter {
            vendor: device & 0xffff,
            device: device >> 16,
            subsystem,
            name: name.into(),
        }) else {
            continue;
        };
        if devices.iter().any(|gpu: &Gpu| {
            gpu.pci_bus_id
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case(bus))
        }) {
            return Err(DetectError::InvalidOutput);
        }
        let percent = |field| {
            scalar(field)
                .filter(|x| *x <= 100.0)
                .map(|x| x.round() as u8)
        };
        gpu.pci_bus_id = Some((*bus).into());
        gpu.temperature_c = temperature(temp);
        gpu.utilization_percent = percent(load);
        gpu.fan_percent = percent(fan);
        gpu.power_w = scalar(power);
        gpu.memory_used_mib = used.parse().ok();
        gpu.memory_total_mib = total.parse().ok();
        gpu.add_details(details);
        devices.push(gpu);
    }
    if !valid && !text.trim().is_empty() {
        return Err(DetectError::InvalidOutput);
    }
    Ok(devices)
}

fn scalar(field: &str) -> Option<f32> {
    let number = field.parse::<f32>().ok()?;
    (number.is_finite() && number >= 0.0).then_some(number)
}

fn temperature(field: &str) -> Option<u16> {
    let degrees = scalar(field)?;
    (degrees <= 200.0).then_some(degrees.round() as u16)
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
        let rows = "0x248410DE, 0x146B10B0, 00000000:01:00.0, 31.52, 4, 30, 39.07, 3687, 8192, NVIDIA GeForce RTX 3070\r\n\
                    0x2C0510DE, 0xF3201569, 00000000:07:00.0, 32.42, 0, N/A, 19.3, 812, 16303, NVIDIA GeForce RTX 5070 Ti\r\n\
                    0x2C0510DE, 0x10B01458, 00000000:09:00.0, 34, 3, 12, 24.9, 12, 16303, NVIDIA GeForce RTX 5070 Ti";
        let cards = parse(rows, &BASIC).unwrap();
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].vendor, "Gainward");
        assert_eq!(cards[0].temperature_c, Some(32));
        assert_eq!(cards[1].vendor, "Palit");
        assert_eq!(cards[1].bios_profile(), "Palit GameRock");
        assert_eq!(cards[1].pci_bus_id.as_deref(), Some("00000000:07:00.0"));
        assert_eq!(cards[1].utilization_percent, Some(0));
        assert_eq!(cards[1].fan_percent, None);
        assert_eq!(cards[1].memory_total_mib, Some(16303));
    }

    #[test]
    fn missing_metrics_are_not_zero_and_an_invalid_row_is_not_a_board() {
        let row = "0x248410de, 0x146b10b0, 0000:01:00.0, N/A, 105, -2, NaN, N/A, 8192, NVIDIA GPU";
        let cards = parse(row, &BASIC).unwrap();
        assert_eq!(cards[0].temperature_c, None);
        assert_eq!(cards[0].utilization_percent, None);
        assert_eq!(cards[0].power_w, None);
        assert_eq!(cards[0].memory_used_mib, None);
        assert_eq!(parse("N/A", &BASIC), Err(DetectError::InvalidOutput));
        for bad in ["0000.01:00.0", "0000:01:20.0", "0000:01:00.8"] {
            assert_eq!(
                parse(&row.replace("0000:01:00.0", bad), &BASIC),
                Err(DetectError::InvalidOutput)
            );
        }
        assert_eq!(
            parse(&row.replace("146b10b0", "10b0"), &BASIC),
            Err(DetectError::InvalidOutput)
        );
        assert_eq!(
            parse(&format!("{row}\n{row}"), &BASIC),
            Err(DetectError::InvalidOutput)
        );
        assert!(
            parse(&row.replace("10b0", "10de"), &BASIC)
                .unwrap()
                .is_empty()
        );
        assert!(
            parse(&row.replace("248410de", "24841002"), &BASIC)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn full_query_adds_limits_and_clocks_but_not_missing_values() {
        for query in [&BASIC, &FULL] {
            assert_eq!(query.argument.split(',').count(), query.columns);
        }
        let row = "0x2C0510DE, 0xF3201569, 00000000:07:00.0, 72, 99, 60, 299.5, 812, 16303, \
                   N/A, 300.00, 2452, 14001, Active, Not Active, Active, Not Active, \
                   NVIDIA GeForce RTX 5070 Ti, OEM";
        let card = parse(row, &FULL).unwrap().remove(0);
        assert_eq!(card.adapter.name, "NVIDIA GeForce RTX 5070 Ti, OEM");
        assert_eq!(card.memory_temperature_c, None);
        assert_eq!(card.power_limit_w, Some(300.0));
        assert_eq!(card.core_clock_mhz, Some(2452));
        assert_eq!(card.memory_clock_mhz, Some(14001));
        assert_eq!(card.limited_by, [Limit::Power, Limit::Heat]);
    }

    #[test]
    fn dxgi_fallback_checks_gpu_and_subsystem_separately() {
        let cards = inventory(Err(DetectError::Unavailable), || {
            [0xf320_1569, 0xf333_10b0, 0xf320_1458]
                .into_iter()
                .map(|subsystem| Adapter {
                    vendor: NVIDIA,
                    device: RTX_5070_TI,
                    subsystem,
                    name: "NVIDIA GeForce RTX 5070 Ti".into(),
                })
                .collect()
        })
        .unwrap();
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].bios_profile(), "Palit GameRock");
        assert_eq!(cards[1].bios_profile(), "Gainward Phoenix-S");
        assert!(cards[0].temperature_c.is_none());
        assert!(cards[0].pci_bus_id.is_none());
        let ready = inventory(Ok(cards), || panic!("zbędne odpytywanie DXGI")).unwrap();
        assert_eq!(ready.len(), 2);
        assert_eq!(
            inventory(Err(DetectError::Timeout), Vec::new),
            Err(DetectError::Timeout)
        );
    }

    #[test]
    fn openrgb_palit_profile_is_accepted_for_a_5070_ti() {
        let gpu = Controller {
            vendor: "Palit".into(),
            name: "Palit GeForce RTX 5070 Ti GameRock".into(),
            location: "I2C: Nvidia NvAPI I2C on GPU 0, address 0x49".into(),
            kind: GPU,
            leds: 1,
        };
        assert!(matches(&gpu));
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
        controller.name = "NVIDIA GeForce RTX 2060 SUPER".into();
        controller.vendor = "Palit".into();
        assert!(matches(&controller));
        // Ta sama nazwa od NvAPI nie wskazuje producenta karty.
        controller.vendor = "NVIDIA".into();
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
