#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    resources::application("CorsNgine", resources::badge::Badge::Cors);
}
