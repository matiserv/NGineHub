//! Programy producentów, które mogą sterować tym samym sprzętem co NGineHub,
//! i numery producentów w USB.

use crate::extensions;

/// Steruje sprzętem wielu marek.
const ANY: &[&str] = &["*"];

pub(crate) const OPENRGB: &str = "OpenRGB";

/// Nazwa, integracje, które obsługują ten sam sprzęt, i pliki programu. Są tu
/// tylko pliki, które same rozmawiają z urządzeniem albo je pokazują.
#[cfg(windows)]
const APPS: &[(&str, &[&str], &[&str])] = &[
    (
        "G HUB",
        &["lifengine"],
        &["lghub_agent.exe", "lghub.exe", "lghub_system_tray.exe"],
    ),
    (
        "Logitech Options",
        &["lifengine"],
        &[
            "logioptionsplus_agent.exe",
            "logioptionsplus.exe",
            "logioptions.exe",
            "logioptionsmgr.exe",
        ],
    ),
    ("Logitech Gaming Software", &["lifengine"], &["lcore.exe"]),
    (
        "Razer Synapse",
        &["razer"],
        &[
            "razerappengine.exe",
            "razer synapse 3.exe",
            "razer synapse service.exe",
            "razer synapse service process.exe",
            "razer synapse.exe",
            "rzsdkservice.exe",
        ],
    ),
    (
        "SteelSeries GG",
        &["steelngine", "audiongine"],
        &[
            "steelseriesgg.exe",
            "steelseriesggclient.exe",
            "steelseriesengine.exe",
            "steelseriesengine3.exe",
            "steelseriessonar.exe",
            "steelseriesprism.exe",
        ],
    ),
    (
        "HyperX NGENUITY",
        &["hyperngine"],
        &["ngenuity2.exe", "ngenuity2helper.exe", "ngenuity.exe"],
    ),
    ("iCUE", &["corsair"], &["icue.exe", "corsair.service.exe"]),
    (
        "Armoury Crate",
        &["asus"],
        &[
            "armourycrate.exe",
            "armourycrate.service.exe",
            "armourycrate.usersessionhelper.exe",
            "lightingservice.exe",
        ],
    ),
    (
        "RGB Fusion",
        &["gigabyte"],
        &["rgbfusion.exe", "selledv2.exe"],
    ),
    ("GIGABYTE Control Center", &["gigabyte"], &["gcc.exe"]),
    (
        "MSI Center",
        &["msi"],
        &[
            "msi.centralserver.exe",
            "msi_central_service.exe",
            "dcv2.exe",
            "ledkeeper2.exe",
            "mystic_light_service.exe",
        ],
    ),
    (
        "Wootility",
        &["wooting"],
        &["wootility.exe", "wootility-lekker.exe"],
    ),
    (
        "ROCCAT Swarm",
        &["roccat"],
        &[
            "roccat_swarm.exe",
            "roccat_swarm_monitor.exe",
            "turtle beach swarm ii.exe",
        ],
    ),
    (
        "MasterPlus",
        &["coolermaster"],
        &["masterplusapp.exe", "masterplus.exe"],
    ),
    ("VIA", &["via", "nubi"], &["via.exe", "vial.exe"]),
    (
        "SignalRGB",
        ANY,
        &["signalrgb.exe", "signalrgblauncher.exe"],
    ),
    (OPENRGB, ANY, &["openrgb.exe"]),
];

#[cfg(not(windows))]
const APPS: &[(&str, &[&str], &[&str])] = &[
    ("OpenRazer", &["razer"], &["openrazer-daemo"]),
    ("Solaar", &["lifengine"], &["solaar"]),
    ("libratbag", ANY, &["ratbagd"]),
    ("ckb-next", &["corsair"], &["ckb-next-daemon", "ckb-next"]),
    ("Wootility", &["wooting"], &["wootility"]),
    (OPENRGB, ANY, &["openrgb"]),
];

/// Program z tabeli, który teraz działa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Program {
    pub file: String,
    pub name: &'static str,
    integrations: &'static [&'static str],
}

impl Program {
    pub fn known(file: &str) -> Option<Self> {
        let lower = file.to_ascii_lowercase();
        let (name, integrations, _) = APPS
            .iter()
            .find(|(_, _, files)| files.contains(&lower.as_str()))?;
        Some(Self {
            file: file.to_owned(),
            name,
            integrations,
        })
    }

    /// Paczki SDK opisują cudzy sprzęt, więc nie wiemy, czyj to program.
    pub fn uses(&self, integration: &str) -> bool {
        integration != extensions::ID
            && (self.integrations == ANY || self.integrations.contains(&integration))
    }
}

/// Numer producenta, integracja, marka i słowo wymagane w nazwie urządzenia,
/// gdy numer należy też do innego sprzętu. Nie ma tu wytwórców samych układów,
/// np. Sonix, bo ich numerów używa wiele marek.
const BRANDS: [(u16, &str, &str, &str); 17] = [
    (0x046d, "lifengine", "Logitech", ""),
    (0x1038, "steelngine", "SteelSeries", ""),
    (0x1532, "razer", "Razer", ""),
    (0x1b1c, "corsair", "Corsair", ""),
    (0x0b05, "asus", "ASUS", ""),
    (0x1462, "msi", "MSI", ""),
    (0x0db0, "msi", "MSI", ""),
    (0x0951, "hyperngine", "HyperX", "hyperx"),
    (0x03f0, "hyperngine", "HyperX", "hyperx"),
    (0x31e3, "wooting", "Wooting", ""),
    (0x1e7d, "roccat", "ROCCAT", ""),
    (0x10f5, "roccat", "Turtle Beach", ""),
    (0x2516, "coolermaster", "Cooler Master", ""),
    (0x331a, "genesis", "Genesis", ""),
    (0x3367, "aim", "Endgame Gear", ""),
    (0x3738, "endorfy", "Endorfy", ""),
    (0x3299, "endorfy", "SPC Gear", ""),
];

/// Mysz i klawiatura, które G HUB tworzy w systemie dla swoich makr.
pub(super) const VIRTUAL: [(u16, u16); 2] = [(0x046d, 0xc231), (0x046d, 0xc232)];

/// Integracja i marka, do których należy numer producenta.
pub(super) fn brand_of(vid: u16, product: &str) -> Option<(&'static str, &'static str)> {
    let product = product.to_ascii_lowercase();
    BRANDS
        .iter()
        .find(|(number, _, _, word)| *number == vid && product.contains(word))
        .map(|(_, integration, brand, _)| (*integration, *brand))
}

/// Numer procesu i nazwa pliku.
#[cfg(windows)]
pub(super) fn all() -> Vec<(u32, String)> {
    ngine_core::process::list().unwrap_or_default()
}

/// Nazwa ma tu najwyżej 15 znaków.
#[cfg(not(windows))]
pub(super) fn all() -> Vec<(u32, String)> {
    let folders = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    let process = |folder: std::fs::DirEntry| {
        let number = folder.file_name().to_str()?.parse().ok()?;
        let name = std::fs::read_to_string(folder.path().join("comm")).ok()?;
        Some((number, name.trim_end().to_owned()))
    };
    folders.filter_map(process).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_programs_are_found_whatever_the_case_of_the_file() {
        for (_, _, files) in APPS {
            for file in *files {
                assert_eq!(*file, file.to_ascii_lowercase());
                assert!(Program::known(&file.to_uppercase()).is_some());
            }
        }
        assert_eq!(Program::known("explorer.exe"), None);
    }

    #[test]
    fn a_shared_vendor_number_needs_the_name_of_the_brand() {
        assert_eq!(brand_of(0x046d, ""), Some(("lifengine", "Logitech")));
        assert_eq!(brand_of(0x03f0, "HP Wired Keyboard"), None);
        let mouse = brand_of(0x03f0, "HyperX Pulsefire Haste 2");
        assert_eq!(mouse, Some(("hyperngine", "HyperX")));
        assert_eq!(brand_of(0x0c45, "Gaming Keyboard"), None);
    }
}
