//! Katalog klawiatury ograniczony do efektów, które potrafimy policzyć
//! na całym biurku. Zmiana grupy nie zmienia zastosowanego efektu.
use super::*;
use ngine_core::config::Tint;
use ngine_core::desk::{Ambient, Backdrop, Impact};
use ngine_core::i18n::label;
use ngine_core::layout::{HEIGHT, WIDTH};
use ngine_core::moment::Spark;

const IMAGE: usize = Effect::GROUPS.len();
const GAME: usize = IMAGE + 1;
pub(super) const SCRIPT: usize = GAME + 1;

fn available(index: usize) -> bool {
    match index {
        2 => ngine_platform::CAPABILITIES.key_events,
        3 => ngine_platform::CAPABILITIES.sound_capture,
        GAME => ngine_platform::CAPABILITIES.game_events,
        _ => true,
    }
}

fn effect_count(game: bool) -> usize {
    static COUNT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    COUNT.get_or_init(|| (0..GAME).map(|i| group(i).len()).sum()) + usize::from(game)
}

fn group(index: usize) -> Vec<(SyncMode, &'static str)> {
    if !available(index) {
        return Vec::new();
    }
    if index == IMAGE {
        return vec![(SyncMode::Image, t!("hub.image.title"))];
    }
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
    if index == 2 {
        list.extend(Impact::ALL.map(|(effect, name)| (SyncMode::Impact(effect), label(name))));
    } else {
        let i = if index == 3 { 2 } else { index };
        list.extend(
            Ambient::GROUPS[i]
                .iter()
                .map(|&(effect, name)| (SyncMode::Ambient(effect), label(name))),
        );
    }
    list
}

/// Efekty, które da się włączyć samą nazwą, bez wskazywania pliku.
pub(super) fn catalogue() -> Vec<(SyncMode, &'static str)> {
    (0..IMAGE).flat_map(group).collect()
}

pub(super) fn group_of(mode: SyncMode) -> usize {
    let group = match mode {
        SyncMode::Solid | SyncMode::Breathe => 0,
        SyncMode::Wave | SyncMode::Sweep | SyncMode::Rainbow => 1,
        SyncMode::Desk | SyncMode::Impact(_) => 2,
        SyncMode::Ambient(effect) => {
            if effect.audio() {
                3
            } else if Ambient::GROUPS[0].iter().any(|&(e, _)| e == effect) {
                0
            } else {
                1
            }
        }
        SyncMode::Audio => 3,
        SyncMode::Game => GAME,
        SyncMode::Image => IMAGE,
        SyncMode::Script(_) => SCRIPT,
        SyncMode::Effect(e) => Effect::GROUPS
            .iter()
            .position(|(_, list)| list.iter().any(|(effect, _)| *effect == e))
            .unwrap_or(0),
    };
    if available(group) { group } else { 0 }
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

pub(super) fn strip(frame: &SyncFrame, start: desk::Point) -> gpui::Div {
    // Przekrój na wysokości klawiatury, ułatwia ustawianie tempa i tła.
    let y = frame.layout.get(Part::Keyboard).y.min(HEIGHT);
    let colors: [u32; 36] = std::array::from_fn(|i| {
        let t = i as f32 / 35.;
        let route = frame.profile.route;
        let point = if route.enabled {
            desk::Point {
                x: start.x + t * (route.end.x - start.x),
                y: start.y + t * (route.end.y - start.y),
            }
        } else {
            desk::Point { x: WIDTH * t, y }
        };
        hex(frame.at(point))
    });
    div()
        .h(px(9.))
        .rounded_sm()
        .overflow_hidden()
        .child(pixels(colors, 1.))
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
                        760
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
                        } else if mode == SyncMode::Ambient(Ambient::VuMeter) {
                            HEIGHT * x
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

/// Wspólny kafelek galerii: nazwa, zaznaczenie i próbka efektu.
pub(super) fn mode_tile(
    id: String,
    name: impl Into<gpui::SharedString>,
    selected: bool,
    sample: impl IntoElement,
    cx: &mut Context<Settings>,
    click: impl Fn(&mut Settings, &mut Context<Settings>) + 'static,
) -> impl IntoElement {
    column()
        .spatial_id(id, cx)
        .flex_1()
        .min_w_0()
        .justify_center()
        .gap_2()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .cursor_pointer()
        .border_color(rgb(if selected { ACCENT } else { LINE }))
        .bg(if selected {
            faded(ACCENT, 0.12)
        } else {
            faded(BACKGROUND, 0.68)
        })
        .hover(|style| style.border_color(rgb(ACCENT)))
        .on_click(cx.listener(move |view, _, _, cx| {
            click(view, cx);
            cx.notify();
        }))
        .child(
            row()
                .gap_1()
                .justify_between()
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(13.))
                        .truncate()
                        .child(name.into()),
                )
                .when(selected, |v| v.child(icon(Icon::Check, 14., ACCENT))),
        )
        .child(sample)
}

/// Puste miejsce, które wyrównuje ostatni wiersz do pozostałych.
pub(super) fn empty_tile() -> gpui::Div {
    div()
        .flex_1()
        .px_3()
        .border_1()
        .border_color(faded(LINE, 0.))
}

fn modes(
    group_index: usize,
    active: SyncMode,
    columns: usize,
    cx: &mut Context<Settings>,
) -> gpui::Div {
    let mut gallery = column().gap_2();
    for (n, line) in group(group_index).chunks(columns).enumerate() {
        let mut items = row().gap_2();
        for (j, &(mode, name)) in line.iter().enumerate() {
            let selected = active == mode;
            let sample = div()
                .h(px(7.))
                .rounded_sm()
                .overflow_hidden()
                .child(pixels(thumbnail(mode), 1.));
            items = items.child(mode_tile(
                format!("rgb-mode-{group_index}-{}", n * columns + j),
                name,
                selected,
                sample,
                cx,
                move |view, cx| view.choose(mode, cx),
            ));
        }
        for _ in line.len()..columns {
            items = items.child(empty_tile());
        }
        gallery = gallery.child(items);
    }
    gallery
}

impl Settings {
    pub(super) fn choose(&mut self, mode: SyncMode, cx: &mut Context<Self>) {
        self.draft.mode = mode;
        if !ngine_platform::CAPABILITIES.screen_capture {
            self.draft.screen = false;
        }
        self.started = Instant::now();
        self.notice = None;
        if mode.audio() && self.sources.is_empty() {
            self.read_sources(cx);
        }
    }

    pub(super) fn effect(&self, columns: usize, cx: &mut Context<Self>) -> gpui::Div {
        use SyncMode::{Game, Rainbow, Sweep, Wave};
        let profile = self.draft;
        let mode = profile.mode;
        let mut groups: Vec<_> = Effect::GROUPS
            .iter()
            .enumerate()
            .filter(|(i, _)| available(*i))
            .map(|(i, (name, _))| (i, label(name)))
            .collect();
        groups.push((IMAGE, t!("hub.image.title")));
        groups.push((SCRIPT, t!("scripts.title")));
        let game =
            available(GAME) && (self.entries.iter().any(|entry| entry.game_events) || mode == Game);
        if game {
            groups.push((GAME, t!("hub.sync.game")));
        }
        let uses = self.scripts.uses(mode);
        let current = if matches!(mode, SyncMode::Script(_)) {
            self.scripts.title(mode)
        } else {
            group(group_of(mode))
                .into_iter()
                .find(|(m, _)| *m == mode)
                .map(|(_, title)| title.to_owned())
                .unwrap_or_default()
        };
        let category = row()
            .gap_1()
            .flex_wrap()
            .children(groups.iter().map(|&(n, name)| {
                let selected = self.group == n;
                row()
                    .spatial_id(format!("rgb-group-{n}"), cx)
                    .h(px(30.))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .text_size(px(13.))
                    .whitespace_nowrap()
                    .text_color(rgb(if selected { ACCENT } else { TEXT_DIM }))
                    .when(selected, |v| v.bg(faded(ACCENT, 0.13)))
                    .hover(|style| style.bg(rgb(RAISED)).text_color(rgb(TEXT)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.group = n;
                        if n == IMAGE {
                            view.choose(SyncMode::Image, cx);
                        } else if n == GAME {
                            view.choose(SyncMode::Game, cx);
                        }
                        cx.notify();
                    }))
                    .child(name)
            }));
        let mut card = card_with(
            t!("hub.sync.gallery", effect_count(game)),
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
        if self.group < IMAGE {
            card = card.child(modes(self.group, mode, columns, cx));
        }
        if self.group == SCRIPT {
            card = card.child(self.script_gallery(columns, cx));
        }
        card = card.child(divider());
        if matches!(mode, SyncMode::Script(_)) {
            card = card.child(self.script_controls(cx));
        }
        if mode == SyncMode::Image {
            card = card.child(self.image_controls(cx));
        }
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
            t!("lights.brightness"),
            profile.brightness,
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
                |p, v| p.speed = v,
            ));
        }
        card = card.child(slider_row);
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
            card = card.child(control("size", t!("lights.size"), profile.size, |p, v| {
                p.size = v
            }));
        }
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
        let mut section = card(t!("hub.rgb.background")).child(tiles(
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
                percent(p.background_speed),
                ACCENT,
                self,
                cx,
                |view, v, _| view.draft.background_speed = v,
            )));
        }
        section.child(controls)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_custom_palettes_override_presets_in_every_shared_mode() {
        use ngine_core::config::Rgb;
        let origin = desk::Point { x: 32., y: 18. };
        for (mode, _) in (0..=GAME).flat_map(group) {
            for tint in [Tint::Dual, Tint::Gradient] {
                let profile = SyncProfile {
                    mode,
                    tint,
                    palette: Palette::Forest,
                    color: Rgb(255, 0, 0),
                    accent: Rgb(0, 0, 255),
                    brightness: 1.,
                    ..Default::default()
                };
                let mut lit = false;
                for millis in [0, 170, 660, 1050, 1500, 3000, 4380] {
                    let event = desk::Impulse {
                        origin,
                        age: millis as f32 * 0.001,
                    };
                    let frame =
                        SyncFrame::from_impulses(profile, Layout::default(), vec![event], millis)
                            .with_game_level(Some(0.75))
                            .with_image((mode == SyncMode::Image).then(|| {
                                use desk::media::{ImageFrame, PIXELS};
                                ImageFrame::from_rgba(vec![255; PIXELS]).unwrap()
                            }));
                    for x in (0..=64).step_by(2) {
                        for y in (0..=36).step_by(3) {
                            let rgb = frame.at(desk::Point {
                                x: x as f32,
                                y: y as f32,
                            });
                            assert_eq!(rgb.1, 0, "{mode:?} {tint:?} ignored custom colors");
                            lit |= rgb.0 > 0 || rgb.2 > 0;
                        }
                    }
                }
                assert!(lit, "{mode:?} {tint:?} never lit");
            }
        }
    }

    #[test]
    fn initial_profile_and_imported_sources_match_platform_support() {
        let capabilities = ngine_platform::CAPABILITIES;
        let mut profile = SyncProfile::default();
        assert!(supported(&profile));
        assert!(catalogue().iter().any(|(mode, _)| *mode == profile.mode));
        profile.mode = SyncMode::Desk;
        assert_eq!(supported(&profile), capabilities.key_events);
        profile.mode = SyncMode::Audio;
        assert_eq!(supported(&profile), capabilities.sound_capture);
        profile.mode = SyncMode::Game;
        assert_eq!(supported(&profile), capabilities.game_events);
        profile.mode = SyncMode::Image;
        assert!(supported(&profile));
        profile.screen = true;
        assert_eq!(supported(&profile), capabilities.screen_capture);
        profile.mode = SyncMode::Script(desk::script::Script {
            id: 1,
            time: false,
            audio: true,
            presses: true,
        });
        assert_eq!(
            supported(&profile),
            capabilities.key_events && capabilities.sound_capture
        );
    }

    #[test]
    fn every_tile_selects_one_distinct_mode_in_its_own_group() {
        let mut seen = Vec::new();
        for index in 0..=GAME {
            let list = group(index);
            assert_eq!(!list.is_empty(), available(index));
            for (mode, title) in list {
                assert!(!title.is_empty() && !seen.contains(&mode));
                assert_eq!(group_of(mode), index);
                seen.push(mode);
            }
        }
        assert_eq!(seen.len(), effect_count(available(GAME)));
        #[cfg(windows)]
        assert_eq!(seen.len(), 49);
        #[cfg(target_os = "linux")]
        assert!(!seen.iter().any(|mode| mode.audio() || mode.reactive()));
    }
}
