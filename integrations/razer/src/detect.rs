//! Skan sprzętu USB i dopasowanie do kontrolera z prywatnej sesji OpenRGB.
use crate::catalog::{self, Model};
use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance, usb_instance_for_hid, usb_model_id},
    layout::Element,
    openrgb::{Controller, razer_strip},
};
use ngine_ui::DeviceKind;

pub fn model(usb: &UsbInstance) -> Option<&'static Model> {
    if usb.vid != catalog::VID || usb.id.is_empty() {
        return None;
    }
    catalog::find(usb.pid)
}

// Wartości device_type z RGBControllerInterface.h w OpenRGB 1.1.
// Klawiatura laptopa i dodatkowy blok klawiszy mają wspólną kategorię w hubie.
fn kind(controller: &Controller) -> Option<DeviceKind> {
    Some(match controller.kind {
        // Taśmy, a także obudowy kart, pompy, stojaki, stacje i podstawki.
        2 | 3 | 4 | 9 | 11 | 17 => DeviceKind::Strip,
        5 | 18 | 19 => DeviceKind::Keyboard,
        6 => DeviceKind::Mouse,
        7 => DeviceKind::Mousepad,
        8 => DeviceKind::Headset,
        12 => DeviceKind::Speakers,
        16 => DeviceKind::Microphone,
        _ => return None,
    })
}

pub fn position(controller: &Controller) -> Element {
    // Hub wywołuje tę funkcję po odfiltrowaniu kontrolerów przez matches.
    kind(controller)
        .map(DeviceKind::art)
        .unwrap_or(Element::Strip)
}

fn without_prefix<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let (start, rest) = value.split_at_checked(prefix.len())?;
    start.eq_ignore_ascii_case(prefix).then(|| rest.trim())
}

fn product_name(controller: &Controller) -> Option<&str> {
    let vendor = controller.vendor.trim();
    let name = controller.name.trim();
    let branded = without_prefix(name, "Razer ");
    if vendor.is_empty() {
        return branded;
    }
    ["Razer", "Razer Inc.", "Razer Inc", "Razer USA, Ltd."]
        .iter()
        .any(|v| vendor.eq_ignore_ascii_case(v))
        .then_some(branded.unwrap_or(name))
}

// W części modeli detektor i kontroler OpenRGB 1.1 używają innych nazw.
// Dodatkowe nazwy są związane z konkretnym PID, a nie wspólnym początkiem.
fn controller_alias(pid: u16) -> Option<&'static str> {
    Some(match pid {
        0x0211 => "BlackWidow Chroma Overwatch",
        0x025e => "Cynosa V2",
        0x0268 => "Blade (Late 2020)",
        0x006a => "Abyssus Elite DVa Edition",
        0x00d6 => "Basilisk V3 Pro 35K Phantom Green Edition (Wired)",
        0x00d7 => "Basilisk V3 Pro 35K Phantom Green Edition (Wireless)",
        0x0071 => "DeathAdder Essential (White Edition)",
        0x007c => "DeathAdder V2 (Wired)",
        0x007d => "DeathAdder V2 (Wireless)",
        0x004c => "Diamondback Chroma",
        0x0045 => "Mamba (Wireless)",
        _ => return None,
    })
}

fn accepts(model: &Model, category: DeviceKind, name: &str) -> bool {
    if !model.shared_rgb || model.kind != category {
        return false;
    }
    let base = model
        .name
        .strip_suffix(" (Wired)")
        .or_else(|| model.name.strip_suffix(" (Wireless)"));
    model.name.eq_ignore_ascii_case(name)
        || base.is_some_and(|v| v.eq_ignore_ascii_case(name))
        || controller_alias(model.pid).is_some_and(|v| v.eq_ignore_ascii_case(name))
}

pub fn matches(controller: &Controller) -> bool {
    let (Some(category), Some(name)) = (kind(controller), product_name(controller)) else {
        return false;
    };
    catalog::MODELS.iter().any(|m| accepts(m, category, name))
}

/// Wykonywane przy otwieraniu kontrolera. Odczyt drzewa USB nie wchodzi do
/// pętli animacji, a indeks OpenRGB nigdy nie jest identyfikatorem myszy.
pub fn instance(controller: &Controller) -> Option<String> {
    identify(
        controller,
        HardwareSnapshot::default().usb(),
        usb_instance_for_hid,
    )
}

fn identify(
    controller: &Controller,
    devices: &[UsbInstance],
    resolve_hid: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    let category = kind(controller)?;
    let name = product_name(controller)?;
    if category == DeviceKind::Strip && name.eq_ignore_ascii_case(razer_strip::NAME) {
        return razer_strip::instance(controller, devices, resolve_hid);
    }
    let location = controller.location.trim();
    let path = ["HID:", "HIDRAW:", "USB:"]
        .iter()
        .find_map(|prefix| without_prefix(location, prefix))
        .unwrap_or(location);

    // Gdy kontroler podaje ścieżkę, wymagana jest właśnie ta sztuka.
    // Odpięcie myszy w trakcie skanowania nie przekierowuje zapisu na sąsiednią.
    if path
        .strip_prefix("/dev/hidraw")
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
    {
        let id = resolve_hid(path)?;
        return devices
            .iter()
            .any(|usb| {
                !id.is_empty()
                    && usb.id == id
                    && model(usb).is_some_and(|m| accepts(m, category, name))
            })
            .then_some(id);
    }
    if let Some(hid) =
        without_prefix(path, r"\\?\HID#").or_else(|| without_prefix(path, r"\\.\HID#"))
    {
        let (vid, pid) = usb_model_id(hid.split_once('#')?.0)?;
        if vid != catalog::VID || !accepts(catalog::find(pid)?, category, name) {
            return None;
        }
        let id = resolve_hid(path)?;
        return devices
            .iter()
            .any(|usb| usb.vid == vid && usb.pid == pid && usb.id == id && !id.is_empty())
            .then_some(id);
    }

    // Kontroler bez ścieżki HID musi mieć dokładnie jednego kandydata.
    let filter = if ["", "USB", "HID", "Unknown"]
        .iter()
        .any(|v| v.eq_ignore_ascii_case(path))
    {
        None
    } else {
        Some(usb_model_id(path)?)
    };
    let mut candidates = devices.iter().filter(|usb| {
        filter.is_none_or(|key| key == (usb.vid, usb.pid))
            && model(usb).is_some_and(|m| accepts(m, category, name))
    });
    let candidate = candidates.next()?;
    candidates.next().is_none().then(|| candidate.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{INTEGRATION, connected};

    fn usb(pid: u16, id: &str) -> UsbInstance {
        UsbInstance {
            vid: catalog::VID,
            pid,
            id: id.into(),
        }
    }

    fn mouse(name: &str, location: &str) -> Controller {
        Controller {
            name: name.into(),
            vendor: "Razer".into(),
            kind: 6,
            location: location.into(),
            leds: 8,
        }
    }

    #[test]
    fn catalog_is_sorted_and_only_offers_registered_lighting_detectors() {
        let detectors = include_str!("../../../core/runtime/src/openrgb/detectors.txt");
        assert!(catalog::MODELS.windows(2).all(|p| p[0].pid < p[1].pid));
        for model in catalog::MODELS {
            assert!(INTEGRATION.devices.contains(&model.kind));
            assert!(!model.name.is_empty());
            if model.shared_rgb {
                let key = format!("Razer {}", model.name);
                assert!(
                    detectors.lines().any(|s| s.eq_ignore_ascii_case(&key)),
                    "{key}"
                );
            }
        }
        for kind in INTEGRATION.devices {
            assert!(
                catalog::MODELS
                    .iter()
                    .any(|m| m.kind == *kind && m.shared_rgb)
            );
        }
    }

    #[test]
    fn scan_keeps_both_mice_and_distinguishes_detection_from_rgb_support() {
        let devices = connected(&[
            usb(0x0099, "first"),
            usb(0x0099, "second"),
            usb(0x00c0, "usb-only"),
            usb(0xffff, "unknown"),
            usb(0x0f21, "ambiguous"),
            usb(0x0099, ""),
            UsbInstance {
                vid: 0x1038,
                ..usb(0x0099, "foreign")
            },
        ]);
        assert_eq!(devices.len(), 3);
        assert!(devices.iter().all(|d| d.kind == DeviceKind::Mouse));
        assert_eq!(devices[0].instance.as_deref(), Some("first"));
        assert_eq!(devices[1].instance.as_deref(), Some("second"));
        assert!(devices[0].shared_rgb && devices[1].shared_rgb);
        assert!(!devices[2].shared_rgb);
    }

    #[test]
    fn shared_hid_collections_resolve_to_the_exact_usb_parent() {
        let devices = [usb(0x0099, "first"), usb(0x0099, "second")];
        for prefix in ["", "HID: ", "HIDRAW: "] {
            let path = r"\\?\hid#vid_1532&pid_0099&mi_01&col02#7&abc#{guid}";
            let ctrl = mouse("Razer Basilisk V3", &format!("{prefix}{path}"));
            let id = identify(&ctrl, &devices, |s| {
                assert_eq!(s, path);
                Some("second".into())
            });
            assert_eq!(id.as_deref(), Some("second"));
            assert!(identify(&ctrl, &devices[..1], |_| Some("second".into())).is_none());
            assert!(identify(&ctrl, &devices[..1], |_| None).is_none());
        }
    }

    #[test]
    fn hidraw_path_requires_the_exact_instance_and_model() {
        let devices = [
            usb(0x0099, "first"),
            usb(0x0099, "second"),
            usb(0x00aa, "pro"),
        ];
        let ctrl = mouse("Razer Basilisk V3", "HIDRAW: /dev/hidraw15");
        assert_eq!(
            identify(&ctrl, &devices, |path| {
                assert_eq!(path, "/dev/hidraw15");
                Some("second".into())
            })
            .as_deref(),
            Some("second")
        );
        assert!(identify(&ctrl, &devices, |_| Some("pro".into())).is_none());
        assert!(identify(&ctrl, &devices, |_| None).is_none());
    }

    #[test]
    fn missing_path_requires_a_unique_compatible_model_and_transport() {
        let devices = [usb(0x00aa, "wired"), usb(0x00ab, "wireless")];
        let find = |name, location| identify(&mouse(name, location), &devices, |_| panic!());
        assert!(find("Basilisk V3 Pro", "").is_none());
        assert_eq!(
            find("Basilisk V3 Pro (Wired)", "").as_deref(),
            Some("wired")
        );
        assert_eq!(
            find("Basilisk V3 Pro", "USB: VID_1532&PID_00AB").as_deref(),
            Some("wireless")
        );
        assert!(find("Basilisk V3 Pro (Wired)", "USB: VID_1532&PID_00AB").is_none());
        assert!(find("Basilisk V3 Pro", "HID: invalid").is_none());
        assert!(find("Basilisk V3", "").is_none());
        assert!(find("Basilisk V3 Pro", r"\\?\hid#vid_1234&pid_00aa#x").is_none());
    }

    #[test]
    fn rejects_other_brands_unrelated_accessories_and_mismatched_sdk_types() {
        for (vendor, name, kind) in [
            ("Other", "Razer Basilisk V3", 6),
            ("", "Basilisk V3", 6),
            ("Razer", "Razer Mouse Bungee V3 Chroma", 6),
            ("Razer", "Razer Basilisk V3", 5),
            ("Razer", "Razer Basilisk V3", 13),
            ("Razer", "Unknown", 6),
            ("Razer", "Razer Kraken Kitty Black Edition", 8),
        ] {
            let device = Controller {
                vendor: vendor.into(),
                kind,
                ..mouse(name, "")
            };
            assert!(!matches(&device), "{name}");
        }
    }

    #[test]
    fn strips_use_their_own_usb_parent_and_argb_needs_a_unique_pair_of_interfaces() {
        let strip = |name, location| Controller {
            kind: 4,
            ..mouse(name, location)
        };
        let hdk = strip(
            "Razer Chroma HDK",
            r"HID: \\?\hid#vid_1532&pid_0f09&mi_02#id",
        );
        let boards = [usb(0x0f09, "a"), usb(0x0f09, "b")];
        assert_eq!(
            identify(&hdk, &boards, |_| Some("b".into())).as_deref(),
            Some("b")
        );
        let argb = strip(
            "Razer Chroma Addressable RGB Controller",
            r"HID: \\?\hid#vid_1532&pid_0f1f&mi_00#id",
        );
        let boards = [usb(0x0f1f, "a"), usb(0x0f1f, "b")];
        assert_eq!(
            identify(&argb, &boards[..1], |_| Some("a".into())).as_deref(),
            Some("a")
        );
        assert!(identify(&argb, &boards, |_| Some("a".into())).is_none());
        assert!(identify(&argb, &boards[..1], |_| Some("b".into())).is_none());
        assert!(identify(&hdk, &boards, |_| Some("a".into())).is_none());
    }

    #[test]
    fn sdk_types_match_their_layout_elements() {
        for (kind, name, expected) in [
            (4, "Chroma HDK", Element::Strip),
            (4, "Chroma PC Case Lighting Kit", Element::Strip),
            (4, "Chroma Addressable RGB Controller", Element::Strip),
            (2, "Core X", Element::Strip),
            (3, "Hanbo Chroma", Element::Strip),
            (9, "Base Station V2 Chroma", Element::Strip),
            (11, "Mouse Dock Pro", Element::Strip),
            (17, "Charging Pad Chroma", Element::Strip),
            (5, "BlackWidow V4", Element::Keyboard),
            (6, "DeathAdder V2 (Wireless)", Element::Mouse),
            (7, "Firefly V2", Element::Mousepad),
            (8, "Kraken V3", Element::Headset),
            (12, "Nommo Chroma", Element::Speakers),
            (16, "Seiren Emote", Element::Microphone),
            (18, "Tartarus Pro", Element::Keyboard),
            (19, "Blade 14 (2023)", Element::Keyboard),
        ] {
            let device = Controller {
                kind,
                vendor: String::new(),
                ..mouse(&format!("Razer {name}"), "")
            };
            assert!(matches(&device), "{name}");
            assert_eq!(position(&device), expected);
        }
    }
}
