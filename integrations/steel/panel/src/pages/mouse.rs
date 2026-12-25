//! Mysz: każdy model pokazuje tylko to, co potrafi.

use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, px};
use steelngine_core::ConnectedMouse;
use steelngine_core::config::MouseButton;
use steelngine_core::keys::{EXTRA, extra_hid, hid_name};
use steelngine_core::lamps;
use steelngine_core::mice::{self, Profile, RIVAL_5};

use super::{lighting, untested};
use crate::capture::Goal;
use crate::panel::Panel;
use crate::widgets::*;

const MEDIA: [(u8, &str); 6] = [
    (0xcd, "Odtwarzaj / pauza"),
    (0xb5, "Następny utwór"),
    (0xb6, "Poprzedni utwór"),
    (0xe9, "Głośniej"),
    (0xea, "Ciszej"),
    (0xe2, "Wycisz dźwięk"),
];

fn name(button: MouseButton) -> String {
    match button {
        MouseButton::Disabled => ngine_core::t!("steel.mouse.disabled").into(),
        MouseButton::Button(1) => ngine_core::t!("steel.mouse.left_button").into(),
        MouseButton::Button(2) => ngine_core::t!("steel.mouse.right_button").into(),
        MouseButton::Button(3) => ngine_core::t!("steel.mouse.middle_button").into(),
        MouseButton::Button(4) => ngine_core::t!("steel.mouse.back").into(),
        MouseButton::Button(5) => ngine_core::t!("steel.mouse.forward").into(),
        MouseButton::Button(51) => ngine_core::t!("steel.mouse.tilt_left").into(),
        MouseButton::Button(52) => ngine_core::t!("steel.mouse.tilt_right").into(),
        MouseButton::Button(n) => ngine_core::t!("steel.mouse.button"),
        MouseButton::Dpi => ngine_core::t!("steel.mouse.dpi_cycle").into(),
        MouseButton::ScrollUp => ngine_core::t!("steel.mouse.scroll_up").into(),
        MouseButton::ScrollDown => ngine_core::t!("steel.mouse.scroll_down").into(),
        MouseButton::Key(code) => ngine_core::t!("steel.mouse.key", hid_name(code)),
        MouseButton::Media(code) => MEDIA.iter().find(|(known, _)| *known == code).map_or_else(
            || ngine_core::t!("steel.mouse.media"),
            |(_, name)| ngine_core::i18n::label(name).into(),
        ),
    }
}

fn options(profile: &Profile) -> Vec<MouseButton> {
    let mut list = vec![MouseButton::Disabled];
    list.extend((1..=5).map(MouseButton::Button));
    let own = profile
        .buttons
        .as_ref()
        .map(|b| b.defaults())
        .unwrap_or_default();
    list.extend(
        own.into_iter()
            .filter(|b| matches!(b, MouseButton::Button(6..))),
    );
    list.push(MouseButton::Dpi);
    if profile.buttons.as_ref().is_some_and(|b| b.wheel) {
        list.extend([MouseButton::ScrollUp, MouseButton::ScrollDown]);
    }
    list.extend(MEDIA.map(|(code, _)| MouseButton::Media(code)));
    list.extend(EXTRA.map(|n| MouseButton::Key(extra_hid(n))));
    list
}

/// Numeracja jak w Inventory huba. Numer jest wyłącznie etykietą, a do
/// silnika przekazujemy identyfikator fizycznego egzemplarza.
pub(super) fn named(mice: &[ConnectedMouse]) -> Vec<(&ConnectedMouse, String)> {
    let mut devices: Vec<_> = mice.iter().collect();
    devices.sort_by(|a, b| a.instance.cmp(&b.instance));
    let mut counts = std::collections::BTreeMap::new();
    let name = |m: &ConnectedMouse| mice::name(m.pid).unwrap_or_default();
    for mouse in &devices {
        counts.entry(name(mouse)).or_insert((0, 0)).0 += 1;
    }
    devices
        .into_iter()
        .map(|mouse| {
            let label = name(mouse);
            let (total, number) = counts.get_mut(label).unwrap();
            *number += 1;
            if *total > 1 {
                (mouse, format!("{label} #{number}"))
            } else {
                (mouse, label.to_owned())
            }
        })
        .collect()
}

pub(super) fn picker(panel: &Panel, cx: &mut Cx) -> Option<AnyElement> {
    // Hub ma własny pasek egzemplarzy. W jego widoku konkretnej myszy
    // zmiana wyboru musi przejść przez ten pasek.
    if panel.device() == Some(ngine_ui::DeviceKind::Mouse) {
        return None;
    }
    let mice = &panel.state.mice;
    if mice.is_empty() || (mice.len() == 1 && panel.state.mouse.is_some() && !waiting(panel)) {
        return None;
    }
    let mut ids = Vec::new();
    let mut options = Vec::new();
    let mut current = SharedString::from("—");
    for (mouse, label) in named(mice) {
        let label = SharedString::from(label);
        if !waiting(panel) && panel.config.mouse_instance.as_ref() == Some(&mouse.instance) {
            current = label.clone();
        }
        ids.push(mouse.instance.clone());
        options.push(label);
    }
    Some(select(
        "mouse-instance",
        ngine_core::t!("steel.panel.mouse"),
        current,
        options,
        panel,
        cx,
        move |panel, index, cx| {
            if let Some(id) = ids.get(index) {
                panel.pick_mouse(id, cx);
            }
        },
    ))
}

pub(super) fn waiting(panel: &Panel) -> bool {
    panel.mouse_target.as_ref().is_some_and(|id| {
        panel.config.mouse_instance.as_ref() != Some(id) || panel.state.mouse.is_none()
    })
}

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    if waiting(panel) {
        return column()
            .gap_4()
            .child(heading(
                ngine_core::t!("steel.panel.mouse"),
                ngine_core::t!("steel.mouse.connect"),
            ))
            .children(picker(panel, cx))
            .into_any_element();
    }
    let mouse = &panel.config.mouse;
    let model = panel.state.mouse.unwrap_or(mouse.model);
    let Some(profile) = mice::find(model) else {
        return heading(
            ngine_core::t!("steel.panel.mouse"),
            ngine_core::t!("steel.mouse.connect"),
        )
        .into_any_element();
    };
    let name = mice::name(model).unwrap_or_default();
    let battery = panel.state.mouse_battery.map(|(level, charging)| {
        let state = if charging {
            ngine_core::t!("steel.mouse.charging")
        } else {
            ""
        };
        ngine_core::t!("steel.mouse.battery")
    });
    let note = match panel.state.mouse {
        Some(_) => ngine_core::t!("steel.mouse.connected", battery.unwrap_or_default()),
        None => ngine_core::t!("steel.mouse.configure"),
    };
    let settings = mouse.managed.then(|| {
        let right = profile.buttons.is_some().then(|| {
            column()
                .flex_1()
                .min_w_0()
                .child(buttons(panel, model, profile, cx))
        });
        div()
            .flex()
            .items_start()
            .gap_4()
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap_4()
                    .child(sensitivity(panel, profile, cx))
                    .children(rest(panel, profile, cx)),
            )
            .children(right)
    });
    let lights = (!profile.zones.is_empty()).then(|| {
        card(ngine_core::t!("steel.mouse.lighting"))
            .child(lighting::editor(
                "mouse-light",
                lighting::Target::Mouse,
                &mouse.lighting,
                panel,
                cx,
                |c| Some(&mut c.mouse.lighting),
            ))
            .child(hint(ngine_core::t!("steel.mouse.reset")))
    });
    column()
        .gap_4()
        .child(heading(ngine_core::t!("steel.panel.mouse"), note))
        .children(picker(panel, cx))
        .children(untested(panel.state.mouse))
        .child(panel_box().child(switch(
            "managed",
            ngine_core::t!("steel.mouse.control"),
            ngine_core::t!("steel.mouse.control_info"),
            mouse.managed,
            cx,
            |panel, cx| panel.edit(cx, |c| c.mouse.managed = !c.mouse.managed),
        )))
        .children(
            (mouse.managed && mouse.untouched).then(|| hint(ngine_core::t!("steel.mouse.onboard"))),
        )
        .children(settings)
        .children(lights)
        .children(panel.device().is_none().then(|| pad(panel, cx)).flatten())
        .into_any_element()
}

/// Podkładka QcK Prism, jeśli leży pod myszą.
pub fn pad(panel: &Panel, cx: &mut Cx) -> Option<AnyElement> {
    let model = panel
        .state
        .lamp
        .and_then(lamps::find)
        .filter(|m| !m.is_headset())?;
    let separate = panel.device() == Some(ngine_ui::DeviceKind::Mousepad);
    let title = if separate {
        ngine_core::t!("steel.mouse.lighting").to_owned()
    } else {
        ngine_core::t!("steel.mouse.pad", model.name)
    };
    Some(
        column()
            .gap_4()
            .children(separate.then(|| heading(ngine_core::t!("layout.mousepad"), model.name)))
            .children(untested(Some(model.pid)))
            .child(
                card(title)
                    .child(lighting::editor(
                        "pad-light",
                        lighting::Target::Mousepad,
                        &panel.config.lamp.lighting,
                        panel,
                        cx,
                        |c| Some(&mut c.lamp.lighting),
                    ))
                    .child(hint(ngine_core::t!("steel.mouse.pad_info"))),
            )
            .into_any_element(),
    )
}

/// Oszczędzanie baterii w myszach bezprzewodowych.
fn rest(panel: &Panel, profile: &Profile, cx: &mut Cx) -> Option<AnyElement> {
    let mouse = &panel.config.mouse;
    let sleep = profile.sleep.as_ref().map(|span| {
        let max = span.max as f32;
        let text = match mouse.sleep {
            None => ngine_core::t!("steel.mouse.device").into(),
            Some(0) => ngine_core::t!("steel.headset.never").into(),
            Some(n) => ngine_core::t!("steel.keyboard.minutes"),
        };
        let at = mouse.sleep.unwrap_or(0) as f32 / max;
        slider(
            "mouse-sleep",
            ngine_core::t!("steel.mouse.sleep"),
            at,
            text,
            ACCENT,
            panel,
            cx,
            move |panel, v, cx| {
                panel.edit(cx, |c| c.mouse.sleep = Some((v * max).round() as u16));
            },
        )
    });
    let dim = profile.dim.as_ref().map(|_| {
        let text = match mouse.dim {
            None => ngine_core::t!("steel.mouse.device").into(),
            Some(0) => ngine_core::t!("steel.headset.never").into(),
            Some(n) => ngine_core::t!("steel.mouse.seconds"),
        };
        let at = mouse.dim.unwrap_or(0) as f32 / 300.0;
        slider(
            "mouse-dim",
            ngine_core::t!("steel.mouse.dim"),
            at,
            text,
            ACCENT,
            panel,
            cx,
            |panel, v, cx| {
                panel.edit(cx, |c| c.mouse.dim = Some((v * 30.0).round() as u16 * 10));
            },
        )
    });
    let parts: Vec<_> = sleep.into_iter().chain(dim).collect();
    (!parts.is_empty()).then(|| {
        card(ngine_core::t!("steel.mouse.power"))
            .children(parts)
            .into_any_element()
    })
}

fn sensitivity(panel: &Panel, profile: &'static Profile, cx: &mut Cx) -> impl IntoElement + use<> {
    let dpi = &panel.config.mouse.dpi;
    let count = dpi.len();
    let max = profile.dpi_range().1 as f32;
    const RATES: [(u16, &str); 4] = [
        (125, "125 Hz"),
        (250, "250 Hz"),
        (500, "500 Hz"),
        (1000, "1000 Hz"),
    ];
    let levels: Vec<_> = dpi
        .iter()
        .enumerate()
        .map(|(n, dpi)| {
            // Skala pierwiastkowa: niskie wartości ustawia się dokładniej.
            slider(
                format!("dpi-{n}"),
                ngine_core::t!("steel.mouse.level", n + 1),
                (*dpi as f32 / max).min(1.0).sqrt(),
                format!("{dpi} DPI"),
                ACCENT,
                panel,
                cx,
                move |panel, v, cx| {
                    let dpi = profile.dpi_step((v * v * max).round() as u16, 0);
                    panel.edit(cx, |c| c.mouse.dpi[n] = dpi);
                },
            )
        })
        .collect();
    card(ngine_core::t!("steel.mouse.sensitivity"))
        .children(levels)
        .child(
            div()
                .flex()
                .gap_2()
                .child(button(
                    "dpi-add",
                    ngine_core::t!("steel.mouse.add"),
                    count < profile.levels(),
                    cx,
                    |panel, cx| {
                        panel.edit(cx, |c| c.mouse.dpi.push(profile.dpi_step(1600, 0)));
                    },
                ))
                .child(button(
                    "dpi-remove",
                    ngine_core::t!("steel.mouse.remove"),
                    count > 1,
                    cx,
                    move |panel, cx| {
                        panel.edit(cx, |c| c.mouse.dpi.truncate(count - 1));
                    },
                )),
        )
        .child(
            column()
                .gap_1()
                .child(ngine_core::t!("steel.mouse.polling"))
                .child(choices(
                    "hz",
                    panel.config.mouse.hz,
                    &RATES,
                    cx,
                    |panel, hz, cx| panel.edit(cx, |c| c.mouse.hz = hz),
                )),
        )
}

fn buttons(
    panel: &Panel,
    model: u16,
    profile: &'static Profile,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    const RIVAL_5_PLACES: [&str; 9] = [
        "Lewy",
        "Prawy",
        "Kółko",
        "Boczny tylny",
        "Boczny przedni",
        "Boczny górny",
        "Przełącznik w górę",
        "Przełącznik w dół",
        "Pod kółkiem",
    ];
    let places: Vec<SharedString> = match mice::family(model) {
        RIVAL_5 => RIVAL_5_PLACES
            .map(|s| ngine_core::i18n::label(s).into())
            .to_vec(),
        _ => (0..panel.config.mouse.buttons.len())
            .map(|n| mice::button_label(profile, n).into())
            .collect(),
    };
    let rows: Vec<_> = places
        .into_iter()
        .enumerate()
        .take(panel.config.mouse.buttons.len())
        .map(|(n, place)| {
            let waiting = panel
                .capture
                .as_ref()
                .is_some_and(|c| c.goal == Goal::MouseButton(n));
            let current: SharedString = if waiting {
                ngine_core::t!("steel.macro.press").into()
            } else {
                name(panel.config.mouse.buttons[n]).into()
            };
            let mut names: Vec<SharedString> = vec![ngine_core::t!("steel.macro.key").into()];
            names.extend(options(profile).into_iter().map(|b| name(b).into()));
            div()
                .flex()
                .items_start()
                .gap_4()
                .child(div().w(px(150.0)).pt(px(8.0)).child(place))
                .child(div().flex_1().min_w_0().child(select(
                    format!("button-{n}"),
                    "",
                    current,
                    names,
                    panel,
                    cx,
                    move |panel, pick, cx| match pick.checked_sub(1) {
                        None => panel.capture(Goal::MouseButton(n), cx),
                        Some(pick) => {
                            panel.capture = None;
                            panel.edit(cx, |c| c.mouse.buttons[n] = options(profile)[pick]);
                        }
                    },
                )))
        })
        .collect();
    card(ngine_core::t!("steel.mouse.buttons"))
        .child(hint(ngine_core::t!("steel.mouse.macro_hint")))
        .children(rows)
}
