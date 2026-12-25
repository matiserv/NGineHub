#[path = "../../../core/resources.rs"]
mod resources;

fn main() {
    resources::application("SteelNgine", resources::badge::Badge::Steel);
}
