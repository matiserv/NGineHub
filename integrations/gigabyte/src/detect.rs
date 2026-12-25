//! GigaNgine identyfikuje kontrolery po danych OpenRGB. Wykrycie płyty
//! w Windows samo w sobie nie jest podstawą do wysyłania komend podświetlenia.

use ngine_core::openrgb::Controller;

fn branded(value: &str) -> bool {
    value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| token.eq_ignore_ascii_case("Gigabyte") || token.eq_ignore_ascii_case("AORUS"))
}

pub fn matches(controller: &Controller) -> bool {
    let vendor = controller.vendor.trim();
    branded(vendor)
        || ((vendor.is_empty() || vendor.eq_ignore_ascii_case("ITE")) && branded(&controller.name))
}

/// Dane lokalne, bez procesu pomocniczego i bez dostępu do magistrali SMBus.
#[cfg(windows)]
pub fn telemetry() -> Vec<String> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    use windows::core::w;

    let mut devices = Vec::new();
    if let Some(vendor) = bios_value(w!("BaseBoardManufacturer"))
        && branded(&vendor)
        && let Some(model) = bios_value(w!("BaseBoardProduct"))
    {
        devices.push(format!("GIGABYTE • {model}"));
    }

    // VendorId to producent układu (np. NVIDIA), producent karty jest
    // w dolnych 16 bitach identyfikatora podsystemu PCI.
    if let Ok(factory) = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() } {
        for index in 0..64 {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
                break;
            };
            let Ok(info) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            if info.SubSysId & 0xFFFF == 0x1458
                && let Some(model) = display_name(&info.Description)
            {
                devices.push(format!("GPU • {model}"));
            }
        }
    }
    devices
}

#[cfg(windows)]
fn bios_value(key: windows::core::PCWSTR) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::w;

    let mut value = [0u16; 256];
    let mut bytes = size_of_val(&value) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"HARDWARE\DESCRIPTION\System\BIOS"),
            key,
            RRF_RT_REG_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status.is_err() {
        return None;
    }
    display_name(&value)
}

#[cfg(any(windows, test))]
fn display_name(value: &[u16]) -> Option<String> {
    let len = value
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(value.len());
    let name = String::from_utf16(&value[..len]).ok()?;
    let name = name.trim();
    (!name.is_empty() && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

#[cfg(not(windows))]
pub fn telemetry() -> Vec<String> {
    Vec::new()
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
        assert!(accepts("AORUS", "GPU"));
        assert!(accepts("", "X570 Aorus Elite"));
        assert!(accepts("ITE", "GIGABYTE Controller"));
        assert!(!accepts("", "IT8297"));
        assert!(!accepts("", "GigabyteClone"));
        assert!(!accepts("Gainward", "GIGABYTE compatible"));
        assert!(!accepts("Other", "RGB Fusion 2.0"));
    }

    #[test]
    fn local_device_names_are_limited_to_the_null_terminated_string() {
        assert_eq!(display_name(&[65, 66, 0, 67]).as_deref(), Some("AB"));
        assert_eq!(display_name(&[0; 128]), None);
        assert_eq!(display_name(&[65, 10, 66]), None);
    }
}
