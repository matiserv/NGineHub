//! Edytor efektów, jedyny dla wszystkich marek, profili gier i rodzajów
//! urządzeń. Kafelek każdego efektu pokazuje go w ruchu i w wybranych barwach.

use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, Bounds, Context, IntoElement, ParentElement, Styled, canvas, div, fill, point,
    prelude::*, px, rgb, size,
};
use ngine_core::{
    config::{Axis, Effect, Lighting, Palette, Rgb, Tint},
    effects::{self, animated},
    i18n,
    keys::Key,
    layout::Element,
    lights::{Board, Spot},
    moment::{Input, Moment},
    t,
};

use crate::widgets::*;

/// Tyle barw ma próbka efektu na kafelku.
const CELLS: usize = 14;
const TILE: f32 = 116.;

/// Co świeci. Od tego zależy, które opcje mają sens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub element: Element,
    /// Diody w jednej barwie nie mają kolorów do wyboru.
    pub single_colour: bool,
    /// Każda zmiana trafia do trwałej pamięci, więc ruch by ją zużył.
    pub still: bool,
}

impl Target {
    pub fn new(element: Element) -> Self {
        Self {
            element,
            single_colour: false,
            still: false,
        }
    }
}

/// Ruch na kafelkach. Udaje pisanie i muzykę, żeby było widać też efekty,
/// które na nie czekają. Nie dotyczy podglądu urządzenia.
pub struct Samples {
    moment: Moment,
    started: Instant,
    last: Instant,
}

impl Default for Samples {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            moment: Moment::default(),
            started: now,
            last: now,
        }
    }
}

impl Samples {
    pub fn step(&mut self) {
        let now = Instant::now();
        let passed = (now - self.last).as_secs_f32().min(0.2);
        self.last = now;
        self.advance(passed, (now - self.started).as_secs_f32());
    }

    fn advance(&mut self, passed: f32, time: f32) {
        // Co chwilę inny klawisz środkowego rzędu, przez ułamek sekundy.
        let turn = time * 1.6;
        let pressed = [7, 11, 4, 14, 9][turn as usize % 5];
        let is_held = turn.fract() < 0.25;
        let level = |band: usize| {
            let beat = (1. - (time * 1.8).fract()).powi(3);
            let sway = 0.5 + 0.5 * (time * 2.3 + band as f32 * 0.7).sin();
            let fall = 1. - band as f32 / 30.;
            ((0.35 * sway + 0.65 * beat) * fall * 255.) as u8
        };
        self.moment.step(
            passed,
            Input {
                down: |key: &Key| is_held && key.hid == pressed,
                click: false,
                spectrum: (0..24).map(level).collect(),
                cooling: 0.4,
            },
        );
    }

    fn strip(&self, lighting: &Lighting) -> Option<Vec<Rgb>> {
        // Rząd środkowych klawiszy pokazuje też kręgi i pojedyncze naciśnięcia.
        let row: Vec<_> = (0..CELLS)
            .map(|n| Spot::new(0.04 + 0.6 * n as f32 / CELLS as f32, 0.6))
            .collect();
        effects::points(lighting, &self.moment, Board::FULL, &row)
    }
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
        Effect::Fire => t!("lights.fire"),
        Effect::Ocean => t!("lights.foam"),
        Effect::Rain => t!("lights.raindrop"),
        Effect::Storm => t!("lights.lightning"),
        Effect::Heartbeat => t!("lights.hit"),
        Effect::Reactive | Effect::Ripple | Effect::Cross => t!("lights.press"),
        Effect::Typing => t!("lights.fast_typing"),
        Effect::Usage => t!("lights.frequent"),
        Effect::Spectrum => t!("lights.peaks"),
        Effect::Bands => t!("lights.treble"),
        Effect::Volume => t!("lights.loud"),
        Effect::Beats => t!("lights.beat"),
        _ => t!("lights.secondary"),
    })
}

fn coloured(effect: Effect) -> bool {
    !matches!(effect, Effect::Device | Effect::Off | Effect::Rainbow)
}

fn paced(lighting: &Lighting) -> bool {
    let steady = matches!(
        lighting.effect,
        Effect::Desk
            | Effect::Typing
            | Effect::Usage
            | Effect::Spectrum
            | Effect::Bands
            | Effect::Volume
    );
    animated(lighting) && !steady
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

fn is_still(effect: Effect) -> bool {
    let lighting = Lighting {
        effect,
        ..Default::default()
    };
    !animated(&lighting) && !effect.needs_keys() && !effect.needs_sound()
}

fn swatch(colours: Option<Vec<Rgb>>) -> AnyElement {
    let colours = colours.unwrap_or_default();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let step = bounds.size.width / CELLS as f32;
            for n in 0..CELLS {
                let lit = colours.get(n).copied().unwrap_or(Rgb(30, 33, 38));
                // Zgaszona dioda też ma być widoczna na ciemnym tle.
                let shown = Rgb(24, 26, 30).mix(lit, 0.94);
                let at = point(bounds.origin.x + step * n as f32, bounds.origin.y);
                let cell = Bounds::new(at, size(step - px(1.5), bounds.size.height));
                window.paint_quad(fill(cell, rgb(hex(shown))).corner_radii(px(2.)));
            }
        },
    )
    .w_full()
    .h(px(14.))
    .into_any_element()
}

pub(crate) fn gallery<P: 'static>(
    id: &str,
    target: Target,
    lighting: &Lighting,
    samples: &Samples,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, Effect, &mut Context<P>) + 'static,
) -> gpui::Div {
    let pick = Rc::new(pick);
    let mut groups = column().gap_4();
    for (group, effects) in Effect::GROUPS {
        let mut line = div().flex().flex_wrap().gap_2();
        let shown = effects.iter().copied();
        let capabilities = ngine_platform::CAPABILITIES;
        let shown: Vec<_> = shown
            .filter(|(effect, _)| capabilities.key_events || !effect.needs_keys())
            .filter(|(effect, _)| capabilities.sound_capture || !effect.needs_sound())
            .filter(|(effect, _)| !target.still || is_still(*effect))
            .collect();
        if shown.is_empty() {
            continue;
        }
        for (effect, name) in shown {
            let selected = effect == lighting.effect;
            let sample = Lighting {
                effect,
                brightness: 1.,
                ..lighting.clone()
            };
            let content = column()
                .w(px(TILE))
                .gap_1p5()
                .child(swatch(samples.strip(&sample)))
                .child(div().text_xs().truncate().child(i18n::label(name)));
            let pick = pick.clone();
            line = line.child(
                tile_box(format!("{id}-{effect:?}"), selected, cx)
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        pick(panel, effect, cx);
                        cx.notify();
                    }))
                    .child(content),
            );
        }
        groups = groups.child(labeled(i18n::label(group), line));
    }
    groups
}

/// Zmiana jednego pola efektu.
pub(crate) type Change<'a> = &'a dyn Fn(&mut Lighting);

/// Galeria efektów i wszystkie ich opcje. `change` dostaje funkcję, którą
/// właściciel stosuje do swojej kopii ustawień.
pub fn editor<P: WidgetHost>(
    id: &str,
    target: Target,
    lighting: &Lighting,
    samples: &Samples,
    panel: &P,
    cx: &mut Context<P>,
    change: impl Fn(&mut P, &mut Context<P>, &dyn Fn(&mut Lighting)) + 'static,
) -> gpui::Div {
    let change = Rc::new(change);
    let pick = change.clone();
    let effects = gallery(
        id,
        target,
        lighting,
        samples,
        cx,
        move |panel, effect, cx| {
            pick(panel, cx, &|light| light.effect = effect);
        },
    );
    column()
        .gap_4()
        .child(effects)
        .children(options(id, target, lighting, panel, cx, change))
}

/// Opcje wybranego efektu, bez galerii.
pub(crate) fn options<P: WidgetHost>(
    id: &str,
    target: Target,
    lighting: &Lighting,
    panel: &P,
    cx: &mut Context<P>,
    change: Rc<impl Fn(&mut P, &mut Context<P>, Change<'_>) + 'static>,
) -> Vec<AnyElement> {
    let effect = lighting.effect;
    let lit = !matches!(effect, Effect::Device | Effect::Off);
    let tinted = !target.single_colour;
    let custom = lit && tinted && !target.still && lighting.tint != Tint::Original;
    let mut parts = Vec::new();
    if effect == Effect::Desk {
        parts.push(hint(ngine_core::desk::hint()).into_any_element());
    }
    if lit && tinted && !target.still {
        let pick = change.clone();
        parts.push(tiles(
            &format!("{id}-tint"),
            lighting.tint,
            &Tint::options(),
            cx,
            move |panel, tint, cx| pick(panel, cx, &|light| light.tint = tint),
        ));
    }
    let colours = tinted && (custom || coloured(effect));
    let sets = colours && !custom && !matches!(effect, Effect::Solid | Effect::Desk);
    if sets {
        let pick = change.clone();
        let list = tiles(
            &format!("{id}-palette"),
            lighting.palette,
            &Palette::ALL,
            cx,
            move |panel, palette, cx| pick(panel, cx, &|light| light.palette = palette),
        );
        parts.push(labeled(t!("lights.colors"), list).into_any_element());
    }
    let mut fields = Vec::new();
    let mut field = |name, key: &str, colour, set: fn(&mut Lighting, Rgb)| {
        let change = change.clone();
        let field = color_field(format!("{id}-{key}"), colour, panel, cx, {
            move |panel, colour, cx| change(panel, cx, &|light| set(light, colour))
        });
        fields.push(labeled(name, field).into_any_element());
    };
    if colours && (!sets || lighting.palette == Palette::Own) {
        let (first, other) = if custom {
            (t!("hub.tint.primary"), Some(t!("hub.tint.secondary")))
        } else {
            (t!("lights.color"), second(effect))
        };
        field(first, "color", lighting.color, |light, colour| {
            light.color = colour;
        });
        if let Some(name) = other {
            field(name, "accent", lighting.accent, |light, colour| {
                light.accent = colour;
            });
        }
    }
    if tinted && (animated(lighting) || effect == Effect::Gradient) {
        let pick = change.clone();
        let background = background_field(
            format!("{id}-background"),
            lighting.background,
            panel,
            cx,
            move |panel, colour, cx| pick(panel, cx, &|light| light.background = colour),
        );
        fields.push(background.into_any_element());
    }
    if !fields.is_empty() {
        let line = div().flex().flex_wrap().gap_4().children(fields);
        parts.push(line.into_any_element());
    }
    if has_axis(effect) || (custom && (lighting.tint == Tint::Gradient || !animated(lighting))) {
        let all = [
            (Axis::Across, t!("lights.across")),
            (Axis::Up, t!("lights.upward")),
            (Axis::Diagonal, t!("lights.diagonal")),
            (Axis::Center, t!("lights.center")),
        ];
        let line = [
            (Axis::Across, t!("lights.along")),
            (Axis::Center, t!("lights.center")),
        ];
        let options: &[_] = if target.element == Element::Keyboard {
            &all
        } else {
            &line
        };
        let pick = change.clone();
        let picker = choices(
            &format!("{id}-axis"),
            lighting.axis,
            options,
            cx,
            move |panel, axis, cx| pick(panel, cx, &|light| light.axis = axis),
        );
        parts.push(labeled(t!("lights.direction"), picker).into_any_element());
    }
    let mut amount =
        |name: &'static str, key: &str, value: f32, text: String, set: fn(&mut Lighting, f32)| {
            let change = change.clone();
            let control = slider(
                format!("{id}-{key}"),
                name,
                value,
                text,
                ACCENT,
                panel,
                cx,
                move |panel, value, cx| change(panel, cx, &|light| set(light, value)),
            );
            parts.push(control);
        };
    if lit {
        amount(
            t!("lights.brightness"),
            "brightness",
            lighting.brightness,
            percent(lighting.brightness),
            |light, value| light.brightness = value,
        );
    }
    if paced(lighting) {
        amount(
            t!("lights.speed"),
            "speed",
            lighting.speed,
            ngine_core::tempo::label(lighting.speed),
            |light, value| light.speed = value,
        );
    }
    if sized(effect) {
        amount(
            t!("lights.size"),
            "size",
            lighting.size,
            percent(lighting.size),
            |light, value| light.size = value,
        );
    }
    if directed(effect) {
        parts.push(switch(
            format!("{id}-reverse"),
            t!("lights.reverse"),
            "",
            lighting.reverse,
            cx,
            move |panel, cx| change(panel, cx, &|light| light.reverse = !light.reverse),
        ));
    }
    let note = if effect.needs_sound() {
        Some(t!("lights.audio"))
    } else if effect == Effect::Usage {
        Some(t!("lights.heatmap"))
    } else if effect.needs_keys() && target.element != Element::Keyboard {
        Some(t!("lights.input"))
    } else {
        None
    };
    parts.extend(note.map(|note| hint(note).into_any_element()));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lights_kept_in_flash_offer_only_effects_that_stand_still() {
        let shown: Vec<_> = Effect::GROUPS
            .iter()
            .flat_map(|(_, effects)| *effects)
            .map(|(effect, _)| *effect)
            .filter(|effect| is_still(*effect))
            .collect();
        let still = [Effect::Device, Effect::Off, Effect::Solid, Effect::Gradient];
        assert_eq!(shown, still);
    }

    #[test]
    fn every_moving_effect_moves_on_its_tile() {
        for (_, effects) in Effect::GROUPS {
            for (effect, name) in effects.iter().copied() {
                let lighting = Lighting {
                    effect,
                    color: Rgb(255, 60, 0),
                    accent: Rgb(0, 90, 255),
                    ..Default::default()
                };
                let mut samples = Samples::default();
                let mut seen = Vec::new();
                for frame in 0..60 {
                    samples.advance(0.05, frame as f32 * 0.05);
                    seen.push(samples.strip(&lighting));
                }
                seen.dedup();
                assert_eq!(seen.len() > 1, animated(&lighting), "{name}");
            }
        }
    }
}
