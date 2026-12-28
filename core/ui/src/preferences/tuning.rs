//! Ustawienia efektu i tła pod nim, obok podglądu.
use super::*;
use ngine_core::config::Tint;
use ngine_core::desk::Backdrop;
use ngine_core::i18n::label;

/// Części panelu bocznego, które można zwinąć.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Background,
    Route,
    Looks,
}

impl Settings {
    fn effect_title(&self) -> String {
        match self.draft.mode {
            SyncMode::Script(_) => self.scripts.title(self.draft.mode),
            SyncMode::Image if self.draft.screen => t!("studio.screen").to_owned(),
            mode => gallery::effect_name(mode).to_owned(),
        }
    }

    /// Zwinięta część pokazuje tylko swój stan. Otwarta jest najwyżej jedna.
    pub(super) fn section(
        &self,
        section: Section,
        title: &'static str,
        state: impl Into<gpui::SharedString>,
        content: impl FnOnce(&Self, &mut Context<Self>) -> gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let open = self.open == Some(section);
        fold(
            format!("studio-section-{}", section as u8),
            title,
            state,
            open,
            cx,
            move |view, _| {
                view.menu = None;
                view.field = None;
                view.open = (!open).then_some(section);
            },
        )
        .when(open, |v| v.child(content(self, cx)))
    }

    pub(super) fn backdrop_name(&self) -> &'static str {
        let mut all = Backdrop::ALL.iter();
        all.find(|(style, _)| *style == self.draft.backdrop)
            .map_or("", |(_, name)| label(name))
    }

    /// Ustawienia wybranego efektu. Pokazujemy tylko te, które coś w nim zmieniają.
    pub(super) fn tuning(&self, cx: &mut Context<Self>) -> gpui::Div {
        use SyncMode::{Game, Rainbow, Sweep, Wave};
        let profile = self.draft;
        let mode = profile.mode;
        let uses = self.scripts.uses(mode);
        let mut card = card_with(self.effect_title(), self.star(mode, "chosen", cx));
        if matches!(mode, SyncMode::Script(_)) {
            card = card.child(self.script_controls(cx));
        }
        if mode == SyncMode::Image {
            card = card.child(self.image_controls(cx));
        }
        if mode == Game {
            card = card.child(hint(t!("hub.sync.game_help")));
            if self.current.enabled {
                card = card.child(match game::current() {
                    game::Signal::Level(v) => {
                        hint(format!("GameSense · {}", percent(v))).text_color(rgb(GOOD))
                    }
                    game::Signal::Waiting => hint(t!("hub.sync.waiting")),
                    _ => warning(t!("hub.sync.blocked")),
                });
            }
        }

        let pattern = match mode {
            SyncMode::Effect(effect) if !mode.reactive() => Some(effect),
            _ => None,
        };
        let mut colors = row().gap_3().flex_wrap();
        let extended = matches!(mode, SyncMode::Impact(_) | SyncMode::Ambient(_));
        let custom = profile.tint != Tint::Original;
        card = card.child(tiles(
            "sync-tint",
            profile.tint,
            &Tint::options(),
            cx,
            |view, tint, _| {
                view.draft.tint = tint;
            },
        ));
        let palettes =
            !custom && (extended || pattern.is_some() || uses.is_some_and(|uses| uses.palette));
        // Skrypt sam mówi, których kolorów używa. Zestaw „Własne” składa się z obu.
        let own = palettes && profile.palette == Palette::Own;
        let first = custom
            || uses.map_or(
                !matches!(mode, Rainbow | SyncMode::Image) && (!palettes || own),
                |uses| uses.color1 || own,
            );
        let second = custom
            || uses.map_or(
                first
                    && (mode == Game
                        || extended
                        || pattern.is_some_and(|e| !matches!(e, Effect::Comet | Effect::Radar))),
                |uses| uses.color2 || own,
            );
        if palettes {
            let options = Palette::ALL
                .iter()
                .map(|(_, name)| label(name).into())
                .collect();
            let current = Palette::ALL
                .iter()
                .find(|(p, _)| *p == profile.palette)
                .unwrap()
                .1;
            card = card.child(select(
                "rgb-palette",
                t!("lights.colors"),
                label(current),
                options,
                self,
                cx,
                |view, index, _| view.draft.palette = Palette::ALL[index].0,
            ));
        }
        if first {
            let name = if custom {
                t!("hub.tint.primary")
            } else if mode == Game {
                t!("hub.sync.low")
            } else {
                t!("lights.color")
            };
            colors = colors.child(
                labeled(
                    name,
                    color_field("color", profile.color, self, cx, |view, v, _| {
                        view.draft.color = v
                    }),
                )
                .flex_1()
                .min_w(px(112.)),
            );
        }
        if second {
            let name = if custom {
                t!("hub.tint.secondary")
            } else if mode == Game {
                t!("hub.sync.high")
            } else {
                t!("lights.secondary")
            };
            colors = colors.child(
                labeled(
                    name,
                    color_field("accent", profile.accent, self, cx, |view, v, _| {
                        view.draft.accent = v
                    }),
                )
                .flex_1()
                .min_w(px(112.)),
            );
        }
        if first || second {
            card = card.child(colors);
        }
        let mut slider_row = column().gap_3();
        let mut control = |id, title, v, text, set: fn(&mut SyncProfile, f32)| {
            div().min_w_0().child(slider(
                id,
                title,
                v,
                text,
                ACCENT,
                self,
                cx,
                move |view, value, _| set(&mut view.draft, value),
            ))
        };
        slider_row = slider_row.child(control(
            "brightness",
            t!("lights.brightness"),
            profile.brightness,
            percent(profile.brightness),
            |p, v| p.brightness = v,
        ));
        if mode.animated()
            && mode != Game
            && (mode != SyncMode::Image || (!profile.screen && self.media.animated()))
        {
            slider_row = slider_row.child(control(
                "speed",
                t!("lights.speed"),
                profile.speed,
                tempo::label(profile.speed),
                |p, v| p.speed = v,
            ));
        }
        let sized = matches!(
            mode,
            Sweep
                | SyncMode::Ambient(_)
                | SyncMode::Impact(_)
                | SyncMode::Effect(
                    Effect::Aurora
                        | Effect::Lava
                        | Effect::Ocean
                        | Effect::Plasma
                        | Effect::Wave
                        | Effect::Stripes
                        | Effect::Comet
                        | Effect::Swirl
                        | Effect::Radar
                )
        );
        if sized || uses.is_some_and(|uses| uses.size) {
            slider_row = slider_row.child(control(
                "size",
                t!("lights.size"),
                profile.size,
                percent(profile.size),
                |p, v| p.size = v,
            ));
        }
        slider_row = slider_row.child(control(
            "effect-power",
            t!("hub.path.power"),
            profile.intensity,
            percent(profile.intensity),
            |p, v| p.intensity = v,
        ));
        card = card.child(slider_row);
        if !profile.route.enabled
            && (custom
                || uses.is_some_and(|uses| uses.axis)
                || matches!(
                    mode,
                    Wave | Rainbow
                        | Sweep
                        | Game
                        | SyncMode::Effect(
                            Effect::Gradient | Effect::Wave | Effect::Stripes | Effect::Comet
                        )
                ))
        {
            let axes = [
                (Axis::Across, t!("lights.across")),
                (Axis::Up, t!("lights.upward")),
                (Axis::Diagonal, t!("lights.diagonal")),
                (Axis::Center, t!("lights.center")),
            ];
            card = card.child(labeled(
                t!("lights.direction"),
                tiles("rgb-axis", profile.axis, &axes, cx, |view, axis, _| {
                    view.draft.axis = axis
                }),
            ));
        }
        let reversible = matches!(
            mode,
            Wave | Rainbow
                | SyncMode::Image
                | SyncMode::Ambient(_)
                | SyncMode::Effect(
                    Effect::Gradient
                        | Effect::Cycle
                        | Effect::Wave
                        | Effect::Stripes
                        | Effect::Comet
                        | Effect::Swirl
                        | Effect::Radar
                        | Effect::Rain
                )
        );
        if reversible || uses.is_some_and(|uses| uses.reverse) {
            card = card.child(switch(
                "reverse",
                t!("lights.reverse"),
                "",
                profile.reverse,
                cx,
                |view, _| view.draft.reverse = !view.draft.reverse,
            ));
        }
        card
    }

    pub(super) fn background(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = self.draft;
        let mut section = column().gap_4().child(tiles(
            "rgb-base",
            p.backdrop,
            &Backdrop::ALL,
            cx,
            |view, style, _| {
                view.draft.backdrop = style;
            },
        ));
        if p.backdrop != Backdrop::Spectrum {
            let mut colors = row().gap_3().child(
                labeled(
                    t!("hub.sync.base_color"),
                    color_field("background", p.background, self, cx, |view, v, _| {
                        view.draft.background = v
                    }),
                )
                .flex_1(),
            );
            if p.backdrop != Backdrop::Still {
                colors = colors.child(
                    labeled(
                        t!("lights.secondary"),
                        color_field(
                            "background-accent",
                            p.background_accent,
                            self,
                            cx,
                            |view, v, _| view.draft.background_accent = v,
                        ),
                    )
                    .flex_1(),
                );
            }
            section = section.child(colors);
        }
        let mut controls = row().gap_3().child(div().min_w_0().flex_1().child(slider(
            "base-brightness",
            t!("hub.sync.back_dim"),
            p.background_brightness,
            percent(p.background_brightness),
            ACCENT,
            self,
            cx,
            |view, v, _| view.draft.background_brightness = v,
        )));
        if p.backdrop.animated() {
            controls = controls.child(div().min_w_0().flex_1().child(slider(
                "base-speed",
                t!("hub.sync.back_speed"),
                p.background_speed,
                tempo::label(p.background_speed),
                ACCENT,
                self,
                cx,
                |view, v, _| view.draft.background_speed = v,
            )));
        }
        section.child(controls)
    }
}
