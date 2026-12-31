use super::*;
#[path = "emulator.rs"]
mod emulator;
use ngine_core::{
    bindings::Deck,
    desk::{SyncProfile, studio::Library},
    game::{Source, View},
    osd,
};
pub(super) fn patch(i: &Item, op: &str, v: Value) -> Action {
    Action {
        id: String::new(),
        target: i.id.clone(),
        version: i.version.clone(),
        action: op.into(),
        changes: v.as_object().unwrap().clone(),
    }
}
#[test]
fn overlay_scopes_and_lost_updates() {
    let mut s = osd::Settings::default();
    let live = Access {
        control: true,
        ..Default::default()
    };
    let full = Access {
        hub: true,
        ..Default::default()
    };
    let i = media::overlay(&s, None, &full);
    let change = patch(
        &i,
        "apply",
        json!({"gb":"true","scope":version(&osd::Scope::Both)}),
    );
    assert_eq!(
        media::patch_overlay(&mut s, &live, &change),
        Err(Failure::Denied)
    );
    assert_eq!(
        media::patch_overlay(&mut s, &Access::default(), &change),
        Err(Failure::Denied)
    );
    let before = s.clone();
    s.enabled = !s.enabled;
    assert_eq!(
        media::patch_overlay(&mut s, &full, &change),
        Err(Failure::Conflict)
    );
    s = before;
    media::patch_overlay(&mut s, &full, &change).unwrap();
    assert_eq!(s.default_layout.scope, osd::Scope::Both);
    assert!(s.default_layout.memory_gb);
    let i = media::overlay(&s, None, &full);
    assert_eq!(
        media::patch_overlay(
            &mut s,
            &full,
            &patch(&i, "apply", json!({"frames":["fake"]}))
        ),
        Err(Failure::Invalid)
    );
}
#[test]
fn mobile_recording_does_not_create_new_sources() {
    let g = ngine_core::moments::Game {
        path: r"C:\private\my-game.exe".into(),
        class: "hidden".into(),
        folder: r"C:\private\clips".into(),
        enabled: true,
        sound: true,
        discord: false,
        discord_volume: 100,
        game_volume: 100,
        mic_volume: 100,
        microphone: None,
        high: false,
        before: 20,
        after: 5,
        kill: true,
        death: false,
        assist: false,
        other: false,
    };
    let c = ngine_core::moments::Config {
        games: vec![g.clone()],
        ..Default::default()
    };
    let i = media::game(&c, &g);
    let encoded = serde_json::to_string(&i).unwrap();
    assert!(!encoded.contains("private") && !encoded.contains("hidden"));
    for key in ["mic", "discord", "path", "enabled", "folder"] {
        assert_eq!(
            i.check(&patch(&i, "apply", json!({(key):true}))),
            Err(Failure::Denied)
        );
    }
    assert!(
        i.check(&patch(&i, "apply", json!({"game":50,"after":10})))
            .is_ok()
    );
}
#[test]
fn remote_macro_targets_only_the_requested_device_and_profile() {
    let mut d = Deck::default();
    let i = profiles::profile("example", "Mouse", &d, 1);
    let create = patch(
        &i,
        "create",
        json!({"name":"Example","app":"example.exe","enabled":true}),
    );
    assert!(profiles::patch(&mut d, "another", "Mouse", true, &create).is_err());
    profiles::patch(&mut d, "example", "Mouse", true, &create).unwrap();
    assert!(d.enabled && d.selected == 1);
    let i = profiles::macro_item("example", "Mouse", &d, true, None);
    let a = patch(
        &i,
        "create",
        json!({"name":"Key","source":"5","steps":[{"kind":"press","key":"65"},{"kind":"delay","ms":40},{"kind":"release","key":"65"}]}),
    );
    profiles::patch(&mut d, "example", "Mouse", true, &a).unwrap();
    assert_eq!(d.profiles[1].macros.len(), 1);
    assert_eq!(d.profiles[1].bindings[0].source, 5);
    assert!(d.profiles[0].bindings.is_empty());
    assert_eq!(
        profiles::patch(&mut d, "example", "Mouse", true, &a),
        Err(Failure::Conflict)
    );
}
#[test]
fn lights_use_the_shared_catalogue_preserving_pc_consent() {
    let mut s = SyncProfile::default();
    let mut i = Item::new("rgb-live", "rgb", "", "");
    lighting::effect(&mut i, &s);
    i.action("apply", "", false, false);
    let a = patch(
        &i,
        "apply",
        json!({"source":version(&Source::Lightsync),"view":version(&View::Lighting),"color":"#CE54AF","speed":36}),
    );
    i.check(&a).unwrap();
    let before = s.pc;
    lighting::edit(&mut s, &a).unwrap();
    assert_eq!(s.pc, before);
    assert_eq!(s.game_source, Source::Lightsync);
    assert_eq!(model::color(s.color), "#CE54AF");
    for key in ["pc", "screen", "script", "path"] {
        assert_eq!(
            i.check(&patch(&i, "apply", json!({(key):true}))),
            Err(Failure::Denied)
        );
    }
}
#[test]
fn studio_membership_rejects_foreign_slots() {
    let mut b = Library::default();
    let id = b.add_group("Group").unwrap();
    let mut cards = Vec::new();
    lighting::studio(&b, &mut cards);
    let group = cards
        .iter()
        .find(|i| i.id == format!("rgb-group-{id}"))
        .unwrap();
    let invalid = patch(group, "apply", json!({"members":["not-a-slot"]}));
    assert_eq!(
        lighting::update_studio(&mut b, &invalid),
        Err(Failure::Invalid)
    );
    let a = patch(group, "apply", json!({"members":["0"]}));
    lighting::update_studio(&mut b, &a).unwrap();
    assert_eq!(b.groups[0].members.len(), 1);
}

#[test]
fn assignments_require_a_real_layer_before_a_shifted_shortcut() {
    let mut deck = Deck::default();
    let data = json!({"source":"6","output":"key-65","layer":true,"ctrl":true});
    let i = profiles::assignments("same", "Mouse", &deck, true);
    let shifted = patch(&i, "apply", data.clone());
    assert_eq!(
        profiles::patch(&mut deck, "same", "Mouse", true, &shifted),
        Err(Failure::Denied)
    );
    let layer = patch(&i, "apply", json!({"source":"5","output":"layer"}));
    profiles::patch(&mut deck, "same", "Mouse", true, &layer).unwrap();
    let i = profiles::assignments("same", "Mouse", &deck, true);
    profiles::patch(&mut deck, "same", "Mouse", true, &patch(&i, "apply", data)).unwrap();
    let b = &deck.profiles[0].bindings[1];
    assert!(b.shifted);
    assert!(matches!(b.action,ngine_core::bindings::Action::Key(c) if c.key==65 && c.ctrl));
}

#[test]
fn group_overrides_follow_studio_and_route_coordinates_are_bounded() {
    use ngine_core::desk::SyncMode;
    let mut b = Library::default();
    let id = b.add_group("Group").unwrap();
    let mut cards = Vec::new();
    lighting::studio(&b, &mut cards);
    let led = cards
        .iter()
        .find(|i| i.id == format!("rgb-led-{id}"))
        .unwrap();
    let invalid = patch(
        led,
        "apply",
        json!({"override":true,"effect":version(&SyncMode::Image)}),
    );
    assert_eq!(led.check(&invalid), Err(Failure::Invalid));
    let active = patch(
        led,
        "apply",
        json!({"override":true,"effect":version(&SyncMode::Solid),"color":"#0102AB","pathEnabled":true,"route":[{"id":"start","x":0.0,"y":0.1},{"id":"end","x":0.9,"y":0.8}]}),
    );
    led.check(&active).unwrap();
    lighting::update_studio(&mut b, &active).unwrap();
    assert!(b.active().groups.contains(&id));
    let p = &b.active().effects[&id];
    assert_eq!(p.mode, SyncMode::Solid);
    assert_eq!(model::color(p.color), "#0102AB");
    assert!(p.route.enabled);
    assert_eq!(p.route.end.x, ngine_core::layout::WIDTH);
    let broken = patch(
        led,
        "apply",
        json!({"route":[{"id":"start","x":0.0,"y":0.1},{"id":"start","x":1.1,"y":0}]}),
    );
    assert_eq!(
        lighting::update_studio(&mut b, &broken),
        Err(Failure::Invalid)
    );
    let off = patch(led, "apply", json!({"override":false}));
    lighting::update_studio(&mut b, &off).unwrap();
    assert!(!b.active().effects.contains_key(&id));
}

#[test]
fn mobile_game_source_changes_match_desktop_and_reject_invalid_explicit_views() {
    use crate::lighting::game;
    use ngine_core::desk::SyncMode;
    let mut profile = SyncProfile::default();
    let mut card = Item::new("rgb-live", "rgb", "", "");
    lighting::effect(&mut card, &profile);
    card.action("apply", "", false, false);
    let select = patch(&card, "apply", json!({"effect":version(&SyncMode::Game)}));
    card.check(&select).unwrap();
    lighting::edit(&mut profile, &select).unwrap();
    assert_eq!(
        (profile.game_source, profile.game_view),
        (Source::Auto, View::Lighting)
    );
    let choices = &card.fields.iter().find(|f| f["key"] == "view").unwrap()["options"];
    for source in game::SOURCES {
        for view in game::VIEWS {
            let item = choices
                .as_array()
                .unwrap()
                .iter()
                .find(|o| o["id"] == version(&view))
                .unwrap();
            let offered = item["showIf"]["values"]
                .as_array()
                .unwrap()
                .contains(&json!(version(&source)));
            assert_eq!(offered, source.supports(view));
            let mut p = SyncProfile {
                game_view: view,
                ..profile
            };
            let mut pc = p;
            game::set_source(&mut pc, source);
            let mut a = patch(&card, "apply", json!({"source":version(&source)}));
            lighting::edit(&mut p, &a).unwrap();
            assert_eq!(p, pc);
            a.changes.insert("view".into(), version(&view).into());
            assert_eq!(lighting::edit(&mut p, &a).is_ok(), offered);
        }
    }
}
