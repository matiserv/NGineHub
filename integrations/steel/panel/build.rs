#[path = "../../../core/resources.rs"]
mod resources;

fn main() {
    resources::embed("SteelNgine", |size| steelngine_core::icon::rgba(size, true));
}
