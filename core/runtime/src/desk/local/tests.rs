use super::*;
use crate::{
    desk::{Ambient, Impact},
    lights::{self, Renderer},
};

fn profile(mode: SyncMode) -> SyncProfile {
    SyncProfile {
        mode,
        intensity: 0.82,
        backdrop: Backdrop::Tide,
        brightness: 0.8,
        ..Default::default()
    }
}

#[test]
fn legacy_controls_keep_their_phase_until_the_user_chooses_studio_parameters() {
    let mut look: Look =
        serde_json::from_str(r#"{"lighting":{"effect":"wave","brightness":0.41}}"#).unwrap();
    assert_eq!(look.lighting.profile().mode, SyncMode::Effect(Effect::Wave));
    let mut expected = look.clone();
    expected.lighting.brightness = 0.73;
    let mut p = look.lighting.profile();
    p.brightness = 0.73;
    look.lighting.update_profile(p);
    assert_eq!(look, expected);
    assert!(!serde_json::to_string(&look).unwrap().contains("studio_v1"));
    let first = Lighting::default().profile();
    let studio = SyncProfile::default();
    assert_eq!(
        (first.color, first.accent, first.brightness),
        (studio.color, studio.accent, studio.brightness)
    );
    p.intensity = 0.4;
    look.lighting.update_profile(p);
    assert_eq!(look.lighting.profile(), p);
    assert!(look.lighting.studio.is_some());
}

#[test]
fn local_and_studio_sample_the_same_scene_at_the_same_instant() {
    let points = [
        Spot::new(0.1, 0.2),
        Spot::new(0.48, 0.55),
        Spot::new(0.9, 0.7),
    ];
    let shape = Shape::zones(points);
    let mut moment = Moment::default();
    moment.time = 3.125;
    let impulses = vec![Impulse {
        origin: Point { x: 30., y: 17. },
        age: 0.13,
    }];
    moment.desk = Some(impulses.clone());
    let mut waves = Vec::new();
    let mut modes: Vec<_> = Effect::GROUPS
        .into_iter()
        .flat_map(|(_, list)| list)
        .filter_map(|(e, _)| SyncMode::from_effect(*e))
        .collect();
    modes.extend([SyncMode::Wave, SyncMode::Audio]);
    modes.extend(
        Ambient::GROUPS
            .into_iter()
            .flatten()
            .map(|(e, _)| SyncMode::Ambient(*e)),
    );
    modes.extend(Impact::ALL.map(|(e, _)| SyncMode::Impact(e)));
    for mode in modes {
        let p = profile(mode);
        let mut look = Look::default();
        look.lighting.set_profile(p);
        let saved = serde_json::to_vec(&look).unwrap();
        let look: Look = serde_json::from_slice(&saved).unwrap();
        assert_eq!(look.lighting.profile(), p);
        let surface = if mode == SyncMode::Desk {
            &moment.layout
        } else {
            &SURFACE
        };
        let frame = SyncFrame::from_impulses(p, surface.clone(), impulses.clone(), 3125);
        let local = lights::paint(&moment, Element::Mouse, &shape, &look).unwrap();
        let expected = points.map(|s| frame.instance_point(Element::Mouse, None, s.x, s.y));
        assert_eq!(local.zones, expected, "{mode:?}");
        let keyboard = lights::paint(
            &moment,
            Element::Keyboard,
            &Shape::Keys { full: true },
            &look,
        )
        .unwrap();
        let key = frame.sampler(Element::Keyboard, None);
        for k in KEYS {
            assert_eq!(
                keyboard.key(k.hid),
                Some(key.key(k.x, k.row.into())),
                "{mode:?}"
            );
        }
        if matches!(mode, SyncMode::Wave | SyncMode::Effect(Effect::Wave)) {
            waves.push(local);
        }
    }
    assert_ne!(waves[0], waves[1]);
}

#[test]
fn the_local_desk_uses_instance_positions_but_does_not_inherit_a_group_effect() {
    let mut moment = Moment::default();
    let part = Element::Mouse;
    for id in ["one", "two"] {
        moment.layout.assign(part, id, id);
    }
    let second = moment.layout.slots(part).nth(1).unwrap();
    moment.layout.move_to(second, 58., 26.);
    moment
        .layout
        .assign_effect(second, 7, profile(SyncMode::Solid));
    let origin = moment.layout.instance_point(part, Some("one"), 0.5, 0.5);
    moment.desk = Some(vec![Impulse { origin, age: 0. }]);
    let mut look = Look::default();
    look.lighting.set_profile(profile(SyncMode::Desk));
    moment.step_studio([&look.lighting].into_iter());
    let shape = Shape::zones([Spot::new(0.5, 0.5)]);
    let read = |id| {
        lights::paint_for(&moment, part, Some(id), &shape, &look)
            .unwrap()
            .zones[0]
    };
    assert_ne!(read("one"), read("two"));
    let frame = &moment.studio.tracks[0].frame;
    assert_eq!(
        read("two"),
        frame.at(moment.layout.instance_point(part, Some("two"), 0.5, 0.5))
    );
}

#[test]
fn slow_desk_and_legacy_lights_share_events_without_truncating_the_slow_wave() {
    let mut moment = Moment::default();
    let mut light = Lighting::default();
    let mut p = profile(SyncMode::Desk);
    p.speed = 0.;
    light.set_profile(p);
    let origin = moment.layout.keyboard(3., 2.);
    let pulses = vec![Impulse { origin, age: 4. }, Impulse { origin, age: 1. }];
    moment.desk = Some(pulses.clone());
    moment.step_studio([&light].into_iter());
    let studio = SyncFrame::from_impulses(p, moment.layout.clone(), pulses.clone(), 100);
    assert_eq!(moment.studio.tracks[0].frame.events, studio.events);
    assert_eq!(studio.events.len(), 2);
    assert_eq!(moment.desk.as_deref(), Some(&pulses[1..]));
}

#[test]
fn a_local_script_survives_reload_without_external_files_and_rejects_mismatches() {
    let source = "slider gain \"Gain\" = 1 from 0 to 4\ncolor = color1 * gain";
    let program = Program::parse(source).unwrap();
    let mut p = profile(SyncMode::Script(program.script()));
    p.knobs = program.defaults();
    let mut look = Look::default();
    look.lighting.set_script(p, source).unwrap();
    p.knobs[0] = 0.2;
    look.lighting.update_profile(p);
    let mut json = serde_json::to_value(&look).unwrap();
    let mut saved: Look = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(saved.lighting.script_source(), Some(source));
    assert_eq!(
        saved.lighting.script_program().unwrap().script(),
        program.script()
    );
    assert_eq!(saved.lighting.profile(), p);
    let mut moment = Moment::default();
    moment.time = 0.125;
    let shape = Shape::zones([Spot::new(0.5, 0.5)]);
    let shared = SyncFrame::new(p, SURFACE.clone(), vec![], 125).with_script(Some(&program));
    let own = lights::paint(&moment, Element::Mouse, &shape, &saved).unwrap();
    assert_eq!(
        own.zones,
        [shared.at(Point {
            x: WIDTH / 2.,
            y: HEIGHT / 2.
        })]
    );
    assert!(saved.lighting.set_script(p, "color = color2").is_err());
    assert_eq!(saved, look);
    json["lighting"]["studio_v1"]["source"] = serde_json::json!("color = color2");
    assert!(serde_json::from_value::<Look>(json).is_err());
    saved.lighting.set_profile(profile(SyncMode::Rainbow));
    assert_eq!(saved.lighting.script_source(), None);
}

#[test]
fn the_live_renderer_reuses_a_profile_and_preserves_manual_leds() {
    let mut look = Look::default();
    look.lighting
        .set_profile(profile(SyncMode::Ambient(Ambient::Silk)));
    let pinned = Rgb(13, 61, 42);
    look.zones.insert(0, pinned);
    look.keys.insert(KEYS[2].hid, pinned);
    let mut renderer = Renderer::default();
    renderer.step([&look.lighting, &look.lighting].into_iter());
    assert_eq!(renderer.moment.studio.tracks.len(), 1);
    let board = renderer
        .paint(Element::Keyboard, &Shape::Keys { full: true }, &look)
        .unwrap();
    let mouse = renderer
        .paint(Element::Mouse, &Shape::line(Element::Mouse, 3), &look)
        .unwrap();
    assert_eq!(board.key(KEYS[2].hid), Some(pinned.scale(0.8)));
    assert_eq!(mouse.zones[0], pinned.scale(0.8));
    renderer.step(std::iter::empty());
    assert!(renderer.moment.studio.tracks.is_empty());
}
