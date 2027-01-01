//! Wspólne edytory funkcji sprzętu. Dostawca przekazuje dane i operacje,
//! nie buduje widoku ani nie obsługuje zdarzeń okna.
pub mod peripherals;

use crate::{
    DeviceKind, Inventory,
    device_panel::{self, Editor},
    hardware::{self, Hardware},
    selected_device,
    widgets::*,
};
use gpui::{App, AppContext, Context, Render, Window, prelude::*};
use ngine_core::{device::Error, t};
use std::io;

pub struct Flag {
    pub id: String,
    pub name: String,
    pub on: bool,
}

pub struct LocalSwitches {
    pub title: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: &'static DeviceKind,
    pub load: fn() -> io::Result<Vec<Flag>>,
    pub save: fn(&str, bool) -> io::Result<()>,
    pub hardware: Hardware,
}

pub fn switches(spec: LocalSwitches, cx: &mut App) -> Option<Editor> {
    let values = (spec.load)();
    if values.as_ref().is_ok_and(Vec::is_empty) {
        return None;
    }
    Some(Editor {
        id: "label",
        title: spec.title,
        icon: spec.kind.icon(),
        kinds: std::slice::from_ref(spec.kind),
        joins: None,
        group: None,
        view: crate::panel::PanelView::new(cx.new(|_| Switches {
            spec,
            values,
            last: None,
        })),
    })
}

struct Switches {
    spec: LocalSwitches,
    values: io::Result<Vec<Flag>>,
    last: Option<(String, LocalSave)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LocalSave {
    Pending,
    Saved,
    Failed,
}

impl Flag {
    fn finish(&mut self, next: bool, result: io::Result<()>) -> LocalSave {
        if result.is_ok() {
            self.on = next;
            LocalSave::Saved
        } else {
            LocalSave::Failed
        }
    }
}

impl Switches {
    fn pending(&self) -> bool {
        matches!(self.last, Some((_, LocalSave::Pending)))
    }

    fn set(&mut self, id: String, next: bool, cx: &mut Context<Self>) {
        if self.pending()
            || !self
                .values
                .as_ref()
                .is_ok_and(|flags| flags.iter().any(|flag| flag.id == id && flag.on != next))
        {
            return;
        }
        self.last = Some((id.clone(), LocalSave::Pending));
        let save = self.spec.save;
        let hardware = self.spec.hardware;
        cx.spawn(async move |panel, cx| {
            let (id, result) = cx
                .background_spawn(async move {
                    let result = save(&id, next);
                    (id, result)
                })
                .await;
            cx.update(|cx| {
                if result.is_ok() {
                    hardware::refresh(hardware, cx);
                }
                let _ = panel.update(cx, |panel, cx| {
                    let Some(flag) = panel
                        .values
                        .as_mut()
                        .ok()
                        .and_then(|flags| flags.iter_mut().find(|f| f.id == id))
                    else {
                        return;
                    };
                    panel.last = Some((id, flag.finish(next, result)));
                    cx.notify();
                });
            });
        })
        .detach();
    }
}

impl Render for Switches {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Ok(flags) = &self.values else {
            return panel_box()
                .child(warning(t!("extras.local_read")))
                .child(row().child(button(
                    "switches-reload",
                    t!("device.reload"),
                    true,
                    cx,
                    |panel: &mut Self, _| {
                        panel.values = (panel.spec.load)();
                    },
                )));
        };
        column().gap_4().children(flags.iter().map(|flag| {
            let id = flag.id.clone();
            let next = !flag.on;
            let result = self
                .last
                .as_ref()
                .filter(|(key, _)| key == &id)
                .map(|(_, status)| match status {
                    LocalSave::Pending => hint(t!("extras.local_saving")),
                    LocalSave::Saved => hint(t!("extras.local_saved")),
                    LocalSave::Failed => warning(t!("hub.save_error")),
                });
            card(flag.name.clone())
                .child(switch_enabled(
                    id.clone(),
                    self.spec.label,
                    self.spec.help,
                    flag.on,
                    !self.pending(),
                    cx,
                    move |panel, cx| panel.set(id.clone(), next, cx),
                ))
                .children(result)
        }))
    }
}

/// Kolejne etapy testu, czy klawiatura zachowuje jednorazową klatkę.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RgbStage {
    Inspect,
    Manual,
    SampleSent,
    Unplugged,
    /// Klawiatura zapamiętała wzór, więc nie dostanie animacji.
    Stored,
    Verified,
    /// Kolory na żywo działają w tej wersji oprogramowania bez testu.
    Known,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RgbAction {
    Inspect,
    Sample,
    Apply,
    Confirm,
    Stop,
}

pub struct RgbDetails {
    pub description: String,
    pub board: Option<String>,
    pub verify_map: bool,
    /// Wygląd ze strony podświetlenia można wysłać jako pojedynczą klatkę.
    pub sends_once: bool,
    pub stage: Option<RgbStage>,
}

pub struct RgbCheck {
    pub vendor: &'static str,
    pub describe: fn(&str) -> Option<RgbDetails>,
    pub run: fn(&str, RgbAction) -> Result<(), Error>,
}

pub fn rgb_check(spec: RgbCheck, cx: &mut App) -> Editor {
    Editor {
        id: "dark-rgb",
        title: t!("dark.rgb"),
        icon: Icon::Lamp,
        kinds: &[DeviceKind::Keyboard],
        joins: None,
        group: None,
        view: crate::panel::PanelView::new(cx.new(|_| Diagnostics {
            spec,
            busy: false,
            result: None,
        })),
    }
}

struct Diagnostics {
    spec: RgbCheck,
    busy: bool,
    result: Option<(String, Result<RgbAction, Error>)>,
}

impl RgbStage {
    fn actions(self) -> &'static [RgbAction] {
        use RgbAction::*;
        match self {
            Self::Inspect => &[Inspect],
            Self::Manual => &[Inspect, Apply, Sample],
            Self::SampleSent => &[Inspect, Stop],
            Self::Unplugged => &[Inspect, Confirm, Stop],
            Self::Stored | Self::Known => &[Inspect],
            Self::Verified => &[Inspect, Stop],
        }
    }
}

impl RgbDetails {
    fn actions(&self, stage: RgbStage) -> impl Iterator<Item = RgbAction> + use<> {
        let sends_once = self.sends_once;
        let actions = stage.actions().iter().copied();
        actions.filter(move |action| sends_once || *action != RgbAction::Apply)
    }
}

impl Diagnostics {
    fn perform(&mut self, id: String, action: RgbAction, cx: &mut Context<Self>) {
        if self.busy
            || selected_device(cx) != Some(&id)
            || !(self.spec.describe)(&id)
                .and_then(|d| Some(d.actions(d.stage?).any(|own| own == action)))
                .unwrap_or_default()
        {
            return;
        }
        let run = self.spec.run;
        self.busy = true;
        self.result = None;
        cx.spawn(async move |panel, cx| {
            let (id, result) = cx
                .background_spawn(async move {
                    let result = run(&id, action);
                    (id, result)
                })
                .await;
            cx.update(|cx| {
                let _ = panel.update(cx, |panel, cx| {
                    panel.busy = false;
                    panel.result =
                        (selected_device(cx) == Some(&id)).then_some((id, result.map(|_| action)));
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
        let mut view = card(t!("dark.rgb")).gap_3().child(hint(t!("dark.macros")));
        let Some((id, details)) =
            selected_device(cx).and_then(|id| Some((id.to_owned(), (self.spec.describe)(id)?)))
        else {
            return view.child(hint(t!("device.missing", self.spec.vendor)));
        };
        view = view
            .child(hint(details.description.clone()))
            .children(details.board.clone().map(hint))
            .when(details.verify_map, |v| v.child(warning(t!("dark.map"))));
        let Some(stage) = details.stage else {
            return view;
        };
        let controls = row()
            .gap_2()
            .flex_wrap()
            .children(details.actions(stage).map(|action| {
                let key = id.clone();
                let (name, label) = match action {
                    RgbAction::Inspect => ("witmod-check", t!("dark.inspect")),
                    RgbAction::Apply => ("witmod-apply", t!("dark.apply")),
                    RgbAction::Sample => ("witmod-test", t!("dark.test")),
                    RgbAction::Confirm => ("witmod-verify", t!("dark.confirm")),
                    RgbAction::Stop if stage == RgbStage::Verified => {
                        ("witmod-stop", t!("dark.stop"))
                    }
                    RgbAction::Stop => ("witmod-cancel", t!("dark.cancel")),
                };
                button(name, label, !self.busy, cx, move |panel, cx| {
                    panel.perform(key.clone(), action, cx)
                })
            }));
        view = view
            .child(hint(match stage {
                RgbStage::Verified => t!("dark.note.live"),
                RgbStage::Inspect => t!("dark.prepare"),
                RgbStage::Stored => t!("dark.stored"),
                RgbStage::Known => t!("dark.known"),
                _ if details.sends_once => t!("dark.manual"),
                _ => t!("dark.check"),
            }))
            .when(
                matches!(
                    stage,
                    RgbStage::Manual | RgbStage::SampleSent | RgbStage::Unplugged
                ),
                |v| v.child(warning(t!("dark.unplug"))),
            )
            .child(controls);
        if self.busy {
            return view.child(hint(t!("device.busy")));
        }
        match &self.result {
            Some((target, result)) if target == &id => match result {
                Ok(RgbAction::Apply) => view.child(hint(t!("dark.applied"))),
                Err(Error::Unavailable) => view.child(warning(t!("dark.busy"))),
                Err(error) => view.child(warning(error.message())),
                _ => view,
            },
            _ => view,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_successful_save_changes_the_switch_for_any_provider() {
        for id in ["one", "two"] {
            let mut flag = Flag {
                id: id.into(),
                name: id.into(),
                on: false,
            };
            assert_eq!(
                flag.finish(true, Err(io::ErrorKind::PermissionDenied.into())),
                LocalSave::Failed
            );
            assert!(!flag.on);
            assert_eq!(flag.finish(true, Ok(())), LocalSave::Saved);
            assert!(flag.on);
            assert_eq!(
                flag.finish(false, Err(io::ErrorKind::InvalidData.into())),
                LocalSave::Failed
            );
            assert!(flag.on);
        }
    }
    #[test]
    fn live_rgb_requires_the_unplug_test_and_explicit_confirmation() {
        for stage in [
            RgbStage::Inspect,
            RgbStage::Manual,
            RgbStage::SampleSent,
            RgbStage::Unplugged,
            RgbStage::Stored,
            RgbStage::Verified,
            RgbStage::Known,
        ] {
            assert_eq!(
                stage.actions().contains(&RgbAction::Confirm),
                stage == RgbStage::Unplugged
            );
            assert_eq!(
                stage.actions().contains(&RgbAction::Sample),
                stage == RgbStage::Manual
            );
            assert!(stage.actions().contains(&RgbAction::Inspect));
            for sends_once in [false, true] {
                let details = RgbDetails {
                    description: String::new(),
                    board: None,
                    verify_map: false,
                    sends_once,
                    stage: Some(stage),
                };
                assert_eq!(
                    details.actions(stage).any(|own| own == RgbAction::Apply),
                    sends_once && stage == RgbStage::Manual
                );
            }
        }
    }
}
