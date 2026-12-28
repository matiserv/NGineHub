//! Public wire observations. See docs/usb-logitech-steel-asus.md for sources,
//! normalisation and which parts of each exchange were captured.

use super::{Fake, keyboard};
use crate::gadget::{Session, feature};
use lifengine_core::{
    catalog::{Product, Protocol},
    config::Rgb,
    gadget::{Effect, Kind},
    hidpp::{Answer, Call},
    lamps,
    onboard::Shape,
};

#[test]
fn hidpp_profile_descriptors_match_public_replies() {
    // Product, response header including the original software ID, first
    // eleven data bytes, expected profile count, button count and page size.
    // Unused trailing bytes in these 20-byte reports were all zero.
    let samples = [
        // G502, G502 Proteus Spectrum, G Pro Wireless (USB captures)
        (0xc07d, "11ff0e0e01010103030b1001000a01", (3, 11, 256)),
        (0xc332, "11ff0e0d01020103030b1001000a01", (3, 11, 256)),
        (0xc088, "1101090e0103010501081000ff0a04", (5, 8, 255)),
        // G502 HERO, LIGHTSPEED, X PLUS
        (0xc08b, "11ff0c0801020105050b1001000a01", (5, 11, 256)),
        (0xc08d, "1101090801030105010b1000ff0a04", (5, 11, 255)),
        (0xc095, "11ff0b0801050105020b1000ff0a04", (5, 11, 255)),
        // G903 HERO (both transports), G900, G903
        (0xc091, "11ff080801040105010c1000ff0a04", (5, 12, 255)),
        (0xc091, "1101080801040105010c1000ff0a04", (5, 12, 255)),
        (0xc081, "11010e0801030105010c1001000a04", (5, 12, 256)),
        (0xc086, "11ff0e0801030105010c1001000a04", (5, 12, 256)),
        // G102/G203 LIGHTSYNC, G203, G403 HERO, G402, G703 HERO
        (0xc092, "11ff0f080104010101061000ff0a01", (1, 6, 255)),
        (0xc084, "11ff0f080102010101060701000a01", (1, 6, 256)),
        (0xc08f, "11ff0f080102010101060701000a01", (1, 6, 256)),
        (0xc07e, "11ff0f080101010101080304000a01", (1, 8, 1024)),
        (0xc090, "1101080b0104010501061000ff0a04", (5, 6, 255)),
    ];
    assert_eq!(feature::ONBOARD.to_be_bytes(), [0x81, 0x00]);
    for (pid, prefix, expected) in samples {
        let product = Product::find(pid).unwrap();
        assert_eq!(
            (product.protocol, product.kind),
            (Protocol::HidPlusPlus, Kind::Mouse)
        );
        let mut reply = [0; 20];
        for (i, byte) in reply[..15].iter_mut().enumerate() {
            *byte = u8::from_str_radix(&prefix[i * 2..i * 2 + 2], 16).unwrap();
        }
        let call = Call {
            device: reply[1],
            index: reply[2],
            function: 0,
        };
        // Never accept another application's packet. For offline replay
        // replace only the client nibble, preserving the function number.
        assert_eq!(call.answer(&reply), None);
        reply[3] = (reply[3] & 0xf0) | 0x0a;
        assert_eq!(call.answer(&reply[..19]), None);
        let Some(Answer::Data(about)) = call.answer(&reply) else {
            panic!("{} descriptor rejected", product.name)
        };
        let shape = Shape::parse(&about).unwrap();
        assert_eq!(
            (shape.profiles, shape.buttons, shape.sector),
            expected,
            "{}",
            product.name
        );
        assert!(shape.shift);
    }
}

#[test]
fn g502_and_pro_wireless_use_their_own_dpi_ranges_and_effect_order() {
    // Feature indices and versions from each startup trace. The current
    // sensitivity is not part of this sample, so only check advertised steps.
    for (pid, dpi, rgb, range, effects) in [
        (
            0xc07d,
            (10usize, 0),
            None,
            [0, 0, 50, 0xe0, 50, 0x2e, 0xe0],
            [0; 4],
        ),
        (
            0xc332,
            (10, 1),
            Some((2usize, 3)),
            [0, 0, 50, 0xe0, 50, 0x2e, 0xe0],
            [0, 1, 10, 3],
        ),
        (
            0xc088,
            (12, 1),
            Some((7, 4)),
            [0, 0, 100, 0xe0, 50, 0x64, 0],
            [0, 1, 3, 10],
        ),
    ] {
        let mut device = Fake {
            wireless: pid == 0xc088,
            ..Default::default()
        };
        device.features.resize(14, (0xffff, 0));
        device.features[dpi.0 - 1] = (0x2201, dpi.1);
        device = device.answer(0x2201, &[1, 0], &range);
        if let Some((index, version)) = rgb {
            device.features[index - 1] = (0x8070, version);
            device = device.answer(0x8070, &[0], &[2, 0, 3]);
            for zone in [0, 1] {
                device = device.answer(0x8070, &[1, zone], &[zone, 0, zone + 1, 4]);
                for (n, effect) in effects.into_iter().enumerate() {
                    let slot = n as u8;
                    device = device.answer(0x8070, &[2, zone, slot], &[zone, slot, 0, effect]);
                }
            }
        }
        let session = Session::open_lights(device, pid).unwrap();
        let sensitivity = session.read_dpi().unwrap().unwrap();
        let expected = if pid == 0xc088 {
            100..=25600
        } else {
            50..=12000
        };
        assert_eq!(
            sensitivity.options,
            expected.step_by(50).collect::<Vec<_>>()
        );
        if rgb.is_none() {
            assert!(session.zones.is_empty());
            assert!(!session.can_sync());
        } else {
            assert_eq!(session.gadget.zones, [1, 2]);
            assert_eq!(session.gadget.effects, Effect::ALL);
            for zone in &session.zones {
                assert_eq!(zone.effects, effects.map(u16::from));
            }
        }
    }
}

#[test]
fn g915_voltage_and_receiver_feature_indices_from_solaar_2253() {
    // Slot 1, voltage feature v3 at 07 and per-key lighting v2 at 0B.
    let mut device = Fake {
        wireless: true,
        ..Default::default()
    };
    device.features.resize(11, (0xffff, 0));
    device.features[6] = (0x1001, 3);
    device.features[10] = (0x8081, 2);
    let device = device.answer(0x1001, &[0], &[0x10, 0x59, 0x80]);
    let session = Session::identify_only(device, 0xc33e).unwrap();
    let keys = session.find(feature::KEY_LIGHTS_NEW).unwrap().unwrap();
    assert_eq!((keys.index, keys.version), (11, 2));
    let battery = session.battery().unwrap().unwrap();
    assert_eq!(battery.millivolts, Some(4185));
    assert!(battery.charging);
    assert_eq!(battery.percent, None);
}

#[test]
fn g_pro_c339_does_not_send_keypad_colours_despite_105_reported_slots() {
    // PeriHub #365, group 1 has a capacity of 0x69. Readback at offset
    // 0x46 skips the entire keypad between the arrows and ISO key.
    for lights_only in [true, false] {
        let device = keyboard()
            .feature(0x8080, 2)
            .answer(0x8080, &[0], &[0, 0x51, 0, 0, 5, 0, 2, 1])
            .answer(0x8080, &[1, 0, 1], &[0, 0x69, 0xff, 0xff, 0xff])
            .answer(0x8080, &[1, 0, 0x10], &[0, 1])
            .answer(0x8080, &[1, 0, 0x40], &[0, 4]);
        let mut session = if lights_only {
            Session::open_lights(device, 0xc339)
        } else {
            Session::open(device, 0xc339)
        }
        .unwrap();
        assert_eq!(session.gadget.kind, Kind::Keyboard);
        assert!(session.gadget.lamps.contains(&0x52));
        assert!(session.gadget.lamps.contains(&0x64));
        assert!(
            !session
                .gadget
                .lamps
                .iter()
                .any(|&lamp| lamps::is_keypad(lamp))
        );
        let frame = super::keys(Rgb(0, 0xc7, 0xbe), &[]);
        assert!(session.show_frame(Some(&frame)));
        let packets = session.talk().sent(0x8080, 3);
        assert!(packets.len() > 5);
        assert_eq!(
            packets[5][4..12],
            [0x4a, 0, 0xc7, 0xbe, 0x4b, 0, 0xc7, 0xbe]
        );
        assert_eq!(
            packets[5][36..44],
            [0x52, 0, 0xc7, 0xbe, 0x64, 0, 0xc7, 0xbe]
        );
    }
}

#[test]
fn g815_addressing_matches_the_g_keys_logo_and_media_captures() {
    // The test supplies a reduced availability bitmap. The addresses
    // and RGB arguments below are from the colour-change captures.
    let mut page = [0; 16];
    for zone in [
        0x99usize, 0x9b, 0x9c, 0x9d, 0x9e, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xd2,
    ] {
        let bit = zone - 112;
        page[2 + bit / 8] |= 1 << (bit % 8);
    }
    let device = keyboard()
        .feature(0x8081, 2)
        .answer(0x8081, &[0, 0, 1], &page);
    let session = Session::open_lights(device, 0xc33f).unwrap();
    let index = |lamp| {
        let number = lamps::zone(lamp).unwrap();
        session
            .lamps
            .as_ref()
            .unwrap()
            .list
            .iter()
            .position(|l| l.number == number)
            .unwrap()
    };
    let orange = Rgb(0xfd, 0x76, 0);
    let keys: Vec<_> = (0x101..=0x105).map(|key| (index(key), orange)).collect();
    session.send_lamps(&keys).unwrap();
    let group = session.talk().sent(0x8081, 6);
    assert_eq!(group[0][..8], [0xfd, 0x76, 0, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8]);
    session.send_lamps(&[(index(0x201), orange)]).unwrap();
    let violet = Rgb(0x8d, 0x40, 0xff);
    for lamp in [0x401, 0x3b6, 0x3cd, 0x3b5, 0x3e2] {
        session.send_lamps(&[(index(lamp), violet)]).unwrap();
    }
    let single = session.talk().sent(0x8081, 1);
    assert_eq!(single.len(), 6);
    assert_eq!(single[0][..4], [0xd2, 0xfd, 0x76, 0]);
    for (packet, number) in single[1..].iter().zip([0x99, 0x9e, 0x9b, 0x9d, 0x9c]) {
        assert_eq!(packet[..4], [number, 0x8d, 0x40, 0xff]);
    }
    assert_eq!(session.talk().sent(0x8081, 7), [[0; 5]; 7]);
}
