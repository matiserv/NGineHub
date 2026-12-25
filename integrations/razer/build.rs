#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    resources::embed("RazeNGine", |size| resources::grid(size, 0x62d84e));
}
