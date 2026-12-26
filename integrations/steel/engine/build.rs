#[path = "../../../core/resources.rs"]
mod resources;

fn main() {
    resources::launcher(
        "steelngine-engine",
        "SteelNgine",
        resources::badge::Badge::Steel,
    );
    resources::launcher(
        "audiongine-engine",
        "AudioNgine",
        resources::badge::Badge::Microphone,
    );
}
