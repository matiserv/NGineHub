#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    resources::application("AsuNgine", resources::badge::Badge::Asus);
}
