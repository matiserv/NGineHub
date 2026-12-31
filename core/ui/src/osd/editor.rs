use super::*;
use gpui::{PathPromptOptions, SharedString, relative};
use ngine_core::{
    osd::{FrameMetric, MAX_GAMES, Scope, same_path},
    osd_metrics,
    telemetry::Metric,
};
use std::path::Path;

fn name(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn label(w: Widget) -> &'static str {
    match w {
        Widget::Battery => t!("osd.battery"),
        Widget::Profile => t!("osd.profile"),
        Widget::Microphone => t!("osd.mic"),
        Widget::ChatMix => "ChatMix",
        Widget::Clips => "momentsNgine",
    }
}

fn entries(
    list: &[(String, String)],
    key: Option<&str>,
) -> (Vec<SharedString>, (SharedString, Option<usize>)) {
    let mut items = vec![SharedString::from(t!("osd.auto"))];
    for (i, (_, name)) in list.iter().enumerate() {
        let n = list[..i].iter().filter(|(_, other)| other == name).count() + 1;
        items.push(
            if list.iter().filter(|(_, other)| other == name).count() > 1 {
                format!("{name} #{n}").into()
            } else {
                name.clone().into()
            },
        );
    }
    let index = match key {
        None => Some(0),
        Some(k) => list.iter().position(|(id, _)| id == k).map(|i| i + 1),
    };
    let title = index
        .map(|i| items[i].clone())
        .unwrap_or_else(|| t!("osd.absent").into());
    (items, (title, index))
}

impl Editor {
    pub(super) fn scope(&self, cx: &mut Context<Self>) -> Div {
        let mut options = vec![SharedString::from(t!("osd.default"))];
        options.extend(
            self.draft
                .options
                .games
                .iter()
                .map(|g| SharedString::from(g.path.to_string_lossy().into_owned())),
        );
        let current = self.draft.selected.map_or(0, |i| i + 1);
        let mut scope = column().gap_3().child(select_marked(
            "osd-scope",
            t!("osd.scope"),
            (options[current].clone(), Some(current)),
            options,
            self,
            cx,
            |v, i, _| {
                v.draft.selected = i.checked_sub(1);
                v.notice = None;
            },
        ));
        if let Some(game) = self.game() {
            scope = scope.child(switch(
                "osd-override",
                t!("osd.override"),
                t!("osd.inherit"),
                game.layout.is_some(),
                cx,
                |v, _| {
                    let s = &mut v.draft.options;
                    if let Some(i) = v.draft.selected {
                        let entry = &mut s.games[i];
                        entry.layout = entry.layout.is_none().then(|| s.default_layout.clone());
                    }
                },
            ));
        }
        scope
    }

    fn image(&mut self, panel: paint::Panel, window: &mut Window) -> Arc<RenderImage> {
        let [w, h] = panel.size();
        if let Some((previous, image)) = &self.preview
            && *previous == panel
        {
            return image.clone();
        }
        let mut img = self.painter.draw(&panel, w * 2, h * 2);
        for p in img.pixels_mut() {
            p.0.swap(0, 2);
        }
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(img)]));
        if let Some((_, old)) = self.preview.replace((panel, image.clone())) {
            let _ = window.drop_image(old);
        }
        image
    }

    fn sample(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let layout = self.layout().clone();
        let show = self.draft.example;
        let mut card = card_with(
            t!("osd.preview"),
            button_with(
                "osd-example",
                Icon::Play,
                if show { t!("osd.hide") } else { t!("osd.show") },
                true,
                cx,
                |v, _| v.draft.example = !v.draft.example,
            ),
        );
        let area = self
            .game()
            .and_then(|g| self.areas.iter().find(|(path, _)| same_path(path, &g.path)))
            .map(|(_, size)| *size)
            .unwrap_or([1920, 1080]);
        let panel = content::example(&layout);
        let size = panel.size();
        let [w, h] = area;
        let [x, y, a, b] =
            platform::overlay::preview(area, size, &placement(&layout)).unwrap_or_default();
        let (frame_w, frame_h) = (w as f32, h as f32);
        let zoom = (292. / frame_w).min(168. / frame_h);
        let miniature = div()
            .relative()
            .flex_none()
            .overflow_hidden()
            .rounded_md()
            .bg(rgb(BACKGROUND))
            .w(px(frame_w * zoom))
            .h(px(frame_h * zoom))
            .child(
                div()
                    .absolute()
                    .left(relative(0.5))
                    .top(relative(0.5))
                    .ml(px(-12.))
                    .mt(px(-12.))
                    .child(icon(Icon::Gamepad, 24., TRACK)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(x as f32 * zoom))
                    .top(px(y as f32 * zoom))
                    .w(px(a as f32 * zoom))
                    .h(px(b as f32 * zoom))
                    .rounded_sm()
                    .bg(faded(ACCENT, 0.22))
                    .border_1()
                    .border_color(rgb(ACCENT)),
            );
        let canvas = column()
            .flex_1()
            .items_center()
            .min_w(px(246.))
            .gap_2()
            .child(miniature)
            .child(hint(format!("{w} × {h}   ·   {a} × {b} px")));
        let mut content = row().flex_wrap().justify_center().gap_4().child(canvas);
        if show {
            content = content.child(
                column().flex_1().min_w(px(260.)).items_center().child(
                    img(self.image(panel, window))
                        .w(px(size[0] as f32))
                        .max_w_full()
                        .h(px(size[1] as f32))
                        .object_fit(gpui::ObjectFit::Contain),
                ),
            );
        } else {
            content = content.child(
                column()
                    .flex_1()
                    .min_w(px(230.))
                    .gap_4()
                    .child(self.monitors(cx))
                    .child(self.corners(cx)),
            );
        }
        card = card.child(content);
        if show {
            card = card
                .child(divider())
                .child(self.monitors(cx))
                .child(self.corners(cx));
        }
        card
    }
    fn monitors(&self, cx: &mut Context<Self>) -> Div {
        let names = self.monitors.clone();
        let index = if self.layout().monitor.is_empty() {
            Some(0)
        } else {
            names
                .iter()
                .position(|m| m == &self.layout().monitor)
                .map(|i| i + 1)
        };
        let mut options = vec![SharedString::from(t!("osd.auto"))];
        for id in &names {
            options.push(t!("osd.screen", id.trim_start_matches(r"\\.\DISPLAY")).into());
        }
        let title = index
            .map(|i| options[i].clone())
            .unwrap_or_else(|| t!("osd.absent").into());
        row()
            .items_end()
            .gap_2()
            .child(column().flex_1().min_w_0().child(select_marked(
                "osd-monitor",
                t!("osd.monitor"),
                (title, index),
                options,
                self,
                cx,
                move |v, i, _| {
                    v.edit().monitor = i
                        .checked_sub(1)
                        .map(|n| names[n].clone())
                        .unwrap_or_default();
                },
            )))
            .child(icon_button(
                "osd-monitors",
                Icon::Refresh,
                t!("osd.reload"),
                true,
                cx,
                |v, cx| v.discover(false, cx),
            ))
    }
    fn corners(&self, cx: &mut Context<Self>) -> Div {
        labeled(
            t!("osd.corner"),
            tiles(
                "osd-corner",
                self.layout().corner,
                &[
                    (0, t!("osd.tl")),
                    (1, t!("osd.tr")),
                    (2, t!("osd.bl")),
                    (3, t!("osd.br")),
                ],
                cx,
                |v, n, _| v.edit().corner = n,
            ),
        )
    }
    pub(super) fn appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let l = self.layout().clone();
        let mode = (l.bar, l.performance);
        let modes = card(t!("osd.mode"))
            .child(tiles(
                "osd-mode",
                mode,
                &[
                    ((false, false), t!("osd.quiet")),
                    ((true, false), t!("osd.strip")),
                    ((false, true), t!("osd.perf")),
                    ((true, true), t!("osd.both")),
                ],
                cx,
                |v, (bar, perf), _| {
                    let l = v.edit();
                    l.bar = bar;
                    l.performance = perf;
                    if l.widgets.is_empty() && (bar || !perf) {
                        l.widgets = Widget::ALL.to_vec();
                    }
                },
            ))
            .child(hint(match mode {
                (false, false) => t!("osd.quiet_note"),
                (false, true) => t!("osd.perf_note"),
                _ => t!("osd.bar_note"),
            }));
        let sample = self.sample(window, cx);
        let style = card(t!("osd.placement"))
            .child(slider(
                "osd-margin",
                t!("osd.margin"),
                l.margin as f32 / 128.,
                format!("{} px", l.margin),
                ACCENT,
                self,
                cx,
                |v, n, _| v.edit().margin = (n * 128.).round() as u16,
            ))
            .child(slider(
                "osd-scale",
                t!("osd.scale"),
                (l.scale - 60) as f32 / 140.,
                format!("{}%", l.scale),
                ACCENT,
                self,
                cx,
                |v, n, _| v.edit().scale = 60 + (n * 140.).round() as u16,
            ))
            .child(slider(
                "osd-alpha",
                t!("osd.opacity"),
                (l.opacity - 30) as f32 / 70.,
                format!("{}%", l.opacity),
                ACCENT,
                self,
                cx,
                |v, n, _| v.edit().opacity = 30 + (n * 70.).round() as u8,
            ))
            .child(switch(
                "osd-contrast",
                t!("osd.contrast"),
                "",
                l.contrast,
                cx,
                |v, _| v.edit().contrast = !v.layout().contrast,
            ));
        column().gap_4().child(modes).child(sample).child(style)
    }

    pub(super) fn widgets(&self, cx: &mut Context<Self>) -> Div {
        let l = self.layout();
        let mut devices = card_with(
            t!("osd.devices"),
            icon_button(
                "osd-read-devices",
                Icon::Refresh,
                t!("osd.reload"),
                true,
                cx,
                |v, cx| v.discover(false, cx),
            ),
        )
        .child(hint(t!("osd.events")));
        for w in l
            .widgets
            .iter()
            .copied()
            .chain(Widget::ALL.into_iter().filter(|w| !l.widgets.contains(w)))
        {
            let id = format!("osd-{w:?}");
            let index = l.widgets.iter().position(|item| *item == w);
            let mut controls = row().gap_2();
            if let Some(i) = index {
                for (symbol, delta, tip) in [
                    (Icon::Left, -1, t!("osd.earlier")),
                    (Icon::Right, 1, t!("osd.later")),
                ] {
                    let j = i.saturating_add_signed(delta);
                    controls = controls.child(icon_button(
                        format!("{id}-{delta}"),
                        symbol,
                        tip,
                        i != j && j < l.widgets.len(),
                        cx,
                        move |v, _| {
                            let list = &mut v.edit().widgets;
                            if i < list.len() && j < list.len() {
                                list.swap(i, j);
                            }
                        },
                    ));
                }
            }
            controls = controls.child(toggle(id, index.is_some(), cx, move |v, _| {
                let l = v.edit();
                if l.widgets.contains(&w) {
                    if l.widgets.len() > 1 || (l.performance && !l.bar) {
                        l.widgets.retain(|x| *x != w);
                    }
                } else {
                    l.widgets.push(w);
                }
            }));
            devices = devices.child(
                row()
                    .justify_between()
                    .gap_3()
                    .child(label(w))
                    .child(controls),
            );
        }
        if l.widgets.contains(&Widget::Battery) {
            let mut list = crate::status::power(cx)
                .into_iter()
                .map(|p| (p.key, p.name))
                .collect::<Vec<_>>();
            if self.isolated {
                list = vec![("demo".into(), "Arctis Nova".into())];
            }
            let (options, current) = entries(&list, l.battery.as_deref());
            devices = devices
                .child(divider())
                .child(select_marked(
                    "osd-power",
                    t!("osd.power"),
                    current,
                    options,
                    self,
                    cx,
                    move |v, i, _| v.edit().battery = i.checked_sub(1).map(|n| list[n].0.clone()),
                ))
                .child(slider(
                    "osd-low",
                    t!("osd.low_level"),
                    (l.low - 1) as f32 / 49.,
                    format!("{}%", l.low),
                    WARNING,
                    self,
                    cx,
                    |v, n, _| v.edit().low = 1 + (n * 49.).round() as u8,
                ));
        }
        if l.widgets.contains(&Widget::Microphone) {
            let list = self.microphones.clone();
            let (options, current) = entries(&list, l.microphone.as_deref());
            devices = devices.child(select_marked(
                "osd-mic",
                t!("osd.headset_mic"),
                current,
                options,
                self,
                cx,
                move |v, i, _| v.edit().microphone = i.checked_sub(1).map(|n| list[n].0.clone()),
            ));
        }
        let mut metrics = div().flex().flex_wrap().gap_2();
        for m in Metric::ALL {
            metrics = metrics.child(tile(
                format!("osd-{m:?}"),
                m.label(),
                l.metrics.contains(&m),
                cx,
                move |v, _| {
                    let items = &mut v.edit().metrics;
                    if !items.contains(&m) {
                        items.push(m);
                    } else if items.len() > 1 {
                        items.retain(|x| *x != m);
                    }
                },
            ));
        }
        let frame_options =
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(FrameMetric::ALL.into_iter().map(|m| {
                    tile(
                        format!("osd-frame-{m:?}"),
                        super::performance::metric_label(m),
                        l.frames.contains(&m),
                        cx,
                        move |v, _| {
                            let layout = v.edit();
                            if layout.frames.contains(&m) {
                                layout.frames.retain(|f| *f != m);
                            } else {
                                layout.frames.push(m);
                                layout.frames.sort_by_key(|x| *x as u8);
                                if !layout.metrics.contains(&Metric::Fps) {
                                    layout.metrics.push(Metric::Fps);
                                }
                            }
                        },
                    )
                }));
        column()
            .gap_4()
            .child(devices)
            .child(
                card(t!("osd.perf"))
                    .child(metrics)
                    .child(labeled(
                        t!("osd.usage"),
                        tiles(
                            "osd-scope-resource",
                            l.scope,
                            &[
                                (Scope::Pc, t!("osd.scope_pc")),
                                (Scope::Game, t!("osd.scope_game")),
                                (Scope::Both, t!("osd.scope_both")),
                            ],
                            cx,
                            |v, n, _| v.edit().scope = n,
                        ),
                    ))
                    .child(labeled(
                        t!("osd.memory"),
                        tiles(
                            "osd-memory",
                            l.memory_gb,
                            &[(false, "%"), (true, "GB")],
                            cx,
                            |v, n, _| v.edit().memory_gb = n,
                        ),
                    ))
                    .child(switch(
                        "osd-charts",
                        t!("osd.graphs"),
                        "",
                        l.charts,
                        cx,
                        |v, _| v.edit().charts = !v.layout().charts,
                    ))
                    .child(hint(t!("osd.metrics"))),
            )
            .child(
                card(t!("osd.frames"))
                    .child(switch(
                        "osd-live-fps",
                        t!("osd.pm"),
                        t!("osd.pm_help"),
                        l.presentmon,
                        cx,
                        |v, _| v.edit().presentmon = !v.layout().presentmon,
                    ))
                    .child(frame_options)
                    .child(hint(t!("osd.fps_help"))),
            )
    }

    fn add(&mut self, path: PathBuf) {
        self.notice = None;
        let s = &mut self.draft.options;
        if !path.is_absolute()
            || !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            self.notice = Some(t!("osd.file_error"));
            return;
        }
        if s.game(&path).is_none() {
            if s.games.len() >= MAX_GAMES {
                self.notice = Some(t!("osd.limit"));
                return;
            }
            s.games.push(Game {
                path: path.clone(),
                layout: None,
                csv: None,
            });
        }
        self.draft.selected = s.games.iter().position(|g| same_path(&g.path, &path));
        self.candidates = None;
    }
    fn pick(&mut self, game: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.isolated {
            return;
        }
        let reply = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |view, cx| {
            if let Ok(Ok(Some(paths))) = reply.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = view.update(cx, |v, cx| {
                    if let Some(game) = game {
                        v.notice = None;
                        let list = &mut v.draft.options.games;
                        let duplicate = list.iter().any(|g| {
                            g.path != game && g.csv.as_ref().is_some_and(|p| same_path(p, &path))
                        });
                        if duplicate || !osd_metrics::valid_csv(&path) {
                            v.notice = Some(t!("osd.file_error"));
                        } else if let Some(entry) = list.iter_mut().find(|g| g.path == game) {
                            entry.csv = Some(path);
                        }
                    } else {
                        v.add(path);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn games(&self, cx: &mut Context<Self>) -> Div {
        let mut head = card(t!("osd.add")).child(hint(t!("osd.match"))).child(
            row()
                .flex_wrap()
                .gap_2()
                .child(button_with(
                    "osd-exe",
                    Icon::Folder,
                    t!("osd.pick"),
                    !self.isolated,
                    cx,
                    |v, cx| v.pick(None, cx),
                ))
                .child(button_with(
                    "osd-windows",
                    Icon::Gamepad,
                    t!("osd.find"),
                    true,
                    cx,
                    |v, cx| {
                        if v.candidates.is_some() {
                            v.candidates = None
                        } else {
                            v.discover(true, cx)
                        }
                    },
                )),
        );
        if let Some(windows) = &self.candidates {
            if windows.is_empty() {
                head = head.child(hint(t!("moments.no_windows")));
            }
            for (i, w) in windows.iter().enumerate() {
                let path = w.path.clone();
                head = head.child(
                    row()
                        .gap_2()
                        .child(icon_button(
                            format!("add-{i}"),
                            Icon::Plus,
                            t!("osd.add"),
                            true,
                            cx,
                            move |v, _| v.add(path.clone()),
                        ))
                        .child(
                            column()
                                .min_w_0()
                                .child(div().truncate().child(w.title.clone()))
                                .child(hint(w.path.to_string_lossy().into_owned()).truncate()),
                        ),
                );
            }
        }
        let mut body = column().gap_4().child(head);
        if self.draft.options.games.is_empty() {
            body = body.child(hint(t!("osd.empty")));
        }
        for (i, g) in self.draft.options.games.iter().enumerate() {
            let exe = g.path.clone();
            let mut buttons = row()
                .flex_wrap()
                .gap_2()
                .child(button_with(
                    format!("game-edit-{i}"),
                    Icon::Grid,
                    t!("osd.edit"),
                    true,
                    cx,
                    move |v, cx| {
                        v.draft.selected = Some(i);
                        v.change_tab(Tab::Layout, cx);
                    },
                ))
                .child(button_with(
                    format!("game-csv-{i}"),
                    Icon::Folder,
                    t!("osd.csv"),
                    !self.isolated,
                    cx,
                    move |v, cx| v.pick(Some(exe.clone()), cx),
                ));
            if g.csv.is_some() {
                buttons = buttons.child(button(
                    format!("game-rtss-{i}"),
                    t!("osd.clear_csv"),
                    true,
                    cx,
                    move |v, _| v.draft.options.games[i].csv = None,
                ));
            }
            let mut game = card_with(
                name(&g.path),
                icon_button(
                    format!("game-remove-{i}"),
                    Icon::Trash,
                    t!("osd.remove"),
                    true,
                    cx,
                    move |v, _| {
                        v.draft.options.games.remove(i);
                        v.draft.selected = None;
                    },
                ),
            )
            .child(hint(g.path.to_string_lossy().into_owned()).truncate());
            if let Some(path) = &g.csv {
                game = game.child(hint(format!("FPS · CSV · {}", path.display())).truncate());
            } else {
                let live = g
                    .layout
                    .as_ref()
                    .unwrap_or(&self.draft.options.default_layout)
                    .presentmon;
                game = game.child(hint(if live {
                    "FPS · PresentMon / RTSS"
                } else {
                    "FPS · RTSS"
                }));
            }
            body = body.child(game.child(buttons));
        }
        body
    }

    pub(super) fn keys(&self, cx: &mut Context<Self>) -> Div {
        let s = &self.draft.options;
        let options = || (0..=12).map(|i| key_name(i).into()).collect();
        card(t!("osd.keys"))
            .child(hint(t!("osd.key_help")))
            .child(select(
                "osd-visible-key",
                t!("osd.visible_key"),
                key_name(s.visibility_key),
                options(),
                self,
                cx,
                |v, n, _| {
                    v.draft.options.visibility_key = n as u8;
                    v.notice = None;
                },
            ))
            .child(select(
                "osd-perf-key",
                t!("osd.perf_key"),
                key_name(s.performance_key),
                options(),
                self,
                cx,
                |v, n, _| {
                    v.draft.options.performance_key = n as u8;
                    v.notice = None;
                },
            ))
    }
}
