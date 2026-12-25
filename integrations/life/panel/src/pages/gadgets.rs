//! Edytory myszy, klawiatur i reszty urządzeń z HID++: światła i przypisania,
//! które liczy program. Zwykłe ustawienia pokazuje wspólny panel.

use std::rc::Rc;
use std::time::Duration;

use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, px, rgb};
use lifengine_core::config::Rgb;
use lifengine_core::gadget::{Dial, Effect, Gadget, GadgetSettings, KeyColors, Kind, Light, Span};
use ngine_core::config::Tint;

use super::buttons::action_select;
use super::{colors, memory};
use crate::capture::Goal;
use crate::panel::{Panel, Tab, selected};
use crate::widgets::*;

/// W osobnym programie wszystkie urządzenia, najpierw karty wspólnego panelu,
/// a pod nimi edytory. W hubie sam edytor wybranego urządzenia.
pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let cards: Vec<_> = panel
        .state
        .gadgets
        .iter()
        .filter(|gadget| selected(gadget, panel.device, panel.instance.as_deref()))
        .filter(|gadget| has_editor(panel.tab, gadget))
        .map(|gadget| entry(panel, gadget, cx).into_any_element())
        .collect();
    if panel.tab != Tab::Gadgets {
        return column().gap_4().children(cards).into_any_element();
    }
    let empty = (cards.is_empty() && panel.shared.is_none()).then(|| {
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
        .children(panel.shared.clone())
        .children(cards)
        .into_any_element()
}

fn has_editor(tab: Tab, gadget: &Gadget) -> bool {
    if tab != Tab::Gadgets {
        return tab.supports(gadget);
    }
    needs_program(gadget) || Tab::Memory.supports(gadget)
}

/// Czy któryś edytor tego urządzenia działa tylko razem z programem.
fn needs_program(gadget: &Gadget) -> bool {
    gadget.rotation.is_some() || Tab::Lighting.supports(gadget) || Tab::Assignments.supports(gadget)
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
            .child(gadget.battery.map(|b| b.label()).unwrap_or_default()),
    )
    .child(hint(about.join(", ")))
    .children(
        gadget
            .shared_active
            .then(|| hint(ngine_core::t!("hub.sync.override"))),
    )
    .children(gadget.error.clone().map(warning));
    let memory = matches!(panel.tab, Tab::Memory | Tab::Gadgets)
        .then(|| memory::section(panel, gadget, cx))
        .flatten();
    if panel.tab == Tab::Memory || !needs_program(gadget) {
        return top.children(memory);
    }
    let top = top.child(switch(
        format!("{id}-managed"),
        ngine_core::t!("life.gadgets.manage"),
        ngine_core::t!("life.gadgets.manage_hint"),
        settings.managed,
        cx,
        move |panel, cx| edit(panel, &id, cx, |s| s.managed = !s.managed),
    ));
    let top = if settings.managed {
        top.children(controls(panel, gadget, &settings, cx))
    } else {
        top.child(hint(ngine_core::t!("life.gadgets.enable_hint")))
    };
    top.children(memory)
}

/// To, czego urządzenie nie umie zapamiętać, więc pilnuje tego program.
fn controls(
    panel: &Panel,
    gadget: &Gadget,
    settings: &GadgetSettings,
    cx: &mut Cx,
) -> Vec<AnyElement> {
    let shows = |tab| (panel.tab == tab || panel.tab == Tab::Gadgets) && tab.supports(gadget);
    let mut list = Vec::new();
    if let Some(span) = gadget.rotation.filter(|_| panel.tab == Tab::Gadgets) {
        list.push(rotation(&gadget.id, settings, span, panel, cx));
    }
    if shows(Tab::Lighting) {
        list.push(lights(gadget, settings, panel, cx));
    }
    if shows(Tab::Assignments) {
        list.push(keys(gadget, settings, panel, cx));
    }
    list
}

/// Zakres obrotu kierownicy, która rozmawia przez HID++.
fn rotation(
    gadget: &str,
    settings: &GadgetSettings,
    span: Span,
    panel: &Panel,
    cx: &mut Cx,
) -> AnyElement {
    let (low, width) = (f32::from(span.low), f32::from(span.high - span.low));
    let value = settings.rotation.unwrap_or(span.value);
    let id = gadget.to_string();
    slider(
        format!("{gadget}-rotation"),
        ngine_core::t!("life.gadgets.range"),
        (f32::from(value) - low) / width,
        format!("{value}°"),
        ACCENT,
        panel,
        cx,
        move |panel, ratio, cx| {
            let degrees = (low + ratio * width).round() as u16 / 10 * 10;
            edit(panel, &id, cx, |s| s.rotation = Some(degrees));
        },
    )
}

/// Czułość na czas trzymania przycisku. Suwak chodzi po wartościach, które
/// mysz zna.
fn aim(gadget: &str, value: u16, dial: &Dial, panel: &Panel, cx: &mut Cx) -> AnyElement {
    let options = dial.options.clone();
    let last = options.len().saturating_sub(1).max(1) as f32;
    let at = options.partition_point(|option| *option < value);
    let id = gadget.to_string();
    slider(
        format!("{gadget}-aim"),
        ngine_core::t!("life.gadgets.aim"),
        at as f32 / last,
        format!("{value} DPI"),
        ACCENT,
        panel,
        cx,
        move |panel, ratio, cx| {
            if let Some(value) = options.get((ratio * last).round() as usize) {
                edit(panel, &id, cx, |s| s.aim = *value);
            }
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
    let note = hint(ngine_core::t!("life.gadgets.program_lights_hint"));
    let body = column().gap_4().child(divider()).child(note).child(labeled(
        ngine_core::t!("life.gadgets.program_lights"),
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
        (Some(chosen), _) => {
            let rendered = settings.key_frame(gadget);
            let tinted = gadget.key_palette() && settings.tint != Tint::Original;
            body.children(
                gadget
                    .key_palette()
                    .then(|| palette(gadget, settings, panel, cx)),
            )
            .child(colors::keyboard(
                gadget,
                rendered.as_ref().unwrap_or(chosen),
                tinted,
                panel,
                cx,
            ))
        }
        (None, Some(light)) => {
            let tintable = match light.effect {
                Effect::Off => false,
                Effect::Solid => {
                    gadget.key_palette() || (gadget.software_rgb() && gadget.light_zones > 1)
                }
                Effect::Breathe | Effect::Cycle => gadget.software_rgb(),
            };
            let body = body.children(tintable.then(|| palette(gadget, settings, panel, cx)));
            let body = body.children(light_details(&gadget.id, light, !tintable, panel, cx, {
                move |panel, light, cx| edit(panel, &id, cx, |s| s.light = Some(light))
            }));
            if !light.effect.animated() {
                body.children(
                    (tintable && settings.tint != Tint::Original)
                        .then(|| preview(light, settings, true, gadget.light_zones)),
                )
            } else if gadget.software_rgb() {
                let id = gadget.id.clone();
                let field = background_field(
                    format!("{id}-background"),
                    settings.background,
                    panel,
                    cx,
                    move |panel, color, cx| edit(panel, &id, cx, |s| s.background = color),
                );
                body.child(row().gap_4().child(field).child(preview(
                    light,
                    settings,
                    true,
                    gadget.light_zones,
                )))
                .children(
                    (settings.background != Rgb::default() || settings.tint != Tint::Original)
                        .then(|| hint(ngine_core::t!("life.gadgets.background_note"))),
                )
            } else {
                body.child(preview(light, settings, false, 1))
                    .child(hint(ngine_core::t!("life.gadgets.background_unavailable")))
            }
        }
        (None, None) => body,
    }
    .into_any_element()
}

fn palette(gadget: &Gadget, settings: &GadgetSettings, panel: &Panel, cx: &mut Cx) -> gpui::Div {
    let id = gadget.id.clone();
    let options = choices(
        &format!("{id}-tint"),
        settings.tint,
        &Tint::options(),
        cx,
        move |panel, tint, cx| {
            edit(panel, &id, cx, |s| s.tint = tint);
        },
    );
    let body = column().gap_3().child(options);
    let primary = match (&settings.colors, settings.light) {
        (Some(keys), _) if settings.tint != Tint::Original => keys.base,
        (None, Some(light)) if light.effect != Effect::Cycle || settings.tint != Tint::Original => {
            light.color
        }
        _ => return body,
    };
    let id = gadget.id.clone();
    let first = color_field(
        format!("{id}-primary"),
        primary,
        panel,
        cx,
        move |panel, color, cx| {
            edit(panel, &id, cx, |s| {
                if let Some(keys) = &mut s.colors {
                    keys.base = color;
                } else if let Some(light) = &mut s.light {
                    light.color = color;
                }
            });
        },
    );
    let id = gadget.id.clone();
    let second = (settings.tint != Tint::Original).then(|| {
        labeled(
            ngine_core::t!("hub.tint.secondary"),
            color_field(
                format!("{id}-secondary"),
                settings.secondary,
                panel,
                cx,
                move |panel, color, cx| {
                    edit(panel, &id, cx, |s| s.secondary = color);
                },
            ),
        )
    });
    body.child(
        row()
            .gap_4()
            .child(labeled(ngine_core::t!("hub.tint.primary"), first))
            .children(second),
    )
}

/// Cały lokalny cykl od lewej do prawej. Zmiana koloru od razu aktualizuje
/// próbki, bez dodatkowego zegara i odpytywania urządzenia przez panel.
fn preview(light: Light, settings: &GadgetSettings, software: bool, zones: u8) -> gpui::Div {
    let cycle = Duration::from_millis(u64::from(light.period));
    // Dwa paski pokazują obie skrajne strefy, zamiast uśredniać ich barwy.
    let rows =
        if software && zones > 1 && settings.tint == Tint::Gradient && light.effect.animated() {
            &[0.0, 1.0][..]
        } else {
            &[0.5][..]
        };
    let strips = rows.iter().map(|&position| {
        let samples = (0..=24).map(|step| {
            let elapsed = cycle * step / 24;
            let color = if software {
                let x = if light.effect.animated() {
                    position
                } else {
                    step as f32 / 24.0
                };
                light.sample_at(
                    settings.background,
                    settings.tint,
                    settings.secondary,
                    x,
                    elapsed,
                )
            } else {
                light.sample(Rgb::default(), elapsed)
            };
            div()
                .flex_1()
                .h(px(26.0 / rows.len() as f32))
                .rounded_sm()
                .bg(rgb(hex(color)))
        });
        row().gap(px(1.0)).children(samples)
    });
    labeled(
        ngine_core::t!("hub.rgb.preview"),
        column()
            .gap(px(1.0))
            .h(px(34.0))
            .justify_center()
            .children(strips),
    )
    .flex_1()
}

/// Kolor, jasność i tempo wybranego efektu.
fn light_details(
    id: &str,
    light: Light,
    show_color: bool,
    panel: &Panel,
    cx: &mut Cx,
    set: impl Fn(&mut Panel, Light, &mut Cx) + 'static,
) -> Vec<AnyElement> {
    let set = Rc::new(set);
    let mut list = Vec::new();
    if show_color && matches!(light.effect, Effect::Solid | Effect::Breathe) {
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

/// Pięć poziomów czułości pod przyciskami. Zero to wyłączony poziom.
fn levels(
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

fn keys(gadget: &Gadget, settings: &GadgetSettings, panel: &Panel, cx: &mut Cx) -> AnyElement {
    let is_mouse = gadget.kind == Kind::Mouse;
    let count = gadget.banks.min(3);
    let bank = if panel.bank < count { panel.bank } else { 0 };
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
    let banks = (count > 1).then(|| {
        let names = [(0, "M1"), (1, "M2"), (2, "M3")];
        choices(
            &format!("{}-bank", gadget.id),
            bank,
            &names[..usize::from(count)],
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
        let aim = aim(&gadget.id, settings.aim, dial, panel, cx);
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
    use lifengine_core::gadget::Battery;

    #[test]
    fn battery_reads_naturally() {
        let text = |percent, millivolts, charging| {
            Battery {
                percent,
                millivolts,
                charging,
                ..Battery::default()
            }
            .label()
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
            Battery {
                level,
                ..Battery::default()
            }
            .label(),
            low
        );
    }
}
