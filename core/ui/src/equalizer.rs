//! Korektor z wykresem, po którym ciągnie się pasma myszą.

use crate::audio_tools::mix::{self, Which};
use crate::field::text_field;
use crate::widgets::*;
use gpui::Context;
use gpui::{
    AnyElement, Bounds, ClipboardItem, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, PathBuilder, Pixels, Point, ScrollEvent, SharedString, Styled,
    canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px,
    relative, rgb, size,
};
use ngine_core::equalizer::{Band, BandKind, EffectState, Equalizer};

/// Audio integrations supply typed data and engine operations. Even effect
/// setup tokens are opaque to the view, which never constructs commands.
pub trait EffectHost: WidgetHost {
    type Action: 'static;
    fn effect_available() -> bool;
    fn configure(&self, action: &Self::Action);
}

pub trait Host: EffectHost + mix::Host {
    fn target(&self) -> Target;
    fn select_target(&mut self, target: Target);
    fn band(&self) -> usize;
    fn select_band(&mut self, index: usize);
    fn eq(&self, target: Target) -> &Equalizer;
    fn edit_eq(
        &mut self,
        cx: &mut Context<Self>,
        target: Target,
        edit: impl FnOnce(&mut Equalizer),
    );
    fn presets(&self) -> &[Equalizer];
    fn edit_presets(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Vec<Equalizer>));
    fn builtins() -> Vec<Equalizer>;
    fn export(eq: &Equalizer) -> String;
    fn import(text: &str) -> Option<Equalizer>;
    fn response(eq: &Equalizer, frequencies: impl Iterator<Item = f32>) -> Vec<f32>;
    fn spectrum(&self) -> &[u8];
    fn direct(&self, target: Target) -> bool;
    fn effect(&self) -> (EffectState, Plug<Self::Action>);
    fn can_transfer(&self) -> bool;
    fn transfer(&mut self, eq: &Equalizer, cx: &mut Context<Self>);
    fn transferred(&self) -> Option<Result<(), ngine_core::device::Error>>;
}

/// Efekt wpinany w Windows: co robi, co zmienia i jak to cofnąć.
pub struct Plug<A> {
    pub id: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    /// Polecenie włączenia albo wyjaśnienie, dlaczego opcja jest niedostępna.
    pub enable: Result<A, &'static str>,
    pub price: &'static str,
    pub disable: A,
    pub waiting: &'static str,
    pub working: &'static str,
}

impl<A: 'static> Plug<A> {
    pub fn show<P: EffectHost<Action = A>>(
        self,
        state: EffectState,
        cx: &mut Context<P>,
    ) -> gpui::Div {
        let disable = self.disable;
        let off = format!("{}-off", self.id);
        let turn_off = button(
            off,
            ngine_core::t!("steel.program.disable"),
            true,
            cx,
            move |panel, _| panel.configure(&disable),
        );
        let body = card(self.title).child(hint(self.about));
        match (state, self.enable) {
            (EffectState::Absent, Err(reason)) => body.child(warning(reason)),
            (EffectState::Absent, Ok(_)) if !P::effect_available() => {
                body.child(warning(ngine_core::t!("steel.program.missing_dll")))
            }
            (EffectState::Absent, Ok(command)) => body
                .child(hint(self.price))
                .child(hint(ngine_core::t!("steel.program.account")))
                .child(div().flex().child(primary(
                    format!("{}-on", self.id),
                    Icon::Bolt,
                    ngine_core::t!("steel.program.enable"),
                    cx,
                    move |panel, _| panel.configure(&command),
                ))),
            (EffectState::Waiting, _) => {
                body.child(self.waiting).child(div().flex().child(turn_off))
            }
            (EffectState::Working, _) => {
                body.child(self.working).child(div().flex().child(turn_off))
            }
            (EffectState::Refused, _) => body
                .child(warning(ngine_core::t!("steel.program.rejected")))
                .child(div().flex().child(turn_off)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Game,
    Chat,
    Mic,
}

const RANGE: f32 = 18.0;
const LOW: f32 = 20.0;
const HIGH: f32 = 20_000.0;
const HEIGHT: f32 = 340.0;
const GRAB: f32 = 18.0;
const DRAG: &str = "eq-band";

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
            Target::Game => ACCENT,
        }
    }
}

pub fn page<P: Host>(panel: &P, cx: &mut Context<P>) -> crate::panel::Content {
    let target = panel.target();
    let tabs = div().min_w_0().child(choices(
        "eq-target",
        target,
        &[
            (Target::Game, ngine_core::t!("steel.eq.game")),
            (Target::Chat, ngine_core::t!("steel.eq.chat")),
            (Target::Mic, ngine_core::t!("steel.panel.mic")),
        ],
        cx,
        |panel, target, _| {
            if panel.target() == target {
                return;
            }
            panel.select_target(target);
            panel.select_band(0);
            panel.field = None;
        },
    ));
    let note = match target {
        Target::Game => ngine_core::t!("steel.eq.game_help"),
        Target::Chat => ngine_core::t!("steel.eq.chat_help"),
        Target::Mic => ngine_core::t!("steel.eq.mic_help"),
    };
    crate::panel::Content::new(
        column()
            .gap_4()
            .child(
                heading(ngine_core::t!("steel.panel.equalizer"), note)
                    .flex_wrap()
                    .child(tabs),
            )
            .child(software(panel, target, cx)),
    )
}

/// W hubie ustawienia programu nie należą do zakładek Audio. Osobne
/// korektory można włączyć i wyłączyć bez opuszczania edytowanego kanału.
fn direct_output<P: Host>(
    panel: &P,
    target: Target,
    shape: &Equalizer,
    cx: &mut Context<P>,
) -> Option<AnyElement> {
    if target == Target::Mic {
        return None;
    }
    let direct = panel.direct(target);
    let (state, plug) = panel.effect();
    if !direct && state == EffectState::Absent {
        return None;
    }
    let effect = plug.show(state, cx);
    if !direct || matches!(state, EffectState::Working | EffectState::Waiting) {
        return Some(effect.into_any_element());
    }
    let shape = shape.clone();
    let move_it = button(
        "to-station",
        ngine_core::t!("steel.eq.transfer"),
        panel.can_transfer(),
        cx,
        move |panel, cx| panel.transfer(&shape, cx),
    );
    let outcome = panel.transferred().map(|result| match result {
        Ok(()) => hint(ngine_core::t!("device.saved")),
        Err(error) => warning(error.message()),
    });
    Some(
        column()
            .gap_3()
            .child(banner(ngine_core::t!("steel.eq.limited")).child(move_it))
            .children(outcome)
            .child(effect)
            .into_any_element(),
    )
}

/// Korektor w Windows słychać tylko w programach przypisanych do kanału,
/// więc strona pokazuje, które to są i które go właśnie omijają.
fn heard<P: Host>(panel: &P, target: Target, cx: &mut Context<P>) -> Option<gpui::Div> {
    let which = match target {
        Target::Game => Which::Game,
        Target::Chat => Which::Chat,
        Target::Mic => return None,
    };
    let working = matches!(
        panel.effect().0,
        EffectState::Working | EffectState::Waiting
    );
    if !panel.audio_enabled() || !panel.direct(target) || !working {
        return None;
    }
    let channels = panel.channels();
    let on = |channel| {
        let programs = panel.programs().iter();
        programs
            .filter(move |exe| mix::assigned(channels, exe) == channel)
            .cloned()
            .collect::<Vec<_>>()
    };
    let (here, outside) = (on(Some(which)), on(None));
    let add = |programs: Vec<String>| {
        move |panel: &mut P, cx: &mut Context<P>| {
            panel.edit_channels(cx, |channels| {
                for exe in &programs {
                    mix::assign(channels, exe, Some(which));
                }
            });
        }
    };
    let names = here.iter().map(|exe| {
        row()
            .gap_2()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(faded(target.color(), 0.16))
            .child(div().size(px(7.)).rounded_full().bg(rgb(target.color())))
            .child(mix::program_name(exe))
    });
    let mut body = card(ngine_core::t!("steel.eq.programs"));
    body = if here.is_empty() {
        body.child(hint(ngine_core::t!("steel.eq.programs_quiet")))
    } else {
        body.child(row().flex_wrap().gap_2().children(names))
    };
    if outside.is_empty() {
        return Some(body);
    }
    let mut buttons = row().flex_wrap().gap_2();
    for exe in &outside {
        buttons = buttons.child(button_with(
            format!("eq-add-{exe}"),
            Icon::Plus,
            mix::program_name(exe),
            true,
            cx,
            add(vec![exe.clone()]),
        ));
    }
    if outside.len() > 1 {
        buttons = buttons.child(button(
            "eq-add-all",
            ngine_core::t!("steel.eq.programs_all"),
            true,
            cx,
            add(outside),
        ));
    }
    Some(
        body.child(warning(ngine_core::t!("steel.eq.programs_bypass")))
            .child(buttons),
    )
}

fn software<P: Host>(panel: &P, target: Target, cx: &mut Context<P>) -> AnyElement {
    let eq = panel.eq(target);
    let color = target.color();
    let bands = eq
        .bands
        .iter()
        .enumerate()
        .map(|(index, band)| {
            let label = if has_gain(band.kind) {
                format!("{} · {}", hertz(band.freq), decibels(band.gain))
            } else {
                hertz(band.freq)
            };
            tile(
                format!("eq-select-{index}"),
                label,
                index == panel.band(),
                cx,
                move |panel, _| {
                    panel.select_band(index);
                },
            )
        })
        .collect::<Vec<_>>();
    let curve = graph(
        panel,
        eq.clone(),
        color,
        cx,
        move |panel, band, freq, db, cx| {
            panel.edit_eq(cx, target, |eq| {
                let band = &mut eq.bands[band];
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
        .children(heard(panel, target, cx))
        .child(
            panel_box()
                .child(toolbar(panel, target, eq, cx))
                .child(curve)
                .child(row().flex_wrap().gap_1().children(bands))
                .child(hint(ngine_core::t!("steel.eq.edit"))),
        )
        .child(
            div()
                .flex()
                .items_start()
                .flex_wrap()
                .gap_4()
                .child(
                    band_card(panel, target, eq, cx)
                        .flex_1()
                        .flex_basis(px(306.))
                        .min_w_0(),
                )
                .child(
                    whole(panel, target, eq, cx)
                        .flex_1()
                        .flex_basis(px(306.))
                        .min_w_0(),
                ),
        )
        .into_any_element()
}

/// Wybór kształtu i jego nazwa.
fn toolbar<P: Host>(
    panel: &P,
    target: Target,
    eq: &Equalizer,
    cx: &mut Context<P>,
) -> impl IntoElement + use<P> {
    let ready = P::builtins();
    let own = panel.presets();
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
        .flex_wrap()
        .justify_between()
        .gap_3()
        .child(
            row()
                .flex_wrap()
                .gap_3()
                .child(toggle("eq-on", eq.on, cx, move |panel, cx| {
                    panel.edit_eq(cx, target, |eq| {
                        eq.on = !eq.on;
                    });
                }))
                .child(div().w(px(210.0)).child(text_field(
                    "eq-name",
                    &eq.name,
                    ngine_core::t!("steel.eq.name"),
                    panel,
                    cx,
                    move |panel, name, cx| panel.edit_eq(cx, target, |eq| eq.name = name),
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
                        panel.edit_eq(cx, target, |dest| *dest = chosen);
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
                        panel.edit_presets(cx, |presets| {
                            match presets.iter_mut().find(|known| known.name == eq.name) {
                                Some(known) => *known = eq,
                                None => presets.push(eq),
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
                        panel
                            .edit_presets(cx, |presets| presets.retain(|known| known.name != name));
                    },
                )),
        )
}

fn band_card<P: Host>(panel: &P, target: Target, eq: &Equalizer, cx: &mut Context<P>) -> gpui::Div {
    let index = panel.band().min(eq.bands.len() - 1);
    let band = eq.bands[index];
    let color = target.color();
    let on = toggle("eq-band-on", band.on, cx, move |panel, cx| {
        panel.edit_eq(cx, target, |eq| {
            let band = &mut eq.bands[index];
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
                let gain = ((v * 2.0 - 1.0) * RANGE * 10.0).round() / 10.0;
                panel.edit_eq(cx, target, |eq| eq.bands[index].gain = gain);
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
                panel.edit_eq(cx, target, |eq| eq.bands[index].kind = kind);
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
                panel.edit_eq(cx, target, |eq| eq.bands[index].freq = freq_at(v).round());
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
                panel.edit_eq(cx, target, |eq| eq.bands[index].q = q);
            },
        ))
}

fn whole<P: Host>(panel: &P, target: Target, eq: &Equalizer, cx: &mut Context<P>) -> gpui::Div {
    let text = P::export(eq);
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
                move |panel, cx| panel.edit_eq(cx, other, |dest| *dest = shape.clone()),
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
                panel.edit_eq(cx, target, |eq| eq.gain = (v * 96.0).round() / 2.0 - 24.0);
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
                        if let Some(eq) = text.and_then(|text| <P as Host>::import(&text)) {
                            panel.edit_eq(cx, target, |dest| *dest = eq);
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
                        panel.edit_eq(cx, target, |dest| *dest = Equalizer::default());
                    },
                )),
        )
        .child(hint(ngine_core::t!("steel.eq.clipboard")))
}

type Moved<P> = std::rc::Rc<dyn Fn(&mut P, usize, f32, f32, &mut Context<P>)>;

fn graph<P: Host>(
    panel: &P,
    eq: Equalizer,
    color: u32,
    cx: &mut Context<P>,
    moved: impl Fn(&mut P, usize, f32, f32, &mut Context<P>) + 'static,
) -> AnyElement {
    let moved: Moved<P> = std::rc::Rc::new(moved);
    let entity = cx.entity();
    let dragging = panel.dragging.as_ref().is_some_and(|d| d == DRAG);
    let (selected, target) = (panel.band(), panel.target());
    let bands = eq.bands;
    // Widmo pochodzi ze słuchawek, więc przy mikrofonie nic by nie mówiło.
    let sound = match target {
        Target::Mic => Vec::new(),
        _ => panel.spectrum().to_vec(),
    };
    let drawing = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            draw_sound(bounds, &sound, window);
            draw::<P>(bounds, &eq, selected, color, window);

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
                        panel.select_band(band);
                        if event.click_count == 2 {
                            moved(panel, band, bands[band].freq, 0.0, cx);
                        } else {
                            panel.dragging = Some(DRAG.into());
                        }
                        cx.notify();
                    });
                }
            });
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
                        panel.select_band(band);
                        panel.edit_eq(cx, target, |eq| {
                            let q = &mut eq.bands[band].q;
                            *q = (*q * if up { 1.12 } else { 1.0 / 1.12 }).clamp(0.2, 10.0);
                        });
                    });
                    cx.stop_propagation();
                }
            });
            if !dragging {
                return;
            }
            window.on_mouse_event({
                let entity = entity.clone();
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() && event.pressed_button == Some(MouseButton::Left) {
                        let (freq, db) = at(event.position);
                        entity.update(cx, |panel, cx| {
                            moved(panel, panel.band(), freq, db, cx);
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
fn panel_band<P: Host>(panel: &P) -> (f32, f32) {
    let band = panel.eq(panel.target()).bands[panel.band()];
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

fn draw<P: Host>(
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
    let curve = P::response(eq, xs.clone().map(freq_at));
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
