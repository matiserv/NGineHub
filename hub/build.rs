#[path = "../core/resources.rs"]
mod resources;

fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        resources::application("NGineHub", resources::badge::Badge::Hub);
    }
}
