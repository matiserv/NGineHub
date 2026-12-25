//! GigaNgine identyfikuje kontrolery po danych OpenRGB. Wykrycie płyty
//! w Windows samo w sobie nie jest podstawą do wysyłania komend podświetlenia.

use ngine_core::openrgb::Controller;

fn branded(value: &str) -> bool {
    value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| token.eq_ignore_ascii_case("Gigabyte") || token.eq_ignore_ascii_case("AORUS"))
}

pub fn matches(controller: &Controller) -> bool {
    if controller.name.trim().is_empty() {
        return false;
    }
    let vendor = controller.vendor.trim();
    branded(vendor)
        || ((vendor.is_empty() || vendor.eq_ignore_ascii_case("ITE")) && branded(&controller.name))
}

/// Dane lokalne, bez procesu pomocniczego i bez dostępu do magistrali SMBus.
pub fn telemetry(
    scan: &ngine_core::adapters::HardwareSnapshot,
) -> Vec<(ngine_ui::DeviceKind, String, String)> {
    let mut devices = Vec::new();
    if let Some((vendor, model)) = scan.base_board()
        && branded(vendor)
    {
        let transport = if ngine_core::openrgb::has_usb_rgb_board(scan.usb()) {
            "RGB Fusion 2 · USB HID"
        } else {
            ""
        };
        devices.push((
            ngine_ui::DeviceKind::Motherboard,
            format!("GIGABYTE {model}"),
            transport.to_owned(),
        ));
    }

    for adapter in scan.gpus() {
        if adapter.subsystem_vendor() == 0x1458 {
            devices.push((
                ngine_ui::DeviceKind::Gpu,
                format!("GIGABYTE {}", adapter.name),
                String::new(),
            ));
        }
    }
    devices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_brand_without_guessing_from_the_bus_or_the_product_category() {
        let accepts = |vendor: &str, name: &str| {
            matches(&Controller {
                vendor: vendor.into(),
                name: name.into(),
                ..Controller::default()
            })
        };
        assert!(accepts("Gigabyte Technology Co., Ltd.", "RGB Fusion 2.0"));
        assert!(accepts("Gigabyte", "B550 GAMING X V2"));
        assert!(!accepts("Gigabyte", " "));
        assert!(accepts("AORUS", "GPU"));
        assert!(accepts("", "X570 Aorus Elite"));
        assert!(accepts("ITE", "GIGABYTE Controller"));
        assert!(!accepts("", "IT8297"));
        assert!(!accepts("", "GigabyteClone"));
        assert!(!accepts("Gainward", "GIGABYTE compatible"));
        assert!(!accepts("Other", "RGB Fusion 2.0"));
    }
}
