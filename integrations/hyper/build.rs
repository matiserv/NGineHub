#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    resources::application("HyperNgine", resources::badge::Badge::Hyper);
}
