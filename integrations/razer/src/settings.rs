//! Ustawienia sprzętowe wybranego egzemplarza. Edycja zmienia wyłącznie
//! podgląd do chwili, w której użytkownik wybierze „Zastosuj”.

mod memory;
mod protocol;
mod usb;

use gpui::{AnyView, App, Context, Entity, IntoElement, Render, Window, prelude::*};
use ngine_core::{hid, t};
use ngine_ui::{DeviceKind, icons::Icon, widgets::*};
use protocol::{Error, Feature, State};
use usb::Target;

pub(crate) fn mount(
    cx: &mut App,
    kind: Option<DeviceKind>,
    instance: Option<String>,
) -> Option<AnyView> {
    if !matches!(kind, None | Some(DeviceKind::Mouse | DeviceKind::Keyboard)) {
        return None;
    }
    // Sama lista węzłów PnP nie otwiera uchwytów urządzeń.
    let panels: Vec<_> = hid::usb_instances()
        .iter()
        .filter_map(|usb| Target::select(usb, kind, instance.as_deref()))
        .flat_map(Target::panels)
        .map(|target| {
            cx.new(|cx| Panel {
                target,
                controls: Controls::new(cx),
                values: None,
                initial: None,
                memory: memory::Editor::default(),
                linked: true,
                busy: false,
                error: None,
                confirmed: false,
            })
        })
        .collect();
    (!panels.is_empty()).then(|| cx.new(|_| Group(panels)).into())
}

struct Group(Vec<Entity<Panel>>);

impl Render for Group {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        column().gap_4().children(self.0.iter().cloned())
    }
}

#[derive(Clone, Copy)]
struct Values {
    current: State,
    draft: State,
}

struct Panel {
    target: Target,
    controls: Controls<Self>,
    values: Option<Values>,
    initial: Option<State>,
    memory: memory::Editor,
    linked: bool,
    busy: bool,
    error: Option<Error>,
    confirmed: bool,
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
    fn request(&mut self, change: Option<(State, State)>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.confirmed = false;
        self.error = None;
        self.values = None;
        let target = self.target.clone();
        cx.spawn(async move |panel, cx| {
            let result = cx.background_spawn(async move { target.run(change) }).await;
            let _ = panel.update(cx, |panel, cx| {
                panel.busy = false;
                match result {
                    Ok(current) => {
                        panel.initial.get_or_insert(current);
                        if let State::Onboard(snapshot) = current {
                            panel.memory.remember(snapshot);
                        }
                        if let State::Button(assignment) = current {
                            panel.initial =
                                Some(State::Button(panel.memory.first_assignment(assignment)));
                        }
                        panel.edit(current);
                        panel.confirmed = change.is_some();
                    }
                    Err(error) => panel.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn edit(&mut self, state: State) {
        self.linked = matches!(state, State::Mouse { dpi, .. } if dpi[0] == dpi[1]);
        let current = self.values.map_or(state, |values| values.current);
        self.values = Some(Values {
            current,
            draft: state,
        });
        self.confirmed = false;
    }

    fn set_axis(&mut self, axis: usize, value: u16) {
        if let Some(Values {
            draft: State::Mouse { dpi, .. },
            ..
        }) = &mut self.values
        {
            dpi[axis] = value;
            if self.linked {
                dpi[1] = dpi[0];
            }
            self.confirmed = false;
        }
    }

    fn mouse(&self, dpi: [u16; 2], hz: Option<u16>, max: u16, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = column().gap_3().child(switch(
            "razer-linked",
            t!("razer.axes"),
            "",
            self.linked,
            cx,
            move |panel, _| {
                panel.linked = !panel.linked;
                if panel.linked {
                    panel.set_axis(0, dpi[0]);
                }
            },
        ));
        for axis in 0..if self.linked { 1 } else { 2 } {
            let value = dpi[axis];
            let label = if self.linked {
                "DPI"
            } else {
                ["DPI X", "DPI Y"][axis]
            };
            view = view.child(slider(
                format!("razer-axis-{axis}"),
                label,
                (value as f32 - 100.) / (max - 100) as f32,
                value.to_string(),
                ACCENT,
                self,
                cx,
                move |panel, position, _| {
                    let steps = (max / 100) - 1;
                    let value = (position.clamp(0., 1.) * steps as f32).round() as u16;
                    panel.set_axis(axis, 100 + 100 * value);
                },
            ));
        }
        if self.linked {
            let presets = [(400, "400"), (800, "800"), (1600, "1600"), (3200, "3200")];
            view = view.child(choices(
                "razer-presets",
                dpi[0],
                &presets[..presets.partition_point(|(value, _)| *value <= max)],
                cx,
                |panel, value, _| panel.set_axis(0, value),
            ));
        }
        let Some(hz) = hz else { return view };
        let rates = [
            (125, "125 Hz"),
            (500, "500 Hz"),
            (1000, "1000 Hz"),
            (2000, "2000 Hz"),
            (4000, "4000 Hz"),
            (8000, "8000 Hz"),
        ];
        let count = if self.target.model.polling.supports_8k() {
            6
        } else {
            3
        };
        view.child(labeled(
            t!("razer.rate"),
            tiles("razer-hz", hz, &rates[..count], cx, |panel, hz, _| {
                if let Some(Values {
                    draft: State::Mouse { hz: rate, .. },
                    ..
                }) = &mut panel.values
                {
                    *rate = Some(hz);
                    panel.confirmed = false;
                }
            }),
        ))
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let short_id: String = self.target.id.chars().take(6).collect();
        let title = format!(
            "{} · {} · USB {short_id}",
            self.target.name,
            match self.target.model.feature {
                Feature::Mouse { .. } if self.target.model.polling == protocol::Polling::None =>
                    "DPI",
                Feature::Mouse { .. } => t!("razer.sensor"),
                Feature::Stages { .. } => t!("razer.memory.stages"),
                Feature::Button { .. } => t!("razer.memory.buttons"),
                Feature::Game { .. } => t!("razer.game"),
                Feature::Onboard => t!("razer.memory.title"),
            }
        );
        let mut view = card(title);
        if self.busy {
            return view.child(hint(t!("razer.wait")));
        }
        if let Feature::Button { layout, slot } = self.target.model.feature {
            view = view.child(self.button_picker(layout, slot, cx));
        }
        if let Some(error) = self.error {
            view = view.child(warning(match error {
                Error::FirstProfile => t!("razer.memory.first_profile"),
                Error::Unavailable => t!("razer.unavailable"),
                Error::Ambiguous => t!("razer.ambiguous"),
                Error::Invalid => t!("razer.invalid"),
                Error::Changed => t!("razer.changed"),
                Error::Unconfirmed => t!("razer.unconfirmed"),
            }));
        }
        let mut actions = row().gap_2().flex_wrap();
        if let Some(Values { current, draft }) = self.values {
            match (self.target.model.feature, draft) {
                (Feature::Mouse { max_dpi }, State::Mouse { dpi, hz }) => {
                    view = view.child(self.mouse(dpi, hz, max_dpi, cx));
                }
                (Feature::Stages { max_dpi }, State::Stages(stages)) => {
                    view = view.child(self.dpi_stages(stages, max_dpi, cx));
                }
                (Feature::Button { layout, .. }, State::Button(draft)) => {
                    let State::Button(current) = current else {
                        return view.child(warning(t!("razer.invalid")));
                    };
                    view = view.child(self.assignment(layout, current, draft, cx));
                }
                (Feature::Game { .. }, State::Game(enabled)) => {
                    view = view.child(switch(
                        "razer-game",
                        t!("razer.game"),
                        t!("razer.game_hint"),
                        enabled,
                        cx,
                        move |panel, _| panel.edit(State::Game(!enabled)),
                    ));
                }
                (Feature::Onboard, State::Onboard(draft)) => {
                    let State::Onboard(current) = current else {
                        return view.child(warning(t!("razer.invalid")));
                    };
                    view = view.child(self.onboard(current, draft, cx));
                }
                _ => return view.child(warning(t!("razer.invalid"))),
            }
            if draft != current {
                actions = actions.child(primary(
                    "razer-apply",
                    Icon::Check,
                    t!("razer.apply"),
                    cx,
                    move |panel, cx| panel.request(Some((current, draft)), cx),
                ));
            } else if self.confirmed {
                view = view.child(hint(t!("razer.confirmed")));
            }
            let restore = match (self.initial, current) {
                (Some(State::Button(first)), State::Button(now))
                    if !first.compatible(now)
                        || matches!(self.target.model.feature, Feature::Button {layout,..} if !first.editable(layout) || !now.editable(layout)) =>
                {
                    None
                }
                (Some(State::Stages(first)), State::Stages(now)) if !first.same_layout(now) => None,
                (Some(State::Onboard(first)), State::Onboard(now)) => {
                    self.memory.restore(first, now).map(State::Onboard)
                }
                (initial, _) => initial,
            };
            if let Some(initial) = restore.filter(|first| *first != draft) {
                actions = actions.child(button(
                    "razer-restore",
                    t!("razer.restore"),
                    true,
                    cx,
                    move |panel, _| panel.edit(initial),
                ));
            }
        }
        let help = match self.target.model.feature {
            Feature::Onboard => t!("razer.memory.help"),
            Feature::Button { .. } => t!("razer.memory.read_button"),
            Feature::Stages { .. } => t!("razer.memory.stage_storage"),
            _ => t!("razer.help"),
        };
        view.child(hint(help)).child(actions.child(button(
            "razer-read",
            t!("razer.read"),
            true,
            cx,
            |panel, cx| panel.request(None, cx),
        )))
    }
}
