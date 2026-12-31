//! Jeden formularz dla urządzenia, profilu gry, grupy i całego biurka.
//! Katalog określa dostępne parametry. Kontrolki zmieniają po jednym polu
//! aktualnego szkicu, również podczas długiego przeciągania suwaka.
use super::{Target, game};
use crate::widgets::*;
use gpui::{AnyElement, Context, IntoElement, SharedString, prelude::*, px};
use ngine_core::{
    config::{Axis, Effect, Lighting, Palette, Rgb, Tint},
    desk::{
        Backdrop, SyncMode, SyncProfile,
        catalogue::{self, Parameters},
        script::Program,
    },
    game::{Trigger, View, diagnostics},
    i18n::label,
    layout::Element,
    t, tempo,
};
use std::rc::Rc;

pub(crate) type Change<'a> = &'a dyn Fn(&mut Lighting);
type Update<P> = Rc<dyn Fn(&mut P, &mut Context<P>, &dyn Fn(&mut SyncProfile))>;

struct Form<'a, P> {
    id: &'a str,
    profile: &'a SyncProfile,
    panel: &'a P,
    update: Update<P>,
}

fn update_local(light: &mut Lighting, edit: &dyn Fn(&mut SyncProfile)) {
    let before = light.profile();
    let mut next = before;
    edit(&mut next);
    if next != before {
        light.update_profile(next);
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn options<P: WidgetHost>(
    id: &str,
    target: Target,
    lighting: &Lighting,
    panel: &P,
    cx: &mut Context<P>,
    change: Rc<impl Fn(&mut P, &mut Context<P>, Change<'_>) + 'static>,
    program: Option<&Program>,
) -> Vec<AnyElement> {
    let profile = lighting.profile();
    let program = program.filter(|source| SyncMode::Script(source.script()) == profile.mode);
    let uses = program.map(Program::uses);
    let fields = catalogue::parameters(&profile, uses, false, target.single_colour, target.still);
    let form = Form {
        id,
        profile: &profile,
        panel,
        update: Rc::new(move |panel, cx, edit| {
            change(panel, cx, &|light| update_local(light, edit));
        }),
    };
    let mut parts = form.controls(&fields, program, cx);
    if fields.animated_background {
        let key: SharedString = format!("{id}-backdrop").into();
        let open = panel.expanded.as_ref() == Some(&key);
        let section = fold(
            key.clone(),
            t!("hub.rgb.background"),
            backdrop_name(profile.backdrop),
            open,
            cx,
            move |panel, _| {
                panel.menu = None;
                panel.field = None;
                panel.expanded = (!open).then(|| key.clone());
            },
        )
        .when(open, |section| section.child(form.background(cx)));
        parts.push(section.into_any_element());
    }
    let note = match profile.mode {
        SyncMode::Desk => Some(ngine_core::desk::hint()),
        SyncMode::Effect(Effect::Usage) => Some(t!("lights.heatmap")),
        mode if mode.audio() => Some(t!("lights.audio")),
        mode if mode.reactive() && target.element != Element::Keyboard => Some(t!("lights.input")),
        _ => None,
    };
    parts.extend(note.map(|text| hint(text).into_any_element()));
    parts
}

pub(crate) fn studio_options<P: WidgetHost>(
    profile: &SyncProfile,
    fields: &Parameters,
    program: Option<&Program>,
    panel: &P,
    cx: &mut Context<P>,
    draft: fn(&mut P) -> &mut SyncProfile,
) -> Vec<AnyElement> {
    Form::studio(profile, panel, draft).controls(fields, program, cx)
}

pub(crate) fn background<P: WidgetHost>(
    profile: &SyncProfile,
    panel: &P,
    cx: &mut Context<P>,
    draft: fn(&mut P) -> &mut SyncProfile,
) -> gpui::Div {
    Form::studio(profile, panel, draft).background(cx)
}

pub(crate) fn backdrop_name(backdrop: Backdrop) -> &'static str {
    Backdrop::ALL
        .iter()
        .find(|(style, _)| *style == backdrop)
        .map_or("", |(_, name)| label(name))
}

fn color_titles(profile: &SyncProfile, tinted: bool) -> (&'static str, &'static str) {
    if tinted {
        return (t!("hub.tint.primary"), t!("hub.tint.secondary"));
    }
    let mode = profile.mode;
    if mode == SyncMode::Game && profile.game_view == View::Level {
        return (t!("hub.sync.low"), t!("hub.sync.high"));
    }
    let accent = match mode {
        SyncMode::Effect(Effect::Fire) => t!("lights.fire"),
        SyncMode::Effect(Effect::Ocean) => t!("lights.foam"),
        SyncMode::Effect(Effect::Rain) => t!("lights.raindrop"),
        SyncMode::Effect(Effect::Storm) => t!("lights.lightning"),
        SyncMode::Effect(Effect::Heartbeat) => t!("lights.hit"),
        SyncMode::Effect(Effect::Reactive | Effect::Ripple | Effect::Cross) => t!("lights.press"),
        SyncMode::Effect(Effect::Typing) => t!("lights.fast_typing"),
        SyncMode::Effect(Effect::Usage) => t!("lights.frequent"),
        SyncMode::Effect(Effect::Spectrum) => t!("lights.peaks"),
        SyncMode::Effect(Effect::Bands) => t!("lights.treble"),
        SyncMode::Effect(Effect::Volume) => t!("lights.loud"),
        SyncMode::Effect(Effect::Beats) => t!("lights.beat"),
        _ => t!("lights.secondary"),
    };
    (t!("lights.color"), accent)
}

impl<'a, P: WidgetHost> Form<'a, P> {
    fn studio(
        profile: &'a SyncProfile,
        panel: &'a P,
        draft: fn(&mut P) -> &mut SyncProfile,
    ) -> Self {
        Self {
            id: "studio-effect",
            profile,
            panel,
            update: Rc::new(move |view, _, edit| edit(draft(view))),
        }
    }

    fn key(&self, field: &str) -> String {
        format!("{}-{field}", self.id)
    }

    fn set<T: Copy + 'static, F: Fn(&mut SyncProfile, T) + 'static>(
        &self,
        set: F,
    ) -> impl Fn(&mut P, T, &mut Context<P>) + use<P, T, F> {
        let update = self.update.clone();
        // Po zmianie efektu lub przeładowaniu skryptu spóźnione zdarzenie
        // nie może edytować innego parametru o tym samym numerze.
        let mode = self.profile.mode;
        move |view, value, cx| {
            update(view, cx, &|profile| {
                if profile.mode == mode {
                    set(profile, value);
                }
            });
        }
    }

    fn color(
        &self,
        key: &str,
        title: &'static str,
        value: Rgb,
        set: fn(&mut SyncProfile, Rgb),
        cx: &mut Context<P>,
    ) -> gpui::Div {
        labeled(
            title,
            color_field(self.key(key), value, self.panel, cx, self.set(set)),
        )
        .flex_1()
        .min_w(px(112.))
    }

    fn amount(
        &self,
        key: &str,
        title: impl Into<SharedString>,
        value: f32,
        display: impl FnOnce(f32) -> String,
        set: impl Fn(&mut SyncProfile, f32) + 'static,
        cx: &mut Context<P>,
    ) -> AnyElement {
        slider(
            self.key(key),
            title,
            value,
            display(value),
            ACCENT,
            self.panel,
            cx,
            self.set(set),
        )
    }

    fn toggle(
        &self,
        key: &str,
        title: impl Into<SharedString>,
        checked: bool,
        toggle: impl Fn(&mut SyncProfile) + 'static,
        cx: &mut Context<P>,
    ) -> AnyElement {
        let set = self.set(move |p, ()| toggle(p));
        switch(self.key(key), title, "", checked, cx, move |panel, cx| {
            set(panel, (), cx)
        })
    }

    fn script_controls(&self, program: &Program, cx: &mut Context<P>) -> gpui::Div {
        let mut view = column().gap_3();
        for (i, knob) in program.knobs().iter().enumerate() {
            let value = self.profile.knobs[i];
            let key = format!("knob-{i}");
            let title = knob.label().to_owned();
            view = view.child(if knob.toggle {
                self.toggle(
                    &key,
                    title,
                    value >= 0.5,
                    move |p| {
                        p.knobs[i] = if p.knobs[i] >= 0.5 { 0. } else { 1. };
                    },
                    cx,
                )
            } else {
                self.amount(
                    &key,
                    title,
                    value,
                    |v| ngine_core::i18n::decimal(knob.value(v), 1),
                    move |p, v| p.knobs[i] = v,
                    cx,
                )
            });
        }
        view
    }

    fn game_title(&self, cx: &mut Context<P>) -> AnyElement {
        let current = self.profile.game_title;
        let id: SharedString = self.key("game-title").into();
        // The game list is dynamic. Capture the candidates used by the open
        // menu, so a disconnect cannot redirect a click to a different game.
        let titles = if self.panel.menu.as_ref() == Some(&id) {
            game::titles(current, diagnostics())
        } else {
            Vec::new()
        };
        select_marked(
            id,
            t!("hub.sync.game_title"),
            (
                game::title_name(current.as_str()).to_owned().into(),
                titles.iter().position(|&title| title == current),
            ),
            titles
                .iter()
                .map(|t| game::title_name(t.as_str()).to_owned().into())
                .collect(),
            self.panel,
            cx,
            self.set(move |p, i: usize| p.game_title = titles[i]),
        )
    }

    fn game_controls(&self, cx: &mut Context<P>) -> gpui::Div {
        let p = self.profile;
        let source = select(
            self.key("game-source"),
            t!("hub.sync.game_source"),
            game::source_name(p.game_source),
            game::SOURCES
                .into_iter()
                .map(|s| game::source_name(s).into())
                .collect(),
            self.panel,
            cx,
            self.set(|p, i: usize| game::set_source(p, game::SOURCES[i])),
        );
        let controls = column()
            .gap_3()
            .child(self.game_title(cx))
            .when(p.game_title.as_str().is_empty(), |v| {
                v.child(hint(t!("hub.sync.game_all_hint")))
            })
            .child(source)
            .when(p.game_title.reads_league(p.game_source), |v| {
                v.child(hint(t!("hub.sync.game_league")))
            });
        #[cfg(windows)]
        let controls = controls
            .children(super::trust::control(
                self.key("chroma-trust"),
                p.game_source,
                cx,
            ))
            .children(super::lightsync::control(
                self.key("lightsync-provider"),
                p.game_source,
                cx,
            ));
        let views: Vec<_> = game::VIEWS
            .into_iter()
            .filter(|&v| p.game_source.supports(v))
            .collect();
        let controls = controls.child(select(
            self.key("game-view"),
            t!("hub.sync.game_view"),
            game::view_name(p.game_view),
            views.iter().map(|&v| game::view_name(v).into()).collect(),
            self.panel,
            cx,
            self.set(move |p, i: usize| {
                if p.game_source.supports(views[i]) {
                    p.game_view = views[i];
                }
            }),
        ));
        match p.game_view {
            View::Level => controls,
            View::Low => controls.child(self.amount(
                "game-threshold",
                t!("hub.sync.game_threshold"),
                f32::from(p.game_threshold) / 100.,
                percent,
                |p, v| p.game_threshold = (v * 100.).round().clamp(1., 100.) as u8,
                cx,
            )),
            View::Lighting => controls.child(select(
                self.key("game-zones"),
                t!("hub.sync.game_zones"),
                if p.game_average {
                    t!("hub.sync.game_average")
                } else {
                    t!("hub.sync.game_auto")
                },
                vec![
                    t!("hub.sync.game_auto").into(),
                    t!("hub.sync.game_average").into(),
                ],
                self.panel,
                cx,
                self.set(|p, i: usize| p.game_average = i == 1),
            )),
            View::Action => controls
                .child(select(
                    self.key("game-trigger"),
                    t!("hub.sync.game_trigger"),
                    game::trigger_name(p.game_trigger),
                    Trigger::ALL
                        .into_iter()
                        .map(|t| game::trigger_name(t).into())
                        .collect(),
                    self.panel,
                    cx,
                    self.set(|p, i: usize| p.game_trigger = Trigger::ALL[i]),
                ))
                .child(hint(t!("hub.sync.game_one_source"))),
        }
    }

    fn controls(
        &self,
        fields: &Parameters,
        program: Option<&Program>,
        cx: &mut Context<P>,
    ) -> Vec<AnyElement> {
        let p = self.profile;
        let mut parts = Vec::new();
        if p.mode == SyncMode::Game {
            parts.push(self.game_controls(cx).into_any_element());
        }
        if matches!(p.mode, SyncMode::Script(_)) {
            match program {
                None => parts.push(warning(t!("scripts.missing")).into_any_element()),
                Some(program) if !program.knobs().is_empty() => {
                    parts.push(self.script_controls(program, cx).into_any_element());
                }
                _ => {}
            }
        }
        if fields.tint {
            parts.push(tiles(
                &self.key("tint"),
                p.tint,
                &Tint::options(),
                cx,
                self.set(|p, value| p.tint = value),
            ));
        }
        if fields.palette {
            let current = Palette::ALL
                .iter()
                .find(|(palette, _)| *palette == p.palette);
            parts.push(select(
                self.key("palette"),
                t!("lights.colors"),
                current.map_or("", |(_, name)| label(name)),
                Palette::ALL
                    .iter()
                    .map(|(_, name)| label(name).into())
                    .collect(),
                self.panel,
                cx,
                self.set(|p, index: usize| p.palette = Palette::ALL[index].0),
            ));
        }
        let static_background = fields.background && !fields.animated_background;
        if fields.color || fields.accent || static_background {
            let (primary, secondary) = color_titles(p, fields.tint && p.tint != Tint::Original);
            let mut colors = row().gap_3().flex_wrap();
            if fields.color {
                colors =
                    colors.child(self.color("color", primary, p.color, |p, v| p.color = v, cx));
            }
            if fields.accent {
                colors = colors.child(self.color(
                    "accent",
                    secondary,
                    p.accent,
                    |p, v| p.accent = v,
                    cx,
                ));
            }
            if static_background {
                colors = colors.child(self.base_color(cx));
            }
            parts.push(colors.into_any_element());
        }
        if fields.brightness {
            parts.push(self.amount(
                "brightness",
                t!("lights.brightness"),
                p.brightness,
                percent,
                |p, v| p.brightness = v,
                cx,
            ));
        }
        if fields.speed {
            parts.push(self.amount(
                "speed",
                t!("lights.speed"),
                p.speed,
                tempo::label,
                |p, v| p.speed = v,
                cx,
            ));
        }
        if fields.size {
            parts.push(self.amount(
                "size",
                t!("lights.size"),
                p.size,
                percent,
                |p, v| p.size = v,
                cx,
            ));
        }
        if fields.intensity {
            parts.push(self.amount(
                "power",
                t!("hub.path.power"),
                p.intensity,
                percent,
                |p, v| p.intensity = v,
                cx,
            ));
        }
        if fields.axis {
            let axes = [
                (Axis::Across, t!("lights.across")),
                (Axis::Up, t!("lights.upward")),
                (Axis::Diagonal, t!("lights.diagonal")),
                (Axis::Center, t!("lights.center")),
            ];
            let picker = tiles(
                &self.key("axis"),
                p.axis,
                &axes,
                cx,
                self.set(|p, value| p.axis = value),
            );
            parts.push(labeled(t!("lights.direction"), picker).into_any_element());
        }
        if fields.reverse {
            parts.push(self.toggle(
                "reverse",
                t!("lights.reverse"),
                p.reverse,
                |p| p.reverse = !p.reverse,
                cx,
            ));
        }
        parts
    }

    fn base_color(&self, cx: &mut Context<P>) -> gpui::Div {
        self.color(
            "background",
            t!("hub.sync.base_color"),
            self.profile.background,
            |p, v| p.background = v,
            cx,
        )
    }

    fn background(&self, cx: &mut Context<P>) -> gpui::Div {
        let p = self.profile;
        let mut section = column().gap_4().child(tiles(
            &self.key("base"),
            p.backdrop,
            &Backdrop::ALL,
            cx,
            self.set(|p, style| p.backdrop = style),
        ));
        if p.backdrop != Backdrop::Spectrum {
            let mut colors = row().gap_3().flex_wrap().child(self.base_color(cx));
            if p.backdrop != Backdrop::Still {
                colors = colors.child(self.color(
                    "background-accent",
                    t!("lights.secondary"),
                    p.background_accent,
                    |p, v| p.background_accent = v,
                    cx,
                ));
            }
            section = section.child(colors);
        }
        section = section.child(self.amount(
            "base-brightness",
            t!("hub.sync.back_dim"),
            p.background_brightness,
            percent,
            |p, v| p.background_brightness = v,
            cx,
        ));
        if p.backdrop.animated() {
            section = section.child(self.amount(
                "base-speed",
                t!("hub.sync.back_speed"),
                p.background_speed,
                tempo::label,
                |p, v| p.background_speed = v,
                cx,
            ));
        }
        section
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_control_preserves_the_legacy_device_look() {
        let mut light: Lighting =
            serde_json::from_str(r#"{"effect":"wave","brightness":0.62}"#).unwrap();
        let before = light.clone();
        update_local(&mut light, &|p| p.brightness = 0.62);
        assert_eq!(light, before);
    }

    #[test]
    fn successive_edits_use_the_latest_draft_for_both_waves() {
        for mode in [SyncMode::Wave, SyncMode::Effect(Effect::Wave)] {
            let mut light = Lighting::default();
            light.set_profile(SyncProfile {
                mode,
                ..Default::default()
            });
            let mut expected = light.profile();
            for change in [
                (|p: &mut SyncProfile| p.brightness = 0.35) as fn(&mut SyncProfile),
                |p| p.backdrop = Backdrop::Tide,
                |p| p.background_speed = 0.7,
                |p| p.axis = Axis::Diagonal,
                |p| p.brightness = 0.8,
            ] {
                change(&mut expected);
                update_local(&mut light, &change);
                assert_eq!(light.profile(), expected);
            }
            assert_eq!(light.profile().mode, mode);
        }
    }

    #[test]
    fn editing_a_script_keeps_its_source_and_custom_controls() {
        let source = "slider gain \"Gain\" = 1 from 0 to 4\ncolor = color1 * gain";
        let program = Program::parse(source).unwrap();
        let profile = SyncProfile {
            mode: SyncMode::Script(program.script()),
            knobs: program.defaults(),
            ..Default::default()
        };
        let mut light = Lighting::default();
        light.set_script(profile, source).unwrap();
        update_local(&mut light, &|p| p.knobs[0] = 0.6);
        update_local(&mut light, &|p| p.color = Rgb(7, 23, 55));
        assert_eq!(light.script_source(), Some(source));
        let edited = light.profile();
        assert_eq!(edited.knobs[0], 0.6);
        assert_eq!(edited.color, Rgb(7, 23, 55));
        assert_eq!(edited.mode, profile.mode);
    }
}
