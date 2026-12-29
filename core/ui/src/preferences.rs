//! Ustawienia są dostępne w hubie i w samodzielnych panelach.
//! Podgląd nie uruchamia silników, sterowników ani pomiarów audio.
use crate::{
    Integration, Navigation, OpenRgbPackage, RgbSupport,
    field::{FieldEditor, text_field},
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
    layout::{Element as Part, Layout},
    t,
    tempo::{self, Clock},
};
use std::time::{Duration, Instant};

mod about;
mod alerts;
mod autosave;
mod channels;
pub(crate) const CHANNELS: &str = "Strefy i wyjścia RGB";
pub(crate) mod diagnostics;
mod gallery;
mod library;
mod media;
mod outputs;
mod programs;
mod reel;
pub(crate) use programs::access_name;
mod route;
mod scenes;
mod scripts;
mod tuning;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    General,
    Channels,
    /// Tylko w hubie: zasobnik i powiadomienia dotyczą całego programu.
    Alerts,
    /// Tylko w hubie: dostęp innych programów.
    Programs,
    /// Ustawienia marki, numer z listy integracji.
    Brand(usize),
    About,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Editor {
    Effects,
    Map,
    Profiles,
    Devices,
}

pub(crate) struct Settings {
    editor: Editor,
    media: media::Media,
    scripts: scripts::Scripts,
    nav: Navigation,
    entries: &'static [Integration],
    controls: Controls<Self>,
    rgb: bool,
    tab: Tab,
    saving_output: bool,
    channels: channels::Panel,
    brand: Option<AnyView>,
    /// Rozwinięta reguła powiadomień.
    rule: Option<u32>,
    program: programs::NewProgram,
    /// Nazwa wpisana dla zapisywanego wyglądu.
    scene: String,
    license: Option<about::License>,
    diagnostics: diagnostics::Form,
    draft: SyncProfile,
    current: SyncProfile,
    profile_cache: desk::ProfileCache,
    gallery: gallery::Gallery,
    /// Otwarta część panelu bocznego.
    open: Option<tuning::Section>,
    changes: autosave::Changes,
    pub(crate) map: studio::Studio,
    library: library::Workspace,
    started: Clock,
    preview_mouse: bool,
    move_start: bool,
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

/// Własne skrypty i profile przeniesione z innego systemu także mogą
/// potrzebować źródła, którego na tym komputerze nie ma.
pub(crate) fn supported(profile: &SyncProfile) -> bool {
    let capabilities = ngine_platform::CAPABILITIES;
    (!profile.mode.audio() || capabilities.sound_capture)
        && (!profile.mode.reactive() || capabilities.key_events)
        && (profile.mode != SyncMode::Game || capabilities.game_events)
        && (profile.mode != SyncMode::Image || !profile.screen || capabilities.screen_capture)
}

/// Wszystkie efekty wspólnego RGB z nazwami, także dla innych programów.
pub(crate) fn effects() -> Vec<(SyncMode, &'static str)> {
    gallery::catalogue()
}

pub(crate) fn mount(
    entries: &'static [Integration],
    nav: Navigation,
    rgb: bool,
    cx: &mut App,
) -> AnyView {
    let library = library::Workspace::open(rgb, cx);
    let current = library.saved.output_profile();
    let draft = library.edit.active().sync;
    let notice = library.failed.then(|| t!("studio.error"));
    cx.new(|cx| {
        let mut view = Settings {
            nav,
            entries,
            controls: Controls::new(cx),
            rgb,
            tab: Tab::General,
            saving_output: false,
            channels: Default::default(),
            brand: None,
            rule: None,
            program: Default::default(),
            scene: String::new(),
            editor: Editor::Effects,
            media: Default::default(),
            scripts: Default::default(),
            license: None,
            diagnostics: diagnostics::Form::restore(cx),
            draft,
            gallery: Default::default(),
            open: None,
            changes: Default::default(),
            current,
            profile_cache: Default::default(),
            map: studio::Studio::new(library.edit.active().layout.clone(), cx),
            library,
            started: Clock::new(tempo::USUAL),
            preview_mouse: false,
            move_start: false,
            notice,
            sources: Vec::new(),
            source: audio::selected(),
            reading: false,
            audio_error: false,
            tick: false,
        };
        cx.observe_global::<crate::Inventory>(|view, cx| {
            if !cx.global::<crate::Inventory>().scanning {
                view.refresh_outputs(cx);
                if let Tab::Brand(n) = view.tab
                    && !view.present(view.entries[n].id, cx)
                {
                    view.brand = None;
                    view.tab = Tab::General;
                }
                cx.notify();
            }
        })
        .detach();
        cx.observe_global::<crate::openrgb::Changed>(|view, cx| {
            view.refresh_outputs(cx);
        })
        .detach();
        cx.observe_global::<OpenRgbPackage>(|_, cx| cx.notify())
            .detach();
        cx.observe_global::<crate::host::Refresh>(|view: &mut Settings, cx| {
            if view.rgb {
                view.refresh_profile(true, cx);
            }
            view.refresh_outputs(cx);
            if view.tab == Tab::About {
                view.collect_report(cx);
            }
            if !view.rgb || view.draft.mode.audio() {
                view.source = audio::selected();
                view.read_sources(cx);
            }
            cx.notify();
        })
        .detach();
        cx.on_release(|view: &mut Settings, cx| {
            for image in view.gallery.reel.close() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        if !rgb || draft.mode.audio() {
            view.read_sources(cx);
        }
        view
    })
    .into()
}

impl Settings {
    fn read_sources(&mut self, cx: &mut Context<Self>) {
        if !ngine_platform::CAPABILITIES.sound_capture || self.reading {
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

    fn present(&self, id: &str, cx: &gpui::App) -> bool {
        !crate::in_hub(cx)
            || cx
                .try_global::<crate::Inventory>()
                .is_some_and(|inv| inv.has_brand(id))
    }
    fn settings(&self, cx: &mut Context<Self>) -> gpui::Div {
        // Pasek zapamiętuje stałe etykiety, tłumaczy je dopiero przy rysowaniu.
        let mut tabs = vec![(Tab::General, "Ogólne", Icon::Gear, "")];
        tabs.push((Tab::Channels, CHANNELS, Icon::Lamp, ""));
        if crate::in_hub(cx) {
            tabs.push((Tab::Alerts, "Baterie", Icon::Battery, ""));
            tabs.push((Tab::Programs, "Programy", Icon::External, ""));
        }
        for (n, entry) in self.entries.iter().enumerate() {
            if entry.settings.is_some() && !crate::in_hub(cx) {
                tabs.push((Tab::Brand(n), entry.name, entry.symbol(), ""));
            }
        }
        tabs.push((Tab::About, "O programie", Icon::Info, ""));
        let tabs = sidebar(&tabs, self.tab, cx, |view, tab, cx| {
            if view.tab == Tab::About && tab != Tab::About {
                view.diagnostics.leave();
                cx.set_global(view.diagnostics.draft());
            }
            view.brand = match tab {
                Tab::Brand(n) => view.entries[n].settings.map(|mount| mount(cx).0),
                _ => None,
            };
            view.tab = tab;
            view.program = Default::default();
            view.notice = None;
            view.menu = None;
            view.dragging = None;
            view.license = None;
            view.field = None;
            view.refresh_outputs(cx);
            if tab == Tab::About {
                view.collect_report(cx);
            }
        });
        match self.tab {
            Tab::General => {
                let content = self
                    .general(cx)
                    .when_some(self.notice, |page, text| page.child(warning(text)));
                panel_layout(tabs, "settings-general", content)
            }
            Tab::Channels => panel_layout(tabs, "settings-channels", self.channel_panel(cx)),
            Tab::Alerts => {
                let content = self
                    .alerts(cx)
                    .when_some(self.notice, |page, text| page.child(warning(text)));
                panel_layout(tabs, "settings-alerts", content)
            }
            Tab::Programs => {
                let content = self
                    .programs(cx)
                    .when_some(self.notice, |page, text| page.child(warning(text)));
                panel_layout(tabs, "settings-programs", content)
            }
            Tab::Brand(n) => {
                let content = panel_page().children(self.brand.clone());
                panel_layout(tabs, self.entries[n].id, content)
            }
            Tab::About => panel_layout(tabs, "settings-about", self.about(cx)),
        }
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
                    crate::Inventory::refresh(cx);
                    cx.refresh_windows();
                },
            )))
            .when(ngine_platform::CAPABILITIES.sound_capture, |page| {
                page.child(self.audio(cx))
            });
        if let Some(entry) = self
            .entries
            .iter()
            .find(|entry| entry.id == crate::extensions::ID)
        {
            page = page.child(
                card(t!("hub.sdk.title"))
                    .child(hint(t!("hub.sdk.intro")))
                    .child(row().child(button(
                        "sdk-panel",
                        t!("hub.devices.open"),
                        true,
                        cx,
                        move |view, _| view.nav.show(entry.id),
                    ))),
            );
        }
        page = page.child(self.startup(cx));
        page
    }

    fn startup(&self, cx: &mut Context<Self>) -> gpui::Div {
        use crate::{
            login,
            status::{self, STARTUP},
        };
        let tray = ngine_platform::CAPABILITIES.tray;
        let mut panel = card(if tray {
            t!("hub.startup")
        } else {
            t!("hub.linux.startup")
        });
        let hub = crate::in_hub(cx);
        let state = cx.global::<status::Status>();
        let outside = state.outside;
        let background = state.preferences.background;
        let writable = outside && !state.broken && STARTUP.available();
        if hub {
            let on = outside && STARTUP.enabled();
            panel = panel.child(switch_enabled(
                "hub-login",
                "NGineHub",
                if tray {
                    t!("alerts.startup_hint")
                } else {
                    t!("hub.linux.startup")
                },
                on,
                writable || on,
                cx,
                move |view: &mut Self, cx| {
                    view.notice = (!login::set_hub(!on, cx)).then(|| t!("hub.save_error"));
                },
            ));
            if tray {
                panel = panel
                    .child(switch_enabled(
                        "hub-background",
                        t!("alerts.background"),
                        t!("alerts.background_hint"),
                        background,
                        outside,
                        cx,
                        move |view: &mut Self, cx| {
                            view.notice = (!status::edit(cx, |p| p.background = !background))
                                .then(|| t!("hub.save_error"));
                        },
                    ))
                    .child(divider())
                    .child(hint(t!("global.startup")));
            }
        }
        let audio = crate::sound::owner(self.entries)
            .filter(|a| !self.entries.iter().any(|e| e.id == a.id));
        let mut rows: Vec<_> = self.entries.iter().chain(audio).collect();
        rows.sort_by_key(|e| (!self.present(e.id, cx) && e.sound.is_none(), e.name));
        let mut count = 0;
        for entry in rows {
            if entry.startup.is_none() && !(hub && tray) {
                continue;
            }
            count += 1;
            let on = !(entry.isolated)() && login::enabled(entry, cx);
            let available = entry.startup.map_or(writable, |start| start.available());
            let note = if !available && entry.startup.is_some() {
                t!("hub.devices.missing_engine")
            } else if entry.startup.is_none() {
                entry.vendor
            } else if entry.sound.is_some() || self.present(entry.id, cx) {
                t!("hub.background")
            } else {
                t!("global.disconnected")
            };
            panel = panel.child(switch_enabled(
                entry.id,
                entry.name,
                note,
                on,
                !(entry.isolated)() && (on || available),
                cx,
                move |view: &mut Self, cx| {
                    view.notice =
                        (!login::set(entry, view.entries, !on, cx)).then(|| t!("hub.save_error"));
                },
            ));
        }
        if !hub && count == 0 { div() } else { panel }
    }

    fn participants(&self, layout: &Layout, cx: &mut Context<Self>) -> gpui::Div {
        let inventory = cx
            .try_global::<crate::Inventory>()
            .filter(|v| v.scanned)
            .cloned();
        let inventory = inventory.as_ref();
        let mut view = card(t!("hub.devices.group"));
        let mut any = false;
        let mut outside = Vec::new();
        for entry in self.entries {
            let Some(support) = entry.rgb else { continue };
            let only_parts = matches!(
                support,
                RgbSupport::Controller(h) if h.family.has_parts() && !h.family.has_usb()
            );
            if only_parts && !self.master().pc {
                continue;
            }
            let status = cx.global::<Services>().status(entry.id);
            let yielding;
            let (text, color) = match status {
                None => (t!("hub.sync.idle"), TEXT_DIM),
                Some(Status::Starting) => (t!("hub.rgb.read"), TEXT_DIM),
                Some(Status::Paused) => (t!("hub.rgb.paused"), WARNING),
                Some(Status::Yielding(name)) => {
                    yielding = t!("hub.rgb.yielding", name);
                    (yielding.as_str(), WARNING)
                }
                Some(Status::Active) => (t!("hub.sync.active"), GOOD),
                Some(Status::Failed) => (t!("hub.sync.error"), WARNING),
                Some(Status::Missing) => (t!("hub.rgb.none"), WARNING),
                Some(Status::Package) if !ngine_platform::CAPABILITIES.bundled_openrgb => {
                    (t!("hub.linux.openrgb"), WARNING)
                }
                Some(Status::Package) => (t!("hub.rgb.package"), WARNING),
            };
            let before = outside.len();
            let devices: Vec<_> = inventory
                .into_iter()
                .flat_map(|inv| inv.lighting())
                .filter(|r| r.entry.id == entry.id && r.device.shared_rgb)
                .map(|r| &r.device)
                .filter(|device| {
                    if entry.id == crate::extensions::ID
                        && !self.master().pc
                        && matches!(device.kind.art(), Part::Motherboard | Part::Gpu)
                    {
                        return false;
                    }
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
                    let own = device.instance.as_deref().and_then(|instance| {
                        cx.global::<Services>()
                            .device_status(device.kind.art(), instance)
                    });
                    // Wspólny powód stoi już obok nazwy marki.
                    if let Some(obstacle) = own.filter(|_| own != status).and_then(Status::obstacle)
                    {
                        label = label.child(hint(obstacle).text_color(rgb(WARNING)));
                    }
                }
                label = label.child(hint(entry.name));
            }
            let title = crate::host::title(entry);
            let symbol = devices
                .first()
                .map_or_else(|| entry.symbol(), |d| d.kind.icon());
            view = view.child(
                row()
                    .gap_3()
                    .child(icon(symbol, 18., entry.accent))
                    .child(label)
                    .child(
                        div()
                            .max_w(px(180.))
                            .text_right()
                            .child(hint(text.to_owned()).text_color(rgb(color))),
                    )
                    .child(icon_button(
                        format!("reload-{}", entry.id),
                        Icon::Refresh,
                        t!("hub.integration.reload", title),
                        crate::sync::can_restart(entry, cx),
                        cx,
                        move |_, cx| crate::sync::restart(entry, cx),
                    )),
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
        let openrgb = self.entries.iter().any(
            |entry| matches!(entry.rgb, Some(RgbSupport::Controller(h)) if h.family.has_parts()),
        );
        if !openrgb
            && !self.entries.iter().any(|entry| {
                entry.id == crate::extensions::ID
                    && cx.global::<crate::Inventory>().reports.iter().any(|r| {
                        r.entry.id == entry.id
                            && r.device.shared_rgb
                            && matches!(r.device.kind.art(), Part::Motherboard | Part::Gpu)
                    })
            })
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
                    self.master().pc,
                    cx,
                    |view, _| view.toggle_pc(),
                ))
                .when(openrgb, |v| match OpenRgbPackage::current(cx) {
                    OpenRgbPackage::Missing if !ngine_platform::CAPABILITIES.bundled_openrgb => {
                        v.child(hint(t!("hub.linux.openrgb")))
                    }
                    OpenRgbPackage::Missing => v.child(hint(t!("hub.rgb.download"))),
                    OpenRgbPackage::Failed => v.child(warning(t!("hub.rgb.package"))),
                    OpenRgbPackage::Preparing => v.child(hint(t!("hub.devices.preparing"))),
                    _ => v,
                })
                .when(openrgb && !self.current.pc, |v| {
                    v.child(hint(t!("hub.rgb.scan")))
                })
                .when(self.master().pc, |v| v.child(hint(t!("hub.sync.pc_note")))),
        )
    }

    fn preview_animated(&self) -> bool {
        let master = self.master();
        let active = self.library.edit.active();
        if active
            .groups
            .iter()
            .filter_map(|id| active.effects.get(id))
            .any(SyncProfile::animated)
        {
            return true;
        }
        if master.mode == SyncMode::Image {
            return self.media.animated() && !master.screen
                || master.screen && self.current.enabled && master == self.current
                || master.backdrop.animated();
        }
        master.animated()
    }

    fn editor_tabs(&self, cx: &mut Context<Self>) -> gpui::Div {
        let tabs = [
            (Editor::Effects, t!("hub.sync.effects"), Icon::Motion),
            (Editor::Map, t!("layout.open"), Icon::Frame),
            (Editor::Profiles, t!("studio.profiles"), Icon::Folder),
            (Editor::Devices, t!("hub.devices.group"), Icon::Grid),
        ];
        local_tabs("editor-tab", self.editor, tabs, cx, |view, tab, _| {
            view.open_tab(tab);
        })
    }

    fn lighting(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        self.refresh_profile(false, cx);
        self.restore_image(cx);
        self.refresh_scripts();
        self.collect_effect();
        let master = self.master();
        self.settle(cx);
        let supported = self.effects_supported();
        let enabled = self.current.enabled;
        let dirty = self.dirty();
        let is_stuck = self.library.failed || self.notice == Some(t!("studio.conflict"));
        let buttons = row()
            .gap_2()
            .flex_none()
            .when(is_stuck, |v| {
                v.child(button_with(
                    "reload",
                    Icon::Refresh,
                    t!("hub.rgb.refresh"),
                    true,
                    cx,
                    |view, cx| {
                        view.notice = None;
                        view.reload_workspace(cx);
                    },
                ))
            })
            .when(self.editor != Editor::Map, |v| {
                v.child(icon_button(
                    "studio-undo",
                    Icon::Undo,
                    t!("studio.undo"),
                    self.can_undo(),
                    cx,
                    Self::undo_change,
                ))
            })
            .when(enabled, |v| {
                v.child(button_with(
                    "off",
                    Icon::Power,
                    t!("hub.sync.disable"),
                    true,
                    cx,
                    |view, cx| view.disable_rgb(cx),
                ))
            })
            .when(supported && !enabled, |bar| {
                bar.child(primary(
                    "apply",
                    Icon::Power,
                    t!("hub.sync.enable"),
                    cx,
                    |view, _| {
                        view.commit_rgb(true);
                    },
                ))
            });
        let note = match self.notice {
            Some(message) => message,
            None if enabled => t!("studio.on"),
            None => t!("studio.off"),
        };
        let head = heading(t!("studio.title"), note).flex_none().child(buttons);
        let tabs = row()
            .flex_none()
            .flex_wrap()
            .gap_3()
            .justify_between()
            .child(self.editor_tabs(cx))
            .child(self.profile_picker(cx));
        let mut page = panel_page()
            .child(head)
            .child(tabs)
            .when(!supported, |page| {
                page.child(warning(t!("hub.linux.unsupported")))
            });
        let seconds = self.started.seconds(self.draft.speed);
        let interval = desk::RIPPLE_LIFETIME / desk::speed_factor(self.draft.speed);
        let layout = self.library.edit.project(&self.map.layout);
        let reactive = master.mode.reactive() || layout.effects().any(|e| e.mode.reactive());
        let game_effect =
            master.mode == SyncMode::Game || layout.effects().any(|e| e.mode == SyncMode::Game);
        let models = studio::figures::Models::connected(cx);
        let listed = models.slots(&layout);
        if !listed.is_empty() && !listed.iter().any(|&slot| layout.get(slot).visible) {
            page = page.child(warning(t!("studio.no_targets")));
        }
        let keys = layout.includes(Part::Keyboard, None);
        let mouse = desk::DeskInput::first_mouse(&layout);
        let key_origin = keys.then(|| layout.keyboard(3., 2.));
        let start = if self.preview_mouse {
            mouse.or(key_origin)
        } else {
            key_origin.or(mouse)
        };
        // Dla zastosowanego efektu pokazujemy rzeczywiste naciśnięcia.
        // GPUI zwalnia ten zegar po zejściu ze strony lub zmianie trybu.
        let live_input = (reactive || master.mode == SyncMode::Image && master.screen)
            && enabled
            && !dirty
            && layout == *self.library.saved.output_layout()
            && !self.entries.iter().all(|entry| (entry.isolated)());
        let frame = if live_input {
            let clock = window.use_keyed_state("desk-preview-clock", cx, |_, _| {
                std::cell::RefCell::new(desk::SyncClock::default())
            });
            clock.read(cx).borrow_mut().frame_for(master)
        } else {
            let events = start
                .filter(|_| reactive)
                .map(|origin| {
                    vec![desk::Impulse {
                        origin,
                        age: seconds % interval,
                    }]
                })
                .unwrap_or_default();
            SyncFrame::from_impulses(master, layout, events, (seconds * 1000.) as u64)
        };
        let frame = if master.mode == SyncMode::Image && !master.screen {
            frame.with_image(self.media.frame(seconds, master))
        } else if matches!(master.mode, SyncMode::Script(_)) && !live_input {
            frame.with_script(self.scripts.program(master.mode))
        } else {
            frame
        };
        let frame = if game_effect {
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
        if self.editor == Editor::Map {
            return page
                .size_full()
                .min_h_0()
                .child(self.map.draw(&frame, window, cx));
        }
        let sample;
        let focused = match self.library.target {
            None => &frame,
            Some(id) => match frame.for_group(id) {
                Some(layer) => layer,
                None => {
                    if self.editor == Editor::Effects {
                        page = page.child(hint(t!("studio.no_visible")));
                    }
                    sample = SyncFrame::from_impulses(
                        self.draft,
                        self.map.layout.clone(),
                        start
                            .map(|origin| desk::Impulse {
                                origin,
                                age: seconds % interval,
                            })
                            .into_iter()
                            .collect(),
                        (seconds * 1000.) as u64,
                    );
                    &sample
                }
            },
        };
        let origin = route::origin(focused, start);
        let width = window.viewport_size().width / px(1.)
            - 48.
            - if crate::in_hub(cx) { SIDEBAR_WIDTH } else { 0. };
        let right_width = (width * 0.38).clamp(310., 520.);
        // Pasek przewijania ma swoje miejsce obok ramek, a nie na nich.
        let inner = right_width
            - if self.editor == Editor::Effects {
                14.
            } else {
                0.
            };
        let scale = (inner - 26.) / ngine_core::layout::WIDTH;
        let preview = self.route_preview(&frame, origin, scale, cx);
        let mut actions = row().gap_2().flex_wrap();
        if self.draft.mode.reactive() {
            for (from_mouse, visible, id, label) in [
                (false, keys, "pulse-key", t!("hub.sync.test_key")),
                (
                    true,
                    mouse.is_some(),
                    "pulse-mouse",
                    t!("hub.sync.test_mouse"),
                ),
            ] {
                if !visible {
                    continue;
                }
                actions = actions.child(button_with(
                    id,
                    if from_mouse {
                        Icon::Mouse
                    } else {
                        Icon::Keyboard
                    },
                    label,
                    true,
                    cx,
                    move |view, _| {
                        view.preview_mouse = from_mouse;
                        view.started.restart();
                        view.notice = None;
                        if enabled && !dirty {
                            let test = if from_mouse {
                                desk::test_mouse()
                            } else {
                                desk::test_wave()
                            };
                            view.notice = Some(match test {
                                Err(_) => t!("hub.save_error"),
                                Ok(()) if from_mouse => t!("hub.sync.mouse_sent"),
                                Ok(()) => t!("hub.sync.sent"),
                            });
                        }
                    },
                ));
            }
        }
        let preview = panel_box()
            .p_3()
            .gap_3()
            .child(preview)
            .when(self.draft.mode.reactive() && start.is_some(), |v| {
                v.child(actions)
            })
            .when(self.draft.mode.reactive(), |v| {
                if start.is_none() {
                    v.child(warning(t!("hub.sync.keyboard_needed")))
                } else if !enabled || dirty {
                    v.child(hint(t!("hub.sync.preview_only")))
                } else {
                    v.child(hint(t!("hub.sync.input_hint")))
                }
            });
        if self.editor == Editor::Effects {
            let left = (width - right_width - 16.).max(280.);
            let targets = self.effect_picker(cx);
            let settings = column()
                .gap_3()
                .pr(px(14.))
                .child(preview)
                .children(targets)
                .child(self.tuning(cx))
                .when(
                    ngine_platform::CAPABILITIES.sound_capture && self.draft.mode.audio(),
                    |v| v.child(self.audio(cx)),
                )
                .children(self.sections(cx));
            let side = div().id("effect-side").flex_1().min_h_0().child(settings);
            return page.size_full().min_h_0().child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .child(self.gallery(left, cx))
                    .child(
                        column()
                            .w(px(right_width))
                            .flex_none()
                            .min_h_0()
                            .child(crate::spatial::scroll("effect-side-scroll", side)),
                    ),
            );
        }
        let left = column().flex_1().min_w_0().gap_3();
        let left = if self.editor == Editor::Profiles {
            left.child(self.groups_panel(cx))
        } else {
            left.children(self.pc_controls(cx))
                .child(self.participants(&frame.layout, cx))
        };
        let right = column()
            .w(px(right_width))
            .flex_none()
            .gap_3()
            .child(preview)
            .when(self.editor == Editor::Profiles, |side| {
                side.child(self.member_panel(cx))
            });
        page.child(div().flex().gap_4().items_start().child(left).child(right))
    }

    /// Tło, trasa i zapisane wyglądy czekają zwinięte pod ustawieniami efektu.
    fn sections(&self, cx: &mut Context<Self>) -> Vec<gpui::Div> {
        use tuning::Section;
        let mut list = Vec::new();
        if self.draft.mode != SyncMode::Solid {
            list.push(self.section(
                Section::Background,
                t!("hub.rgb.background"),
                self.backdrop_name(),
                Self::background,
                cx,
            ));
        }
        let state = if self.draft.route.enabled {
            t!("studio.enabled")
        } else {
            t!("hub.sync.idle")
        };
        list.push(self.section(
            Section::Route,
            t!("hub.path.title"),
            state,
            Self::route_controls,
            cx,
        ));
        // Tylko w hubie, bo zapisane wyglądy dotyczą całego biurka.
        if self.library.target.is_none() && crate::in_hub(cx) {
            let count = crate::remote::scenes(cx).list.len();
            list.push(self.section(
                Section::Looks,
                t!("scenes.title"),
                count.to_string(),
                Self::scenes,
                cx,
            ));
        }
        list
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Animacja tylko na widocznej stronie. Kolor stały odświeża jedynie stan usług.
        if self.rgb && !self.tick {
            self.tick = true;
            // Miniatury ruszają się zawsze, więc strona efektów nie zamiera
            // przy stałym kolorze.
            let moving = self.preview_animated() || self.editor == Editor::Effects;
            let step = |view: &mut Self, cx: &mut Context<Self>| {
                view.tick = false;
                cx.notify();
            };
            if moving && !window.is_window_active() {
                // Okno obok gry nie potrzebuje pełnego tempa.
                crate::motion::after(Duration::from_millis(66), window, cx, step);
            } else if moving {
                crate::motion::next(window, cx, step);
            } else {
                cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    let _ = view.update(cx, step);
                })
                .detach();
            }
        }
        let layout = if self.rgb && matches!(self.editor, Editor::Effects | Editor::Map) {
            // Galeria i ustawienia przewijają się osobno, więc podgląd nie ucieka.
            // Mapa dopasowuje się do okna.
            div().flex().size_full().child(self.lighting(window, cx))
        } else if self.rgb {
            device_page(
                format!("studio-scroll-{}", self.editor as u8),
                self.lighting(window, cx),
            )
        } else {
            if self.tab == Tab::About {
                self.wrap_report(window);
            }
            self.settings(cx)
        };
        layout.track_focus(&self.focus).on_key_down(cx.listener(
            |view, event: &gpui::KeyDownEvent, _, cx| {
                if view.field_key(event, cx) {
                    cx.stop_propagation();
                } else if view.rgb && !event.is_held {
                    let key = &event.keystroke;
                    if key.modifiers.control && key.key == "s" {
                        view.finish();
                    } else if key.modifiers.control && key.key == "z" && view.editor != Editor::Map
                    {
                        view.undo_change(cx);
                    } else if key.key == "escape" && view.editor != Editor::Effects {
                        view.open_tab(Editor::Effects);
                    } else {
                        return;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
            },
        ))
    }
}
