#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    resources::application("GainNgnie", resources::badge::Badge::Gain);
}
