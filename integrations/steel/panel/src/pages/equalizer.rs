//! Korektor z wykresem, po którym ciągnie się pasma myszą.

use gpui::{
    AnyElement, Bounds, ClipboardItem, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, PathBuilder, Pixels, Point, ScrollEvent, SharedString, Styled,
    canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px,
    relative, rgb, size,
};
use steelngine_core::EffectState;
use steelngine_core::config::{Band, BandKind, Config, Equalizer};
use steelngine_core::eq::{STATION_FREQS, for_station, from_text, ready_made, response, to_text};
use steelngine_core::nova::{CUSTOM_PRESET, NovaSetting};

use crate::field::text_field;
use crate::panel::Panel;
use crate::widgets::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Game,
    Chat,
    Mic,
    /// Korektor w stacji.
    Station,
}

const RANGE: f32 = 18.0;
const LOW: f32 = 20.0;
const HIGH: f32 = 20_000.0;
const HEIGHT: f32 = 340.0;
const GRAB: f32 = 18.0;
const DRAG: &str = "eq-band";

fn of(config: &mut Config, target: Target) -> &mut Equalizer {
    match target {
        Target::Mic => &mut config.mic.eq,
        Target::Chat => &mut config.channels.chat.eq,
        _ => &mut config.channels.game.eq,
    }
}

/// Miejsce częstotliwości na wykresie, 0.0–1.0.
fn place(freq: f32) -> f32 {
    (freq / LOW).ln() / (HIGH / LOW).ln()
}

fn freq_at(x: f32) -> f32 {
    LOW * (HIGH / LOW).powf(x.clamp(0.0, 1.0))
}

fn height_of(db: f32) -> f32 {
    (0.5 - db / (2.0 * RANGE)).clamp(0.0, 1.0)
}

fn db_at(y: f32) -> f32 {
    (0.5 - y.clamp(0.0, 1.0)) * 2.0 * RANGE
}

fn has_gain(kind: BandKind) -> bool {
    matches!(
        kind,
        BandKind::Peak | BandKind::LowShelf | BandKind::HighShelf
    )
}

fn point_db(band: &Band) -> f32 {
    if has_gain(band.kind) { band.gain } else { 0.0 }
}

impl Target {
    fn color(self) -> u32 {
        match self {
            Target::Chat => CHAT,
            Target::Mic => VOICE,
            _ => ACCENT,
        }
    }
}

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let target = panel.target;
    let tabs = div().flex_none().w(px(470.0)).child(choices(
        "eq-target",
        target,
        &[
            (Target::Game, ngine_core::t!("steel.eq.game")),
            (Target::Chat, ngine_core::t!("steel.eq.chat")),
            (Target::Mic, ngine_core::t!("steel.panel.mic")),
            (Target::Station, ngine_core::t!("steel.eq.device")),
        ],
        cx,
        |panel, target, _| {
            panel.target = target;
            panel.band = 0;
            panel.field = None;
        },
    ));
    let content = if target == Target::Station {
        station(panel, cx)
    } else {
        software(panel, target, cx)
    };
    let note = match target {
        Target::Game => ngine_core::t!("steel.eq.game_help"),
        Target::Chat => ngine_core::t!("steel.eq.chat_help"),
        Target::Mic => ngine_core::t!("steel.eq.mic_help"),
        Target::Station => ngine_core::t!("steel.eq.device_help"),
    };
    column()
        .gap_4()
        .child(heading(ngine_core::t!("steel.panel.equalizer"), note).child(tabs))
        .child(content)
        .into_any_element()
}

/// W hubie ustawienia programu nie należą do zakładek Audio. Osobne
/// korektory można włączyć i wyłączyć bez opuszczania edytowanego kanału.
fn direct_output(
    panel: &Panel,
    target: Target,
    shape: &Equalizer,
    cx: &mut Cx,
) -> Option<AnyElement> {
    let channels = &panel.config.channels;
    let direct = match target {
        Target::Game => channels.game.device.is_none(),
        Target::Chat => channels.chat.device.is_none(),
        _ => false,
    };
    if !matches!(target, Target::Game | Target::Chat)
        || (!direct && panel.state.effect == EffectState::Absent)
    {
        return None;
    }
    let effect = super::program::effect(panel, cx);
    if !direct
        || matches!(
            panel.state.effect,
            EffectState::Working | EffectState::Waiting
        )
    {
        return Some(effect.into_any_element());
    }
    let shape = shape.clone();
    let move_it = button(
        "to-station",
        ngine_core::t!("steel.eq.transfer"),
        panel
            .state
            .nova
            .as_ref()
            .is_some_and(|n| panel.shows_headset(n.model)),
        cx,
        move |panel, _| {
            panel.nova(NovaSetting::Eq(for_station(&shape)));
            panel.target = Target::Station;
        },
    );
    Some(
        column()
            .gap_3()
            .child(banner(ngine_core::t!("steel.eq.limited")).child(move_it))
            .child(effect)
            .into_any_element(),
    )
}

fn software(panel: &Panel, target: Target, cx: &mut Cx) -> AnyElement {
    let config = &panel.config;
    let eq = match target {
        Target::Mic => &config.mic.eq,
        Target::Chat => &config.channels.chat.eq,
        _ => &config.channels.game.eq,
    };
    let color = target.color();
    let curve = graph(
        panel,
        eq.clone(),
        color,
        cx,
        move |panel, band, freq, db, cx| {
            panel.edit(cx, |c| {
                let band = &mut of(c, target).bands[band];
                band.on = true;
                band.freq = freq.round();
                if has_gain(band.kind) {
                    band.gain = (db * 10.0).round() / 10.0;
                }
            });
        },
    );
    column()
        .gap_4()
        .children(direct_output(panel, target, eq, cx))
        .child(
            panel_box()
                .child(toolbar(panel, target, eq, cx))
                .child(curve)
                .child(hint(ngine_core::t!("steel.eq.edit"))),
        )
        .child(
            div()
                .flex()
                .items_start()
                .gap_4()
                .child(band_card(panel, target, eq, cx).flex_1().min_w_0())
                .child(whole(panel, target, eq, cx).flex_1().min_w_0()),
        )
        .into_any_element()
}

/// Wybór kształtu i jego nazwa.
fn toolbar(panel: &Panel, target: Target, eq: &Equalizer, cx: &mut Cx) -> impl IntoElement + use<> {
    let ready = ready_made();
    let own = &panel.config.presets;
    let list: Vec<Equalizer> = own.iter().chain(&ready).cloned().collect();
    let names: Vec<SharedString> = list
        .iter()
        .enumerate()
        .map(|(n, eq)| {
            let name = if n < own.len() {
                ngine_core::t!("steel.eq.custom", eq.name)
            } else {
                eq.name.clone()
            };
            name.into()
        })
        .collect();
    let saved = own.iter().any(|known| known.name == eq.name);
    let (name, copy) = (eq.name.clone(), eq.clone());
    row()
        .justify_between()
        .gap_3()
        .child(
            row()
                .gap_3()
                .child(toggle("eq-on", eq.on, cx, move |panel, cx| {
                    panel.edit(cx, |c| {
                        let eq = of(c, target);
                        eq.on = !eq.on;
                    });
                }))
                .child(div().w(px(210.0)).child(text_field(
                    "eq-name",
                    &eq.name,
                    ngine_core::t!("steel.eq.name"),
                    panel,
                    cx,
                    move |panel, name, cx| panel.edit(cx, |c| of(c, target).name = name),
                )))
                .child(div().w(px(210.0)).child(select(
                    "eq-ready",
                    "",
                    ngine_core::t!("steel.eq.presets"),
                    names,
                    panel,
                    cx,
                    move |panel, n, cx| {
                        let chosen = list[n].clone();
                        panel.edit(cx, |c| *of(c, target) = chosen);
                    },
                ))),
        )
        .child(
            row()
                .gap_1()
                .child(icon_button(
                    "eq-save",
                    Icon::Save,
                    if saved {
                        ngine_core::t!("steel.eq.save")
                    } else {
                        ngine_core::t!("steel.eq.add")
                    },
                    true,
                    cx,
                    move |panel, cx| {
                        let eq = copy.clone();
                        panel.edit(cx, |c| {
                            match c.presets.iter_mut().find(|known| known.name == eq.name) {
                                Some(known) => *known = eq,
                                None => c.presets.push(eq),
                            }
                        });
                    },
                ))
                .child(icon_button(
                    "eq-forget",
                    Icon::Trash,
                    ngine_core::t!("steel.eq.remove"),
                    saved,
                    cx,
                    move |panel, cx| {
                        panel.edit(cx, |c| c.presets.retain(|known| known.name != name));
                    },
                )),
        )
}

fn band_card(panel: &Panel, target: Target, eq: &Equalizer, cx: &mut Cx) -> gpui::Div {
    let index = panel.band.min(eq.bands.len() - 1);
    let band = eq.bands[index];
    let color = target.color();
    let on = toggle("eq-band-on", band.on, cx, move |panel, cx| {
        panel.edit(cx, |c| {
            let band = &mut of(c, target).bands[index];
            band.on = !band.on;
        });
    });
    let gain = has_gain(band.kind).then(|| {
        slider(
            "eq-band-gain",
            ngine_core::t!("steel.eq.gain"),
            (band.gain + RANGE) / (2.0 * RANGE),
            decibels(band.gain),
            color,
            panel,
            cx,
            move |panel, v, cx| {
                let gain = ((v * 2.0 - 1.0) * RANGE * 2.0).round() / 2.0;
                panel.edit(cx, |c| of(c, target).bands[index].gain = gain);
            },
        )
    });
    card_with(ngine_core::t!("steel.eq.band", index + 1), on)
        .child(tiles(
            "eq-kind",
            band.kind,
            &[
                (BandKind::Peak, ngine_core::t!("steel.eq.peak")),
                (BandKind::LowShelf, ngine_core::t!("steel.eq.low_shelf")),
                (BandKind::HighShelf, ngine_core::t!("steel.eq.high_shelf")),
                (BandKind::HighPass, ngine_core::t!("steel.eq.low_cut")),
                (BandKind::LowPass, ngine_core::t!("steel.eq.high_cut")),
                (BandKind::Notch, ngine_core::t!("steel.eq.notch")),
            ],
            cx,
            move |panel, kind, cx| {
                panel.edit(cx, |c| of(c, target).bands[index].kind = kind);
            },
        ))
        .child(slider(
            "eq-freq",
            ngine_core::t!("steel.eq.frequency"),
            place(band.freq),
            hertz(band.freq),
            color,
            panel,
            cx,
            move |panel, v, cx| {
                panel.edit(cx, |c| of(c, target).bands[index].freq = freq_at(v).round());
            },
        ))
        .children(gain)
        .child(slider(
            "eq-q",
            ngine_core::t!("steel.eq.width"),
            1.0 - (band.q / 0.2).ln() / (10.0f32 / 0.2).ln(),
            format!("Q {}", ngine_core::i18n::decimal(band.q, 2)),
            color,
            panel,
            cx,
            move |panel, v, cx| {
                let q = 0.2 * (10.0f32 / 0.2).powf(1.0 - v);
                panel.edit(cx, |c| of(c, target).bands[index].q = q);
            },
        ))
}

fn whole(panel: &Panel, target: Target, eq: &Equalizer, cx: &mut Cx) -> gpui::Div {
    let text = to_text(eq);
    let sides = [
        (Target::Game, ngine_core::t!("steel.panel.games")),
        (Target::Chat, ngine_core::t!("steel.eq.chat_target")),
        (Target::Mic, ngine_core::t!("steel.eq.mic_target")),
    ];
    let others = sides
        .into_iter()
        .filter(|(other, _)| *other != target)
        .map(|(other, name)| {
            let shape = eq.clone();
            button(
                format!("eq-to-{name}"),
                ngine_core::t!("steel.eq.copy_target"),
                true,
                cx,
                move |panel, cx| panel.edit(cx, |c| *of(c, other) = shape.clone()),
            )
        });
    let others: Vec<_> = others.collect();
    card(ngine_core::t!("steel.eq.overall"))
        .child(slider(
            "eq-gain",
            ngine_core::t!("steel.eq.volume"),
            (eq.gain + 24.0) / 48.0,
            decibels(eq.gain),
            target.color(),
            panel,
            cx,
            move |panel, v, cx| {
                panel.edit(cx, |c| of(c, target).gain = (v * 96.0).round() / 2.0 - 24.0);
            },
        ))
        .child(div().flex().flex_wrap().gap_2().children(others))
        .child(divider())
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(button_with(
                    "eq-paste",
                    Icon::Clip,
                    ngine_core::t!("steel.eq.paste"),
                    true,
                    cx,
                    move |panel, cx| {
                        let text = cx.read_from_clipboard().and_then(|item| item.text());
                        if let Some(eq) = text.and_then(|text| from_text(&text)) {
                            panel.edit(cx, |c| *of(c, target) = eq);
                        }
                    },
                ))
                .child(button_with(
                    "eq-copy",
                    Icon::Copy,
                    ngine_core::t!("steel.eq.copy"),
                    true,
                    cx,
                    move |_, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                    },
                ))
                .child(button(
                    "eq-flat",
                    ngine_core::t!("steel.eq.reset"),
                    true,
                    cx,
                    move |panel, cx| {
                        panel.edit(cx, |c| *of(c, target) = Equalizer::default());
                    },
                )),
        )
        .child(hint(ngine_core::t!("steel.eq.clipboard")))
}

fn station(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let Some(nova) = panel
        .state
        .nova
        .as_ref()
        .filter(|n| panel.shows_headset(n.model))
    else {
        return hint(ngine_core::t!("steel.eq.dock")).into_any_element();
    };
    let own = nova.eq_preset == CUSTOM_PRESET;
    let mut eq = Equalizer::default();
    for (n, band) in eq.bands.iter_mut().enumerate() {
        *band = Band {
            on: true,
            kind: BandKind::Peak,
            freq: STATION_FREQS[n],
            gain: if own { nova.eq[n] } else { 0.0 },
            q: 1.41,
        };
    }
    let shape = eq.clone();
    let bands = eq.bands.map(|b| b.gain);
    panel_box()
        .child(choices(
            "station-preset",
            nova.eq_preset.min(CUSTOM_PRESET),
            &[
                (0, ngine_core::t!("steel.eq.flat")),
                (1, ngine_core::t!("steel.eq.bass")),
                (2, ngine_core::t!("steel.eq.focus")),
                (3, ngine_core::t!("steel.eq.smile")),
                (CUSTOM_PRESET, ngine_core::t!("steel.eq.user")),
            ],
            cx,
            |panel, preset, _| panel.nova(NovaSetting::EqPreset(preset)),
        ))
        .children(own.then(|| {
            graph(panel, shape, ACCENT, cx, move |panel, band, _, db, _| {
                let mut bands = bands;
                bands[band] = (db.clamp(-10.0, 10.0) * 2.0).round() / 2.0;
                panel.nova(NovaSetting::Eq(bands));
            })
        }))
        .into_any_element()
}

type Moved = std::rc::Rc<dyn Fn(&mut Panel, usize, f32, f32, &mut Cx)>;

fn graph(
    panel: &Panel,
    eq: Equalizer,
    color: u32,
    cx: &mut Cx,
    moved: impl Fn(&mut Panel, usize, f32, f32, &mut Cx) + 'static,
) -> AnyElement {
    let moved: Moved = std::rc::Rc::new(moved);
    let entity = cx.entity();
    let dragging = panel.dragging.as_ref().is_some_and(|d| d == DRAG);
    let (selected, target) = (panel.band, panel.target);
    let bands = eq.bands;
    // Widmo pochodzi ze słuchawek, więc przy mikrofonie nic by nie mówiło.
    let sound = match target {
        Target::Mic => Vec::new(),
        _ => panel.live.spectrum.clone(),
    };
    let drawing = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            draw_sound(bounds, &sound, window);
            draw(bounds, &eq, selected, color, window);

            let at = move |position: Point<Pixels>| {
                let x = (position.x - bounds.origin.x) / bounds.size.width;
                let y = (position.y - bounds.origin.y) / bounds.size.height;
                (freq_at(x), db_at(y))
            };
            window.on_mouse_event({
                let (entity, moved, hitbox) = (entity.clone(), moved.clone(), hitbox.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if !phase.bubble()
                        || event.button != MouseButton::Left
                        || !hitbox.is_hovered(window)
                    {
                        return;
                    }
                    let Some(band) = nearest(&bands, bounds, event.position) else {
                        return;
                    };
                    entity.update(cx, |panel, cx| {
                        panel.band = band;
                        if event.click_count == 2 {
                            moved(panel, band, bands[band].freq, 0.0, cx);
                        } else {
                            panel.dragging = Some(DRAG.into());
                        }
                        cx.notify();
                    });
                }
            });
            if target != Target::Station {
                window.on_mouse_event({
                    let entity = entity.clone();
                    move |event: &ScrollEvent, phase, window, cx| {
                        // Kółko działa tylko nad punktem, dalej przewija stronę.
                        if !phase.bubble() || !hitbox.is_hovered(window) {
                            return;
                        }
                        let Some(band) = nearest(&bands, bounds, event.position) else {
                            return;
                        };
                        let up = event.delta.pixel_delta(px(16.0)).y > px(0.0);
                        entity.update(cx, |panel, cx| {
                            panel.band = band;
                            panel.edit(cx, |c| {
                                let q = &mut of(c, target).bands[band].q;
                                *q = (*q * if up { 1.12 } else { 1.0 / 1.12 }).clamp(0.2, 10.0);
                            });
                        });
                        cx.stop_propagation();
                    }
                });
            }
            if !dragging {
                return;
            }
            window.on_mouse_event({
                let entity = entity.clone();
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() && event.pressed_button == Some(MouseButton::Left) {
                        let (freq, db) = at(event.position);
                        entity.update(cx, |panel, cx| {
                            moved(panel, panel.band, freq, db, cx);
                            cx.notify();
                        });
                    }
                }
            });
            stop_dragging(entity, window);
        },
    );
    let labels = [31.0, 125.0, 500.0, 2000.0, 8000.0, 16_000.0].map(|freq| {
        hint(hertz(freq))
            .absolute()
            .bottom(px(4.0))
            .left(relative(place(freq)))
            .ml(px(-18.0))
    });
    let levels = [12.0, 6.0, -6.0, -12.0].map(|db| {
        hint(format!("{db:+.0}"))
            .absolute()
            .left(px(6.0))
            .top(relative(height_of(db)))
            .mt(px(-8.0))
    });
    div()
        .relative()
        .h(px(HEIGHT))
        .w_full()
        .rounded_md()
        .bg(rgb(BACKGROUND))
        .overflow_hidden()
        .child(drawing.absolute().size_full())
        .children(labels)
        .children(levels)
        .when(dragging, |this| {
            let band = &panel_band(panel);
            this.child(
                div()
                    .absolute()
                    .top(px(8.0))
                    .right(px(10.0))
                    .font_family(DISPLAY)
                    .text_size(px(17.0))
                    .child(format!("{}  {}", hertz(band.0), decibels(band.1))),
            )
        })
        .into_any_element()
}

/// Częstotliwość i wzmocnienie ciągniętego pasma.
fn panel_band(panel: &Panel) -> (f32, f32) {
    if panel.target == Target::Station {
        let gain = panel.state.nova.as_ref().map_or(0.0, |n| n.eq[panel.band]);
        return (STATION_FREQS[panel.band], gain);
    }
    let mut config = panel.config.clone();
    let band = of(&mut config, panel.target).bands[panel.band];
    (band.freq, point_db(&band))
}

fn spot(band: &Band, bounds: Bounds<Pixels>) -> Point<Pixels> {
    point(
        bounds.origin.x + bounds.size.width * place(band.freq),
        bounds.origin.y + bounds.size.height * height_of(point_db(band)),
    )
}

fn nearest(bands: &[Band], bounds: Bounds<Pixels>, at: Point<Pixels>) -> Option<usize> {
    bands
        .iter()
        .enumerate()
        .map(|(n, band)| {
            let spot = spot(band, bounds);
            let (dx, dy) = ((spot.x - at.x) / px(1.0), (spot.y - at.y) / px(1.0));
            (n, dx.hypot(dy))
        })
        .filter(|(_, distance)| *distance < GRAB)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(n, _)| n)
}

/// Widmo tego, co teraz słychać, jako tło wykresu.
fn draw_sound(bounds: Bounds<Pixels>, bands: &[u8], window: &mut gpui::Window) {
    // Pasma silnika biegną od 40 Hz do 14 kHz w równych krokach.
    let edge = |n: usize| place(40.0 * (14_000.0f32 / 40.0).powf(n as f32 / bands.len() as f32));
    for (n, band) in bands.iter().enumerate() {
        let (left, right) = (edge(n), edge(n + 1));
        let tall = *band as f32 / 255.0 * 0.8;
        let bar = Bounds::new(
            point(
                bounds.origin.x + bounds.size.width * left + px(1.0),
                bounds.origin.y + bounds.size.height * (1.0 - tall),
            ),
            size(
                bounds.size.width * (right - left) - px(2.0),
                bounds.size.height * tall,
            ),
        );
        let shade = linear_gradient(
            180.0,
            linear_color_stop(faded(TEXT, 0.2), 0.0),
            linear_color_stop(faded(TEXT, 0.05), 1.0),
        );
        window.paint_quad(fill(bar, shade));
    }
}

fn draw(
    bounds: Bounds<Pixels>,
    eq: &Equalizer,
    selected: usize,
    color: u32,
    window: &mut gpui::Window,
) {
    let at = |x: f32, y: f32| {
        point(
            bounds.origin.x + bounds.size.width * x,
            bounds.origin.y + bounds.size.height * y,
        )
    };
    for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
        let line = Bounds::new(at(0.0, height_of(db)), size(bounds.size.width, px(1.0)));
        window.paint_quad(fill(line, rgb(if db == 0.0 { TRACK } else { CARD })));
    }
    const POINTS: usize = 160;
    let xs = (0..=POINTS).map(|n| n as f32 / POINTS as f32);
    let curve = response(eq, xs.clone().map(freq_at));
    let mut line = PathBuilder::stroke(px(2.5));
    let mut area = PathBuilder::fill();
    area.move_to(at(0.0, 0.5));
    for (n, (x, db)) in xs.zip(curve).enumerate() {
        let spot = at(x, height_of(db));
        area.line_to(spot);
        if n == 0 {
            line.move_to(spot);
        } else {
            line.line_to(spot);
        }
    }
    area.line_to(at(1.0, 0.5));
    area.close();
    let color = if eq.on { color } else { TRACK };
    if let Ok(path) = area.build() {
        window.paint_path(path, faded(color, 0.13));
    }
    if let Ok(path) = line.build() {
        window.paint_path(path, rgb(color));
    }
    for (n, band) in eq.bands.iter().enumerate() {
        let radius = px(if n == selected { 8.0 } else { 6.0 });
        let center = spot(band, bounds);
        let knob = Bounds::new(
            point(center.x - radius, center.y - radius),
            size(radius * 2.0, radius * 2.0),
        );
        let shade = match (band.on, n == selected) {
            (_, true) => TEXT,
            (true, _) => color,
            _ => TRACK,
        };
        window.paint_quad(fill(knob, rgb(shade)).corner_radii(radius));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_axes_are_reversible() {
        for freq in [20.0, 142.3, 1000.0, 20_000.0] {
            assert!((freq_at(place(freq)) / freq - 1.0).abs() < 1e-3);
        }
        for db in [-18.0, -3.5, 0.0, 12.0] {
            assert!((db_at(height_of(db)) - db).abs() < 1e-3);
        }
    }

    #[test]
    fn only_a_click_near_a_point_grabs_it() {
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(700.0), px(HEIGHT)));
        let bands = Equalizer::default().bands;
        let on = spot(&bands[4], bounds);
        assert_eq!(nearest(&bands, bounds, on), Some(4));
        assert_eq!(nearest(&bands, bounds, point(on.x, on.y + px(60.0))), None);
    }
}
