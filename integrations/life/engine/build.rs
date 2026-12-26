#[path = "../../../core/resources.rs"]
mod resources;

fn main() {
    resources::application("LogiNGine", resources::badge::Badge::Life);
}
