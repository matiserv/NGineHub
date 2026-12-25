//! Myszy, klawiatury, słuchawki i reszta urządzeń z HID++.

use std::rc::Rc;
use std::time::Duration;

use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, px, rgb};
use lifengine_core::config::Rgb;
use lifengine_core::gadget::{
    Battery, Dial, Effect, Equalizer, Gadget, GadgetSettings, KeyColors, Kind, Light, Span,
};

use super::buttons::action_select;
use super::{colors, memory};
use crate::capture::Goal;
use crate::panel::Panel;
use crate::widgets::*;

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let cards: Vec<_> = panel
        .state
        .gadgets
        .iter()
        .filter(|gadget| {
            panel
                .instance
                .as_ref()
                .is_none_or(|instance| gadget.instance == *instance)
        })
        .filter(|gadget| {
            panel.device.is_none_or(|kind| match kind {
                ngine_ui::DeviceKind::Keyboard => gadget.kind == Kind::Keyboard,
                ngine_ui::DeviceKind::Mouse => gadget.kind == Kind::Mouse,
                ngine_ui::DeviceKind::Headset => gadget.kind == Kind::Headset,
                ngine_ui::DeviceKind::Speakers => gadget.kind == Kind::Speaker,
                _ => false,
            })
        })
        .map(|gadget| entry(panel, gadget, cx).into_any_element())
        .collect();
    let empty = cards.is_empty().then(|| {
        card(ngine_core::t!("life.gadgets.empty"))
            .child(hint(ngine_core::t!("life.gadgets.connect")))
    });
    column()
        .gap_4()
        .child(heading(
            panel
                .device
                .map_or(ngine_core::t!("life.gadgets.title"), |kind| kind.label()),
            ngine_core::t!("life.gadgets.help"),
        ))
        .children(empty)
        .children(cards)
        .into_any_element()
}

/// Zmienia ustawienia jednego urządzenia.
pub fn edit(panel: &mut Panel, id: &str, cx: &mut Cx, change: impl FnOnce(&mut GadgetSettings)) {
    panel.edit_gadget(id, cx, change);
}

fn entry(panel: &Panel, gadget: &Gadget, cx: &mut Cx) -> impl IntoElement + use<> {
    let settings = panel
        .config
        .gadgets
        .get(&gadget.id)
        .cloned()
        .unwrap_or_default();
    let id = gadget.id.clone();
    let mut about = vec![gadget.kind.name().to_string()];
    about.extend(
        (!gadget.firmware.is_empty())
            .then(|| ngine_core::t!("life.gadgets.firmware", gadget.firmware)),
    );
    let siblings = panel
        .state
        .gadgets
        .iter()
        .filter(|other| other.kind == gadget.kind && other.name == gadget.name);
    let title = if siblings.clone().count() > 1 {
        let number = 1 + siblings
            .filter(|other| other.instance < gadget.instance)
            .count();
        format!("{} #{number}", gadget.name)
    } else {
        gadget.name.clone()
    };
    let top = card_with(
        title,
        div()
            .font_family(DISPLAY)
            .text_color(rgb(TEXT_DIM))
            .child(gadget.battery.map(battery).unwrap_or_default()),
    )
    .child(hint(about.join(", ")))
    .children(
        gadget
            .shared_active
            .then(|| hint(ngine_core::t!("hub.sync.override"))),
    )
    .children(gadget.error.clone().map(warning))
    .child(switch(
        format!("{id}-managed"),
        ngine_core::t!("life.gadgets.manage"),
        ngine_core::t!("life.gadgets.manage_hint"),
        settings.managed,
        cx,
        move |panel, cx| edit(panel, &id, cx, |s| s.managed = !s.managed),
    ));
    let controls = settings
        .managed
        .then(|| controls(panel, gadget, &settings, cx));
    top.children(controls.into_iter().flatten())
        .children(memory::section(panel, gadget, cx))
}

fn battery(battery: Battery) -> String {
    battery.label()
}

fn controls(
    panel: &Panel,
    gadget: &Gadget,
    settings: &GadgetSettings,
    cx: &mut Cx,
) -> Vec<AnyElement> {
    let id = &gadget.id;
    let mut list = Vec::new();
    if let Some(dial) = &gadget.dpi {
        let value = settings.dpi.unwrap_or(dial.value);
        list.push(dial_slider(
            id,
            "dpi",
            ngine_core::t!("life.gadgets.dpi"),
            value,
            "DPI",
            dial,
            panel,
            cx,
            |s, v| {
                s.dpi = Some(v);
            },
        ));
    }
    if let Some(dial) = &gadget.rate {
        let value = settings.rate.unwrap_or(dial.value);
        list.push(dial_slider(
            id,
            "rate",
            ngine_core::t!("life.gadgets.rate"),
            value,
            "Hz",
            dial,
            panel,
            cx,
            |s, v| {
                s.rate = Some(v);
            },
        ));
    }
    if let Some(span) = gadget.rotation {
        let value = settings.rotation.unwrap_or(span.value);
        list.push(span_slider(
            id,
            "rotation",
            ngine_core::t!("life.gadgets.range"),
            value,
            "°",
            span,
            panel,
            cx,
            |s, v| {
                s.rotation = Some(v / 10 * 10);
            },
        ));
    }
    if let Some(span) = gadget.brightness {
        let value = settings.brightness.unwrap_or(span.value);
        list.push(span_slider(
            id,
            "brightness",
            ngine_core::t!("life.gadgets.brightness"),
            value,
            "",
            span,
            panel,
            cx,
            |s, v| {
                s.brightness = Some(v);
            },
        ));
    }
    if let Some(now) = gadget.sidetone {
        let value = u16::from(settings.sidetone.unwrap_or(now));
        let span = Span {
            low: 0,
            high: 100,
            value,
        };
        list.push(span_slider(
            id,
            "sidetone",
            ngine_core::t!("life.gadgets.sidetone"),
            value,
            "%",
            span,
            panel,
            cx,
            |s, v| {
                s.sidetone = Some(v as u8);
            },
        ));
    }
    if !gadget.effects.is_empty() || !gadget.lamps.is_empty() {
        list.push(lights(gadget, settings, panel, cx));
    }
    if let Some(equalizer) = &gadget.equalizer {
        list.push(bands(id, equalizer, settings.equalizer.as_ref(), panel, cx));
    }
    if !gadget.buttons.is_empty() {
        list.push(keys(gadget, settings, panel, cx));
    }
    list
}

/// Suwak po wartościach, które urządzenie zna.
#[allow(clippy::too_many_arguments)]
fn dial_slider(
    gadget: &str,
    part: &str,
    label: &'static str,
    value: u16,
    unit: &str,
    dial: &Dial,
    panel: &Panel,
    cx: &mut Cx,
    set: fn(&mut GadgetSettings, u16),
) -> AnyElement {
    let options = dial.options.clone();
    let last = options.len().saturating_sub(1).max(1) as f32;
    let at = options.partition_point(|option| *option < value);
    let id = gadget.to_string();
    slider(
        format!("{gadget}-{part}"),
        label,
        at as f32 / last,
        format!("{value} {unit}"),
        ACCENT,
        panel,
        cx,
        move |panel, ratio, cx| {
            if let Some(value) = options.get((ratio * last).round() as usize) {
                edit(panel, &id, cx, |s| set(s, *value));
            }
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn span_slider(
    gadget: &str,
    part: &str,
    label: &'static str,
    value: u16,
    unit: &str,
    span: Span,
    panel: &Panel,
    cx: &mut Cx,
    set: fn(&mut GadgetSettings, u16),
) -> AnyElement {
    let (low, width) = (f32::from(span.low), f32::from(span.high - span.low));
    let id = gadget.to_string();
    slider(
        format!("{gadget}-{part}"),
        label,
        (f32::from(value) - low) / width,
        format!("{value}{unit}"),
        ACCENT,
        panel,
        cx,
        move |panel, ratio, cx| {
            edit(panel, &id, cx, |s| {
                set(s, (low + ratio * width).round() as u16)
            });
        },
    )
}

/// Co robią światła urządzenia.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Device,
    Effect(Effect),
    Keys,
}

fn lights(gadget: &Gadget, settings: &GadgetSettings, panel: &Panel, cx: &mut Cx) -> AnyElement {
    let mut options = vec![(Mode::Device, ngine_core::t!("life.gadgets.device_default"))];
    let known = Effect::ALL
        .into_iter()
        .filter(|effect| gadget.effects.contains(effect));
    options.extend(known.map(|effect| (Mode::Effect(effect), effect.label())));
    options.extend(
        (!gadget.lamps.is_empty()).then_some((Mode::Keys, ngine_core::t!("life.gadgets.per_key"))),
    );
    let mode = match (&settings.colors, settings.light) {
        (Some(_), _) => Mode::Keys,
        (None, Some(light)) => Mode::Effect(light.effect),
        (None, None) => Mode::Device,
    };
    let id = gadget.id.clone();
    let body = column().gap_4().child(divider()).child(labeled(
        ngine_core::t!("life.gadgets.lighting"),
        tiles(
            &format!("{id}-effect"),
            mode,
            &options,
            cx,
            move |panel, mode, cx| {
                edit(panel, &id, cx, |s| {
                    let old = s.light.unwrap_or_default();
                    (s.light, s.colors) = match mode {
                        Mode::Device => (None, None),
                        Mode::Effect(effect) => (Some(Light { effect, ..old }), None),
                        // Kolor z poprzedniego trybu staje się tłem.
                        Mode::Keys => {
                            let base = KeyColors {
                                base: old.color,
                                ..Default::default()
                            };
                            (s.light, Some(s.colors.clone().unwrap_or(base)))
                        }
                    };
                });
            },
        ),
    ));
    let id = gadget.id.clone();
    match (&settings.colors, settings.light) {
        (Some(chosen), _) => body.child(colors::keyboard(gadget, chosen, panel, cx)),
        (None, Some(light)) => {
            let body = body.children(light_details(&gadget.id, light, panel, cx, {
                move |panel, light, cx| edit(panel, &id, cx, |s| s.light = Some(light))
            }));
            if !light.effect.animated() {
                body
            } else if gadget.software_rgb() {
                let id = gadget.id.clone();
                let field = background_field(
                    format!("{id}-background"),
                    settings.background,
                    panel,
                    cx,
                    move |panel, color, cx| edit(panel, &id, cx, |s| s.background = color),
                );
                body.child(
                    row()
                        .gap_4()
                        .child(field)
                        .child(preview(light, settings.background)),
                )
                .children(
                    (settings.background != Rgb::default())
                        .then(|| hint(ngine_core::t!("life.gadgets.background_note"))),
                )
            } else {
                body.child(preview(light, Rgb::default()))
                    .child(hint(ngine_core::t!("life.gadgets.background_unavailable")))
            }
        }
        (None, None) => body,
    }
    .into_any_element()
}

/// Cały lokalny cykl od lewej do prawej. Zmiana koloru od razu aktualizuje
/// próbki, bez dodatkowego zegara i odpytywania urządzenia przez panel.
fn preview(light: Light, background: Rgb) -> gpui::Div {
    let cycle = Duration::from_millis(u64::from(light.period));
    let samples = (0..=24).map(|step| {
        let color = light.sample(background, cycle * step / 24);
        div().flex_1().h(px(26.0)).rounded_sm().bg(rgb(hex(color)))
    });
    labeled(
        ngine_core::t!("hub.rgb.preview"),
        row().gap(px(1.0)).h(px(34.0)).children(samples),
    )
    .flex_1()
}

/// Kolor, jasność i tempo wybranego efektu.
pub fn light_details(
    id: &str,
    light: Light,
    panel: &Panel,
    cx: &mut Cx,
    set: impl Fn(&mut Panel, Light, &mut Cx) + 'static,
) -> Vec<AnyElement> {
    let set = Rc::new(set);
    let mut list = Vec::new();
    if matches!(light.effect, Effect::Solid | Effect::Breathe) {
        let set = set.clone();
        let field = color_field(format!("{id}-color"), light.color, panel, cx, {
            move |panel, color, cx| set(panel, Light { color, ..light }, cx)
        });
        list.push(div().flex().child(field).into_any_element());
    }
    if light.effect != Effect::Off {
        let set = set.clone();
        list.push(slider(
            format!("{id}-level"),
            ngine_core::t!("life.gadgets.light_level"),
            f32::from(light.level) / 100.0,
            format!("{}%", light.level),
            ACCENT,
            panel,
            cx,
            move |panel, value, cx| {
                let level = (value * 100.0).round().max(1.0) as u8;
                set(panel, Light { level, ..light }, cx);
            },
        ));
    }
    if light.effect.animated() {
        list.push(slider(
            format!("{id}-period"),
            ngine_core::t!("life.gadgets.cycle"),
            (f32::from(light.period) - 1000.0) / 19_000.0,
            format!("{} s", light.period / 1000),
            ACCENT,
            panel,
            cx,
            move |panel, value, cx| {
                let period = 1000 + (value * 19.0).round() as u16 * 1000;
                set(panel, Light { period, ..light }, cx);
            },
        ));
    }
    list
}

/// Pięć poziomów czułości. Zero to wyłączony poziom.
pub fn levels(
    id: &str,
    levels: [u16; 5],
    dial: &Dial,
    panel: &Panel,
    cx: &mut Cx,
    set: impl Fn(&mut Panel, [u16; 5], &mut Cx) + 'static,
) -> AnyElement {
    let set = Rc::new(set);
    let last = dial.options.len() as f32;
    let sliders: Vec<_> = levels
        .into_iter()
        .enumerate()
        .map(|(n, level)| {
            let (options, set) = (dial.options.clone(), set.clone());
            let at = if level == 0 {
                0
            } else {
                options.partition_point(|o| *o < level) + 1
            };
            slider(
                format!("{id}-level-{n}"),
                ngine_core::t!("life.gadgets.level", n + 1),
                at as f32 / last,
                if level == 0 {
                    ngine_core::t!("life.gadgets.off").into()
                } else {
                    format!("{level} DPI")
                },
                ACCENT,
                panel,
                cx,
                move |panel, ratio, cx| {
                    let at = (ratio * last).round() as usize;
                    let mut levels = levels;
                    levels[n] = at.checked_sub(1).map_or(0, |at| options[at]);
                    set(panel, levels, cx);
                },
            )
        })
        .collect();
    div()
        .grid()
        .grid_cols(2)
        .gap_x_6()
        .gap_y_2()
        .children(sliders)
        .into_any_element()
}

fn bands(
    gadget: &str,
    equalizer: &Equalizer,
    chosen: Option<&Vec<i8>>,
    panel: &Panel,
    cx: &mut Cx,
) -> AnyElement {
    let gains = chosen
        .filter(|g| g.len() == equalizer.gains.len())
        .unwrap_or(&equalizer.gains);
    let (low, width) = (
        f32::from(equalizer.low),
        f32::from(equalizer.high) - f32::from(equalizer.low),
    );
    let sliders: Vec<_> = equalizer
        .bands
        .iter()
        .zip(gains)
        .enumerate()
        .map(|(n, (band, gain))| {
            let (id, gains) = (gadget.to_string(), gains.clone());
            slider(
                format!("{gadget}-band-{n}"),
                hertz(f32::from(*band)),
                (f32::from(*gain) - low) / width,
                format!("{gain:+} dB"),
                ACCENT,
                panel,
                cx,
                move |panel, value, cx| {
                    let mut gains = gains.clone();
                    gains[n] = (low + value * width).round() as i8;
                    edit(panel, &id, cx, |s| s.equalizer = Some(gains));
                },
            )
        })
        .collect();
    let grid = div()
        .grid()
        .grid_cols(2)
        .gap_x_6()
        .gap_y_2()
        .children(sliders);
    column()
        .gap_4()
        .child(divider())
        .child(labeled(ngine_core::t!("life.gadgets.eq"), grid))
        .into_any_element()
}

fn keys(gadget: &Gadget, settings: &GadgetSettings, panel: &Panel, cx: &mut Cx) -> AnyElement {
    let is_mouse = gadget.kind == Kind::Mouse;
    let bank = if panel.bank < gadget.banks {
        panel.bank
    } else {
        0
    };
    let shifted = panel.shifted;
    let rows: Vec<_> = gadget
        .buttons
        .iter()
        .map(|button| {
            let mut known = settings.bank(bank).iter();
            let action = known
                .find(|b| (b.button, b.shifted) == (button.number, shifted))
                .map(|b| &b.action);
            let goal = Goal::Key(gadget.id.clone(), bank, button.number, shifted);
            row()
                .gap_3()
                .min_w_0()
                .child(
                    div()
                        .flex_none()
                        .w(px(if is_mouse { 110.0 } else { 40.0 }))
                        .child(SharedString::from(button.name.clone())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(action_select(goal, action, is_mouse, panel, cx)),
                )
        })
        .collect();
    let banks = (gadget.banks > 1).then(|| {
        let names = [(0, "M1"), (1, "M2"), (2, "M3")];
        choices(
            &format!("{}-bank", gadget.id),
            bank,
            &names[..usize::from(gadget.banks)],
            cx,
            |panel, bank, _| {
                panel.bank = bank;
                panel.capture = None;
            },
        )
    });
    let mut body = column()
        .gap_4()
        .child(divider())
        .child(card_title(if is_mouse {
            ngine_core::t!("life.gadgets.mouse_buttons")
        } else {
            ngine_core::t!("life.gadgets.gkeys")
        }))
        .child(
            row()
                .gap_4()
                .children(banks)
                .child(layers(&gadget.id, panel, cx)),
        )
        .child(div().grid().grid_cols(2).gap_x_6().gap_y_2().children(rows))
        .child(hint(if is_mouse {
            ngine_core::t!("life.gadgets.mouse_hint")
        } else {
            ngine_core::t!("life.gadgets.gkeys_hint")
        }));
    if let Some(dial) = gadget.dpi.as_ref().filter(|_| is_mouse) {
        let id = gadget.id.clone();
        let list = levels(
            &id.clone(),
            settings.levels,
            dial,
            panel,
            cx,
            move |panel, levels, cx| {
                edit(panel, &id, cx, |s| s.levels = levels);
            },
        );
        let aim = dial_slider(
            &gadget.id,
            "aim",
            ngine_core::t!("life.gadgets.aim"),
            settings.aim,
            "DPI",
            dial,
            panel,
            cx,
            |s, value| s.aim = value,
        );
        body = body
            .child(labeled(ngine_core::t!("life.gadgets.dpi_buttons"), list))
            .child(aim)
            .child(hint(ngine_core::t!("life.gadgets.dpi_hint")));
    }
    body.into_any_element()
}

/// Zwykłe znaczenie przycisków albo to z przytrzymanym G-Shift.
pub fn layers(id: &str, panel: &Panel, cx: &mut Cx) -> AnyElement {
    let options = [
        (false, ngine_core::t!("life.buttons.default")),
        (true, ngine_core::t!("life.buttons.shift")),
    ];
    choices(
        &format!("{id}-layer"),
        panel.shifted,
        &options,
        cx,
        |panel, on, _| {
            panel.shifted = on;
            panel.capture = None;
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_reads_naturally() {
        let text = |percent, millivolts, charging| {
            battery(Battery {
                percent,
                millivolts,
                charging,
                ..Battery::default()
            })
        };
        let (percent, volts, charging, low) = [
            (
                "Bateria 64%",
                "Ładowanie, 3,95 V",
                "Ładowanie",
                "Niski poziom baterii",
            ),
            ("Battery 64%", "Charging, 3.95 V", "Charging", "Low battery"),
            (
                "Akku 64%",
                "Wird geladen, 3,95 V",
                "Wird geladen",
                "Akku schwach",
            ),
            (
                "Batterie 64%",
                "En charge, 3,95 V",
                "En charge",
                "Batterie faible",
            ),
        ][ngine_core::i18n::language() as usize];
        assert_eq!(text(Some(64), None, false), percent);
        assert_eq!(text(None, Some(3950), true), volts);
        assert_eq!(text(None, None, true), charging);
        let level = Some(lifengine_core::gadget::BatteryLevel::Low);
        assert_eq!(
            battery(Battery {
                level,
                ..Battery::default()
            }),
            low
        );
    }
}
