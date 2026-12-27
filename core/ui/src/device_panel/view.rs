//! Układ strony urządzenia: nagłówek, zakładki, rysunek, inspektor i zapis.

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    canvas, div, prelude::*, px, rgb,
};
use ngine_core::{
    config::{Effect, Rgb},
    device::{
        Input, LightZone, MouseButton, Origin, Setting, Settings, SnapPair, Storage, Topic, Value,
    },
    fans::{self, FanControl},
    keys::Key,
    layout::Element,
    lights::Shape,
    t,
};

use super::{
    LISTED_CHANGES, Panel, Tab, Task,
    light::{Source, zone_name},
    restore::{ago, brief, listed},
};
mod board_zones;
use crate::{
    lighting::{self, Target as EffectTarget},
    stage::{self, Cap, Hotspot, Part, Place, Placed, Press, Scene, Side},
    widgets::*,
};

/// Powyżej tylu pozycji kafelki zastępuje rozwijana lista.
const MOST_TILES: usize = 6;
const PROFILE_NAMES: [&str; 8] = ["1", "2", "3", "4", "5", "6", "7", "8"];
const INSPECTOR: f32 = 300.;
const GAP: f32 = 16.;
/// Obramowanie i margines `panel_box` po obu stronach.
const BOX: f32 = 38.;
/// Tyle stref mieści się z podpisami po bokach rysunku.
const MOST_CAPTIONS: usize = 8;
/// Tyle nazw rozróżnia punkty przywracania na liście i tyle znaków mieści jej wiersz.
const NAMED_CHANGES: usize = 3;
const LINE_ROOM: usize = 64;
/// W węższej kolumnie opis obok przycisków paska byłby nieczytelny.
const NOTES: f32 = 300.;
/// Mniejsza lista klawiszy to wybrane klawisze, a nie układ klawiatury.
const WHOLE_BOARD: usize = 55;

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
            Setting::Key(code) | Setting::FnKey(code) => Self::Key(code),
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
        Topic::Lighting => Icon::Lamp,
        Topic::GameMode => Icon::Gamepad,
        Topic::Keys | Topic::FnKeys => Icon::Keyboard,
        Topic::Buttons => Icon::Buttons,
        Topic::Sound => Icon::Volume,
        Topic::Equaliser => Icon::Curve,
        Topic::Screen => Icon::Screen,
        Topic::Power => Icon::Battery,
    }
}

type Controls<'a> = Vec<(Setting, &'a Input)>;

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
    let names: Vec<_> = settings
        .iter()
        .map(|setting| panel.setting_label(*setting))
        .collect();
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
        // Bez pierwszego odczytu nie wiemy jeszcze, czy domyślną zakładką
        // będzie podświetlenie, ustawienia myszy czy np. korektor.
        let waiting = self.busy && self.stored().is_none() && !self.light.has_editor();
        let current = if waiting { None } else { self.current_tab() };
        let tabs = self.tabs();
        let bar = (tabs.len() > 1)
            .then_some(current)
            .flatten()
            .map(|tab| tab_bar(&tabs, tab, cx, Self::open_tab));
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
                .children(self.editors.get(n).map(|editor| editor.view.clone()))
                .into_any_element(),
            Some(Tab::Topic(topic)) => {
                let content = self.topic(topic, cx);
                if self.preview.is_some() {
                    preview_only(content).into_any_element()
                } else {
                    content.into_any_element()
                }
            }
            None if waiting => panel_box()
                .min_h(px(300.))
                .items_center()
                .justify_center()
                .child(hint(t!("device.busy")))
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
                        true,
                        cx,
                        move |panel, cx| {
                            crate::sound::open_equaliser(&panel.device.instance, &nav, cx);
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
        let battery = stored.and_then(|stored| stored.battery_percent);
        let about: Vec<_> = [
            Some(self.device.kind.label().to_owned()),
            (!self.device.note.is_empty()).then(|| self.device.note.clone()),
            battery.map(|percent| t!("device.battery", percent)),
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
        let status = if self.preview.is_some() {
            Some(t!("device.refreshing"))
        } else if self.busy && stored.is_some() {
            Some(t!("device.busy"))
        } else {
            None
        };
        let refresh = self.device.connection.is_some().then(|| {
            icon_button(
                "refresh-device",
                Icon::Refresh,
                t!("device.reload"),
                !self.busy,
                cx,
                Self::read,
            )
        });
        row()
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
                            .id("device-preview")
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
                            .child(hint(about.join(" · ")).truncate()),
                    ),
            )
            .child(
                row()
                    .flex_none()
                    .gap_3()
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
                if panel.is_changed() {
                    return;
                }
                panel.talk(Task::Profile(number), None, cx, move |connection| {
                    connection.select_profile_from(&shown, number)
                });
            },
        );
        let selector = row().gap_2().child(hint(t!("device.profile"))).child(pick);
        Some(if self.busy {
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
            !self.busy,
            cx,
            Self::restore_previous,
        )
    }

    /// Udany odczyt nie zawsze dowodzi, że urządzenie ma komplet ustawień.
    /// W trakcie zapisu oferta dotyczy dopiero jego wyniku.
    fn restore_offer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let draft = self.draft.as_ref().filter(|_| !self.busy)?;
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
            !self.busy && !self.rescanned && warning.applies(&self.device, self.draft.as_ref())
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
            let banner = banner(error.message()).when(sure, |this| this.flex_wrap().gap_y_2());
            return Some(banner.child(actions).into_any_element());
        }
        if let Some(offer) = self.restore_offer(cx) {
            return Some(offer);
        }
        // Opis pod nazwą mówi dokładniej, np. że światła dopiero się łączą.
        let silent = self.device.connection.is_none()
            && self.device.lights.is_none()
            && self.digital.is_none();
        if silent && self.device.note.is_empty() {
            return Some(
                panel_box()
                    .child(hint(t!("device.unsupported")))
                    .into_any_element(),
            );
        }
        let stored = self.stored()?;
        let only_battery =
            stored.is_empty() && stored.battery_percent.is_some() && stored.details.is_empty();
        (only_battery && !self.light.has_editor()).then(|| {
            panel_box()
                .child(hint(t!("device.battery_only")))
                .into_any_element()
        })
    }

    fn topic(&self, topic: Topic, cx: &mut Context<Self>) -> gpui::Div {
        let empty = Settings::new(Storage::Device, Origin::Device);
        let draft = self.edited().unwrap_or(&empty);
        let topics = draft.topics();
        // Warstwa z Fn ma własny temat, ale tę samą zakładkę.
        let has_plain = topics.iter().any(|(other, _)| *other == Topic::Keys);
        let has_fn = topics.iter().any(|(other, _)| *other == Topic::FnKeys);
        let wanted = if topic == Topic::Keys && has_fn && (self.fn_layer || !has_plain) {
            Topic::FnKeys
        } else {
            topic
        };
        let response = (topic == Topic::Sensitivity
            && self.range.tab_topic(self.device.kind, Topic::Response) == topic)
            .then(|| topics.iter().find(|(t, _)| *t == Topic::Response))
            .flatten()
            .map(|(_, inputs)| {
                card(Topic::Response.title()).children(
                    inputs
                        .iter()
                        .map(|(setting, input)| self.control(*setting, input, cx)),
                )
            });
        let controls: Controls = topics
            .into_iter()
            .find(|(other, _)| *other == wanted)
            .map(|(_, controls)| controls)
            .unwrap_or_default();
        // Edytor marki pokazuje to samo miejsce dokładniej niż rysunek.
        if !matches!(topic, Topic::Sensitivity | Topic::Buttons) && !self.joined(topic).is_empty() {
            let controls = controls.into_iter();
            return card(topic.title())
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
        let stage = panel_box().overflow_hidden().children(layers);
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
                if let Some(travel) = self.travel(draft, cx) {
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
                return self.board(width, Press::Nothing, |code| on.contains(&code), cx);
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

    fn scene(&self, width: f32) -> Scene {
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
            return self.board(width, Press::Nothing, |_| false, cx);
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

    /// Klawisze, które ma ten model. Bez opisu diod i klawiszy zostaje pełny układ.
    fn board_keys(&self) -> Vec<Placed> {
        let size = self.light.board();
        match self.light.lights.as_ref().map(|lights| &lights.shape) {
            Some(Shape::Keys { full }) => {
                return stage::drawn(|key| *full || !key.is_numpad());
            }
            Some(Shape::Board { spots, .. }) if spots.iter().any(|spot| spot.key.is_some()) => {
                return stage::mapped(size, spots);
            }
            // Mała klawiatura kończy się w połowie bloku nawigacji.
            Some(Shape::Board { .. }) => {
                return stage::drawn(|key| {
                    key.x + key.width / 2. <= size.columns + 0.3 && key.row >= size.first_row
                });
            }
            _ => {}
        }
        let listed: Vec<u8> = self
            .edited()
            .into_iter()
            .fold(Vec::new(), |mut all, draft| {
                for (_, controls) in draft.topics() {
                    all.extend(controls.iter().filter_map(|(setting, _)| match setting {
                        Setting::Key(code) => Some(*code),
                        _ => None,
                    }));
                }
                all
            });
        let is_whole = listed.len() >= WHOLE_BOARD;
        stage::drawn(|key| !is_whole || listed.contains(&key.hid))
    }

    fn board(
        &self,
        available: f32,
        press: Press,
        selected: impl Fn(u8) -> bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let keys = self.board_keys();
        let own = self
            .edited()
            .and_then(|draft| draft.colour(Setting::Colour(1)));
        let changed: Vec<u8> = self
            .draft
            .iter()
            .flat_map(|draft| draft.edited.changed_from(&draft.stored))
            .filter_map(|setting| match setting {
                Setting::Key(code) if !self.fn_layer => Some(code),
                Setting::FnKey(code) if self.fn_layer => Some(code),
                _ => None,
            })
            .collect();
        let cap = |key: &Key| Cap {
            enabled: true,
            light: self.light.on_key(key).or(own).unwrap_or(stage::UNLIT),
            selected: selected(key.hid),
            marked: if press == Press::Drag {
                self.light.is_painted(key) && self.light.board_groups().is_none()
            } else {
                changed.contains(&key.hid)
            },
        };
        let board = |width| {
            stage::keyboard(
                &self.id("key"),
                Some(width),
                &keys,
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
        };
        let case = self.artwork.and_then(|art| Some((art, art.key_block()?)));
        match case {
            Some((artwork, block)) => {
                let scene = self.scene(available);
                stage::cased(artwork, block, &scene, &keys, board)
            }
            None => stage::framed(available, &keys, board),
        }
    }

    fn key_stage(
        &self,
        controls: &Controls,
        picked: Option<Target>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drawn: Vec<u8> = self.board_keys().iter().map(|key| key.key.hid).collect();
        let hidden: Vec<_> = controls
            .iter()
            .filter_map(|(setting, _)| match setting {
                Setting::Key(code) | Setting::FnKey(code) if !drawn.contains(code) => Some((
                    Some(Target::Key(*code)),
                    ngine_core::device::key_name(*code),
                )),
                _ => None,
            })
            .collect();
        let board = self.board(
            width,
            Press::Pick,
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
            labeled(t!("device.other_keys"), list)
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
        let lights = self.light.lights.as_ref();
        let groups = self.light.board_groups();
        let paintable =
            self.light.look.is_ours() && lights.is_some_and(|lights| !lights.single_colour);
        let shared = self.light.is_shared.then(|| {
            banner(t!("lights.shared")).child(button(
                self.id("shared"),
                t!("studio.title"),
                true,
                cx,
                |_, cx| {
                    if let Some(nav) = cx.try_global::<crate::Navigation>() {
                        nav.shared_rgb();
                    }
                },
            ))
        });
        let editing = self.aliases.editing();
        let tools = paintable && !editing;
        let stage = stage
            .child(status)
            .children(shared)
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
            .children(tools.then(|| {
                self.paint_tools(
                    self.light.element == Element::Keyboard && groups.is_none(),
                    cx,
                )
            }));
        if self.light.element == Element::Keyboard {
            let press = if paintable && !self.aliases.editing() {
                Press::Drag
            } else {
                Press::Nothing
            };
            let board = self.board(width, press, |_| false, cx);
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
        let line = row().flex_wrap().gap_2().children(zones);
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
                        for placed in panel.board_keys() {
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
        let gallery = lighting::gallery(
            &id,
            target,
            look,
            &self.light.samples,
            cx,
            |panel: &mut Self, effect, _| {
                panel.light.change(|look| look.lighting.effect = effect);
            },
        );
        let options = lighting::options(
            &id,
            target,
            look,
            self,
            cx,
            std::rc::Rc::new(
                |panel: &mut Self, _: &mut Context<Self>, change: lighting::Change<'_>| {
                    panel.light.change(|look| change(&mut look.lighting));
                },
            ),
        );
        let failed = self.light.save_failed;
        let beside = self.width >= 860.;
        let options = (!options.is_empty())
            .then(|| card(t!("lights.options")).children(options))
            .map(|card| {
                if beside {
                    card.flex_none().w(px(INSPECTOR))
                } else {
                    card
                }
            });
        let gallery = card(t!("lights.effect"))
            .child(gallery)
            .child(hint(t!("lights.saved")))
            .children(failed.then(|| warning(t!("lights.not_saved"))));
        if beside {
            div()
                .flex()
                .items_start()
                .gap_4()
                .child(gallery.flex_1().min_w_0())
                .children(options)
        } else {
            column().gap_4().child(gallery).children(options)
        }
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
        let onboard = topic == Topic::Lighting;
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

    fn control(&self, setting: Setting, input: &Input, cx: &mut Context<Self>) -> AnyElement {
        let id = self.id(format_args!("{setting:?}"));
        let label = match setting {
            Setting::Key(_) | Setting::FnKey(_) => t!("device.key_action").to_owned(),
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
        if self.earlier.is_empty() || self.busy || self.is_changed() || is_part {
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
        if stored.is_empty() || (topic.is_none() && !changed) {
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
        if self.draft.as_ref().is_some_and(|draft| draft.just_saved) {
            notes = notes.child(hint(done).text_color(rgb(GOOD)));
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
        if stored.can_restore_factory {
            let label = if self.confirming_reset {
                t!("device.factory_confirm")
            } else {
                t!("device.factory")
            };
            let reset = button(
                "factory-device",
                label,
                !self.busy,
                cx,
                Self::restore_factory,
            );
            actions = actions.child(reset);
        }
        if changed {
            actions = actions.child(button(
                "undo-device",
                t!("device.undo"),
                !self.busy,
                cx,
                Self::undo,
            ));
        }
        if (changed || stored.unsaved) && !self.busy {
            actions = actions.child(primary("save-device", Icon::Save, save, cx, Self::save));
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
