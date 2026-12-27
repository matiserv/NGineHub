//! Karta działa także przy samym wykryciu USB. Odczyty HID i pojedyncze
//! klatki są wyłącznie w zadaniu w tle dla wskazanej sztuki.

use gpui::{App, Context, Render, Window, prelude::*};
use ngine_core::{adapters::UsbDescription, device::Error, t};
use ngine_ui::{
    DeviceKind, Inventory,
    device_panel::{self, Editor},
    icons::Icon,
    selected_device,
    widgets::{button, card, hint, row, warning},
};

use super::{
    Keyboard,
    witmod::{self, Action, Stage},
    witmod_place,
};

pub fn editor(cx: &mut App) -> Editor {
    Editor {
        id: "dark-rgb",
        title: t!("dark.rgb"),
        icon: Icon::Lamp,
        kinds: &[DeviceKind::Keyboard],
        joins: None,
        view: cx
            .new(|cx| {
                cx.observe_global::<Inventory>(|panel: &mut Diagnostics, cx| {
                    panel.devices = ngine_core::adapters::usb_descriptions();
                    cx.notify();
                })
                .detach();
                Diagnostics {
                    devices: ngine_core::adapters::usb_descriptions(),
                    busy: false,
                    result: None,
                }
            })
            .into(),
    }
}

struct Diagnostics {
    devices: Vec<UsbDescription>,
    busy: bool,
    result: Option<(String, Result<Action, Error>)>,
}

impl Diagnostics {
    fn perform(&mut self, device: UsbDescription, action: Action, cx: &mut Context<Self>) {
        if self.busy || selected_device(cx) != Some(device.usb.id.as_str()) {
            return;
        }
        self.busy = true;
        self.result = None;
        let place = witmod_place(&device.usb);
        let id = device.usb.id;
        cx.spawn(async move |panel, cx| {
            let (id, result) = cx
                .background_spawn(async move {
                    let result = witmod::run(place, &id, action);
                    (id, result)
                })
                .await;
            cx.update(|cx| {
                let _ = panel.update(cx, |panel, cx| {
                    panel.busy = false;
                    panel.result = Some((id, result.map(|_| action)));
                    cx.notify();
                });
                Inventory::refresh(cx);
                device_panel::reload(cx);
            });
        })
        .detach();
    }
}

impl Render for Diagnostics {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = selected_device(cx);
        let mut view = card(t!("dark.rgb")).gap_3().child(hint(t!("dark.macros")));
        let Some(device) = self
            .devices
            .iter()
            .find(|d| Some(d.usb.id.as_str()) == selected)
        else {
            return view.child(hint(t!("device.missing", "Dark Project")));
        };
        let Some(keyboard) = Keyboard::recognise(device) else {
            return view;
        };
        view = view.child(hint(format!(
            "USB {:04X}:{:04X} · {}",
            device.usb.vid,
            device.usb.pid,
            keyboard.note()
        )));
        if !keyboard.is_witmod() {
            return view;
        }
        let state = witmod::state(&device.usb.id);
        let live = state.as_ref().is_some_and(|s| s.live());
        let ready = state.as_ref().is_some_and(|s| s.ready);
        let stage = state.as_ref().map(|s| s.stage).unwrap_or_default();
        if let Some(state) = state {
            view = view.child(hint(state.board.details()));
            if state.board.compact_or_iso() {
                view = view.child(warning(t!("dark.map")));
            }
        }
        let press = |action, id: &'static str, label: &'static str, cx: &mut Context<Self>| {
            let device = device.clone();
            button(id, label, !self.busy, cx, move |panel, cx| {
                panel.perform(device.clone(), action, cx)
            })
        };
        let mut controls = row().gap_2().flex_wrap().child(press(
            Action::Inspect,
            "witmod-check",
            t!("dark.inspect"),
            cx,
        ));
        if stage == Stage::Verified {
            controls = controls.child(press(Action::Stop, "witmod-stop", t!("dark.stop"), cx));
        } else if ready {
            match stage {
                Stage::Manual => {
                    controls = controls
                        .child(press(Action::Apply, "witmod-apply", t!("dark.apply"), cx))
                        .child(press(Action::Sample, "witmod-test", t!("dark.test"), cx));
                    view = view.child(hint(t!("dark.manual")));
                }
                Stage::Unplugged => {
                    controls = controls.child(press(
                        Action::Confirm,
                        "witmod-verify",
                        t!("dark.confirm"),
                        cx,
                    ));
                }
                _ => {}
            }
            if stage != Stage::Manual {
                controls =
                    controls.child(press(Action::Stop, "witmod-cancel", t!("dark.cancel"), cx));
            }
            view = view.child(warning(t!("dark.unplug")));
        }
        view = view
            .child(hint(if live {
                t!("dark.note.live")
            } else {
                t!("dark.prepare")
            }))
            .child(controls);
        if self.busy {
            return view.child(hint(t!("device.busy")));
        }
        match &self.result {
            Some((id, result)) if id == &device.usb.id => match result {
                Ok(Action::Apply) => view.child(hint(t!("dark.applied"))),
                Err(Error::Unavailable) => view.child(warning(t!("dark.busy"))),
                Err(error) => view.child(warning(error.message())),
                _ => view,
            },
            _ => view,
        }
    }
}
