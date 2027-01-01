//! GPUI jest jedyną warstwą widoku dla huba i programów samodzielnych.
pub mod artwork;
pub mod audio_tools;
pub mod bindings;
#[cfg(windows)]
mod brand;
pub mod catalogue;
mod devices;
mod directory;
pub mod panel;
pub use directory::{DeviceItem, device_items};
#[cfg(windows)]
pub mod extensions;
pub mod extras;
pub mod game_editor;
pub mod game_profiles;
pub mod macro_page;
pub mod measurements;
pub mod network;
#[cfg(windows)]
mod windows_devices;
#[cfg(windows)]
pub use windows_devices::INTEGRATION as WINDOWS_LIGHTING;
#[cfg(target_os = "linux")]
pub mod extensions {
    pub const ID: &str = "external-sdk";
}
pub mod home;
mod host;
mod instance;
mod login;
#[cfg(windows)]
mod moments;
mod motion;
#[cfg(windows)]
mod osd;
#[cfg(windows)]
pub(crate) mod mobile;
/// False until the user opens a device of a sleeping logon integration.
/// Passive inventory queries may still report that device.
pub use login::allows as integration_active;
mod openrgb;
#[cfg(windows)]
mod update;
pub use openrgb::OpenRgbPackage;
#[cfg(windows)]
pub use update::clean_cached_installers;
mod preferences;
mod remote;
mod report;
pub mod service;
pub use report::{set_commit, synapse_active, write_report};
mod rgb_outputs;
mod sound;
pub use sound::{mount as audio_page, register_audio};
mod spatial;
mod sync;
pub use host::{Integration, Navigation, in_hub, run, standalone};
pub use status::{Collect, Reading, ask as ask_batteries};
pub use sync::{DirectLights, OpenLights, RgbSupport, Rival};
pub mod device_art;
pub mod device_panel;
pub mod driving;
pub mod equalizer;
pub mod field;
pub mod hardware;
pub mod icons;
pub mod integration_settings;
pub mod lighting;
pub mod link;
mod stage;
mod status;
pub mod studio;
#[cfg(windows)]
mod toast;
mod wear;
#[cfg(target_os = "linux")]
use ngine_platform::toast;
#[cfg(windows)]
use ngine_tray as tray;
pub mod widgets;

pub use devices::{DetectedDevice, DeviceKind, Inventory, Report, selected_device};

#[cfg(windows)]
pub mod mix_input;

pub mod screens;
