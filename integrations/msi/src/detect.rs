//! Co MSI ma w komputerze i który kontroler OpenRGB do tego należy.
//! Tylko dane z Windows, bez otwierania urządzeń.

use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance, usb_instance_for_hid},
    layout::Element,
    openrgb::{Controller, has_msi_rgb_board, msi_graphics_cards, msi_motherboards},
};
use ngine_ui::{DetectedDevice, DeviceKind, catalogue::Listed};

/// Producent karty graficznej zapisany w jej identyfikatorze PCI.
const GPU_MAKER: u16 = 0x1462;

/// Rodzaje kontrolerów OpenRGB. Pozostałe numery to układy płyty głównej.
const GPU: u32 = 2;
const STRIP: u32 = 4;
const KEYBOARD: u32 = 5;
const LAPTOP: u32 = 19;
const MONITOR: u32 = 20;

/// Sterownik Optix pokazuje jako listwę ten sam monitor, który drugi sterownik
/// opisuje dokładniej. Dwa kontrolery wysyłałyby kolory jeden przez drugi.
pub fn matches(controller: &Controller) -> bool {
    controller.vendor.trim() == "MSI"
        && !controller.name.trim().is_empty()
        && controller.kind != STRIP
        && !(position(controller) == Element::Motherboard
            && ngine_core::openrgb::msi_motherboards().any(|name| controller.name.contains(name)))
}

pub fn position(controller: &Controller) -> Element {
    match controller.kind {
        GPU => Element::Gpu,
        KEYBOARD | LAPTOP => Element::Keyboard,
        // Hub nie ma kategorii monitorów, więc są wśród akcesoriów świetlnych.
        MONITOR => Element::Strip,
        _ => Element::Motherboard,
    }
}

/// Płyta i karta są jedyne w swoim rodzaju. Resztę wskazuje egzemplarz USB.
pub fn instance(controller: &Controller) -> Option<String> {
    match position(controller) {
        Element::Motherboard | Element::Gpu => None,
        _ => usb_instance_for_hid(controller.location.strip_prefix("HID:")?.trim()),
    }
}

const PERIPHERALS: [((u16, u16), DeviceKind, &str); 2] = [
    ((0x0db0, 0x0b30), DeviceKind::Keyboard, "Vigor GK30"),
    // Wszystkie monitory z Mystic Light mają ten sam numer USB.
    ((0x1462, 0x3fa4), DeviceKind::Strip, "Gaming Monitor"),
];

pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    use ngine_ui::catalogue::UsbModel;

    PERIPHERALS
        .iter()
        .map(|&((vid, pid), _, _)| UsbModel::new(vid, pid))
        .chain([UsbModel::new(0x0db0, 0x0076)])
}

pub fn catalogue() -> impl Iterator<Item = Listed> {
    PERIPHERALS
        .iter()
        .map(|(_, kind, name)| Listed::unchecked(*kind, format!("MSI {name}"), true))
        .chain(
            msi_motherboards().map(|name| {
                Listed::unchecked(DeviceKind::Motherboard, format!("MSI {name}"), true)
            }),
        )
        .chain(msi_graphics_cards().map(|name| Listed::unchecked(DeviceKind::Gpu, name, true)))
}

pub fn connected(scan: &HardwareSnapshot) -> Vec<DetectedDevice> {
    let board = scan
        .base_board()
        .and_then(|board| motherboard(board, scan.usb()));
    let cards = scan
        .gpus()
        .iter()
        .filter(|card| card.subsystem_vendor() == GPU_MAKER)
        .map(|card| part(DeviceKind::Gpu, &card.name, true));
    board
        .into_iter()
        .chain(cards)
        .chain(scan.usb().iter().filter_map(peripheral))
        .collect()
}

fn part(kind: DeviceKind, model: &str, shared_rgb: bool) -> DetectedDevice {
    DetectedDevice {
        kind,
        name: format!("MSI {model}"),
        instance: None,
        shared_rgb,
    }
}

/// Płyta bez kontrolera, który wolno włączyć, jest tylko rozpoznana.
fn motherboard(board: (&str, &str), usb: &[UsbInstance]) -> Option<DetectedDevice> {
    let maker = board.0.to_ascii_lowercase();
    (maker == "msi" || maker.starts_with("micro-star")).then(|| {
        if let Some(unit) = ngine_core::openrgb::msi_761(board, usb) {
            super::native::adopt_look(&unit.id, board.1);
            ngine_ui::hardware::register_direct(&unit.id, super::native::open);
            ngine_core::lights::argb::register(&unit.id, super::native::ports());
            let mut found = part(DeviceKind::Motherboard, board.1, true);
            found.instance = Some(unit.id.clone());
            return found;
        }
        part(
            DeviceKind::Motherboard,
            board.1,
            has_msi_rgb_board(board, usb),
        )
    })
}

fn peripheral(usb: &UsbInstance) -> Option<DetectedDevice> {
    let (_, kind, name) = PERIPHERALS
        .iter()
        .find(|(id, ..)| *id == (usb.vid, usb.pid))?;
    (!usb.id.is_empty()).then(|| DetectedDevice {
        instance: Some(usb.id.clone()),
        ..part(*kind, name, true)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controller(vendor: &str, kind: u32) -> Controller {
        Controller {
            vendor: vendor.into(),
            name: "x".into(),
            kind,
            ..Controller::default()
        }
    }

    fn usb(vid: u16, pid: u16, id: &str) -> UsbInstance {
        UsbInstance {
            vid,
            pid,
            id: id.into(),
        }
    }

    #[test]
    fn catalogue_includes_pc_parts_without_claiming_hardware_tests() {
        use ngine_ui::catalogue::Support;
        let entries: Vec<_> = catalogue().collect();
        assert!(
            entries
                .iter()
                .all(|model| model.support == Support::Expected)
        );
        for (kind, name) in [
            (
                DeviceKind::Gpu,
                "MSI GeForce RTX 3080 12GB Gaming Z Trio LHR",
            ),
            (
                DeviceKind::Motherboard,
                "MSI MAG X870 TOMAHAWK WIFI (MS-7E51)",
            ),
            (DeviceKind::Keyboard, "MSI Vigor GK30"),
        ] {
            assert!(
                entries
                    .iter()
                    .any(|entry| entry.kind == kind && entry.name == name)
            );
        }
        assert_eq!(usb_models().count(), PERIPHERALS.len() + 1);
    }

    #[test]
    fn one_monitor_never_becomes_two_controllers() {
        assert!(matches(&controller("MSI", MONITOR)));
        assert!(!matches(&controller("MSI", STRIP)));
        assert!(matches(&controller("MSI", 0)));
        assert!(!matches(&controller("SteelSeries", KEYBOARD)));
        assert!(!matches(&controller("", 0)));
    }

    #[test]
    fn a_board_is_lit_only_through_a_safe_controller() {
        let board = ("Micro-Star International Co., Ltd.", "B550 (MS-7C91)");
        let lit = motherboard(board, &[usb(0x1462, 0x7c91, "a")]).unwrap();
        assert!(lit.shared_rgb && lit.name == "MSI B550 (MS-7C91)");
        // Numer z listy detektorów, które OpenRGB uważa za niesprawdzone.
        assert!(
            !motherboard(board, &[usb(0x1462, 0x7c42, "a")])
                .unwrap()
                .shared_rgb
        );
        assert!(!motherboard(board, &[]).unwrap().shared_rgb);
        assert!(motherboard(("Dell Inc.", "x"), &[usb(0x1462, 0x7c91, "a")]).is_none());
    }

    #[test]
    fn the_scan_and_openrgb_agree_on_the_category() {
        for ((vid, pid), kind) in [((0x0db0, 0x0b30), KEYBOARD), ((0x1462, 0x3fa4), MONITOR)] {
            let found = peripheral(&usb(vid, pid, "one")).unwrap();
            assert_eq!(found.kind.art(), position(&controller("MSI", kind)));
            assert_eq!(found.instance.as_deref(), Some("one"));
            assert!(peripheral(&usb(vid, pid, "")).is_none());
        }
        assert!(peripheral(&usb(0x0db0, 0x3fa4, "one")).is_none());
        assert_eq!(instance(&controller("MSI", KEYBOARD)), None);
    }
}
