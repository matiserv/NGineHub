#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    resources::application("DarkNgine", resources::badge::Badge::Dark);
}
