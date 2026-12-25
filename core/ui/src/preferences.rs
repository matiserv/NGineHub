//! Ustawienia są dostępne w hubie i w samodzielnych panelach.
//! Podgląd nie uruchamia silników, sterowników ani pomiarów audio.
use crate::{
    Integration, Navigation, RgbSupport,
    field::FieldEditor,
    studio,
    sync::{Services, Status},
    widgets::*,
};
use gpui::{AnyView, App, Context, Render, Window, div, prelude::*, px, rgb};
use ngine_core::{
    audio,
    config::{Axis, Effect, Palette},
    desk::{self, SyncFrame, SyncMode, SyncProfile},
    game,
    i18n::{Language, language, set_language},
    layout::{Element as Part, Layout, LayoutCache},
    moment::Spark,
    t,
};
use std::time::{Duration, Instant};

mod gallery;

struct Settings {
    nav: Navigation,
    entries: &'static [Integration],
    controls: Controls<Self>,
    rgb: bool,
    draft: SyncProfile,
    current: SyncProfile,
    group: usize,
    layout: LayoutCache,
    started: Instant,
    notice: Option<&'static str>,
    sources: Vec<audio::Source>,
    source: String,
    reading: bool,
    audio_error: bool,
    tick: bool,
}

impl std::ops::Deref for Settings {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}
impl std::ops::DerefMut for Settings {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

pub(crate) fn mount(
    entries: &'static [Integration],
    nav: Navigation,
    rgb: bool,
    cx: &mut App,
) -> AnyView {
    let saved = SyncProfile::load();
    let notice = saved.is_err().then(|| t!("layout.load_error"));
    let current = saved.unwrap_or_default();
    cx.new(|cx| {
        let mut view = Settings {
            nav,
            entries,
            controls: Controls::new(cx),
            rgb,
            draft: current,
            group: gallery::group_of(current.mode),
            current,
            layout: LayoutCache::default(),
            started: Instant::now(),
            notice,
            sources: Vec::new(),
            source: audio::selected(),
            reading: false,
            audio_error: false,
            tick: false,
        };
        cx.observe_global::<crate::host::Refresh>(|view: &mut Settings, cx| {
            view.layout = LayoutCache::default();
            if let Ok(profile) = SyncProfile::load() {
                if view.draft == view.current {
                    view.draft = profile;
                    view.group = gallery::group_of(profile.mode);
                }
                view.current = profile;
            }
            if !view.rgb || view.draft.mode.audio() {
                view.source = audio::selected();
                view.read_sources(cx);
            }
            cx.notify();
        })
        .detach();
        if !rgb || current.mode.audio() {
            view.read_sources(cx);
        }
        view
    })
    .into()
}

impl Settings {
    fn read_sources(&mut self, cx: &mut Context<Self>) {
        if self.reading {
            return;
        }
        self.reading = true;
        cx.spawn(async move |view, cx| {
            let sources = cx.background_spawn(async { audio::sources() }).await;
            let _ = view.update(cx, |view, cx| {
                view.reading = false;
                view.audio_error = sources.is_err();
                view.sources = sources.unwrap_or_default();
                cx.notify();
            });
        })
        .detach();
    }

    fn audio(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut options = vec![gpui::SharedString::from(t!("hub.default_output"))];
        let mut selected = if self.source.is_empty() {
            options[0].clone()
        } else {
            t!("hub.unavailable").into()
        };
        for source in &self.sources {
            let kind = if source.input {
                t!("hub.input")
            } else {
                t!("hub.output")
            };
            let name = gpui::SharedString::from(format!("{kind} · {}", source.name));
            if source.id == self.source {
                selected = name.clone();
            }
            options.push(name);
        }
        let refresh = icon_button(
            "refresh-sources",
            Icon::Undo,
            t!("hub.rgb.refresh"),
            !self.reading,
            cx,
            Self::read_sources,
        );
        card_with(t!("hub.audio"), refresh)
            .child(select(
                "source",
                "",
                selected,
                options,
                self,
                cx,
                |view, index, _| {
                    let id = match index {
                        0 => "",
                        i => match view.sources.get(i - 1) {
                            Some(source) => &source.id,
                            None => return,
                        },
                    };
                    if audio::select(id).is_ok() {
                        view.source = id.to_owned();
                        view.notice = None;
                    } else {
                        view.notice = Some(t!("hub.save_error"));
                    }
                },
            ))
            .child(hint(t!("hub.audio_hint")))
            .when(self.audio_error, |v| {
                v.child(warning(t!("hub.unavailable")))
            })
    }

    fn general(&self, cx: &mut Context<Self>) -> gpui::Div {
        let langs = Language::ALL.map(|lang| (lang, lang.name()));
        let mut page = panel_page()
            .child(heading(t!("hub.general"), t!("hub.general_hint")))
            .child(card(t!("hub.language")).child(choices(
                "language",
                language(),
                &langs,
                cx,
                |view, lang, cx| {
                    view.notice = set_language(lang)
                        .is_err()
                        .then(|| t!("hub.language_error"));
                    cx.refresh_windows();
                },
            )))
            .child(self.audio(cx));
        let mut startup = card(t!("hub.startup"));
        let mut any = false;
        for entry in self.entries {
            if let Some(start) = entry.startup {
                let on = start.enabled();
                any = true;
                startup = startup.child(switch(
                    entry.id,
                    entry.name,
                    t!("hub.background"),
                    on,
                    cx,
                    move |view, _| {
                        view.notice = start.set(!on).is_err().then(|| t!("hub.save_error"));
                    },
                ));
            }
        }
        if any {
            page = page.child(startup);
        }
        page
    }

    fn apply(&mut self, enabled: bool) {
        let mut profile = if enabled { self.draft } else { self.current };
        profile.enabled = enabled;
        if profile.save().is_err() {
            self.notice = Some(t!("hub.save_error"));
            return;
        }
        self.draft = profile;
        self.group = gallery::group_of(profile.mode);
        self.current = profile;
        self.nav.apply_rgb();
        self.notice = None;
    }

    fn participants(&self, layout: &Layout, cx: &mut Context<Self>) -> gpui::Div {
        let inventory = cx.try_global::<crate::Inventory>().filter(|v| v.scanned);
        let mut view = card(t!("hub.devices.group"));
        let mut any = false;
        let mut outside = Vec::new();
        for entry in self.entries {
            let Some(support) = entry.rgb else { continue };
            let pc = matches!(support, RgbSupport::Controller(_));
            if pc && !self.draft.pc {
                continue;
            }
            let status = cx.global::<Services>().status(entry.id);
            let (text, color) = match status {
                None => (t!("hub.sync.idle"), TEXT_DIM),
                Some(Status::Starting) => (t!("hub.rgb.read"), TEXT_DIM),
                Some(Status::Active) => (t!("hub.sync.active"), GOOD),
                Some(Status::Failed) => (t!("hub.sync.error"), WARNING),
                Some(Status::Missing) => (t!("hub.rgb.none"), WARNING),
                Some(Status::Package) => (t!("hub.rgb.package"), WARNING),
            };
            let before = outside.len();
            let devices: Vec<_> = inventory
                .into_iter()
                .flat_map(|inv| &inv.reports)
                .filter(|r| r.entry.id == entry.id && r.device.shared_rgb)
                .map(|r| &r.device)
                .filter(|device| {
                    let included = layout.includes(device.kind.art(), device.instance.as_deref());
                    if !included {
                        outside.push(device.name.as_str());
                    }
                    included
                })
                .collect();
            // Nie zgłaszaj jako działających modeli, których nie było w skanie.
            // Błędy usług pokazujemy również dla pominiętych urządzeń.
            if inventory.is_some()
                && devices.is_empty()
                && (color != WARNING || before != outside.len())
            {
                continue;
            }
            let mut label = column().min_w_0().flex_1();
            if devices.is_empty() {
                label = label.child(entry.name);
            } else {
                for device in &devices {
                    label = label.child(device.name.clone());
                }
                label = label.child(hint(entry.name));
            }
            let symbol = devices.first().map_or(entry.icon, |d| d.kind.icon());
            view = view.child(
                row()
                    .gap_3()
                    .child(icon(symbol, 18., entry.accent))
                    .child(label)
                    .child(
                        div()
                            .max_w(px(180.))
                            .text_right()
                            .child(hint(text).text_color(rgb(color))),
                    ),
            );
            any = true;
        }
        view.when(!any, |v| v.child(hint(t!("hub.sync.no_targets"))))
            .when(!outside.is_empty(), |v| {
                v.child(divider()).child(hint(format!(
                    "{} · {}",
                    t!("hub.sync.hidden"),
                    outside.join(", ")
                )))
            })
    }

    fn pc_controls(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !self
            .entries
            .iter()
            .any(|entry| matches!(entry.rgb, Some(RgbSupport::Controller(_))))
        {
            return None;
        }
        Some(
            panel_box()
                .p_4()
                .gap_2()
                .child(switch(
                    "pc",
                    t!("hub.sync.pc"),
                    "",
                    self.draft.pc,
                    cx,
                    |view, _| view.draft.pc = !view.draft.pc,
                ))
                .child(hint(t!("hub.rgb.automatic")))
                .when(self.draft.pc, |v| v.child(hint(t!("hub.sync.pc_note")))),
        )
    }

    fn lighting(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let enabled = self.current.enabled;
        let dirty = self.current != self.draft;
        let label = if enabled {
            t!("hub.sync.save")
        } else {
            t!("hub.sync.enable")
        };
        let buttons = row()
            .gap_2()
            .flex_none()
            .when(dirty, |v| {
                v.child(icon_button(
                    "reset",
                    Icon::Undo,
                    t!("hub.sync.reset"),
                    true,
                    cx,
                    |view, _| {
                        view.draft = view.current;
                        view.group = gallery::group_of(view.draft.mode);
                        view.notice = None;
                    },
                ))
            })
            .when(enabled, |v| {
                v.child(button(
                    "off",
                    t!("hub.sync.disable"),
                    true,
                    cx,
                    |view, _| view.apply(false),
                ))
            })
            .child(primary("apply", Icon::Power, label, cx, |view, _| {
                view.apply(true)
            }));
        let note = if dirty {
            t!("layout.dirty")
        } else {
            desk::hint()
        };
        let head = heading(t!("hub.desk.title"), note).child(buttons);
        let seconds = studio::preview_seconds(self.started.elapsed());
        let interval = desk::RIPPLE_LIFETIME / desk::speed_factor(self.draft.speed);
        let layout = self.layout.current().clone();
        let keys = layout.includes(Part::Keyboard, None);
        let events = if self.draft.mode.reactive() && keys {
            vec![Spark {
                x: 3.,
                y: 2.,
                seed: 1,
                age: seconds % interval,
            }]
        } else {
            vec![]
        };
        let frame = SyncFrame::new(self.draft, layout, events, (seconds * 1000.) as u64);
        let frame = if self.draft.mode == SyncMode::Game {
            let live = self.current.enabled && !dirty;
            let value = if live {
                game::current().level()
            } else {
                Some(0.5 + 0.45 * seconds.sin())
            };
            frame.with_game_level(value)
        } else {
            frame
        };
        let preview = studio::sync_preview(&frame, 4.5);
        let mut actions = row().gap_2().flex_wrap().child(button_with(
            "layout",
            Icon::Frame,
            t!("layout.open"),
            true,
            cx,
            |view, _| view.nav.edit_layout(),
        ));
        if self.draft.mode.reactive() && keys && enabled {
            actions = actions.child(button_with(
                "pulse",
                Icon::Play,
                t!("hub.sync.test"),
                !dirty,
                cx,
                |view, _| {
                    view.started = Instant::now();
                    view.notice = Some(if desk::test_wave().is_ok() {
                        t!("hub.sync.sent")
                    } else {
                        t!("hub.save_error")
                    });
                },
            ));
        }
        let mut left = column().flex_1().min_w_0().gap_4().child(self.effect(cx));
        if self.draft.mode.audio() {
            left = left.child(self.audio(cx));
        }
        left = left.child(self.participants(&frame.layout, cx));
        let right = column()
            .w(px(340.))
            .flex_none()
            .gap_4()
            .child(
                card(t!("hub.sync.preview"))
                    .child(row().justify_center().child(preview))
                    .child(gallery::strip(&frame))
                    .child(actions)
                    .when(self.draft.mode.reactive() && !keys, |v| {
                        v.child(warning(t!("hub.sync.keyboard_needed")))
                    }),
            )
            .children(self.pc_controls(cx));
        panel_page()
            .child(head)
            .child(div().flex().gap_4().items_start().child(left).child(right))
    }
}

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut view = if self.rgb {
            self.lighting(cx)
        } else {
            self.general(cx)
        };
        if let Some(text) = self.notice {
            view = view.child(hint(text).text_color(rgb(WARNING)));
        }
        // Animacja tylko na widocznej stronie. Kolor stały odświeża jedynie stan usług.
        if self.rgb && !self.tick {
            self.tick = true;
            let wait = if !self.draft.mode.animated() {
                1000
            } else {
                40
            };
            cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
                let _ = view.update(cx, |view, cx| {
                    view.tick = false;
                    cx.notify();
                });
            })
            .detach();
        }
        crate::spatial::scroll(
            "preferences-scroll",
            div()
                .id("preferences")
                .size_full()
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, _, cx| {
                    if view.field_key(event, cx) {
                        cx.stop_propagation();
                    }
                }))
                .child(view),
        )
    }
}
