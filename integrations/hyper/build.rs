#[path = "src/icon.rs"]
mod icon;
#[path = "../../core/resources.rs"]
mod resources;

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    resources::embed("HyperNgine", icon::app);
}
