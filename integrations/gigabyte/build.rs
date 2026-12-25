#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    resources::application("GigaNgine", resources::badge::Badge::Giga);
}
