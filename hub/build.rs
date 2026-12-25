#[path = "../core/resources.rs"]
mod resources;

fn main() {
    resources::application("NGineHub", resources::badge::Badge::Hub);
}
