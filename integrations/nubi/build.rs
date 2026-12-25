#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    resources::application("NubiNgine", resources::badge::Badge::Nubi);
}
