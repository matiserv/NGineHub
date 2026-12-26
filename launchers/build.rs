#[path = "../core/resources.rs"]
mod resources;

use resources::badge::Badge;

/// Stały identyfikator służy do wyboru ikony, a nazwa integracji określa plik EXE.
const BRANDS: &[(&str, &str)] = &[
    ("steelngine", "SteelNgine"),
    ("audiongine", "AudioNgine"),
    ("lifengine", "LifeNgine"),
    ("hyperngine", "HyperNgine"),
    ("gigabyte", "GigaNgine"),
    ("gainward", "GainNgine"),
    ("razer", "RazeNGine"),
    ("nubi", "NubiNgine"),
    ("dark", "DarkNgine"),
    ("genesis", "GeneNgine"),
    ("asus", "AsuNgine"),
    ("corsair", "CorsNgine"),
    ("network", "LumiNgine"),
    ("wooting", "WootNgine"),
    ("via", "QmkNgine"),
    ("roccat", "RocNgine"),
    ("endorfy", "EndoNgine"),
    ("coolermaster", "CoolNgine"),
    ("msi", "MystNgine"),
    ("aim", "AimNgine"),
];

fn main() {
    for (id, name) in BRANDS {
        resources::launcher(&name.to_ascii_lowercase(), name, Badge::of_brand(id));
    }
}
