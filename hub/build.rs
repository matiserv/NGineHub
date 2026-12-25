#[path = "../core/resources.rs"]
mod resources;

fn main() {
    resources::embed("NGineHub", |size| resources::grid(size, 0xff6b2c));
}
