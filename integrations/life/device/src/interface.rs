//! Pozostałe klasy interfejsów Windows, w tym kierownice i filtr Logitech.

pub fn paths(interface: &windows_core::GUID) -> Vec<String> {
    ngine_core::hid::interface_paths(interface).unwrap_or_default()
}
