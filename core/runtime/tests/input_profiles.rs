//! Publiczny format JSON. Nie uruchamiamy odtwarzacza ani usługi systemowej.
use ngine_core::bindings::{Action, Deck, Device, Step};
use std::path::Path;

#[test]
fn sample_profiles_round_trip_without_starting_or_binding_an_app() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/profiles");
    let temp = tempfile::tempdir().unwrap();
    for (name, mouse) in [("mouse.json", true), ("keyboard.json", false)] {
        let device = Device {
            provider: "razer".into(),
            instance: "test".into(),
            mouse,
        };
        let profile = device.import(&examples.join(name)).unwrap();
        assert!(profile.app.is_empty());
        assert_eq!(profile.bindings[0].action, Action::Layer);
        assert_eq!(profile.bindings[1].action, Action::Macro(1));
        assert_eq!(profile.macros[0].steps.last(), Some(&Step::Up(160)));
        let deck = Deck {
            profiles: vec![profile.clone()],
            ..Deck::default()
        };
        assert!(!deck.enabled);
        deck.validate(mouse).unwrap();
        let path = temp.path().join(name);
        device.export(&path, &profile).unwrap();
        assert_eq!(device.import(&path).unwrap(), profile);
        let other = Device {
            mouse: !mouse,
            ..device
        };
        assert!(other.import(&path).is_err());
    }
}
