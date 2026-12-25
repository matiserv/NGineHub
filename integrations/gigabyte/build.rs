#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    resources::embed("GigaNgine", |size| resources::grid(size, 0x9b94ff));
}
