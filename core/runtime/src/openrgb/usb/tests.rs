use super::*;
use crate::{
    config::Rgb,
    openrgb::{
        self,
        tests::{describe, expect, frame, recolor, report_data, server},
    },
};
use std::io::{Read, Write};

use super::super::modes;

fn sdk(kind: u32, port: &str) -> Controller {
    Controller {
        name: "Previously unknown controller".into(),
        vendor: "Example".into(),
        kind,
        leds: 2,
        location: port.into(),
    }
}

fn mode(name: &str, flags: u32) -> Vec<u8> {
    modes::tests::wire(name, [0, flags, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], &[])
}

fn wire(device: &Controller, modes: &[Vec<u8>]) -> Vec<u8> {
    describe(
        device,
        modes,
        0,
        &[("Logo", 0, 1, &[]), ("Scroll Wheel", 0, 1, &[])],
    )
}

#[test]
fn any_sdk_kind_and_transport_can_supply_the_layout() {
    for kind in (0..=21).chain([4321]) {
        let device = sdk(kind, "I2C: 2 address 0x55");
        let binary = wire(&device, &[mode("Direct", 0x20)]);
        let info = found(openrgb::parse_controller(&binary, 5).unwrap());
        assert_eq!(info.device, device);
        assert!(info.paintable);
        assert_eq!(info.zones[1].start, 1);
        assert_eq!(info.zones[1].name, "Scroll Wheel");
        assert!(info.digital.is_none());
        assert_eq!(identify(&device).unwrap().len(), 32);
    }
    let keyboard = sdk(5, "Bluetooth: 123");
    let payload = describe(
        &keyboard,
        &[mode("Custom", 0x20)],
        0,
        &[("Keys", 2, 2, &[1, 2, 0, 1])],
    );
    let found = found(openrgb::parse_controller(&payload, 5).unwrap());
    assert_eq!(position(&found.device), Element::Keyboard);
    assert_eq!(found.positions.len(), 2);
    assert!(found.paintable);
    assert_eq!(position(&sdk(1, "")), Element::Ram);
    assert_eq!(position(&sdk(20, "")), Element::Monitor);
    assert_eq!(position(&sdk(99, "")), Element::Strip);
}

#[test]
fn identical_product_names_do_not_replace_physical_identity() {
    let win = r"\\?\hid#vid_aaaa&pid_bbbb&mi_02#A";
    for path in [win, "/dev/hidraw77"] {
        let controller = sdk(6, &format!("HID: {path}"));
        let id = identify_with(&controller, |actual| {
            assert_eq!(actual, path);
            Some("native-id".into())
        });
        assert_eq!(id.as_deref(), Some("native-id"));
    }
    assert!(identify_with(&sdk(6, win), |_| None).is_none());
    let first = sdk(1, "I2C: 4 address 0x55");
    let next = sdk(1, "I2C: 4 address 0x56");
    assert_ne!(identify(&first), identify(&next));
    assert_eq!(
        identify(&first),
        identify(&Controller {
            leds: 300,
            ..first.clone()
        })
    );
}

#[test]
fn settings_and_animation_depend_on_volatile_sdk_capabilities() {
    let device = sdk(12, "USB: 8");
    for name in ["Direct", "Custom", "Static"] {
        let info = |flags| {
            found(openrgb::parse_controller(&wire(&device, &[mode(name, flags)]), 5).unwrap())
        };
        assert!(info(0x20).paintable);
        assert!(info(0x120).paintable); // Manual save is never requested.
        assert!(!info(0x220).paintable);
        assert!(!info(0x220).has_effects);
    }
    let preset = found(openrgb::parse_controller(&wire(&device, &[mode("Wave", 0)]), 5).unwrap());
    assert!(preset.has_effects && !preset.paintable);
    let unknown = found(openrgb::parse_controller(&wire(&device, &[]), 5).unwrap());
    assert!(!unknown.paintable && !unknown.has_effects);
}

#[test]
fn broken_driver_does_not_hide_unrelated_devices_on_the_same_server() {
    let device = sdk(1, "SMBus: 2 address 0x50");
    let payload = wire(&device, &[mode("Direct", 0x20)]);
    let (mut client, job) = server(move |socket| {
        expect(socket, 0, 0, &[]);
        socket.write_all(&frame(0, 0, &2u32.to_le_bytes())).unwrap();
        report_data(socket, 0, &[1, 2, 3]);
        report_data(socket, 1, &payload);
    });
    let discovered = client
        .lenient()
        .unwrap()
        .into_iter()
        .flatten()
        .map(found)
        .collect::<Vec<_>>();
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].device, device);
    job.join().unwrap();
}

#[test]
fn socket_frames_keep_zone_order_then_stop_when_an_identical_unit_takes_the_index() {
    for kind in [0, 1, 5, 6, 20, 999] {
        let device = sdk(kind, "Bus A");
        let colors = (0..device.leds)
            .map(|i| Rgb(i as u8, 89, 222))
            .collect::<Vec<_>>();
        let packet = openrgb::led_packet(&colors);
        let description = wire(&device, &[mode("Direct", 0x20)]);
        let twin = wire(&sdk(kind, "Bus B"), &[mode("Direct", 0x20)]);
        let (client, job) = server(move |socket| {
            expect(socket, 0, 0, &[]);
            socket.write_all(&frame(0, 0, &2u32.to_le_bytes())).unwrap();
            report_data(socket, 0, &twin);
            report_data(socket, 1, &description);
            report_data(socket, 1, &description);
            expect(socket, 1, 1050, &packet);
            report_data(socket, 1, &recolor(&description, &packet[6..]));
            report_data(socket, 1, &twin);
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        });
        let mut stream = client.stream(&device).unwrap();
        stream.set_colors(&colors).unwrap();
        assert_eq!(
            stream.set_colors(&colors).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        assert!(stream.set_colors(&colors).is_err());
        drop(stream);
        job.join().unwrap();
    }
}
