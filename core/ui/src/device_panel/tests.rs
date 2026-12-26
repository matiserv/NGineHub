use super::view::{Target, elements};
use ngine_core::{
    device::{LightZone, MouseButton, Setting},
    layout::Element,
};

use crate::stage::{Side, zone_place};

#[test]
fn only_mouse_pages_group_response_with_sensitivity() {
    use super::{DeviceKind, Range, Topic};
    for range in [Range::All, Range::WithoutEqualiser] {
        assert_eq!(
            range.tab_topic(DeviceKind::Mouse, Topic::Response),
            Topic::Sensitivity
        );
        assert_eq!(
            range.tab_topic(DeviceKind::Mouse, Topic::Sensitivity),
            Topic::Sensitivity
        );
        assert_eq!(
            range.tab_topic(DeviceKind::Mouse, Topic::Buttons),
            Topic::Buttons
        );
        assert_eq!(
            range.tab_topic(DeviceKind::Keyboard, Topic::Response),
            Topic::Response
        );
    }
    let response = Range::Only(Topic::Response);
    assert_eq!(
        response.tab_topic(DeviceKind::Mouse, Topic::Response),
        Topic::Response
    );
}

#[test]
fn a_button_and_its_modifiers_share_one_place_on_the_drawing() {
    let button = MouseButton::Back;
    let own = Target::of(Element::Mouse, Setting::Button(button));
    assert_eq!(own, Some(Target::Button(button)));
    assert_eq!(
        own,
        Target::of(Element::Mouse, Setting::ButtonModifiers(button))
    );
    // Poza myszą nie wiemy, gdzie jest przycisk, więc trafia na zwykłą listę.
    assert_eq!(Target::of(Element::Wheel, Setting::Button(button)), None);
}

#[test]
fn every_named_zone_lies_on_every_drawing() {
    for element in elements() {
        for zone in [
            LightZone::Logo,
            LightZone::Wheel,
            LightZone::Top,
            LightZone::Middle,
            LightZone::Bottom,
            LightZone::Left,
            LightZone::Right,
        ] {
            let place = zone_place(element, zone, 0);
            assert!((0. ..=1.).contains(&place.x) && (0. ..=1.).contains(&place.y));
            assert_ne!(place.side, Side::Inside);
        }
    }
}
