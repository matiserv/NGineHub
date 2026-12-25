//! Jeden panel ustawień dla wszystkich marek. Integracja podaje listę
//! urządzeń, a wygląd, zapis, cofanie zmian i komunikaty należą do panelu.

use std::sync::Arc;

use gpui::{AnyElement, AnyView, App, Context, Entity, IntoElement, Render, Window, prelude::*};
use ngine_core::{
    device::{Connection, Error, Input, Origin, Setting, Settings, Storage, Topic, Value},
    t,
};

use crate::{
    DeviceKind, Integration, field::FieldEditor, icons::Icon, selected_device, widgets::*,
};

/// Powyżej tylu pozycji kafelki zastępuje rozwijana lista.
const MOST_TILES: usize = 6;
const PROFILE_NAMES: [&str; 8] = ["1", "2", "3", "4", "5", "6", "7", "8"];

pub struct Device {
    pub kind: DeviceKind,
    pub name: String,
    pub instance: String,
    /// Brak połączenia oznacza model rozpoznany, ale bez znanego protokołu.
    pub connection: Option<Arc<dyn Connection>>,
}

impl Device {
    fn matches(&self, kind: Option<DeviceKind>, instance: Option<&str>) -> bool {
        kind.is_none_or(|kind| kind == self.kind)
            && instance.is_none_or(|instance| instance == self.instance)
    }
}

/// `devices` wylicza podłączony sprzęt bez otwierania go.
pub fn mount(
    integration: &'static Integration,
    devices: fn() -> Vec<Device>,
    category: Option<&str>,
    cx: &mut App,
) -> AnyView {
    mount_with(integration, devices, category, Vec::new(), cx)
}

/// `editors` to rozbudowane edytory marki, na przykład korektor albo ekran.
/// Stoją pod wspólnymi ustawieniami, w tej samej ramce strony.
pub fn mount_with(
    integration: &'static Integration,
    devices: fn() -> Vec<Device>,
    category: Option<&str>,
    editors: Vec<AnyView>,
    cx: &mut App,
) -> AnyView {
    let kind = category.and_then(DeviceKind::from_id);
    let instance = selected_device(cx).map(str::to_owned);
    cx.new(|cx| {
        cx.observe_global::<crate::host::Refresh>(Page::reload)
            .detach();
        let mut page = Page {
            integration,
            devices,
            kind,
            instance,
            panels: Vec::new(),
            editors,
        };
        page.reload(cx);
        page
    })
    .into()
}

/// Same karty ustawień, do wstawienia w istniejącą stronę marki. `None`, gdy
/// nie ma czego ustawiać.
pub fn embed(devices: Vec<Device>, category: Option<&str>, cx: &mut App) -> Option<AnyView> {
    let kind = category.and_then(DeviceKind::from_id);
    let instance = selected_device(cx).map(str::to_owned);
    let panels: Vec<_> = devices
        .into_iter()
        .filter(|device| device.matches(kind, instance.as_deref()))
        .map(|device| cx.new(|cx| Panel::new(device, cx)))
        .collect();
    (!panels.is_empty()).then(|| cx.new(|_| Embedded(panels)).into())
}

/// Edytor marki zapisał coś w urządzeniu, więc karty muszą odczytać je od nowa.
pub fn reload(cx: &mut App) {
    cx.set_global(crate::host::Refresh);
}

struct Embedded(Vec<Entity<Panel>>);

impl Render for Embedded {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        column().gap_4().children(self.0.iter().cloned())
    }
}

struct Page {
    integration: &'static Integration,
    devices: fn() -> Vec<Device>,
    kind: Option<DeviceKind>,
    instance: Option<String>,
    panels: Vec<Entity<Panel>>,
    editors: Vec<AnyView>,
}

impl Page {
    fn reload(&mut self, cx: &mut Context<Self>) {
        let devices = (self.devices)();
        self.panels = devices
            .into_iter()
            .filter(|device| device.matches(self.kind, self.instance.as_deref()))
            .map(|device| cx.new(|cx| Panel::new(device, cx)))
            .collect();
        cx.notify();
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.kind.map_or(self.integration.name, DeviceKind::label);
        let head = heading(title, (self.integration.description)()).child(button_with(
            "refresh-devices",
            Icon::Undo,
            t!("hub.rgb.refresh"),
            true,
            cx,
            Self::reload,
        ));
        let missing = self
            .panels
            .is_empty()
            .then(|| panel_box().child(hint(t!("device.missing", self.integration.vendor))));
        let content = panel_page()
            .child(head)
            .children(missing)
            .children(self.panels.iter().cloned())
            .children(self.editors.iter().cloned());
        device_page(self.integration.id, content)
    }
}

/// Stan rozmowy z urządzeniem. Kopia robocza istnieje tylko po udanym odczycie.
enum State {
    RecognisedOnly,
    Busy,
    Failed(Error),
    Ready(Box<Draft>),
}

struct Draft {
    stored: Settings,
    edited: Settings,
    just_saved: bool,
}

struct Panel {
    device: Device,
    state: State,
    /// Klawisz wybrany do zmiany, osobno dla warstwy zwykłej i z Fn.
    picked_keys: Vec<(Topic, Setting)>,
    confirming_reset: bool,
    controls: Controls<Self>,
}

impl std::ops::Deref for Panel {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}

impl std::ops::DerefMut for Panel {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

impl Panel {
    fn new(device: Device, cx: &mut Context<Self>) -> Self {
        let mut panel = Self {
            device,
            state: State::RecognisedOnly,
            picked_keys: Vec::new(),
            confirming_reset: false,
            controls: Controls::new(cx),
        };
        panel.read(cx);
        panel
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.talk(false, cx, |connection| connection.read());
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let State::Ready(draft) = &self.state else {
            return;
        };
        let (before, after) = (draft.stored.clone(), draft.edited.clone());
        self.talk(true, cx, move |connection| {
            connection.write(&before, &after)
        });
    }

    /// Transmisja HID może trwać długo, więc nigdy nie blokuje okna.
    fn talk(
        &mut self,
        saving: bool,
        cx: &mut Context<Self>,
        request: impl FnOnce(&dyn Connection) -> Result<Settings, Error> + Send + 'static,
    ) {
        let Some(connection) = self.device.connection.clone() else {
            return;
        };
        self.state = State::Busy;
        self.confirming_reset = false;
        self.controls.menu = None;
        self.controls.dragging = None;
        cx.spawn(async move |panel, cx| {
            let result = cx
                .background_spawn(async move { request(connection.as_ref()) })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                panel.state = match result {
                    Ok(stored) => State::Ready(Box::new(Draft {
                        edited: stored.clone(),
                        stored,
                        just_saved: saving,
                    })),
                    Err(error) => State::Failed(error),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn change(&mut self, setting: Setting, value: Value) {
        if let State::Ready(draft) = &mut self.state
            && draft.edited.set(setting, value)
        {
            if let Some(connection) = &self.device.connection {
                draft.edited = connection.reshape(setting, draft.edited.clone());
            }
            draft.just_saved = false;
        }
    }

    /// Pierwsze kliknięcie tylko pyta, bo utraconych ustawień nie da się cofnąć.
    fn restore_factory(&mut self, cx: &mut Context<Self>) {
        if self.confirming_reset {
            self.talk(true, cx, |connection| connection.restore_factory());
        } else {
            self.confirming_reset = true;
        }
    }

    fn undo(&mut self) {
        if let State::Ready(draft) = &mut self.state {
            draft.edited = draft.stored.clone();
        }
    }

    fn header(&self) -> gpui::Div {
        let (own_name, battery) = match &self.state {
            State::Ready(draft) => (draft.stored.own_name, draft.stored.battery_percent),
            _ => (None, None),
        };
        card_with(
            own_name.map_or_else(|| self.device.name.clone(), str::to_owned),
            hint(battery.map_or(String::new(), |percent| t!("device.battery", percent))),
        )
    }

    /// Mysz i klawiatura za jednym odbiornikiem mają ten sam egzemplarz USB.
    fn id(&self, part: String) -> String {
        format!("{}-{:?}-{part}", self.device.instance, self.device.kind)
    }

    fn control(&self, setting: Setting, input: &Input, cx: &mut Context<Self>) -> AnyElement {
        let id = self.id(format!("{setting:?}"));
        let label = match setting {
            Setting::Key(_) | Setting::FnKey(_) => t!("device.key_action").to_owned(),
            _ => setting.label(),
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
            Input::Choice { selected, options } => {
                let current = options.iter().find(|option| option.value == *selected);
                let values: Vec<_> = options.iter().map(|option| option.value).collect();
                select(
                    id,
                    label,
                    current.map_or("", |option| option.label),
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

    fn cards(&self, draft: &Draft, cx: &mut Context<Self>) -> Vec<gpui::Div> {
        draft
            .edited
            .topics()
            .into_iter()
            .map(|(topic, controls)| {
                let card = card(topic.title());
                if matches!(topic, Topic::Keys | Topic::FnKeys) {
                    return card.child(self.key_picker(topic, &controls, cx));
                }
                card.children(
                    controls
                        .into_iter()
                        .map(|(setting, input)| self.control(setting, input, cx))
                        .collect::<Vec<_>>(),
                )
            })
            .collect()
    }

    /// Dziesiątki klawiszy zajęłyby całą stronę, więc zmieniamy je po jednym.
    fn key_picker(
        &self,
        topic: Topic,
        keys: &[(Setting, &Input)],
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let picked = self.picked_keys.iter().find(|(other, _)| *other == topic);
        let index = picked
            .and_then(|(_, picked)| keys.iter().position(|(key, _)| key == picked))
            .unwrap_or(0);
        let (setting, input) = keys[index];
        let settings: Vec<_> = keys.iter().map(|(setting, _)| *setting).collect();
        let names: Vec<_> = keys.iter().map(|(key, _)| key.label().into()).collect();
        let key = select(
            self.id(format!("{topic:?}")),
            t!("device.pick_key"),
            setting.label(),
            names,
            self,
            cx,
            move |panel, index, _| {
                panel.picked_keys.retain(|(other, _)| *other != topic);
                panel.picked_keys.push((topic, settings[index]));
            },
        );
        column()
            .gap_3()
            .child(key)
            .child(self.control(setting, input, cx))
    }

    /// Zmiana profilu wczytuje inne ustawienia, więc czeka na zapis bieżących.
    fn profiles(&self, draft: &Draft, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let profiles = draft.stored.profiles?;
        if draft.edited != draft.stored {
            return None;
        }
        let numbers: Vec<_> = (1..=profiles.count).zip(PROFILE_NAMES).collect();
        let id = self.id("profile".into());
        let pick = tiles(&id, profiles.active, &numbers, cx, |panel, number, cx| {
            panel.talk(false, cx, move |connection| {
                connection.select_profile(number)
            });
        });
        Some(panel_box().child(labeled(t!("device.profile"), pick)))
    }

    /// Pasek zapisu wygląda tak samo dla każdej marki. Różni się tylko opisem
    /// trwałości, bo ten zależy od urządzenia.
    fn save_bar(&self, draft: &Draft, cx: &mut Context<Self>) -> gpui::Div {
        let (save, storage, done) = match draft.edited.storage {
            Storage::Device => (t!("device.save"), t!("device.stored"), t!("device.saved")),
            Storage::UntilReconnected => (
                t!("device.apply"),
                t!("device.temporary"),
                t!("device.applied"),
            ),
        };
        let mut bar = panel_box().child(hint(storage));
        let uncertain = &draft.stored.maybe_forgotten;
        if !uncertain.is_empty() {
            bar = bar.child(hint(t!("device.maybe_forgotten", labels(uncertain))));
        }
        if draft.stored.origin == Origin::Assumed {
            bar = bar.child(warning(t!("device.assumed")));
        }
        let silent = &draft.stored.not_reported;
        if !silent.is_empty() {
            bar = bar.child(warning(t!("device.not_reported", labels(silent))));
        }
        if let Some(notice) = draft.stored.notice {
            bar = bar.child(warning(notice));
        }
        if draft.just_saved {
            bar = bar.child(hint(done).text_color(gpui::rgb(GOOD)));
        }
        let mut actions = row().gap_2().flex_wrap();
        let changed = draft.edited != draft.stored;
        if !changed && draft.stored.unsaved {
            bar = bar.child(warning(t!("device.unsaved")));
        }
        if changed || draft.stored.unsaved {
            actions = actions.child(primary("save-device", Icon::Save, save, cx, Self::save));
        }
        if changed {
            actions = actions.child(button(
                "undo-device",
                t!("device.undo"),
                true,
                cx,
                |panel, _| {
                    panel.undo();
                },
            ));
        }
        actions = actions.child(self.reload_button(cx));
        if draft.stored.can_restore_factory {
            let label = if self.confirming_reset {
                t!("device.factory_confirm")
            } else {
                t!("device.factory")
            };
            let reset = button("factory-device", label, true, cx, Self::restore_factory);
            actions = actions.child(reset);
        }
        bar.child(actions)
    }

    fn reload_button(&self, cx: &mut Context<Self>) -> AnyElement {
        button("reload-device", t!("device.reload"), true, cx, Self::read)
    }
}

fn labels(settings: &[Setting]) -> String {
    let names: Vec<_> = settings.iter().map(|setting| setting.label()).collect();
    names.join(", ")
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = self.header();
        let page = column().gap_4();
        let page = match &self.state {
            State::RecognisedOnly => page.child(header.child(hint(t!("device.unsupported")))),
            State::Busy => page.child(header.child(hint(t!("device.busy")))),
            State::Failed(error) => page.child(
                header
                    .child(warning(error.message()))
                    .child(row().child(self.reload_button(cx))),
            ),
            State::Ready(draft) if draft.stored.is_empty() => {
                let battery = draft.stored.battery_percent.map(|_| {
                    column()
                        .gap_3()
                        .child(hint(t!("device.battery_only")))
                        .child(row().child(self.reload_button(cx)))
                });
                page.child(header.children(battery))
            }
            State::Ready(draft) => page
                .child(header)
                .children(self.profiles(draft, cx))
                .children(self.cards(draft, cx))
                .child(self.save_bar(draft, cx)),
        };
        page.track_focus(&self.focus).on_key_down(cx.listener(
            |panel, event: &gpui::KeyDownEvent, _, cx| {
                if panel.field_key(event, cx) {
                    cx.stop_propagation();
                }
            },
        ))
    }
}
