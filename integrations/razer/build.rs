#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    resources::application("RazeNGine", resources::badge::Badge::Raze);
}
