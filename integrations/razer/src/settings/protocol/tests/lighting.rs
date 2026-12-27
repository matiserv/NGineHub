use super::super::lighting::Kind;
use super::*;

fn effect(kind: Kind) -> (Setting, Value) {
    (Setting::Effect, Value::Number(kind as u32))
}

fn colour(red: u8, green: u8, blue: u8) -> (Setting, Value) {
    (Setting::Colour(1), Value::Colour(Rgb(red, green, blue)))
}

#[test]
fn stored_effects_have_the_documented_bytes() {
    let random = (Setting::RandomColour, Value::Toggle(true));
    let speed = |level| (Setting::Speed, Value::Number(level));
    let left = (Setting::Direction, Value::Number(2));
    type Case<'a> = (&'a [(Setting, Value)], &'a [u8]);
    let cases: [Case; 9] = [
        (
            &[effect(Kind::Static), colour(1, 2, 3)],
            &[9, 15, 2, 1, 1, 1, 0, 0, 1, 1, 2, 3],
        ),
        (
            &[effect(Kind::Breathing), colour(1, 2, 3)],
            &[9, 15, 2, 1, 1, 2, 1, 0, 1, 1, 2, 3],
        ),
        (
            &[effect(Kind::Breathing), random],
            &[6, 15, 2, 1, 1, 2, 0, 0, 0],
        ),
        (&[effect(Kind::Spectrum)], &[6, 15, 2, 1, 1, 3, 0, 0, 0]),
        (
            &[effect(Kind::Wave), left],
            &[6, 15, 2, 1, 1, 4, 2, 0x28, 0],
        ),
        (
            &[effect(Kind::Reactive), speed(4), colour(1, 2, 3)],
            &[9, 15, 2, 1, 1, 5, 0, 1, 1, 1, 2, 3],
        ),
        (
            &[effect(Kind::Starlight), speed(3), colour(1, 2, 3)],
            &[9, 15, 2, 1, 5, 7, 0, 1, 1, 1, 2, 3],
        ),
        (
            &[effect(Kind::Starlight), random],
            &[6, 15, 2, 1, 5, 7, 0, 2, 0],
        ),
        (
            &[effect(Kind::Wheel), left],
            &[6, 15, 2, 1, 5, 10, 2, 0x28, 0],
        ),
    ];
    for (changes, bytes) in cases {
        // Dioda 01 to rolka myszy, a 05 to klawiatura.
        let pid = if bytes[4] == 1 { 0x00b9 } else { 0x0287 };
        let mut device = Virtual::for_model(pid);
        let before = open(&mut device, pid);
        save(&mut device, pid, &before, changes).unwrap();
        assert_eq!(body(&device.writes[0]), bytes);
        assert_eq!(device.writes.len(), 1);
    }
}

#[test]
fn an_effect_reaches_every_zone_and_is_read_back() {
    let mut device = Virtual::default();
    let before = open(&mut device, 0x00cb);
    assert_eq!(before.number(Setting::Effect), Some(0));
    assert!(before.not_reported.is_empty());
    let changes = [effect(Kind::Static), colour(255, 0, 0)];
    let saved = save(&mut device, 0x00cb, &before, &changes).unwrap();
    let zones: Vec<_> = device.writes.iter().map(|report| report[9]).collect();
    assert_eq!(zones, [0x01, 0x04, 0x0a]);
    assert_eq!(saved.colour(Setting::Colour(1)), Some(Rgb(255, 0, 0)));
    // Inny kolor jednej strefy to stan, którego panel nie potrafi opisać.
    device.effects.insert((1, 0x04), vec![3, 0, 0, 0]);
    let mixed = open(&mut device, 0x00cb);
    assert_eq!(mixed.number(Setting::Effect), Some(u32::MAX));
    assert_eq!(mixed.colour(Setting::Colour(1)), None);
}

#[test]
fn two_colour_breathing_from_the_device_survives_other_changes() {
    let mut device = Virtual::default();
    let two_colours = vec![2, 2, 0, 2, 1, 2, 3, 4, 5, 6];
    device.effects.insert((1, 0x05), two_colours.clone());
    let before = open(&mut device, 0x0257);
    assert_eq!(before.number(Setting::Effect), Some(u32::MAX));
    let dimmer = [(Setting::Brightness, Value::Number(50))];
    save(&mut device, 0x0257, &before, &dimmer).unwrap();
    assert_eq!(body(&device.writes[0]), [3, 15, 4, 1, 5, 128]);
    assert_eq!(device.effects[&(1, 0x05)], two_colours);
}

#[test]
fn effects_without_readback_show_the_last_saved_value() {
    let mut device = Virtual::default();
    let before = open(&mut device, 0x0084);
    assert_eq!(before.not_reported, [Setting::Effect]);
    let changes = [effect(Kind::Static), colour(1, 2, 3)];
    let saved = save(&mut device, 0x0084, &before, &changes).unwrap();
    assert_eq!(saved.colour(Setting::Colour(1)), Some(Rgb(1, 2, 3)));
    // Zapis innej opcji nie wysyła efektu drugi raz.
    device.writes.clear();
    let dimmer = [(Setting::Brightness, Value::Number(10))];
    let dimmed = save(&mut device, 0x0084, &saved, &dimmer).unwrap();
    assert!(device.writes.iter().all(|report| report[7] == 4));
    assert_eq!(dimmed.colour(Setting::Colour(1)), Some(Rgb(1, 2, 3)));
}

#[test]
fn accessories_without_any_readback_are_marked_as_assumed() {
    let mut device = Virtual::default();
    let before = open(&mut device, 0x0c04);
    assert_eq!(before.origin, Origin::Assumed);
    assert_eq!(before.storage, Storage::Device);
    save(&mut device, 0x0c04, &before, &[effect(Kind::Spectrum)]).unwrap();
    assert_eq!(device.writes[0][1], 0x3f);
    assert_eq!(body(&device.writes[0]), [6, 15, 2, 1, 0, 3, 0, 0, 0]);
}

#[test]
fn charging_pad_returns_to_its_own_effects_before_saving_one() {
    let mut device = Virtual::default();
    let before = open(&mut device, 0x0f26);
    save(&mut device, 0x0f26, &before, &[effect(Kind::Spectrum)]).unwrap();
    assert_eq!(device.writes[0][1], 0x3f);
    assert_eq!(body(&device.writes[0]), [2, 0, 4, 0, 0]);
    assert_eq!(device.writes[1][1], 0x1f);
}

#[test]
fn keyboard_history_and_saves_are_bound_to_the_bank_even_without_a_selector() {
    for pid in [0x02a7, 0x02cf, 0x02ea] {
        let mut device = Virtual::for_model(pid);
        let before = open(&mut device, pid);
        assert_eq!(before.profiles, None);
        assert_eq!(before.physical_profile, Some(1));
        device.active_profile = 2;
        let now = open(&mut device, pid);
        assert_eq!(now.physical_profile, Some(2));
        let point = ngine_core::device::history::Point::of(&before);
        match before.origin {
            Origin::Assumed => assert!(point.is_none()),
            _ => assert!(!point.unwrap().fits(&now)),
        }
        assert_eq!(
            save(&mut device, pid, &before, &[effect(Kind::Spectrum)]),
            Err(Error::ChangedMeanwhile)
        );
        assert!(device.writes.is_empty());
    }
}

#[test]
fn keyboards_with_profiles_save_light_in_the_active_one() {
    let mut device = Virtual {
        active_profile: 3,
        ..Default::default()
    };
    let before = open(&mut device, 0x02a7);
    assert_eq!(before.profiles, None);
    save(&mut device, 0x02a7, &before, &[effect(Kind::Spectrum)]).unwrap();
    assert_eq!(body(&device.writes[0]), [6, 15, 2, 3, 5, 3, 0, 0, 0]);
}

#[test]
fn changing_the_effect_offers_only_its_own_parameters() {
    let mut device = Virtual::default();
    let before = open(&mut device, 0x0287);
    let steady = edit(0x0287, &before, &[effect(Kind::Static), colour(1, 2, 3)]);
    assert_eq!(steady.number(Setting::Speed), None);
    let reactive = edit(0x0287, &steady, &[effect(Kind::Reactive)]);
    assert_eq!(reactive.colour(Setting::Colour(1)), Some(Rgb(1, 2, 3)));
    assert!(reactive.number(Setting::Speed).is_some());
    let wave = edit(0x0287, &reactive, &[effect(Kind::Wave)]);
    assert_eq!(wave.colour(Setting::Colour(1)), None);
    assert_eq!(wave.number(Setting::Direction), Some(1));
    let random = edit(
        0x0287,
        &wave,
        &[
            effect(Kind::Breathing),
            (Setting::RandomColour, Value::Toggle(true)),
        ],
    );
    assert_eq!(random.colour(Setting::Colour(1)), None);
    assert_eq!(random.number(Setting::Direction), None);
}
