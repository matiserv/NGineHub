#[path = "../../../core/resources.rs"]
mod resources;

fn main() {
    resources::launcher(
        "steelngine-engine",
        "SteelNGine",
        resources::badge::Badge::Steel,
    );
    resources::launcher(
        "audiongine-engine",
        "AudioNGine",
        resources::badge::Badge::Microphone,
    );
}
