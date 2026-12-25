#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    resources::embed("GainNgnie", |size| resources::grid(size, 0x6fd59c));
}
