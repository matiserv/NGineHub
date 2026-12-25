#[path = "../../../core/resources.rs"]
mod resources;

fn main() {
    resources::application("LifeNgine", resources::badge::Badge::Life);
}
