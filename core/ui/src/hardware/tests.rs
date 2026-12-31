use super::*;
use ngine_core::{
    config::Rgb,
    device::{Error, Settings},
    lights::Look,
};

const BOARDS: Hardware = Hardware {
    family: Family::Gigabyte,
    read: || Ok(Vec::new()),
    matches: |device| device.vendor == "Gigabyte",
    position: |device| match device.kind {
        1 => Element::Ram,
        2 => Element::Gpu,
        6 => Element::Mouse,
        _ => Element::Motherboard,
    },
    instance: |device| (device.kind == 6).then(|| device.location.clone()),
};

fn found(name: &str, kind: u32, location: &str, leds: usize) -> Found {
    Found {
        digital: None,
        device: Controller {
            vendor: "Gigabyte".into(),
            name: name.into(),
            location: location.into(),
            kind,
            leds,
        },
        zones: Vec::new(),
        positions: Vec::new(),
        paintable: true,
        has_effects: true,
    }
}

fn report(kind: DeviceKind, name: &str, instance: Option<&str>) -> DetectedDevice {
    DetectedDevice {
        kind,
        name: name.into(),
        shared_rgb: true,
        instance: instance.map(str::to_owned),
    }
}

struct Silent;
impl Connection for Silent {
    fn read(&self) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }
    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }
}

fn silent(_: &Identified) -> Option<Arc<dyn Connection>> {
    Some(Arc::new(Silent))
}

fn sources<'a>(reports: &'a [&'a DetectedDevice], devices: &'a [Identified]) -> Sources<'a> {
    Sources {
        family: BOARDS.family,
        own: Vec::new(),
        reports,
        readings: &[],
        error: None,
        link: Link::Ready,
        devices,
    }
}

#[test]
fn fusion_profile_keeps_the_fifth_slot_after_controller_discovery() {
    let card = |bus| {
        let mut gpu = found("Gigabyte GeForce RTX 3060 Ti Gaming OC PRO LHR", 2, bus, 5);
        gpu.zones = (0..5)
            .map(|start| LedZone {
                name: format!("GPU zone {}", start + 1),
                start,
                count: 1,
            })
            .collect();
        BOARDS.identify(gpu).unwrap()
    };
    let pci = || {
        vec![ngine_core::adapters::Adapter {
            vendor: 0x10de,
            device: 0x2489,
            subsystem: 0x405e1458,
            name: "NVIDIA GeForce RTX 3060 Ti".into(),
        }]
    };
    let mut devices = [
        BOARDS.identify(found("B550", 0, "HID: 1", 5)).unwrap(),
        card("I2C: 1"),
    ];
    crate::rgb_outputs::apply_gpu_defaults(&mut devices, pci);
    assert_eq!(devices[0].outputs.logo, None);
    let gpu = &devices[1];
    assert_eq!(gpu.outputs.logo, Some(4));
    assert_eq!(gpu.outputs.ports[4].id, "output/GPU zone 5");
    let mut frame = [Rgb(1, 2, 3); 5];
    gpu.outputs
        .mask(&Default::default(), &gpu.key(), &mut frame);
    assert_eq!(frame[..4], [Rgb(0, 0, 0); 4]);
    assert_eq!(frame[4], Rgb(1, 2, 3));

    let mut two_cards = [card("I2C: 1"), card("I2C: 2")];
    crate::rgb_outputs::apply_gpu_defaults(&mut two_cards, pci);
    assert!(two_cards.iter().all(|d| d.outputs.logo.is_none()));
}

#[test]
fn a_usb_controller_needs_an_unambiguous_instance() {
    let mouse = || found("M2", 6, "usb", 2);
    assert!(BOARDS.identify(mouse()).is_some());
    let unknown = Hardware {
        instance: |_| None,
        ..BOARDS
    };
    assert!(unknown.identify(mouse()).is_none());
    assert!(unknown.identify(found("B550", 0, "HID: 1", 2)).is_some());
    let dark = Found {
        device: Controller {
            leds: 0,
            ..mouse().device
        },
        ..mouse()
    };
    assert!(BOARDS.identify(dark).is_none());
}

#[test]
fn own_settings_replace_firmware_effects_of_openrgb() {
    let razer = Hardware {
        family: Family::Razer,
        ..BOARDS
    };
    assert!(
        !razer
            .identify(found("Mouse", 6, "usb", 2))
            .unwrap()
            .has_effects
    );
    assert!(
        BOARDS
            .identify(found("M2", 6, "usb", 2))
            .unwrap()
            .has_effects
    );
}

#[test]
fn the_page_the_saved_look_and_the_live_frame_share_one_key() {
    let board = BOARDS.identify(found("B550", 0, "HID: A#1", 2)).unwrap();
    assert_eq!(board.id(), "gigabyte:b550@hid: a#1");
    let ram = BOARDS.identify(found("DRAM", 1, "I2C: 1", 8)).unwrap();
    let devices = [board.clone(), ram.clone()];
    for device in assemble(sources(&[], &devices), silent) {
        let key = lights::key(device.kind.art(), &device.instance);
        assert!([board.key(), ram.key()].contains(&key), "{key}");
    }
}

#[test]
fn a_device_from_many_sources_is_listed_once() {
    let mouse = report(DeviceKind::Mouse, "AORUS M2 #1", Some("usb"));
    let board = report(DeviceKind::Motherboard, "GIGABYTE B550", None);
    let controllers = [
        BOARDS.identify(found("B550", 0, "HID: 1", 4)).unwrap(),
        BOARDS.identify(found("M2", 6, "usb", 2)).unwrap(),
        BOARDS.identify(found("DRAM", 1, "I2C: 1", 8)).unwrap(),
        BOARDS.identify(found("DRAM", 1, "I2C: 2", 8)).unwrap(),
    ];
    let reports = [&mouse, &board];
    let readings = [Reading {
        kind: DeviceKind::Motherboard,
        instance: None,
        name: "GIGABYTE B550".into(),
        detail: "USB HID".into(),
    }];
    let mut sources = sources(&reports, &controllers);
    sources.readings = &readings;
    sources.own = vec![Device {
        kind: DeviceKind::Mouse,
        name: "M2".into(),
        instance: "usb".into(),
        connection: Some(Arc::new(Silent)),
        lights: None,
        note: String::new(),
    }];
    let list = assemble(sources, |target| {
        assert_ne!(target.part, Element::Mouse, "own settings come first");
        silent(target)
    });
    let names: Vec<_> = list.iter().map(|device| device.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "AORUS M2 #1",
            "GIGABYTE B550",
            "DRAM · I2C: 1",
            "DRAM · I2C: 2"
        ]
    );
    assert!(
        list.iter()
            .all(|d| d.lights.is_some() && d.connection.is_some())
    );
    assert_eq!(list[1].note, "USB HID");
    assert_ne!(list[2].instance, list[3].instance);
}

#[test]
fn a_known_mouse_can_be_set_before_openrgb_answers() {
    let mouse = report(DeviceKind::Mouse, "M2", Some("usb"));
    let board = report(DeviceKind::Motherboard, "B550", None);
    let reports = [&mouse, &board];
    let mut waiting = sources(&reports, &[]);
    waiting.link = Link::Connecting;
    let list = assemble(waiting, silent);
    assert!(list[0].lights.is_some());
    // Klucz płyty zależy od magistrali, której jeszcze nie znamy.
    assert!(list[1].lights.is_none());
    assert_eq!(list[1].note, t!("hub.rgb.connecting"));
    let list = assemble(sources(&reports, &[]), silent);
    assert!(list.iter().all(|device| device.lights.is_none()));
    assert!(list.iter().all(|d| d.note == t!("hub.rgb.no_controller")));
}

#[test]
fn generic_controller_waits_for_real_geometry_and_exposes_supported_effects() {
    let mouse = report(DeviceKind::Mouse, "USB mouse", Some("usb"));
    let reports = [&mouse];
    let mut waiting = sources(&reports, &[]);
    waiting.family = Family::RgbNgine;
    waiting.link = Link::Connecting;
    let list = assemble(waiting, |_| unreachable!());
    assert!(list[0].lights.is_none() && list[0].connection.is_none());
    assert_eq!(list[0].note, t!("hub.rgb.connecting"));

    let generic = Hardware {
        family: Family::RgbNgine,
        ..BOARDS
    };
    assert!(generic.identify_for_test(found("M", 6, "", 2)).is_none());
    assert!(
        generic
            .identify_for_test(found("Board", 0, "I2C: 1", 2))
            .is_none()
    );

    let target = generic.identify_for_test(found("M", 6, "usb", 2)).unwrap();
    assert!(target.paintable && target.has_effects && !target.variable_zones());
}

#[test]
fn effects_join_settings_that_have_no_lights() {
    struct Plain;
    impl Connection for Plain {
        fn lacks_lighting(&self) -> bool {
            true
        }
        fn read(&self) -> Result<Settings, Error> {
            Err(Error::Asleep)
        }
        fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
            Err(Error::Asleep)
        }
    }
    let own: Arc<dyn Connection> = Arc::new(Plain);
    let devices = [BOARDS.identify(found("M2", 6, "usb", 2)).unwrap()];
    let mouse = report(DeviceKind::Mouse, "M2", Some("usb"));
    let reports = [&mouse];
    let mut sources = sources(&reports, &devices);
    sources.own = vec![Device {
        kind: DeviceKind::Mouse,
        name: "M2".into(),
        instance: devices[0].instance.clone().unwrap(),
        connection: Some(own.clone()),
        lights: None,
        note: String::new(),
    }];
    let list = assemble(sources, silent);
    assert_eq!(list.len(), 1);
    assert!(!Arc::ptr_eq(&own, list[0].connection.as_ref().unwrap()));
}

#[test]
fn attaching_and_losing_lighting_keeps_dpi_connection_and_profile_key() {
    let connection: Arc<dyn Connection> = Arc::new(Silent);
    let mut device = Device {
        kind: DeviceKind::Mouse,
        name: "Twin".into(),
        instance: "usb-a".into(),
        note: "DPI".into(),
        lights: None,
        connection: Some(connection.clone()),
    };
    let generic = Hardware {
        family: Family::RgbNgine,
        ..BOARDS
    };
    let mut target = generic
        .identify_for_test(found("M", 6, "usb-a", 3))
        .unwrap();
    let key = target.key();
    let note = attach_controller(&mut device, "rgbNgine", Some(target.clone()), Link::Ready);
    assert_eq!(device.lights.as_ref().unwrap().shape, target.shape);
    assert!(note.contains("rgbNgine"));
    attach_controller(&mut device, "rgbNgine", None, Link::Retrying);
    assert!(device.lights.is_none());
    target.paintable = false;
    let note = attach_controller(&mut device, "rgbNgine", Some(target), Link::Ready);
    assert!(device.lights.is_none());
    assert!(note.contains(t!("lights.onboard_only")));
    assert_eq!(device.note, "DPI");
    assert!(Arc::ptr_eq(
        &connection,
        device.connection.as_ref().unwrap()
    ));
    assert_eq!(device.name, "Twin");
    assert_eq!(lights::key(device.kind.art(), &device.instance), key);
}

#[test]
fn a_controller_without_led_colours_offers_only_its_own_effects() {
    let only_effects = Found {
        paintable: false,
        ..found("C300 GLASS", 15, "HID: 1", 1)
    };
    let devices = [BOARDS.identify(only_effects).unwrap()];
    let list = assemble(sources(&[], &devices), silent);
    assert!(list[0].lights.is_none() && list[0].connection.is_some());
}

#[test]
fn leds_follow_the_matrix_and_every_header_is_a_separate_row() {
    let zone = |name: &str, start, count| LedZone {
        name: name.into(),
        start,
        count,
    };
    let keyboard = shape(Element::Keyboard, 2, &[], &vec![Some((0.25, 1.)), None]);
    let spots = keyboard.spots();
    assert_eq!(keyboard.board_size().first_row, 1);
    assert_eq!((spots[0].x, spots[0].y), (0.25, 1.));
    assert_eq!((spots[1].x, spots[1].y), (0.5, 0.5));
    let zones = [zone("D_LED1", 0, 4), zone("Logo", 4, 1)];
    let Shape::Zones(spots) = shape(Element::Motherboard, 5, &zones, &vec![]) else {
        panic!()
    };
    assert_eq!(spots.len(), 5);
    assert_eq!((spots[0].x, spots[0].y), (0.125, 0.25));
    assert_eq!((spots[4].x, spots[4].y), (0.5, 0.75));
    let single = [zone("A", 0, 1), zone("B", 1, 1)];
    assert_eq!(
        shape(Element::Gpu, 2, &single, &vec![]),
        Shape::line(Element::Gpu, 2)
    );
}

#[test]
fn a_look_paints_every_led_of_a_controller() {
    let mut look = Look::default();
    look.lighting.effect = ngine_core::config::Effect::Solid;
    look.lighting.color = Rgb(1, 2, 3);
    let board = BOARDS.identify(found("B550", 0, "HID: 1", 18)).unwrap();
    let moment = Default::default();
    let frame = lights::paint(&moment, board.part, &board.shape, &look).unwrap();
    assert_eq!(frame.zones.len(), board.device.leds);
}
#[test]
fn aliases_identify_duplicate_and_unnamed_outputs_without_changing_ranges() {
    let zones = vec![
        LedZone {
            name: "RGB".into(),
            start: 0,
            count: 3,
        },
        LedZone {
            name: "RGB".into(),
            start: 3,
            count: 7,
        },
        LedZone {
            name: String::new(),
            start: 10,
            count: 1,
        },
    ];
    let names = zone_list(zones.clone(), None);
    assert_eq!(names[0].name, "RGB");
    assert_eq!(names[1].name, "RGB #2");
    assert_eq!(names[2].name, "LED 3");
    for (before, after) in zones.iter().zip(names.iter()) {
        assert_eq!((before.start, before.count), (after.start, after.count));
    }
}
