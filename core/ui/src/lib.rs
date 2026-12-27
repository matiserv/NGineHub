//! GPUI jest jedyną warstwą widoku dla huba i programów samodzielnych.
pub mod artwork;
pub mod bindings;
#[cfg(windows)]
mod brand;
pub mod catalogue;
mod devices;
#[cfg(windows)]
pub mod extensions;
pub mod game_profiles;
pub mod macro_page;
#[cfg(windows)]
mod windows_devices;
#[cfg(target_os = "linux")]
pub mod extensions {
    pub const ID: &str = "external-sdk";
}
mod host;
mod instance;
mod openrgb;
pub use openrgb::OpenRgbPackage;
mod preferences;
mod remote;
mod report;
pub use report::{set_commit, synapse_active, write_report};
mod rgb_outputs;
mod sound;
pub use sound::{mount as audio_page, register_audio};
mod spatial;
mod sync;
pub use host::{Integration, Navigation, in_hub, run, standalone};
pub use status::{Collect, Reading, ask as ask_batteries};
pub use sync::{DirectLights, OpenLights, RgbSupport};
pub mod device_art;
pub mod device_panel;
pub mod field;
pub mod hardware;
pub mod icons;
pub mod lighting;
pub mod link;
mod stage;
mod status;
pub mod studio;
#[cfg(windows)]
mod toast;
#[cfg(target_os = "linux")]
use ngine_platform::toast;
#[cfg(windows)]
pub mod tray;
pub mod widgets;

pub use devices::{DetectedDevice, DeviceKind, Inventory, Report, selected_device};

#[cfg(windows)]
pub mod mix_input;

pub mod screens;
