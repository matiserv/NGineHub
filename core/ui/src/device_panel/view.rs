//! Układ strony urządzenia: nagłówek, zakładki, rysunek, inspektor i zapis.

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    canvas, div, prelude::*, px, rgb,
};
use ngine_core::{
    config::{Effect, Rgb},
    device::{
        Input, LightZone, Magnetic, MouseButton, Origin, Setting, Settings, SnapPair, Storage,
        Topic, Value,
    },
    fans::{self, FanControl},
    keys::Key,
    layout::Element,
    lights::Shape,
    protocols::onboard::functions::is_field,
    t,
};

use super::{
    LISTED_CHANGES, Outcome, Panel, Tab, Task,
    light::{Source, zone_name},
    restore::{ago, brief, listed},
};
mod board_zones;
mod comparison;
use crate::{
    lighting::{self, Target as EffectTarget},
    spatial::Spatial,
    stage::{self, Cap, Hotspot, Part, Place, Press, Scene, Side},
    widgets::*,
};

/// Powyżej tylu pozycji kafelki zastępuje rozwijana lista.
const MOST_TILES: usize = 6;
const PROFILE_NAMES: [&str; 8] = ["1", "2", "3", "4", "5", "6", "7", "8"];
const INSPECTOR: f32 = 300.;
const GAP: f32 = 16.;
/// Obramowanie i margines `panel_box` po obu stronach.
pub(super) const BOX: f32 = 38.;
/// Tyle stref mieści się z podpisami po bokach rysunku.
const MOST_CAPTIONS: usize = 8;
/// Tyle nazw rozróżnia punkty przywracania na liście i tyle znaków mieści jej wiersz.
const NAMED_CHANGES: usize = 3;
const LINE_ROOM: usize = 64;
/// W węższej kolumnie opis obok przycisków paska byłby nieczytelny.
const NOTES: f32 = 300.;

/// Miejsce na rysunku, którego ustawienia pokazuje inspektor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Button(MouseButton),
    Key(u8),
    Zone(LightZone),
    Part(Part),
    Stage(u8),
    Band(u16),
}

impl Target {
    pub fn of(element: Element, setting: Setting) -> Option<Self> {
        Some(match setting {
            Setting::Button(button) | Setting::ButtonModifiers(button)
                if element == Element::Mouse =>
            {
                Self::Button(button)
            }
            Setting::Key(code)
            | Setting::FnKey(code)
            | Setting::KeyColour(code)
            | Setting::LayerKey(_, code) => Self::Key(code),
            Setting::ZoneColour(zone) => Self::Zone(zone),
            Setting::DpiStage(number)
            | Setting::DpiStageVertical(number)
            | Setting::DpiStageColour(number) => Self::Stage(number),
            Setting::EqualiserBand(hertz) => Self::Band(hertz),
            _ => Self::Part(Part::of(element, setting)?),
        })
    }

    fn label(self, panel: &Panel) -> String {
        match self {
            Self::Button(button) => Setting::Button(button).label(),
            Self::Key(code) => Setting::Key(code).label(),
            Self::Zone(zone) => panel.setting_label(Setting::ZoneColour(zone)),
            Self::Part(part) => part.label().into(),
            Self::Stage(number) => Setting::DpiStage(number).label(),
            Self::Band(hertz) => Setting::EqualiserBand(hertz).label(),
        }
    }
}

pub(super) fn icon(topic: Topic) -> Icon {
    match topic {
        Topic::Sensitivity => Icon::Dial,
        Topic::Response => Icon::Bolt,
        Topic::Sticks => Icon::Gamepad,
        Topic::Vibration => Icon::Force,
        Topic::Lighting => Icon::Lamp,
        Topic::GameMode => Icon::Gamepad,
        Topic::Keys | Topic::FnKeys => Icon::Keyboard,
        Topic::Macros => Icon::Record,
        Topic::Buttons => Icon::Buttons,
        Topic::Sound => Icon::Volume,
        Topic::Equaliser => Icon::Curve,
        Topic::Screen => Icon::Screen,
        Topic::Power => Icon::Battery,
    }
}

pub(super) type Controls<'a> = Vec<(Setting, &'a Input)>;

/// Geometry is independent of the key map. A remap and the corresponding
/// LED share one cell, while a colour-only device keeps every LED selectable.
fn matrix_positions(controls: &Controls<'_>) -> Vec<((u8, u8), String)> {
    let mut positions = std::collections::BTreeMap::new();
    for (setting, input) in controls {
        match (setting, input) {
            (Setting::MatrixKey(_, r, c), _) => {
                positions.insert((*r, *c), format!("{r},{c} · {}", shown(input)));
            }
            (Setting::MatrixColour(r, c), Input::Colour(colour)) => {
                positions
                    .entry((*r, *c))
                    .or_insert_with(|| format!("{r},{c} · #{:06X}", hex(*colour)));
            }
            _ => {}
        }
    }
    positions.into_iter().collect()
}

/// Wartość do podpisu na rysunku.
fn shown(input: &Input) -> SharedString {
    match input {
        Input::Choice { selected, options } => options
            .iter()
            .find(|option| option.value == *selected)
            .map_or("", |option| option.label)
            .into(),
        Input::Range { value, unit, .. } => unit.format(*value).into(),
        Input::Toggle(_) | Input::Colour(_) => "".into(),
    }
}

/// Klawisze, na które działa blokada w trybie gry.
fn affected(setting: Setting) -> &'static [u8] {
    match setting {
        Setting::LockWindowsKey => &[0xe3, 0xe7],
        Setting::LockAltTab => &[0xe2, 0x2b],
        Setting::LockAltF4 => &[0xe2, 0x3d],
        Setting::SnapTap(SnapPair::LeftRight) => &[0x04, 0x07],
        Setting::SnapTap(SnapPair::ForwardBack) => &[0x1a, 0x16],
        _ => &[],
    }
}

type KeyGroup = (&'static str, fn(&Key) -> bool);

fn groups() -> [KeyGroup; 5] {
    [
        ("WASD", |key| matches!(key.name, "W" | "A" | "S" | "D")),
        (t!("lights.arrows"), |key| (0x25..=0x28).contains(&key.vk)),
        (t!("lights.digits"), |key| (0x30..=0x39).contains(&key.vk)),
        (t!("lights.functions"), |key| {
            (0x70..=0x7b).contains(&key.vk)
        }),
        (t!("lights.all_keys"), |_| true),
    ]
}

fn labels(panel: &Panel, settings: &[Setting]) -> String {
    grouped_labels(settings, |setting| panel.setting_label(setting))
}

fn grouped_labels(settings: &[Setting], label: impl Fn(Setting) -> String) -> String {
    let mut names = Vec::new();
    let mut rgb = 0;
    for &setting in settings {
        if matches!(setting, Setting::MatrixColour(..) | Setting::KeyColour(_)) {
            rgb += 1;
        } else {
            names.push(label(setting));
        }
    }
    if rgb > 0 {
        names.push(format!("RGB × {rgb}"));
    }
    names.join(", ")
}

/// Przy odczycie można przewijać stronę, ale przeciągnięcie starej wartości
/// nie może stać się edycją w połowie ruchu, gdy przyjdą nowe dane.
fn preview_only(view: gpui::Div) -> gpui::Div {
    view.relative().opacity(0.8).child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .block_mouse_except_scroll(),
    )
}

impl Panel {
    pub(super) fn page(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        self.watch_pad(cx);
        // Bez pierwszego odczytu nie wiemy jeszcze, czy domyślną zakładką
        // będzie podświetlenie, ustawienia myszy czy np. korektor.
        let waiting = self.busy() && self.stored().is_none() && !self.light.has_editor();
        let tabs = self.tabs();
        let current = if waiting {
            None
        } else {
            self.selected_tab(&tabs)
        };
        self.rgb_gallery = current == Some(Tab::Topic(Topic::Lighting)) && self.light.has_editor();
        if self.light.pending() || self.light.is_shared {
            self.light.preview_edits(self.rgb_gallery);
        }
        let bar = (tabs.len() > 1).then_some(current).flatten().map(|tab| {
            use super::TaskGroup;
            // Przy padzie jest tu też test, gałki i wibracje.
            let input = match self.has_pad() {
                true => (t!("layout.gamepad"), Icon::Gamepad),
                false => (t!("hub.tabs.input"), Icon::Buttons),
            };
            let grouped = [
                (TaskGroup::Visual, t!("hub.tabs.visual"), Icon::Lamp),
                (TaskGroup::Input, input.0, input.1),
                (TaskGroup::Gaming, t!("hub.tabs.gaming"), Icon::Gamepad),
                (
                    TaskGroup::Performance,
                    t!("hub.tabs.performance"),
                    Icon::Dial,
                ),
                (TaskGroup::Audio, t!("hub.tabs.audio"), Icon::Volume),
            ];
            let mut members: [Vec<Tab>; 5] = Default::default();
            for &(item, ..) in &tabs {
                let task = match item {
                    Tab::Topic(topic) => Some(TaskGroup::topic(topic)),
                    Tab::Editor(index) => self.editors[index].group,
                };
                if let Some(i) = grouped.iter().position(|g| Some(g.0) == task) {
                    members[i].push(item);
                }
            }
            let groups = std::array::from_fn::<_, 5, _>(|i| TabGroup {
                title: grouped[i].1,
                icon: grouped[i].2,
                tabs: &members[i],
            });
            grouped_tab_bar(&tabs, &groups, tab, cx, Self::open_tab)
        });
        let body = match current {
            _ if self.width == 0. => div().into_any_element(),
            _ if self.show_preview => panel_box()
                .gap_3()
                .child(self.drawing(self.width - BOX, cx))
                .child(row().justify_center().child(button(
                    "hide-device",
                    t!("device.hide_preview"),
                    true,
                    cx,
                    |panel, cx| {
                        panel.show_preview = false;
                        cx.notify();
                    },
                )))
                .into_any_element(),
            Some(Tab::Editor(n)) => div()
                .children(self.editors.get(n).map(|editor| editor.view.0.clone()))
                .into_any_element(),
            Some(Tab::Topic(topic)) => {
                let content = self.topic(topic, cx);
                let is_waiting = self.preview.is_some() || self.busy() || self.review.is_some();
                if is_waiting && !self.pad.is_tuning() {
                    preview_only(content).into_any_element()
                } else {
                    content.into_any_element()
                }
            }
            None if waiting => panel_box()
                .min_h(px(300.))
                .items_center()
                .justify_center()
                .child(hint(t!("device.reading")))
                .into_any_element(),
            None if matches!(self.range, super::Range::Only(_)) => panel_box()
                .child(hint(t!("device.no_equaliser")))
                .into_any_element(),
            None => panel_box()
                .child(self.drawing(self.width - BOX, cx))
                .into_any_element(),
        };
        let entity = cx.entity();
        let ruler = canvas(
            move |bounds, _, cx| {
                let measured = f32::from(bounds.size.width);
                if (entity.read(cx).width - measured).abs() > 0.5 {
                    // W trakcie rysowania nie wolno zlecić kolejnej klatki.
                    cx.defer(move |cx| {
                        entity.update(cx, |panel, cx| {
                            panel.width = measured;
                            panel.cache.measure(panel.range, measured);
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let topic = match current {
            Some(Tab::Topic(topic)) => Some(topic),
            _ => None,
        };
        let joined = topic
            .filter(|_| !self.show_preview)
            .map(|topic| self.joined(topic))
            .unwrap_or_default();
        column()
            .relative()
            .gap_4()
            .child(ruler)
            .child(self.header(cx))
            .children(self.trouble(cx))
            .children(self.comparison(cx))
            .children(self.readings(cx))
            .children(self.fan_control(cx))
            .children(bar)
            .child(body)
            .children(self.save_bar(topic, cx))
            .children(joined)
            .children(self.equaliser_link(topic, cx))
    }

    /// Korektor zapisany w urządzeniu jest na stronie Audio.
    fn equaliser_link(&self, topic: Option<Topic>, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let hidden = self.range == super::Range::WithoutEqualiser
            && matches!(topic, None | Some(Topic::Sound))
            && self.topics().contains(&Topic::Equaliser);
        let nav = cx.try_global::<crate::Navigation>()?.clone();
        hidden.then(|| {
            panel_box().child(
                row()
                    .justify_between()
                    .gap_4()
                    .child(hint(t!("device.equaliser_elsewhere")))
                    .child(button(
                        "open-audio",
                        t!("device.open_audio"),
                        !self.device.instance.trim().is_empty(),
                        cx,
                        move |panel, cx| {
                            if let Some(active) = cx.try_global::<super::ActivePanel>()
                                && active.panel.entity_id() == cx.entity().entity_id()
                            {
                                nav.equaliser(
                                    active.provider,
                                    &panel.device.instance,
                                    panel.device.kind,
                                );
                            }
                        },
                    )),
            )
        })
    }

    /// Wentylatory obsługuje osobny program, więc tu jest tylko informacja.
    fn fan_control(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !matches!(self.light.element, Element::Motherboard | Element::Gpu) {
            return None;
        }
        let line = row().min_h(px(34.)).justify_between().gap_4();
        let Some(fan_control) = self.fan_control else {
            return Some(panel_box().child(line.child(hint(t!("device.busy")))));
        };
        let line = match fan_control {
            FanControl::Running => line.child(hint(t!("device.fans.running"))),
            FanControl::Installed => line.child(hint(t!("device.fans.installed"))),
            FanControl::Missing => line
                .child(div().min_w_0().child(hint(t!("device.fans.missing"))))
                .child(button_with(
                    "fan-control-site",
                    Icon::External,
                    t!("device.fans.get"),
                    true,
                    cx,
                    |_, cx| cx.open_url(fans::SITE),
                )),
        };
        Some(panel_box().child(line))
    }

    fn header(&self, cx: &mut Context<Self>) -> gpui::Div {
        let stored = self.stored();
        let name = stored
            .and_then(|stored| stored.own_name)
            .map_or_else(|| self.device.name.clone(), str::to_owned);
        // Prefer the same live reading as the home card. The fallback is a
        // completed panel read, never the loading preview or a recovery draft.
        let battery = cx
            .try_global::<super::ActivePanel>()
            .filter(|active| {
                active.panel.entity_id() == cx.entity_id()
                    && !self.device.instance.trim().is_empty()
            })
            .and_then(|active| crate::status::battery(active.provider, &self.device.instance, cx))
            .or_else(|| {
                let draft = self.draft.as_ref().filter(|draft| !draft.guessed)?;
                Some(ngine_core::device::Battery {
                    percent: draft.stored.battery_percent?,
                    charging: draft.stored.charging,
                })
            });
        let about: Vec<_> = [
            Some(self.device.kind.label().to_owned()),
            (!self.device.note.is_empty()).then(|| self.device.note.clone()),
            self.rgb_note.clone(),
            self.device.lights.as_ref().map(|lights| {
                if lights.single_colour {
                    return t!("scope.fixed").into();
                }
                let per_key = matches!(&lights.shape, Shape::Keys { .. })
                    || lights
                        .shape
                        .spots()
                        .iter()
                        .filter(|s| s.key.is_some())
                        .count()
                        > 1;
                let zones = lights.shape.spots().len();
                let mut label = if per_key {
                    t!("scope.key").to_owned()
                } else if zones == 1 {
                    t!("scope.single").to_owned()
                } else {
                    t!("scope.zone", zones)
                };
                if lights.still {
                    label.push_str(" · ");
                    label.push_str(t!("scope.static"));
                }
                label
            }),
        ]
        .into_iter()
        .flatten()
        .collect();
        let status = self
            .operation
            .or_else(|| self.is_changed().then(|| t!("device.pending")));
        let refresh = match (&self.device.connection, self.integration) {
            (Some(_), _) => Some(icon_button(
                "refresh-device",
                Icon::Refresh,
                t!("device.reload"),
                !self.busy(),
                cx,
                Self::read,
            )),
            // Bez ustawień do odczytania zostają same światła.
            (None, Some(entry)) => Some(icon_button(
                "reload-integration",
                Icon::Refresh,
                t!("hub.integration.reload", crate::host::title(entry)),
                crate::sync::can_restart(entry, cx),
                cx,
                move |_, cx| crate::sync::restart(entry, cx),
            )),
            (None, None) => None,
        };
        row()
            .flex_wrap()
            .justify_between()
            .gap_4()
            .child(
                row()
                    .gap_3()
                    .min_w_0()
                    .child(
                        row()
                            .flex_none()
                            .justify_center()
                            .spatial_id("device-preview", cx)
                            .w(px(90.))
                            .h(px(52.))
                            .rounded_lg()
                            .border_1()
                            .border_color(rgb(if self.show_preview { ACCENT } else { TRACK }))
                            .bg(rgb(RAISED))
                            .cursor_pointer()
                            .hover(|s| s.border_color(rgb(ACCENT)))
                            .tooltip(|_, cx| tooltip(t!("device.preview").into(), cx))
                            .on_click(cx.listener(|panel, _, _, cx| {
                                panel.show_preview = !panel.show_preview;
                                cx.notify();
                            }))
                            .child(crate::artwork::thumbnail_for(
                                self.device.kind.art(),
                                self.artwork,
                                ACCENT,
                                78.,
                                44.,
                            )),
                    )
                    .child(
                        column()
                            .min_w_0()
                            .child(
                                row()
                                    .gap_2()
                                    .child(
                                        div()
                                            .font_family(DISPLAY)
                                            .text_size(px(24.))
                                            .line_height(px(29.))
                                            .min_w_0()
                                            .truncate()
                                            .child(name),
                                    )
                                    .children(status.map(|text| hint(text).truncate())),
                            )
                            .child(
                                row()
                                    .gap_2()
                                    .min_w_0()
                                    .children(battery_indicator(battery))
                                    .child(hint(about.join(" · ")).min_w_0().truncate()),
                            ),
                    ),
            )
            .child(
                row()
                    .flex_none()
                    .gap_3()
                    .children(crate::screens::link(
                        self.device.kind,
                        &self.device.instance,
                        cx,
                    ))
                    .children((self.digital.is_some()).then(|| {
                        button_with(
                            "digital-channels",
                            Icon::Lamp,
                            t!("hub.tabs.ports"),
                            true,
                            cx,
                            |_, cx| {
                                if let Some(nav) = cx.try_global::<crate::Navigation>() {
                                    nav.show_section(
                                        crate::host::SETTINGS,
                                        crate::preferences::CHANNELS,
                                    );
                                }
                            },
                        )
                    }))
                    .children(self.profiles(cx))
                    .children(refresh),
            )
    }

    /// Zmiana profilu wczytuje inne ustawienia, więc czeka na zapis bieżących.
    fn profiles(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let profiles = self.stored()?.profiles?;
        if self.is_changed() {
            return None;
        }
        let numbers: Vec<_> = (1..=profiles.count).zip(PROFILE_NAMES).collect();
        let pick = tiles(
            &self.id("profile"),
            profiles.active,
            &numbers,
            cx,
            |panel, number, cx| {
                let Some(shown) = panel.stored().cloned() else {
                    return;
                };
                if panel.is_changed() || shown.profiles.is_some_and(|p| p.active == number) {
                    return;
                }
                panel.talk(Task::Profile(number), None, cx, move |connection| {
                    connection.select_profile_from(&shown, number)
                });
            },
        );
        let selector = row().gap_2().child(hint(t!("device.profile"))).child(pick);
        Some(if self.busy() {
            preview_only(selector)
        } else {
            selector
        })
    }

    fn restore_button(&self, cx: &mut Context<Self>) -> AnyElement {
        button_with(
            "restore-device",
            Icon::Undo,
            t!("device.restore"),
            !self.busy(),
            cx,
            Self::restore_previous,
        )
    }

    /// Udany odczyt nie zawsze dowodzi, że urządzenie ma komplet ustawień.
    /// W trakcie zapisu oferta dotyczy dopiero jego wyniku.
    fn restore_offer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let draft = self
            .draft
            .as_ref()
            .filter(|_| !self.busy() && self.review.is_none())?;
        let rescue = self.rescue.as_ref()?;
        let is_part = matches!(self.range, super::Range::Only(_));
        if is_part && !rescue.sure || !draft.accepts_restore(&self.device.name, rescue) {
            return None;
        }
        let (text, button) = if rescue.sure {
            (t!("device.restore_offer"), self.restore_button(cx))
        } else {
            let load = button_with(
                "load-previous",
                Icon::Undo,
                t!("device.restore_load"),
                true,
                cx,
                Self::load_rescue,
            );
            (t!("device.restore_check"), load)
        };
        let offer = banner(text).flex_wrap().gap_y_2();
        let button = div().flex_none().child(button);
        Some(offer.child(button).into_any_element())
    }

    fn history_warning(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use super::restore::Operation;
        let pending = self.warning.as_ref().filter(|warning| {
            !self.busy() && !self.rescanned && warning.applies(&self.device, self.draft.as_ref())
        })?;
        let label = match pending.operation {
            Operation::Save => t!("device.history.save_once"),
            Operation::Reset => t!("device.history.reset_once"),
        };
        let shown = pending.clone();
        let cancel = button(
            "history-cancel",
            t!("device.history.cancel"),
            true,
            cx,
            move |panel, cx| panel.decide_history(&shown, false, cx),
        );
        let shown = pending.clone();
        let proceed = button("history-proceed", label, true, cx, move |panel, cx| {
            panel.decide_history(&shown, true, cx)
        });
        let text = t!("device.history.warning", &self.device.name);
        Some(
            banner(text)
                .flex_wrap()
                .gap_y_2()
                .child(row().flex_wrap().gap_2().child(cancel).child(proceed))
                .into_any_element(),
        )
    }

    fn readings(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let state = self.stored()?;
        if state.details.is_empty() || matches!(self.range, super::Range::Only(_)) {
            return None;
        }
        let values = state.details.iter().map(|(key, value)| {
            row()
                .justify_between()
                .gap_x_3()
                .flex_wrap()
                .child(hint(key.clone()))
                .child(hint(value.clone()).text_color(rgb(TEXT)))
        });
        let reload = (state.is_empty() && self.failure.is_none())
            .then(|| row().justify_end().child(self.reload_button(cx)));
        Some(
            panel_box()
                .gap_2()
                .child(hint(t!("scope.read")))
                .children(values)
                .children(reload),
        )
    }

    /// Dlaczego nie ma ustawień. Efekty z programu działają niezależnie od tego.
    fn trouble(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(warning) = self.history_warning(cx) {
            return Some(warning);
        }
        if let Some(error) = self.failure {
            // Przy dwóch przyciskach dłuższy opis dostaje własny wiersz.
            let sure = !self.is_changed() && self.rescue.as_ref().is_some_and(|rescue| rescue.sure);
            let restore = sure.then(|| self.restore_button(cx));
            let retry = (!self.is_changed()).then(|| self.reload_button(cx));
            let actions = row().flex_none().gap_2().children(restore).children(retry);
            let banner = banner(error.message()).flex_wrap().gap_y_2();
            return Some(banner.child(actions).into_any_element());
        }
        if let Some(offer) = self.restore_offer(cx) {
            return Some(offer);
        }
        // Opis pod nazwą mówi dokładniej, np. że światła dopiero się łączą.
        let silent = self.device.connection.is_none()
            && self.device.lights.is_none()
            && self.digital.is_none();
        if silent && self.device.note.is_empty() && self.rgb_note.is_none() {
            return Some(
                panel_box()
                    .child(hint(t!("device.unsupported")))
                    .into_any_element(),
            );
        }
        let stored = self.stored()?;
        let only_battery =
            stored.is_empty() && stored.battery_percent.is_some() && stored.details.is_empty();
        (only_battery && !self.light.has_editor() && !self.has_pad()).then(|| {
            panel_box()
                .child(hint(t!("device.battery_only")))
                .into_any_element()
        })
    }

    fn topic(&self, topic: Topic, cx: &mut Context<Self>) -> gpui::Div {
        let empty = Settings::new(Storage::Device, Origin::Device);
        let draft = self.edited().unwrap_or(&empty);
        let inputs = |topic| {
            draft
                .visible_controls()
                .filter(move |(s, _)| s.topic() == topic)
        };
        // Warstwa z Fn ma własny temat, ale tę samą zakładkę.
        let has_plain = topic == Topic::Keys && inputs(Topic::Keys).next().is_some();
        let has_fn = topic == Topic::Keys && inputs(Topic::FnKeys).next().is_some();
        let wanted = if topic == Topic::Keys && has_fn && (self.fn_layer || !has_plain) {
            Topic::FnKeys
        } else {
            topic
        };
        let response =
            (topic == Topic::Sensitivity
                && self.range.tab_topic(self.device.kind, Topic::Response) == topic)
                .then(|| {
                    let mut response = inputs(Topic::Response).peekable();
                    response.peek()?;
                    Some(card(Topic::Response.title()).children(
                        response.map(|(setting, input)| self.control(setting, input, cx)),
                    ))
                })
                .flatten();
        let mut controls: Controls = inputs(wanted).collect();
        if topic == Topic::Macros {
            return self.macros(controls, cx);
        }
        if topic == Topic::Sticks {
            // Częstotliwość i kalibracja dotyczą całego pada, a nie jednej gałki.
            let whole = self.range.tab_topic(self.device.kind, Topic::Response) == topic;
            controls.extend(inputs(Topic::Response).filter(|_| whole));
            return self.pad_page(cx).children(self.pad_settings(controls, cx));
        }
        if topic == Topic::Buttons && self.has_pad() {
            return self.pad_buttons(controls, cx);
        }
        let mut switches: Vec<_> = controls
            .iter()
            .filter_map(|(setting, _)| match setting {
                Setting::Magnetic(id, _) => Some(*id),
                _ => None,
            })
            .collect();
        switches.dedup();
        let magnetic = switches.first().copied().map(|first| {
            let key = self
                .magnetic_key
                .filter(|id| switches.contains(id))
                .unwrap_or(first);
            controls
                .retain(|(setting, _)| !matches!(setting, Setting::Magnetic(id, _) if *id != key));
            // Mod-Tap i Toggle mają też klawiatury ze zwykłymi przełącznikami.
            let is_magnetic = controls.iter().any(|(setting, _)| match setting {
                Setting::Magnetic(_, field) => *field != Magnetic::Function && !is_field(*field),
                setting => *setting == Setting::ActuationPoint,
            });
            let choose = select(
                self.id("magnetic-key"),
                match is_magnetic {
                    true => t!("device.magnetic.key"),
                    false => t!("device.pick_key"),
                },
                Magnetic::key(key),
                switches
                    .iter()
                    .map(|id| Magnetic::key(*id).into())
                    .collect(),
                self,
                cx,
                move |panel, index, _| {
                    panel.travel = None;
                    panel.magnetic_key = switches.get(index).copied();
                },
            );
            let preview = self
                .device
                .connection
                .as_ref()
                .is_some_and(|c| c.can_preview_travel())
                .then(|| {
                    let sample = self.travel.and_then(|(_, _, value)| value);
                    let value = sample
                        .map(|v| format!("{v}%"))
                        .unwrap_or_else(|| t!("device.magnetic.no_sample").into());
                    column()
                        .gap_1()
                        .child(switch_enabled(
                            self.id("preview-travel"),
                            t!("device.magnetic.preview"),
                            value,
                            self.travel.is_some(),
                            !self.busy(),
                            cx,
                            move |panel, cx| panel.preview_travel(key, cx),
                        ))
                        .children(sample.map(|v| {
                            div().h(px(4.)).w_full().rounded_full().bg(rgb(LINE)).child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(rgb(ACCENT))
                                    .w(gpui::relative(f32::from(v) / 100.)),
                            )
                        }))
                });
            let calibration = self.calibration(cx);
            column()
                .gap_2()
                .child(choose)
                .children(preview)
                .children(calibration)
        });
        let mut available_layers = controls
            .iter()
            .filter_map(|(setting, _)| match setting {
                Setting::LayerKey(layer, _)
                | Setting::MatrixKey(layer, ..)
                | Setting::Encoder(layer, _, _) => Some(*layer),
                _ => None,
            })
            .collect::<Vec<_>>();
        available_layers.sort_unstable();
        available_layers.dedup();
        let layer_picker = available_layers.first().copied().map(|first| {
            let selected = if available_layers.contains(&self.keyboard_layer) {
                self.keyboard_layer
            } else {
                first
            };
            controls.retain(|(setting, _)| match setting {
                Setting::LayerKey(layer, _)
                | Setting::MatrixKey(layer, ..)
                | Setting::Encoder(layer, _, _) => *layer == selected,
                _ => true,
            });
            select(
                self.id("keyboard-layer"),
                "",
                t!("device.layer.index", selected),
                available_layers
                    .iter()
                    .map(|layer| t!("device.layer.index", layer).into())
                    .collect(),
                self,
                cx,
                move |panel, i, _| {
                    if let Some(layer) = available_layers.get(i) {
                        panel.keyboard_layer = *layer;
                    }
                },
            )
        });
        let positions = matrix_positions(&controls);
        let mut matrix_editor = None;
        if !positions.is_empty() {
            let selected = positions
                .iter()
                .position(|(id, _)| Some(*id) == self.matrix_position)
                .unwrap_or(0);
            let position = positions[selected].0;
            let rows = positions
                .iter()
                .map(|((row, _), _)| *row)
                .max()
                .unwrap_or(0);
            let cols = positions
                .iter()
                .map(|((_, col), _)| *col)
                .max()
                .unwrap_or(0);
            let grid = (rows < 12
                && cols < 32
                && controls
                    .iter()
                    .any(|(s, _)| matches!(s, Setting::MatrixColour(..))))
            .then(|| {
                let pitch = ((self.width - BOX - 12.) / (f32::from(cols) + 1.)).clamp(7., 32.);
                column().children((0..=rows).map(|r| {
                    row().children((0..=cols).map(|c| {
                        let tile = div().flex_none().size(px(pitch)).p(px(1.));
                        let Some(value) = draft.colour(Setting::MatrixColour(r, c)) else {
                            return tile.into_any_element();
                        };
                        tile.spatial_id(SharedString::from(format!("matrix-{r}-{c}")), cx)
                            .cursor_pointer()
                            .on_click(cx.listener(move |panel, _, _, cx| {
                                panel.matrix_position = Some((r, c));
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .size_full()
                                    .rounded_sm()
                                    .bg(rgb(hex(value)))
                                    .border_2()
                                    .border_color(rgb(if position == (r, c) {
                                        ACCENT
                                    } else {
                                        LINE
                                    }))
                                    .hover(|style| style.border_color(rgb(TEXT))),
                            )
                            .into_any_element()
                    }))
                }))
            });
            let key = select(
                self.id("matrix-key"),
                t!("device.keys_list"),
                positions[selected].1.clone(),
                positions
                    .iter()
                    .map(|(_, label)| label.clone().into())
                    .collect(),
                self,
                cx,
                move |panel, index, _| {
                    panel.matrix_position = positions.get(index).map(|(id, _)| *id)
                },
            );
            let mut selected = Vec::new();
            controls.retain(|&(setting, input)| {
                if let Setting::MatrixKey(_, r, c) | Setting::MatrixColour(r, c) = setting {
                    if (r, c) == position {
                        selected.push(self.control(setting, input, cx));
                    }
                    return false;
                }
                true
            });
            let editor = column()
                .gap_3()
                .children(grid)
                .child(key)
                .children(selected);
            if controls.is_empty() {
                return card(topic.title()).children(layer_picker).child(editor);
            }
            matrix_editor = Some(editor);
        }
        // Edytor marki pokazuje to samo miejsce dokładniej niż rysunek.
        if !matches!(topic, Topic::Sensitivity | Topic::Buttons) && !self.joined(topic).is_empty() {
            let controls = controls.into_iter();
            return card(topic.title())
                .children(magnetic)
                .children(layer_picker)
                .children(matrix_editor)
                .children(controls.map(|(setting, input)| self.control(setting, input, cx)));
        }
        let element = self.light.element;
        let mut targets = Vec::new();
        for (setting, _) in &controls {
            if let Some(target) = Target::of(element, *setting)
                && !targets.contains(&target)
            {
                targets.push(target);
            }
        }
        let picked = self
            .picked
            .filter(|picked| targets.contains(picked))
            .or(targets.first().copied());

        let stacked = element == Element::Keyboard && topic != Topic::Response
            || matches!(topic, Topic::Lighting | Topic::Equaliser)
            // Boczny panel myszy potrzebuje miejsca na dodatkowe kafelki.
            || targets
                .iter()
                .any(|target| matches!(target, Target::Button(MouseButton::Side { .. })))
            || self.width < 860.;
        let stage_width = if stacked {
            self.width
        } else {
            self.width - INSPECTOR - GAP
        } - BOX;
        let layers = (topic == Topic::Keys && has_plain && has_fn).then(|| {
            row().child(choices(
                &self.id("layer"),
                wanted == Topic::FnKeys,
                &[
                    (false, t!("device.layer.plain")),
                    (true, t!("device.layer.fn")),
                ],
                cx,
                |panel, fn_layer, _| panel.fn_layer = fn_layer,
            ))
        });
        let stage = panel_box()
            .overflow_hidden()
            .children(layers)
            .children(magnetic)
            .children(layer_picker)
            .children(matrix_editor);
        let stage = match topic {
            Topic::Lighting if self.light.has_editor() || self.digital.is_some() => {
                self.light_stage(stage, stage_width, cx)
            }
            _ => {
                stage.child(self.stage(topic, draft, &controls, &targets, picked, stage_width, cx))
            }
        };
        let effects = (topic == Topic::Lighting && self.light.has_editor())
            .then(|| self.effects(cx).into_any_element());
        let inspector = self.inspector(topic, controls, &targets, picked, stacked, cx);
        if stacked {
            return column()
                .gap_4()
                .child(stage)
                .children(
                    (topic == Topic::Lighting)
                        .then(|| self.zone_controls(&targets, cx))
                        .flatten(),
                )
                .children(effects)
                .children(inspector)
                .children(response);
        }
        div()
            .flex()
            .items_start()
            .gap_4()
            .child(stage.flex_1().min_w_0())
            .child(
                column()
                    .flex_none()
                    .w(px(INSPECTOR))
                    .gap_4()
                    .children(inspector)
                    .children(response),
            )
    }

    /// Rysunek z miejscami, których dotyczą ustawienia tej zakładki.
    #[allow(clippy::too_many_arguments)]
    fn stage(
        &self,
        topic: Topic,
        draft: &Settings,
        controls: &Controls,
        targets: &[Target],
        picked: Option<Target>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match topic {
            Topic::Sensitivity | Topic::Equaliser => {
                if let Some(graph) = self.graph(draft, controls, picked, cx) {
                    return graph;
                }
            }
            Topic::Response => {
                if let Some(travel) = self.travel(draft, controls, cx) {
                    return travel;
                }
            }
            Topic::Keys => return self.key_stage(controls, picked, width, cx),
            Topic::GameMode if self.light.element == Element::Keyboard => {
                let on: Vec<u8> = controls
                    .iter()
                    .filter(|(_, input)| input.value() == Value::Toggle(true))
                    .flat_map(|(setting, _)| affected(*setting).iter().copied())
                    .collect();
                return self.board(width, Press::Nothing, None, |code| on.contains(&code), cx);
            }
            _ => {}
        }
        let extras: Vec<u8> = targets
            .iter()
            .filter_map(|target| match target {
                Target::Button(MouseButton::Extra(number)) => Some(*number),
                _ => None,
            })
            // Przycisk z miejscem na obrazie nie trafia do rzędu pod nim.
            .filter(|number| {
                let button = MouseButton::Extra(*number);
                self.artwork.is_none_or(|art| art.button(button).is_none())
            })
            .collect();
        let unnamed = targets
            .iter()
            .filter(|target| matches!(target, Target::Zone(LightZone::Extra(_))))
            .count();
        let element = self.light.element;
        let spots: Vec<_> = targets
            .iter()
            .filter_map(|target| {
                let of_target = |(setting, input): &(Setting, &Input)| {
                    (Target::of(element, *setting) == Some(*target)).then(|| (*input).clone())
                };
                let (place, value, colour) = match *target {
                    Target::Button(button) => {
                        let input = controls.iter().find_map(of_target)?;
                        let own = self.artwork.and_then(|artwork| artwork.button(button));
                        let place = own.unwrap_or_else(|| stage::button_place(button, &extras));
                        (place, shown(&input), None)
                    }
                    Target::Zone(zone) => (
                        self.artwork
                            .and_then(|artwork| artwork.zone(zone))
                            .unwrap_or_else(|| stage::zone_place(element, zone, unnamed)),
                        "".into(),
                        draft.colour(Setting::ZoneColour(zone)),
                    ),
                    Target::Part(part) => {
                        let own = self.artwork.and_then(|artwork| artwork.part(part));
                        (own.unwrap_or(part.place(element)), "".into(), None)
                    }
                    Target::Key(_) | Target::Stage(_) | Target::Band(_) => return None,
                };
                Some(Hotspot {
                    enabled: true,
                    target: *target,
                    place,
                    label: target.label(self).into(),
                    value,
                    colour,
                })
            })
            .collect();
        if spots.is_empty() || element == Element::Keyboard {
            return self.drawing(width, cx);
        }
        let numbered = !extras.is_empty();
        let scene = stage::scene(
            &self.id("spot"),
            self.scene(width),
            spots,
            picked,
            cx,
            |panel, target, _| panel.pick_target(target),
        );
        column()
            .gap_3()
            .child(scene)
            .children(numbered.then(|| hint(t!("device.numbered"))))
            .into_any_element()
    }

    pub(super) fn scene(&self, width: f32) -> Scene {
        // Bez klatek z programu rysunek ma kolor, który podaje samo urządzenie.
        let own = self
            .edited()
            .and_then(|draft| draft.colour(Setting::Colour(1)));
        let mean = self
            .light
            .frame
            .zones
            .iter()
            .enumerate()
            .find_map(|(n, color)| self.light.visible(n).then_some(*color));
        Scene {
            visibility: self.rgb_visible.clone(),
            element: self.light.element,
            artwork: self.artwork,
            lights_only: self.light.outputs.fusion || self.light.has_hidden_outputs(),
            gpu_strip: self
                .light
                .outputs
                .logo
                .filter(|&n| self.light.visible(n))
                .map(|n| {
                    self.light
                        .frame
                        .zones
                        .get(n)
                        .copied()
                        .unwrap_or(Rgb(156, 162, 172))
                }),
            accent: mean.or(own).unwrap_or(Rgb(96, 109, 126)),
            lights: self.light.spots(self.artwork),
            width,
        }
    }

    /// Samo urządzenie, bez miejsc do kliknięcia.
    fn drawing(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        if self.light.element == Element::Keyboard {
            return self.board(width, Press::Nothing, None, |_| false, cx);
        }
        let spots: Vec<Hotspot<Target>> = Vec::new();
        stage::scene(
            &self.id("drawing"),
            self.scene(width),
            spots,
            None,
            cx,
            |_, _, _| {},
        )
    }

    pub(super) fn keyboard(&self) -> stage::Keyboard {
        let keys = self.light.board_keys.clone();
        let own = self
            .edited()
            .and_then(|draft| draft.colour(Setting::Colour(1)));
        let mut colours = [stage::UNLIT; 256];
        for placed in &keys {
            let key = placed.key;
            colours[key.hid as usize] = self.light.on_key(key).or(own).unwrap_or(stage::UNLIT);
        }
        stage::Keyboard { keys, colours }
    }

    fn board(
        &self,
        available: f32,
        press: Press,
        controls: Option<&Controls>,
        selected: impl Fn(u8) -> bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let keyboard = self.keyboard();
        if keyboard.keys.is_empty() {
            if let Some(art) = self.artwork {
                let preview = crate::artwork::thumbnail_for(
                    Element::Keyboard,
                    Some(art),
                    hex(self.scene(available).accent),
                    available,
                    300.,
                );
                return column()
                    .relative()
                    .child(self.rgb_visible.marker())
                    .items_center()
                    .gap_3()
                    .child(preview)
                    .child(hint(t!("device.layout_missing")))
                    .into_any_element();
            }
            return hint(t!("device.layout_missing")).into_any_element();
        }
        let changed: Vec<u8> = self
            .draft
            .iter()
            .flat_map(|draft| draft.edited.changed_from(&draft.stored))
            .filter_map(|setting| match setting {
                Setting::Key(code) if !self.fn_layer => Some(code),
                Setting::FnKey(code) if self.fn_layer => Some(code),
                Setting::LayerKey(layer, code) if layer == self.keyboard_layer => Some(code),
                Setting::KeyColour(code) => Some(code),
                _ => None,
            })
            .collect();
        let cap = |key: &Key| {
            Cap {
                enabled: controls.is_none_or(|controls| {
                    controls.iter().any(|(setting, _)| match *setting {
                        // Fn ma własną diodę, ale nie wolno zabrać mu działania.
                        Setting::KeyColour(code) => code == key.hid,
                        Setting::Key(code) | Setting::FnKey(code) | Setting::LayerKey(_, code) => {
                            code == key.hid && code != 240
                        }
                        _ => false,
                    })
                }),
                light: keyboard.colours[key.hid as usize],
                selected: selected(key.hid),
                marked: if press == Press::Drag {
                    self.light.is_painted(key) && self.light.board_groups().is_none()
                } else {
                    changed.contains(&key.hid)
                },
            }
        };
        keyboard.render(
            &self.scene(available),
            &self.id("key"),
            cap,
            press,
            cx,
            move |panel, key, first, _| {
                if press == Press::Drag {
                    if first {
                        panel.light.begin_stroke();
                    }
                    if panel.light.painting() {
                        panel.light.paint_key(key);
                    }
                } else {
                    panel.picked = Some(Target::Key(key.hid));
                }
            },
        )
    }

    fn key_stage(
        &self,
        controls: &Controls,
        picked: Option<Target>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drawn: Vec<u8> = self
            .light
            .board_keys
            .iter()
            .map(|key| key.key.hid)
            .collect();
        let hidden: Vec<_> = controls
            .iter()
            .filter_map(|(setting, _)| match setting {
                Setting::Key(code) | Setting::FnKey(code) | Setting::LayerKey(_, code)
                    if !drawn.contains(code) =>
                {
                    Some((
                        Some(Target::Key(*code)),
                        ngine_core::device::key_name(*code),
                    ))
                }
                _ => None,
            })
            .collect();
        let board = self.board(
            width,
            Press::Pick,
            Some(controls),
            |code| picked == Some(Target::Key(code)),
            cx,
        );
        let others = (!hidden.is_empty()).then(|| {
            let list = tiles(
                &self.id("other-keys"),
                picked,
                &hidden,
                cx,
                |panel, target, _| panel.picked = target,
            );
            let title = if drawn.is_empty() {
                t!("device.keys_list")
            } else {
                t!("device.other_keys")
            };
            labeled(title, list)
        });
        column()
            .gap_4()
            .child(board)
            .children(others)
            .into_any_element()
    }

    /// Światła na rysunku: podgląd, a po wybraniu efektu także malowanie.
    fn light_stage(&self, stage: gpui::Div, width: f32, cx: &mut Context<Self>) -> gpui::Div {
        let (name, note, colour) = match self.light.source {
            Source::Live => (t!("lights.live"), t!("lights.live_hint"), GOOD),
            Source::Unavailable => (t!("lights.no_frame"), t!("lights.waiting_frame"), TEXT_DIM),
            Source::Simulated if self.light.is_shared => (
                t!("lights.local_preview"),
                t!("lights.local_hint"),
                TEXT_DIM,
            ),
            Source::Simulated => (
                t!("lights.simulated"),
                t!("lights.simulated_hint"),
                TEXT_DIM,
            ),
            Source::Alone => (t!("lights.alone"), t!("lights.alone_hint"), TEXT_DIM),
        };
        let status = row()
            .gap_2()
            .child(
                div()
                    .flex_none()
                    .size(px(9.))
                    .rounded_full()
                    .bg(rgb(colour)),
            )
            .child(div().flex_none().text_color(rgb(colour)).child(name))
            .child(hint(note).min_w_0().truncate());
        let obstacle = (self.light.source == Source::Unavailable
            || self.light.source == Source::Simulated && !self.light.is_shared)
            .then(|| cx.try_global::<crate::sync::Services>())
            .flatten()
            .and_then(|all| all.device_status(self.light.element, &self.device.instance))
            .and_then(crate::sync::Status::obstacle);
        let lights = self.light.lights.as_ref();
        // Bez mapy HID zachowujemy rzeczywiste strefy, również przy więcej
        // niż dwunastu diodach. Nie przypisujemy im umownych klawiszy.
        let keyboard = self.light.element == Element::Keyboard;
        let has_keys = keyboard && !self.light.board_keys.is_empty();
        let groups = if keyboard && !has_keys {
            lights
                .map(|l| l.shape.spots())
                .filter(|spots| !spots.is_empty())
        } else {
            self.light.board_groups()
        };
        let paintable =
            self.light.look.is_ours() && lights.is_some_and(|lights| !lights.single_colour);
        let shared = self.light.is_shared.then(|| {
            let note = match self.light.game {
                Some(ref profile) => format!(
                    "{}\n{}",
                    lighting::game::assignment(profile),
                    t!("lights.shared")
                ),
                None => t!("lights.shared").to_owned(),
            };
            let detail = self.light.map_preview.is_some();
            let controls = row()
                .gap_2()
                .flex_wrap()
                .when(
                    self.integration.is_some() && !self.aliases.editing(),
                    |bar| {
                        bar.child(button_with(
                            self.id("map-preview"),
                            Icon::Frame,
                            if detail {
                                t!("lights.map_hide")
                            } else {
                                t!("lights.map_show")
                            },
                            true,
                            cx,
                            |panel, cx| {
                                panel.light.end_stroke();
                                if panel.light.map_preview.take().is_none() {
                                    panel.light.map_preview = panel.integration.map(|entry| {
                                        crate::studio::Target::for_card(entry, &panel.device, cx)
                                    });
                                }
                            },
                        ))
                    },
                )
                .child(button(
                    self.id("shared"),
                    t!("studio.title"),
                    true,
                    cx,
                    |panel, cx| {
                        if let Some(nav) = cx.try_global::<crate::Navigation>() {
                            if let Some(entry) = panel.integration {
                                nav.rgb_target(crate::studio::Target::for_card(
                                    entry,
                                    &panel.device,
                                    cx,
                                ));
                            } else {
                                nav.shared_rgb();
                            }
                        }
                    },
                ));
            banner(note).flex_wrap().child(controls)
        });
        let editing = self.aliases.editing();
        let tools = paintable && !editing;
        let status = status.when(self.light.is_shared && self.light.look.is_ours(), |bar| {
            bar.child(choices(
                &self.id("rgb-preview"),
                self.light.local_preview,
                &[
                    (false, t!("lights.live")),
                    (true, t!("lights.local_preview")),
                ],
                cx,
                |panel, local, _| panel.light.local_preview = local,
            ))
        });
        let stage = stage
            .child(status)
            .children(obstacle.map(warning))
            .children(shared);
        if !editing && let Some(target) = &self.light.map_preview {
            return stage.child(self.map_preview(target, width, cx));
        }
        let stage = stage
            .children(
                (!editing
                    && !self.light.look.is_ours()
                    && lights.is_some_and(|l| !l.single_colour)
                    && (self.light.element == Element::Keyboard
                        || lights.is_some_and(|l| {
                            (0..l.shape.spots().len()).any(|n| self.light.visible(n))
                        })))
                .then(|| {
                    row()
                        .gap_3()
                        .flex_wrap()
                        .child(button_with(
                            self.id("paint-start"),
                            Icon::Lamp,
                            t!("lights.start"),
                            true,
                            cx,
                            |panel, _| {
                                panel.light.erasing = false;
                                panel
                                    .light
                                    .change(|look| look.lighting.effect = Effect::Off);
                            },
                        ))
                        .child(hint(t!("lights.start_hint")))
                }),
            )
            .children(tools.then(|| self.paint_tools(has_keys && groups.is_none(), cx)));
        if self.light.element == Element::Keyboard {
            let press = if paintable && !self.aliases.editing() {
                Press::Drag
            } else {
                Press::Nothing
            };
            let board = self.board(width, press, None, |_| false, cx);
            let zones = groups.map_or_else(
                || self.light.loose_zones(),
                |s| (0..s.len()).filter(|&n| self.light.visible(n)).collect(),
            );
            let all_hidden = groups.is_some() && zones.is_empty();
            let controls = ((paintable || self.aliases.editing()) && !zones.is_empty())
                .then(|| self.zone_buttons(zones, groups, cx));
            return stage
                .child(board)
                .children(controls)
                .children(all_hidden.then(|| hint(t!("lights.outputs_off"))));
        }
        let spots = lights.map_or(&[][..], |lights| lights.shape.spots());
        if !spots.is_empty() && (0..spots.len()).all(|n| !self.light.visible(n)) {
            return stage
                .child(self.drawing(width, cx))
                .child(hint(t!("lights.outputs_off")));
        }
        if self.light.element == Element::Motherboard
            && let Some(map) = self.board_zones(spots.len(), width, paintable, cx)
        {
            let stage = stage.child(map);
            return stage.children(tools.then(|| self.led_detail(cx)).flatten());
        }
        if !paintable
            && !self.aliases.editing()
            && !self.aliases.has_custom()
            && !self.light.outputs.fusion
        {
            return stage.child(self.drawing(width, cx));
        }
        let many = (0..spots.len()).filter(|&n| self.light.visible(n)).count() > MOST_CAPTIONS;
        let hotspots = spots
            .iter()
            .enumerate()
            .filter(|(n, _)| self.light.visible(*n))
            .map(|(n, spot)| {
                let zone = zone_name(n, spot);
                let (x, y) = self.light.position(n, spot);
                let own = self.artwork.and_then(|artwork| artwork.zone(zone));
                let side = if let Some(own) = own.filter(|_| !many) {
                    own.side
                } else if many {
                    Side::Inside
                } else if n % 2 == 0 {
                    Side::Left
                } else {
                    Side::Right
                };
                Hotspot {
                    enabled: paintable || self.aliases.editing(),
                    target: n,
                    place: Place {
                        x: own.map_or(x, |own| own.x),
                        y: own.map_or(y, |own| own.y),
                        side,
                    },
                    label: self.zone_label(n, spot).into(),
                    value: self
                        .light
                        .look
                        .zones
                        .get(&(n as u16))
                        .filter(|_| paintable)
                        .map(|c| format!("#{:06X}", hex(*c)))
                        .unwrap_or_default()
                        .into(),
                    colour: self.light.frame.zones.get(n).copied(),
                }
            })
            .collect();
        let scene = stage::scene(
            &self.id("zone"),
            self.scene(width),
            hotspots,
            None,
            cx,
            |panel, zone, _| panel.pick_zone(zone),
        );
        stage
            .child(scene)
            .children(tools.then(|| self.led_detail(cx)).flatten())
    }

    fn map_preview(
        &self,
        target: &crate::studio::Target,
        width: f32,
        cx: &Context<Self>,
    ) -> gpui::Div {
        use crate::studio::figures;
        let layout = self.light.shared_layout();
        let Some((slot, model)) = figures::Models::connected(cx).isolate(layout, target) else {
            return warning(t!("lights.map_unavailable"));
        };
        // The card already has the published LED frame or the local draft.
        // Reuse it instead of starting another game, screen or audio reader.
        let mut keys = [[stage::UNLIT; 23]; 6];
        for placed in &self.light.board_keys {
            let key = placed.key;
            if let Some(color) = self.light.on_key(key)
                && let Some(cell) = keys
                    .get_mut(key.row as usize)
                    .and_then(|row| row.get_mut(key.x as usize))
            {
                *cell = color;
            }
        }
        let dots = self.light.spots(self.artwork);
        let colors = figures::Light::Published {
            dots: &dots,
            keys: &keys,
        };
        figures::detail(&model, layout, slot, colors, width)
            .relative()
            .child(self.rgb_visible.marker())
    }

    /// Diody klawiatury, które nie leżą pod żadnym klawiszem.
    fn zone_buttons(
        &self,
        zones: Vec<usize>,
        groups: Option<&[ngine_core::lights::Spot]>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let zones: Vec<_> = zones
            .into_iter()
            .map(|n| {
                let lit = self.light.frame.zones.get(n).copied();
                let colour = lit.unwrap_or(stage::UNLIT);
                tile_content(
                    self.id(format_args!("zone-{n}")),
                    row()
                        .gap_2()
                        .child(div().size(px(14.)).rounded_full().bg(rgb(hex(colour))))
                        .children(
                            groups
                                .map(|s| self.zone_label(n, &s[n]))
                                .or_else(|| self.loose_alias(n)),
                        ),
                    self.light.look.zones.contains_key(&(n as u16)),
                    cx,
                    move |panel, _| panel.pick_zone(n),
                )
            })
            .collect();
        let line = row()
            .relative()
            .child(self.rgb_visible.marker())
            .flex_wrap()
            .gap_2()
            .children(zones);
        labeled(
            if groups.is_some() {
                t!("lights.outputs")
            } else {
                t!("lights.loose")
            },
            line,
        )
    }

    fn paint_tools(&self, keys: bool, cx: &mut Context<Self>) -> gpui::Div {
        let brush = color_field(
            self.id("brush"),
            self.light.brush,
            self,
            cx,
            |panel, colour, _| {
                panel.light.brush = colour;
                panel.light.erasing = false;
            },
        );
        let mode = choices(
            &self.id("brush-mode"),
            self.light.erasing,
            &[(false, t!("lights.brush")), (true, t!("lights.eraser"))],
            cx,
            |panel, erasing, _| panel.light.erasing = erasing,
        );
        let sets: Vec<_> = groups()
            .into_iter()
            .filter(|_| keys)
            .enumerate()
            .map(|(n, (name, belongs))| {
                button(
                    self.id(format_args!("group-{n}")),
                    name,
                    true,
                    cx,
                    move |panel, _| {
                        panel.light.begin_stroke();
                        for placed in panel.light.board_keys.clone() {
                            if belongs(placed.key) {
                                panel.light.paint_key(placed.key);
                            }
                        }
                        panel.light.end_stroke();
                    },
                )
            })
            .collect();
        let look = &self.light.look;
        let clear = button(
            self.id("clear"),
            t!("lights.clear"),
            !look.keys.is_empty() || !look.zones.is_empty(),
            cx,
            |panel, _| {
                panel.light.clear();
            },
        );
        column()
            .gap_2()
            .child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .child(mode)
                    .child(brush)
                    .child(swatches(
                        &self.id("paint-palette"),
                        self.light.brush,
                        cx,
                        |panel, colour, _| {
                            panel.light.erasing = false;
                            panel.light.brush = colour;
                        },
                    )),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .children(sets)
                    .children((!keys).then(|| {
                        button(self.id("fill"), t!("lights.fill"), true, cx, |panel, _| {
                            panel.light.fill_visible()
                        })
                    }))
                    .child(button_with(
                        self.id("undo-paint"),
                        Icon::Undo,
                        t!("lights.undo"),
                        self.light.can_undo(),
                        cx,
                        |panel, _| panel.light.undo(),
                    ))
                    .child(clear),
            )
            .child(hint(if keys {
                t!("lights.paint_keys")
            } else {
                t!("lights.paint_zones")
            }))
    }

    /// Wspólny katalog efektów i opcje wybranego.
    fn effects(&self, cx: &mut Context<Self>) -> gpui::Div {
        let lights = self.light.lights.as_ref();
        let target = EffectTarget {
            element: self.light.element,
            single_colour: lights.is_some_and(|lights| lights.single_colour),
            still: lights.is_some_and(|lights| lights.still),
        };
        let look = &self.light.look.lighting;
        let id = self.id("effect");
        let editor = lighting::editor(
            &id,
            target,
            look,
            Some(self.width),
            self,
            cx,
            |panel, _, change| panel.light.change(|look| change(&mut look.lighting)),
        );
        let name = self
            .stored()
            .and_then(|stored| stored.own_name)
            .unwrap_or(&self.device.name);
        column()
            .gap_3()
            .child(lighting::target_label(name))
            .child(editor)
            .child(hint(t!("lights.saved")))
            .when(self.light.save_failed, |v| {
                v.child(warning(t!("lights.not_saved")))
            })
    }

    /// Ustawienia wskazanego miejsca, a pod nimi te, które dotyczą całości.
    fn inspector(
        &self,
        topic: Topic,
        controls: Controls,
        targets: &[Target],
        picked: Option<Target>,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let element = self.light.element;
        let (own, rest): (Controls, Controls) = controls
            .into_iter()
            .partition(|(setting, _)| Target::of(element, *setting).is_some());
        let own: Vec<_> = own
            .into_iter()
            .filter(|(setting, _)| Target::of(element, *setting) == picked)
            .map(|(setting, input)| self.control(setting, input, cx))
            .collect();
        let rest: Vec<_> = rest
            .into_iter()
            .map(|(setting, input)| self.control(setting, input, cx))
            .collect();
        if own.is_empty() && rest.is_empty() {
            return None;
        }
        // Światła pada działają tylko do wyłączenia i nie mają efektów.
        let onboard = topic == Topic::Lighting && !self.has_pad();
        let title = if onboard {
            t!("lights.onboard")
        } else if targets.is_empty() {
            topic.title()
        } else {
            t!("device.general")
        };
        let own = picked
            .filter(|_| !own.is_empty())
            .map(|target| card(target.label(self)).children(own));
        let only_onboard = onboard && !self.light.has_editor();
        let rest = (!rest.is_empty() || only_onboard).then(|| {
            card(title)
                .children(rest)
                .children(only_onboard.then(|| hint(t!("lights.onboard_only"))))
        });
        if stacked && self.width >= 860. && own.is_some() && rest.is_some() {
            return Some(
                div()
                    .flex()
                    .items_start()
                    .gap_4()
                    .children(own.map(|card| card.flex_1().min_w_0()))
                    .children(rest.map(|card| card.flex_1().min_w_0())),
            );
        }
        Some(column().gap_4().children(own).children(rest))
    }

    pub(super) fn control(
        &self,
        setting: Setting,
        input: &Input,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = self.id(format_args!("{setting:?}"));
        let label = match setting {
            Setting::Magnetic(_, field) => field.label(),
            Setting::Macro(_, part) => part.label(),
            // Resztę nazwy podaje tytuł ramki.
            Setting::Motor(motor) => motor.label().to_owned(),
            Setting::Stick(_, part) => part.label().to_owned(),
            Setting::Travel(_, part) => part.label().to_owned(),
            Setting::Trigger(_, part) => part.label().to_owned(),
            Setting::Key(_) | Setting::FnKey(_) | Setting::LayerKey(..) => {
                t!("device.key_action").to_owned()
            }
            Setting::Button(_) if self.light.element == Element::Mouse => {
                t!("device.key_action").to_owned()
            }
            _ => self.setting_label(setting),
        };
        match input {
            Input::Toggle(on) => {
                let on = *on;
                switch(id, label, "", on, cx, move |panel, _| {
                    panel.change(setting, Value::Toggle(!on));
                })
            }
            Input::Choice { selected, options } if options.len() <= MOST_TILES => {
                let options: Vec<_> = options.iter().map(|o| (o.value, o.label)).collect();
                let pick = tiles(&id, *selected, &options, cx, move |panel, value, _| {
                    panel.change(setting, Value::Number(value));
                });
                labeled(label, pick).into_any_element()
            }
            Input::Choice { options, .. } => {
                let values: Vec<_> = options.iter().map(|option| option.value).collect();
                select(
                    id,
                    label,
                    shown(input),
                    options.iter().map(|option| option.label.into()).collect(),
                    self,
                    cx,
                    move |panel, index, _| {
                        panel.change(setting, Value::Number(values[index]));
                    },
                )
            }
            Input::Range {
                value,
                min,
                max,
                step,
                unit,
            } => {
                let (min, step) = (*min, *step);
                let steps = (*max - min) / step;
                let position = ((*value - min) / step) as f32 / steps.max(1) as f32;
                slider(
                    id,
                    label,
                    position,
                    unit.format(*value),
                    ACCENT,
                    self,
                    cx,
                    move |panel, position, _| {
                        let chosen = (position.clamp(0., 1.) * steps as f32).round() as u32;
                        panel.change(setting, Value::Number(min + chosen * step));
                    },
                )
            }
            Input::Colour(colour) => {
                let field = color_field(id, *colour, self, cx, move |panel, colour, _| {
                    panel.change(setting, Value::Colour(colour));
                });
                labeled(label, field).into_any_element()
            }
        }
    }

    /// Nazwa poza kartą, na której widać, czego dotyczy samo „A” albo „1 kHz”.
    fn full_label(&self, setting: Setting) -> String {
        let label = self.setting_label(setting);
        match setting {
            Setting::Key(_) => format!("{} {label}", t!("device.pick_key")),
            Setting::EqualiserBand(_) => format!("{} {label}", setting.topic().title()),
            _ => label,
        }
    }

    /// Lista czeka na zapis bieżących zmian, tak jak wybór profilu. Strona Audio
    /// pokazuje tylko korektor, a wczytanie zmieniłoby też resztę.
    fn earlier_settings(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let is_part = matches!(self.range, super::Range::Only(_));
        if self.earlier.is_empty() || self.busy() || self.is_changed() || is_part {
            return None;
        }
        let points = self.earlier.iter().map(|point| {
            let names = point.changed.iter().map(|own| self.full_label(*own));
            let when = format!("{}: ", ago(point.at));
            brief(when, names, NAMED_CHANGES, LINE_ROOM).into()
        });
        let list = select(
            self.id("earlier"),
            "",
            t!("device.earlier"),
            points.collect(),
            self,
            cx,
            |panel, index, _| panel.load_earlier(index),
        );
        Some(div().flex_none().child(list).into_any_element())
    }

    /// Pasek zapisu wygląda tak samo dla każdej marki. Różni się tylko opisem
    /// trwałości, bo ten zależy od urządzenia.
    fn save_bar(&self, topic: Option<Topic>, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let stored = self.stored()?;
        let changed = self.is_changed();
        if self.review.is_some() || stored.is_empty() || (topic.is_none() && !changed) {
            return None;
        }
        let (save, storage, done) = match self.edited()?.storage {
            Storage::Device => (t!("device.save"), t!("device.stored"), t!("device.saved")),
            Storage::UntilReconnected => (
                t!("device.apply"),
                t!("device.temporary"),
                t!("device.applied"),
            ),
        };
        let direction = if matches!(stored.origin, Origin::Device) && stored.not_reported.is_empty()
        {
            t!("scope.both")
        } else {
            t!("scope.write")
        };
        let mut notes = column()
            .gap_2()
            .min_w_0()
            .child(hint(format!("{direction} · {storage}")));
        let uncertain = &stored.maybe_forgotten;
        if !uncertain.is_empty() {
            notes = notes.child(hint(t!("device.maybe_forgotten", labels(self, uncertain))));
        }
        // Brak odczytu to cecha modelu, a nie kłopot, więc nie jest ostrzeżeniem.
        match self.origin() {
            Some(Origin::Assumed) => notes = notes.child(hint(t!("device.assumed"))),
            Some(Origin::Remembered) => notes = notes.child(hint(t!("device.remembered"))),
            _ => {}
        }
        let silent: Vec<_> = stored
            .not_reported
            .iter()
            .copied()
            .filter(|setting| {
                Some(self.range.tab_topic(self.device.kind, setting.topic())) == topic
            })
            .collect();
        if !silent.is_empty() {
            notes = notes.child(hint(t!("device.not_reported", labels(self, &silent))));
        }
        if let Some(notice) = stored.notice {
            notes = notes.child(warning(notice));
        }
        if let Some(operation) = self.operation {
            notes = notes.child(hint(operation).text_color(rgb(TEXT)));
        } else if changed {
            notes = notes.child(hint(t!("device.pending")).text_color(rgb(ACCENT)));
        } else if let Some(outcome) = self.draft.as_ref().and_then(|draft| draft.outcome) {
            notes = notes.child(match outcome {
                Outcome::Saved => hint(done).text_color(rgb(GOOD)),
                Outcome::Sent => warning(t!("device.sent")),
                Outcome::Matched => hint(t!("device.matched")).text_color(rgb(GOOD)),
            });
        }
        if !changed && stored.unsaved {
            notes = notes.child(warning(t!("device.unsaved")));
        }
        if let Some((draft, skipped)) = self.draft.as_ref().and_then(|d| Some((d, d.restored?))) {
            // Zmiany mogą leżeć na innych zakładkach, więc lista jest w pasku.
            if changed {
                let changes = draft.edited.changed_from(&draft.stored);
                let names = changes.iter().map(|own| self.full_label(*own));
                let text = t!("device.restore_loaded", listed(names, LISTED_CHANGES));
                notes = notes.child(hint(text).text_color(rgb(TEXT)));
            }
            if skipped > 0 {
                notes = notes.child(warning(t!("device.restore_skipped", skipped)));
            }
        }
        let mut actions = row()
            .flex_none()
            .ml_auto()
            .gap_2()
            .flex_wrap()
            .children(self.earlier_settings(cx));
        if stored.can_restore_factory && !changed {
            let label = if self.confirming_reset {
                t!("device.factory_confirm")
            } else {
                t!("device.factory")
            };
            let reset = button(
                "factory-device",
                label,
                !self.busy(),
                cx,
                Self::restore_factory,
            );
            actions = actions.child(reset);
        }
        if changed {
            actions = actions.child(button(
                "undo-device",
                t!("device.undo"),
                !self.busy(),
                cx,
                Self::undo,
            ));
        }
        if changed || stored.unsaved {
            actions = actions.child(if self.busy() {
                button_with("save-device", Icon::Save, save, false, cx, Self::save)
            } else {
                primary("save-device", Icon::Save, save, cx, Self::save)
            });
        }
        Some(
            panel_box().child(
                row()
                    .flex_wrap()
                    .gap_4()
                    .child(notes.flex_1().flex_basis(px(NOTES)))
                    .child(actions),
            ),
        )
    }
}

/// Rodzaje, dla których scena opisuje części i strefy, muszą mieć rysunek.
#[cfg(test)]
pub(super) fn elements() -> impl Iterator<Item = Element> {
    crate::DeviceKind::ALL
        .into_iter()
        .map(crate::DeviceKind::art)
}

#[cfg(test)]
mod matrix_tests {
    use super::*;
    #[test]
    fn colours_can_be_selected_alone_or_alongside_a_binding() {
        let red = Input::Colour(Rgb(255, 0, 0));
        let positions = matrix_positions(&vec![(Setting::MatrixColour(8, 21), &red)]);
        assert_eq!(positions, [((8, 21), "8,21 · #FF0000".to_string())]);
        let binding = Input::Toggle(true);
        assert_eq!(
            matrix_positions(&vec![
                (Setting::MatrixKey(0, 8, 21), &binding),
                (Setting::MatrixColour(8, 21), &red)
            ])
            .len(),
            1
        );
        let mut settings = (0..9)
            .flat_map(|r| (0..22).map(move |c| Setting::MatrixColour(r, c)))
            .collect::<Vec<_>>();
        settings.push(Setting::Speed);
        assert_eq!(
            grouped_labels(&settings, |_| "speed".into()),
            "speed, RGB × 198"
        );
    }
}
