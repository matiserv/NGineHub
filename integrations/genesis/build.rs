#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    resources::application("GeneNgine", resources::badge::Badge::Gene);
}
