//! Katalog klawiatury ograniczony do efektów, które potrafimy policzyć
//! na całym biurku. Zmiana grupy nie zmienia zastosowanego efektu.
use super::*;
use ngine_core::i18n::label;
use ngine_core::layout::{HEIGHT, WIDTH};

const GAME: usize = Effect::GROUPS.len();

fn group(index: usize) -> Vec<(SyncMode, &'static str)> {
    if index == GAME {
        return vec![(SyncMode::Game, "GameSense")];
    }
    let mut list = Vec::new();
    if index == 1 {
        list.push((SyncMode::Wave, t!("hub.sync.wave")));
    }
    if index == 3 {
        list.push((SyncMode::Audio, t!("hub.sync.audio")));
    }
    for &(effect, name) in Effect::GROUPS[index].1 {
        if let Some(mode) = SyncMode::from_effect(effect) {
            let title = match mode {
                SyncMode::Desk => t!("hub.sync.desk"),
                SyncMode::Solid => t!("hub.sync.solid"),
                SyncMode::Effect(Effect::Wave) => t!("hub.sync.color_wave"),
                _ => label(name),
            };
            list.push((mode, title));
        }
    }
    list
}

pub(super) fn group_of(mode: SyncMode) -> usize {
    match mode {
        SyncMode::Solid | SyncMode::Breathe => 0,
        SyncMode::Wave | SyncMode::Sweep | SyncMode::Rainbow => 1,
        SyncMode::Desk => 2,
        SyncMode::Audio => 3,
        SyncMode::Game => GAME,
        SyncMode::Effect(e) => Effect::GROUPS
            .iter()
            .position(|(_, list)| list.iter().any(|(effect, _)| *effect == e))
            .unwrap_or(0),
    }
}

fn pixels<const N: usize>(colors: [u32; N], gap: f32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let step = bounds.size.width / N as f32;
            for (i, color) in colors.iter().enumerate() {
                let at = gpui::point(bounds.left() + step * i as f32, bounds.top());
                let size = gpui::size((step - px(gap)).max(px(1.)), bounds.size.height);
                window.paint_quad(
                    gpui::fill(gpui::Bounds::new(at, size), rgb(*color)).corner_radii(px(1.)),
                );
            }
        },
    )
    .size_full()
}

pub(super) fn strip(frame: &SyncFrame) -> gpui::Div {
    // Przekrój na wysokości klawiatury, ułatwia ustawianie tempa i tła.
    let y = frame.layout.get(Part::Keyboard).y.min(HEIGHT);
    let colors: [u32; 36] = std::array::from_fn(|i| {
        hex(frame.at(desk::Point {
            x: WIDTH * i as f32 / 35.,
            y,
        }))
    });
    div().h(px(15.)).child(pixels(colors, 2.))
}

/// Statyczne próbki nie uruchamiają dodatkowych zegarów ani źródeł dźwięku.
fn thumbnail(mode: SyncMode) -> [u32; 10] {
    use ngine_core::config::Rgb;
    use std::sync::OnceLock;
    static SAMPLES: OnceLock<Vec<(SyncMode, [u32; 10])>> = OnceLock::new();
    let samples = SAMPLES.get_or_init(|| {
        (0..GAME)
            .flat_map(group)
            .map(|(mode, _)| {
                let profile = SyncProfile {
                    mode,
                    brightness: 1.,
                    color: Rgb(255, 91, 40),
                    accent: Rgb(80, 148, 255),
                    ..Default::default()
                };
                let colors = std::array::from_fn(|i| {
                    let x = i as f32 / 9.;
                    let time_series = matches!(
                        mode,
                        SyncMode::Breathe
                            | SyncMode::Audio
                            | SyncMode::Effect(
                                Effect::Cycle
                                    | Effect::Heartbeat
                                    | Effect::Reactive
                                    | Effect::Storm
                            )
                    );
                    let ms = if time_series {
                        i * 390
                    } else if mode.audio() {
                        770
                    } else {
                        2120
                    };
                    let presses = if mode.reactive() {
                        vec![Spark {
                            x: 3.,
                            y: 2.,
                            seed: 1,
                            age: if time_series { x } else { 0.53 },
                        }]
                    } else {
                        vec![]
                    };
                    let frame = SyncFrame::new(profile, Layout::default(), presses, ms as u64);
                    let at = desk::Point {
                        x: x * WIDTH,
                        y: if mode.reactive() {
                            frame.layout.keyboard(3., 2.).y
                        } else {
                            23.
                        },
                    };
                    hex(Rgb(24, 28, 35).mix(frame.at(at), 0.94))
                });
                (mode, colors)
            })
            .collect()
    });
    samples
        .iter()
        .find(|(m, _)| *m == mode)
        .map_or([TRACK; 10], |(_, colors)| *colors)
}

fn modes(group_index: usize, active: SyncMode, cx: &mut Context<Settings>) -> gpui::Div {
    let list = group(group_index)
        .into_iter()
        .enumerate()
        .map(|(i, (mode, name))| {
            let sample = div()
                .w(px(30.))
                .h(px(11.))
                .child(pixels(thumbnail(mode), 0.5));
            let content = row().gap_2().child(sample).child(name);
            tile_content(
                format!("rgb-mode-{group_index}-{i}"),
                content,
                active == mode,
                cx,
                move |view, cx| view.choose(mode, cx),
            )
        });
    div().flex().flex_wrap().gap_2().children(list)
}

impl Settings {
    fn choose(&mut self, mode: SyncMode, cx: &mut Context<Self>) {
        self.draft.mode = mode;
        self.started = Instant::now();
        self.notice = None;
        if mode.audio() && self.sources.is_empty() {
            self.read_sources(cx);
        }
    }

    pub(super) fn effect(&self, cx: &mut Context<Self>) -> gpui::Div {
        use SyncMode::{Game, Rainbow, Solid, Sweep, Wave};
        let profile = self.draft;
        let mode = profile.mode;
        let mut groups: Vec<_> = Effect::GROUPS
            .iter()
            .enumerate()
            .map(|(i, (name, _))| (i, label(name)))
            .collect();
        if self.entries.iter().any(|entry| entry.game_events) || mode == Game {
            groups.push((GAME, t!("hub.sync.game")));
        }
        let current = group(group_of(mode))
            .into_iter()
            .find(|(m, _)| *m == mode)
            .map(|(_, title)| title)
            .unwrap_or_default();
        let category = tiles("rgb-group", self.group, &groups, cx, |view, n, cx| {
            view.group = n;
            if n == GAME {
                view.choose(SyncMode::Game, cx);
            }
        });
        let mut card = card_with(
            t!("hub.sync.effect"),
            row()
                .gap_2()
                .child(icon(
                    if mode == Game {
                        Icon::Gamepad
                    } else {
                        Icon::Motion
                    },
                    16.,
                    ACCENT,
                ))
                .child(div().text_color(rgb(ACCENT)).child(current)),
        )
        .child(category);
        if self.group != GAME {
            card = card.child(modes(self.group, mode, cx));
        }
        card = card.child(divider());
        if mode == Game {
            card = card.child(hint(t!("hub.sync.game_help")));
            if self.current.enabled && self.draft == self.current {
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
        if pattern.is_some() {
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
                t!("steel.lighting.colors"),
                label(current),
                options,
                self,
                cx,
                |view, index, _| view.draft.palette = Palette::ALL[index].0,
            ));
        }
        if mode != Rainbow && (pattern.is_none() || profile.palette == Palette::Own) {
            let name = if mode == Game {
                t!("hub.sync.low")
            } else {
                t!("steel.lighting.color")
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
            if mode == Game || pattern.is_some_and(|e| !matches!(e, Effect::Comet | Effect::Radar))
            {
                let name = if mode == Game {
                    t!("hub.sync.high")
                } else {
                    t!("steel.lighting.secondary")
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
        }
        if mode != Solid {
            colors = colors.child(
                background_field("background", profile.background, self, cx, |view, v, _| {
                    view.draft.background = v
                })
                .flex_1()
                .min_w(px(112.)),
            );
        }
        card = card.child(colors);
        let mut slider_row = row().gap_4();
        let mut control = |id, title, v, set: fn(&mut SyncProfile, f32)| {
            div().flex_1().min_w_0().child(slider(
                id,
                title,
                v,
                percent(v),
                ACCENT,
                self,
                cx,
                move |view, value, _| set(&mut view.draft, value),
            ))
        };
        slider_row = slider_row.child(control(
            "brightness",
            t!("steel.lighting.brightness"),
            profile.brightness,
            |p, v| p.brightness = v,
        ));
        if mode.animated() && mode != Game {
            slider_row = slider_row.child(control(
                "speed",
                t!("steel.lighting.speed"),
                profile.speed,
                |p, v| p.speed = v,
            ));
        }
        card = card.child(slider_row);
        if matches!(
            mode,
            Sweep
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
        ) {
            card = card.child(control(
                "size",
                t!("steel.lighting.size"),
                profile.size,
                |p, v| p.size = v,
            ));
        }
        if matches!(
            mode,
            Wave | Rainbow
                | Sweep
                | Game
                | SyncMode::Effect(
                    Effect::Gradient | Effect::Wave | Effect::Stripes | Effect::Comet
                )
        ) {
            let axes = [
                (Axis::Across, t!("steel.lighting.across")),
                (Axis::Up, t!("steel.lighting.upward")),
                (Axis::Diagonal, t!("steel.lighting.diagonal")),
                (Axis::Center, t!("steel.lighting.center")),
            ];
            card = card.child(labeled(
                t!("steel.lighting.direction"),
                tiles("rgb-axis", profile.axis, &axes, cx, |view, axis, _| {
                    view.draft.axis = axis
                }),
            ));
        }
        if matches!(
            mode,
            Wave | Rainbow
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
        ) {
            card = card.child(switch(
                "reverse",
                t!("steel.lighting.reverse"),
                "",
                profile.reverse,
                cx,
                |view, _| view.draft.reverse = !view.draft.reverse,
            ));
        }
        card
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_tile_selects_one_distinct_mode_in_its_own_group() {
        let mut seen = Vec::new();
        for index in 0..=GAME {
            let list = group(index);
            assert!(!list.is_empty());
            for (mode, title) in list {
                assert!(!title.is_empty() && !seen.contains(&mode));
                assert_eq!(group_of(mode), index);
                seen.push(mode);
            }
        }
        assert_eq!(seen.len(), 28);
    }
}
