//! Wybór efektu świetlnego, wspólny dla myszy, klawiatury i profili gier.

use std::rc::Rc;

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, px, rgb};
use ngine_core::config::Tint;
use ngine_core::layout::Element;
use steelngine_core::config::{Axis, Config, Effect, Lighting, Palette, Rgb};
use steelngine_core::effects::animated;
use steelngine_core::{catalog, lamps, mice};

use crate::panel::Panel;
use crate::widgets::*;

/// Co będzie świecić.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Keyboard,
    Mouse,
    Mousepad,
    /// Każda zmiana trafia do pamięci urządzenia, więc tylko nieruchome efekty.
    Still,
}

/// Za co w danym efekcie odpowiada drugi kolor.
fn second(effect: Effect) -> Option<&'static str> {
    Some(match effect {
        Effect::Desk | Effect::Device | Effect::Off | Effect::Solid | Effect::Rainbow => {
            return None;
        }
        Effect::Breathe | Effect::Comet | Effect::Scanner | Effect::Radar | Effect::Pulse => {
            return None;
        }
        Effect::Fire => ngine_core::t!("steel.lighting.fire"),
        Effect::Ocean => ngine_core::t!("steel.lighting.foam"),
        Effect::Rain => ngine_core::t!("steel.lighting.raindrop"),
        Effect::Storm => ngine_core::t!("steel.lighting.lightning"),
        Effect::Heartbeat => ngine_core::t!("steel.lighting.hit"),
        Effect::Reactive | Effect::Ripple | Effect::Cross => ngine_core::t!("steel.lighting.press"),
        Effect::Typing => ngine_core::t!("steel.lighting.fast_typing"),
        Effect::Usage => ngine_core::t!("steel.lighting.frequent"),
        Effect::Spectrum => ngine_core::t!("steel.lighting.peaks"),
        Effect::Bands => ngine_core::t!("steel.lighting.treble"),
        Effect::Volume => ngine_core::t!("steel.lighting.loud"),
        Effect::Beats => ngine_core::t!("steel.lighting.beat"),
        _ => ngine_core::t!("steel.lighting.secondary"),
    })
}

fn colored(effect: Effect) -> bool {
    !matches!(effect, Effect::Device | Effect::Off | Effect::Rainbow)
}

fn paced(lighting: &Lighting) -> bool {
    let still = matches!(
        lighting.effect,
        Effect::Desk
            | Effect::Typing
            | Effect::Usage
            | Effect::Spectrum
            | Effect::Bands
            | Effect::Volume
            | Effect::Pulse
            | Effect::Sparks
    );
    animated(lighting) && !still
}

fn directed(effect: Effect) -> bool {
    matches!(
        effect,
        Effect::Gradient
            | Effect::Rainbow
            | Effect::Wave
            | Effect::Stripes
            | Effect::Comet
            | Effect::Swirl
            | Effect::Radar
            | Effect::Rain
    )
}

fn has_axis(effect: Effect) -> bool {
    matches!(
        effect,
        Effect::Gradient
            | Effect::Rainbow
            | Effect::Wave
            | Effect::Stripes
            | Effect::Comet
            | Effect::Scanner
            | Effect::Typing
    )
}

fn sized(effect: Effect) -> bool {
    matches!(
        effect,
        Effect::Aurora
            | Effect::Lava
            | Effect::Ocean
            | Effect::Plasma
            | Effect::Rainbow
            | Effect::Wave
            | Effect::Stripes
            | Effect::Comet
            | Effect::Scanner
            | Effect::Swirl
            | Effect::Radar
            | Effect::Ripple
            | Effect::Beats
    )
}

pub(super) fn sync_hint(target: Target, lighting: &Lighting, panel: &Panel) -> Option<AnyElement> {
    let (pid, element, id) = match target {
        Target::Keyboard => (panel.state.keyboard?, Element::Keyboard, None),
        Target::Mouse => (
            panel.state.mouse?,
            Element::Mouse,
            panel.config.mouse_instance.as_deref(),
        ),
        Target::Mousepad => (panel.state.lamp?, Element::Mousepad, None),
        Target::Still => return None,
    };
    if lighting.effect == Effect::Device && !panel.config.trust_models && !catalog::is_verified(pid)
    {
        return None;
    }
    let text = if panel.sync_map(element, id)? {
        ngine_core::t!("hub.sync.override")
    } else {
        ngine_core::t!("hub.sync.excluded")
    };
    Some(hint(text).into_any_element())
}

/// Każde pole odpowiada jednej rzeczywistej strefie w kolejności HID.
fn strip(target: Target, lighting: &Lighting, panel: &Panel) -> Option<AnyElement> {
    let colors = match target {
        Target::Mouse => {
            let pid = panel.state.mouse.unwrap_or(panel.config.mouse.model);
            let spots = mice::find(pid)?.spots();
            mice::light_colors(
                pid,
                panel.config.mouse_instance.as_deref(),
                &spots,
                lighting,
                &panel.motion(lighting.effect),
                None,
            )?
        }
        Target::Mousepad | Target::Still => {
            let pid = if target == Target::Still {
                panel.state.headset_lamp?
            } else {
                panel.state.lamp?
            };
            lamps::find(pid)?.sample(lighting, &panel.motion(lighting.effect))?
        }
        Target::Keyboard => return None,
    };
    let cells = colors.into_iter().map(|color| {
        let shown = Rgb(24, 26, 30).mix(color, 0.95);
        div().flex_1().h_full().rounded_sm().bg(rgb(hex(shown)))
    });
    Some(
        row()
            .h(px(22.0))
            .gap(px(3.0))
            .children(cells)
            .into_any_element(),
    )
}

pub fn editor(
    id: &'static str,
    target: Target,
    lighting: &Lighting,
    panel: &Panel,
    cx: &mut Cx,
    of: impl Fn(&mut Config) -> Option<&mut Lighting> + 'static,
) -> AnyElement {
    let change = Rc::new(
        move |panel: &mut Panel, cx: &mut Cx, change: &dyn Fn(&mut Lighting)| {
            panel.edit(cx, |c| {
                if let Some(lighting) = of(c) {
                    change(lighting);
                }
            });
        },
    );
    let effect = lighting.effect;
    let lit = !matches!(effect, Effect::Device | Effect::Off);
    let mut parts = Vec::new();
    if target != Target::Keyboard {
        parts.extend(sync_hint(target, lighting, panel));
    }
    parts.extend(strip(target, lighting, panel));

    let groups = Effect::GROUPS
        .iter()
        .enumerate()
        .filter_map(|(n, (name, list))| {
            let fits = |effect: Effect| {
                let light = Lighting {
                    effect,
                    ..Default::default()
                };
                target != Target::Still || !animated(&light)
            };
            let list: Vec<_> = list
                .iter()
                .copied()
                .filter(|(effect, _)| fits(*effect))
                .collect();
            let pick = change.clone();
            (!list.is_empty()).then(|| {
                let tiles = tiles(
                    &format!("{id}-{n}"),
                    effect,
                    &list,
                    cx,
                    move |panel, effect, cx| {
                        pick(panel, cx, &|l| l.effect = effect);
                    },
                );
                labeled(ngine_core::i18n::label(name), tiles).into_any_element()
            })
        });
    parts.extend(groups);
    if effect == Effect::Desk {
        parts.push(hint(ngine_core::desk::hint()).into_any_element());
    }

    let custom = lit && lighting.tint != Tint::Original;
    if lit {
        let pick = change.clone();
        parts.push(tiles(
            &format!("{id}-tint"),
            lighting.tint,
            &Tint::options(),
            cx,
            move |panel, tint, cx| pick(panel, cx, &|l| l.tint = tint),
        ));
    }
    let colors = custom || colored(effect);
    let sets = colors && !custom && !matches!(effect, Effect::Solid | Effect::Desk);
    if sets {
        let pick = change.clone();
        let list = tiles(
            &format!("{id}-palette"),
            lighting.palette,
            &Palette::ALL,
            cx,
            move |panel, palette, cx| pick(panel, cx, &|l| l.palette = palette),
        );
        parts.push(labeled(ngine_core::t!("steel.lighting.colors"), list).into_any_element());
    }
    if colors && (!sets || lighting.palette == Palette::Own) {
        let mut field = |name, key: &str, color, set: fn(&mut Lighting, Rgb)| {
            let change = change.clone();
            let field = color_field(format!("{id}-{key}"), color, panel, cx, {
                move |panel, color, cx| change(panel, cx, &|l| set(l, color))
            });
            labeled(name, field).flex_1()
        };
        let first = field(
            if custom {
                ngine_core::t!("hub.tint.primary")
            } else {
                ngine_core::t!("steel.lighting.color")
            },
            "color",
            lighting.color,
            |l, color| l.color = color,
        );
        let second_label = if custom {
            Some(ngine_core::t!("hub.tint.secondary"))
        } else {
            second(effect)
        };
        let other = second_label
            .map(|name| field(name, "accent", lighting.accent, |l, color| l.accent = color));
        parts.push(
            row()
                .gap_4()
                .child(first)
                .children(other)
                .into_any_element(),
        );
    }
    if (animated(lighting) || effect == Effect::Gradient) && target != Target::Still {
        let pick = change.clone();
        parts.push(
            background_field(
                format!("{id}-background"),
                lighting.background,
                panel,
                cx,
                move |panel, color, cx| pick(panel, cx, &|l| l.background = color),
            )
            .into_any_element(),
        );
    }
    if has_axis(effect) || (custom && (lighting.tint == Tint::Gradient || !animated(lighting))) {
        let all = [
            (Axis::Across, ngine_core::t!("steel.lighting.across")),
            (Axis::Up, ngine_core::t!("steel.lighting.upward")),
            (Axis::Diagonal, ngine_core::t!("steel.lighting.diagonal")),
            (Axis::Center, ngine_core::t!("steel.lighting.center")),
        ];
        let line = [
            (Axis::Across, ngine_core::t!("steel.lighting.along")),
            (Axis::Center, ngine_core::t!("steel.lighting.center")),
        ];
        let pick = change.clone();
        let options: &[_] = if target == Target::Keyboard {
            &all
        } else {
            &line
        };
        let picker = choices(
            &format!("{id}-axis"),
            lighting.axis,
            options,
            cx,
            move |panel, axis, cx| pick(panel, cx, &|l| l.axis = axis),
        );
        parts.push(labeled(ngine_core::t!("steel.lighting.direction"), picker).into_any_element());
    }
    let mut amount = |name: &'static str, key: &str, value: f32, set: fn(&mut Lighting, f32)| {
        let change = change.clone();
        slider(
            format!("{id}-{key}"),
            name,
            value,
            percent(value),
            ACCENT,
            panel,
            cx,
            move |panel, v, cx| change(panel, cx, &|l| set(l, v)),
        )
    };
    if lit {
        parts.push(amount(
            ngine_core::t!("steel.lighting.brightness"),
            "brightness",
            lighting.brightness,
            |l, v| l.brightness = v,
        ));
    }
    if paced(lighting) {
        parts.push(amount(
            ngine_core::t!("steel.lighting.speed"),
            "speed",
            lighting.speed,
            |l, v| l.speed = v,
        ));
    }
    if sized(effect) {
        parts.push(amount(
            ngine_core::t!("steel.lighting.size"),
            "size",
            lighting.size,
            |l, v| l.size = v,
        ));
    }
    if directed(effect) {
        parts.push(switch(
            format!("{id}-reverse"),
            ngine_core::t!("steel.lighting.reverse"),
            "",
            lighting.reverse,
            cx,
            move |panel, cx| change(panel, cx, &|l| l.reverse = !l.reverse),
        ));
    }
    let note = if effect.needs_sound() {
        Some(ngine_core::t!("steel.lighting.audio"))
    } else if effect == Effect::Usage {
        Some(ngine_core::t!("steel.lighting.heatmap"))
    } else if effect.needs_keys() && matches!(target, Target::Mouse | Target::Mousepad) {
        Some(ngine_core::t!("steel.lighting.input"))
    } else {
        None
    };
    parts.extend(note.map(|note| hint(note).into_any_element()));
    column().gap_4().children(parts).into_any_element()
}
