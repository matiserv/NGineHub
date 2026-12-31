#[path = "../core/resources.rs"]
mod resources;

use resources::badge::Badge;

/// Stały identyfikator służy do wyboru ikony, a nazwa integracji określa plik EXE.
const BRANDS: &[(&str, &str)] = &[
    ("steelngine", "SteelNGine"),
    ("audiongine", "AudioNGine"),
    ("lifengine", "LogiNGine"),
    ("hyperngine", "HyperNGine"),
    ("gigabyte", "GigaNGine"),
    ("gainward", "GainNGine"),
    ("razer", "RazeNGine"),
    ("nubi", "NubiNGine"),
    ("dark", "DarkNGine"),
    ("genesis", "GeneNGine"),
    ("asus", "AsuNGine"),
    ("corsair", "CorsNGine"),
    ("network", "LumiNGine"),
    ("wooting", "WootNGine"),
    ("via", "QmkNGine"),
    ("roccat", "RocNGine"),
    ("endorfy", "EndoNGine"),
    ("coolermaster", "CoolNGine"),
    ("msi", "MystNGine"),
    ("aim", "AimNGine"),
    ("pads", "PadNGine"),
];

fn main() {
    for (id, name) in BRANDS {
        assert!(name.ends_with("NGine"), "Invalid integration name: {name}");
        resources::launcher(&name.to_ascii_lowercase(), name, Badge::of_brand(id));
    }
}
