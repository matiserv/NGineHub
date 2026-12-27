pub const PAGE: &str = "macros";
use crate::{Integration, Inventory, Navigation, bindings, widgets::*};
use gpui::{AnyView, App, Context, Render, Window, prelude::*};
use ngine_core::{bindings::Device, t};

/// Classic integration files keep their own IDs and assignments. Open only
/// the editor a user explicitly selects.
pub struct Source {
    pub id: &'static str,
    pub mount: fn(&mut App) -> crate::panel::PanelView,
}
static SOURCES: std::sync::OnceLock<&'static [Source]> = std::sync::OnceLock::new();
pub fn register(entries: &'static [Source]) {
    let _ = SOURCES.set(entries);
}

#[derive(Clone, PartialEq, Eq)]
enum Choice {
    General(Option<String>),
    Device(Device),
    Brand(&'static str),
}
struct Wanted(Option<Choice>);
impl gpui::Global for Wanted {}
pub(crate) struct Active(pub bool);
impl gpui::Global for Active {}
pub(crate) fn editing(cx: &App) -> bool {
    cx.try_global::<Active>().is_some_and(|s| s.0)
}
pub(crate) fn open_general(app: String, cx: &mut App) {
    cx.set_global(Wanted(Some(Choice::General(Some(app)))));
    if let Some(nav) = cx.try_global::<Navigation>() {
        nav.show(PAGE);
    }
}
pub(crate) fn open_device(device: Device, cx: &mut App) {
    cx.set_global(Wanted(Some(Choice::Device(device))));
    if let Some(nav) = cx.try_global::<Navigation>() {
        nav.show(PAGE);
    }
}
pub fn open_brand(id: &'static str, cx: &mut App) {
    cx.set_global(Wanted(Some(Choice::Brand(id))));
    if let Some(nav) = cx.try_global::<Navigation>() {
        nav.show(PAGE);
    }
}

struct Library {
    entries: &'static [Integration],
    current: Option<Choice>,
    editor: Option<AnyView>,
}

pub(crate) fn mount(entries: &'static [Integration], cx: &mut App) -> AnyView {
    let wanted = cx.try_global::<Wanted>().and_then(|w| w.0.clone());
    cx.set_global(Wanted(None));
    cx.new(|cx| {
        let mut page = Library {
            entries,
            current: None,
            editor: None,
        };
        page.select(wanted.unwrap_or(Choice::General(None)), cx);
        cx.observe_global::<Inventory>(|page, cx| {
            let scan = cx.global::<Inventory>();
            if scan.scanning || !scan.scanned {
                return;
            }
            if let Some(Choice::Device(device)) = &page.current
                && !scan
                    .reports
                    .iter()
                    .any(|r| bindings::device(r).as_ref() == Some(device))
                && !device.instance.is_empty()
            {
                page.select(Choice::General(None), cx);
            } else if let Some(Choice::Brand(id)) = &page.current
                && !scan.has_brand(id)
            {
                page.select(Choice::General(None), cx);
            }
            cx.notify();
        })
        .detach();
        page
    })
    .into()
}
impl Library {
    fn select(&mut self, choice: Choice, cx: &mut Context<Self>) {
        if self.current.as_ref() == Some(&choice) {
            return;
        }
        let view = match &choice {
            Choice::General(app) => bindings::general::mount(app.as_deref(), cx),
            Choice::Device(d) => bindings::draft(d, cx),
            Choice::Brand(id) => {
                let Some(src) = SOURCES
                    .get()
                    .into_iter()
                    .flat_map(|s| s.iter())
                    .find(|s| s.id == *id)
                else {
                    return;
                };
                (src.mount)(cx).0
            }
        };
        self.current = Some(match choice {
            Choice::General(_) => Choice::General(None),
            other => other,
        });
        self.editor = Some(view);
        cx.notify();
    }
}

impl Render for Library {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut options = vec![(
            Choice::General(None),
            t!("global.title").to_string(),
            Icon::Record,
        )];
        for r in &cx.global::<Inventory>().reports {
            if let Some(d) = bindings::device(r)
                && !options
                    .iter()
                    .any(|(c, _, _)| c == &Choice::Device(d.clone()))
            {
                options.push((
                    Choice::Device(d),
                    r.device.name.clone(),
                    r.device.kind.icon(),
                ));
            }
        }
        // Also allow offline profile authoring and export.
        if options.len() == 1
            || matches!(&self.current,Some(Choice::Device(d)) if d.instance.is_empty())
        {
            for mouse in [false, true] {
                let kind = if mouse {
                    crate::DeviceKind::Mouse
                } else {
                    crate::DeviceKind::Keyboard
                };
                options.push((
                    Choice::Device(Device {
                        provider: match &self.current {
                            Some(Choice::Device(d)) if d.instance.is_empty() => d.provider.clone(),
                            _ => "offline".into(),
                        },
                        instance: String::new(),
                        mouse,
                    }),
                    kind.label().into(),
                    kind.icon(),
                ));
            }
        }
        for source in SOURCES.get().copied().unwrap_or_default() {
            if let Some(entry) = self.entries.iter().find(|e| {
                e.id == source.id && !(e.isolated)() && cx.global::<Inventory>().has_brand(e.id)
            }) {
                options.push((
                    Choice::Brand(source.id),
                    entry.name.to_string(),
                    entry.symbol(),
                ));
            }
        }
        if self.current.is_none() {
            self.select(Choice::General(None), cx);
        }
        let mut line = row().gap_2().flex_wrap();
        for (i, (choice, name, icon)) in options.into_iter().enumerate() {
            let active = self.current.as_ref() == Some(&choice);
            let click =
                move |page: &mut Library, cx: &mut Context<Self>| page.select(choice.clone(), cx);
            let id = format!("macro-target-{i}");
            line = line.child(if active {
                primary(id, icon, name, cx, click)
            } else {
                button_with(id, icon, name, true, cx, click)
            });
        }
        let key = match &self.current {
            Some(Choice::General(_)) => "macro-general".to_owned(),
            Some(Choice::Device(device)) => format!(
                "macros-{}-{}-{}",
                device.provider, device.mouse, device.instance
            ),
            Some(Choice::Brand(id)) => format!("macros-{id}"),
            None => "macro-chooser".into(),
        };
        let head = panel_page()
            .child(heading(
                t!("binding_editor.macros"),
                if matches!(self.current, Some(Choice::General(_))) {
                    t!("global.intro")
                } else if cfg!(windows) {
                    t!("binding_editor.library")
                } else {
                    t!("binding_editor.export_hint")
                },
            ))
            .child(line);
        device_page(key, head.children(self.editor.clone()))
    }
}
