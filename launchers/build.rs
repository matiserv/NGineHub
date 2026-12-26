#[path = "../core/resources.rs"]
mod resources;

use resources::badge::Badge;

/// Plik i nazwa. Plik nazywa się tak, jak identyfikator integracji.
const BRANDS: &[(&str, &str)] = &[
    ("steelngine", "SteelNgine"),
    ("lifengine", "LifeNgine"),
    ("hyperngine", "HyperNgine"),
    ("gigabyte", "GigaNgine"),
    ("gainward", "GainNgnie"),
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
    for (file, name) in BRANDS {
        resources::launcher(file, name, Badge::of_brand(file));
    }
}
