#[path = "../../../core/resources.rs"]
mod resources;

fn main() {
    resources::embed("LifeNgine", |size| lifengine_core::icon::rgba(size, true));
}
