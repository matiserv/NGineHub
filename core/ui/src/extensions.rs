//! Zewnętrzny program zgłasza dane. Każdą kontrolkę tworzy ten sam panel GPUI.
use crate::{
    DetectedDevice, DeviceKind, Integration, Inventory, Navigation, RgbSupport, widgets::*,
};
use gpui::{AnyView, App, Context, IntoElement, Render, Window, prelude::*};
use ngine_core::{
    extensions::{self, Device, Package, Widget},
    t,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const INTEGRATION: Integration = Integration {
    id: "external-sdk",
    devices: &DeviceKind::ALL,
    detect: |_| {
        let catalog = extensions::scan();
        let mut devices = Vec::new();
        for package in &catalog.packages {
            for device in &package.devices {
                if let Some(kind) = DeviceKind::from_id(&device.kind) {
                    devices.push(DetectedDevice {
                        name: device.name.clone(),
                        kind,
                        shared_rgb: device.leds > 0,
                        instance: Some(package.instance(device)),
                    });
                }
            }
        }
        devices
    },
    name: "NGineHub SDK",
    vendor: "SDK",
    description: || t!("hub.sdk.intro"),
    icon: Icon::Grid,
    accent: ACCENT,
    mount,
    background: None,
    isolated: || false,
    startup: None,
    rgb: Some(RgbSupport::External),
    input_profiles: false,
    game_events: false,
    features: &[],
    artwork: &[],
};

struct Panel {
    widgets: Controls<Self>,
    kind: Option<DeviceKind>,
    selected: Option<String>,
    confirming: Option<String>,
    failed: bool,
    busy: bool,
    // Jedna wartość na serię ruchów suwaka. Id zmiany zapobiega wysłaniu
    // starego stanu, nawet gdy użytkownik wrócił do tej samej wartości.
    edits: BTreeMap<String, (u64, i32)>,
    revision: u64,
}

impl std::ops::Deref for Panel {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.widgets
    }
}
impl std::ops::DerefMut for Panel {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.widgets
    }
}

fn mount(tab: Option<&str>, _: Navigation, cx: &mut App) -> AnyView {
    let selected = crate::selected_device(cx).map(str::to_owned);
    cx.new(|cx| Panel {
        widgets: Controls::new(cx),
        kind: tab.and_then(DeviceKind::from_id),
        selected,
        confirming: None,
        failed: false,
        busy: false,
        edits: BTreeMap::new(),
        revision: 0,
    })
    .into()
}

impl Panel {
    fn execute(
        &mut self,
        cx: &mut Context<Self>,
        task: impl FnOnce() -> std::io::Result<()> + Send + 'static,
    ) {
        self.failed = false;
        cx.spawn(async move |panel, cx| {
            let failed = cx.background_spawn(async move { task().is_err() }).await;
            let _ = panel.update(cx, |panel, cx| {
                panel.failed |= failed;
                panel.busy = false;
                Inventory::refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn trust(&mut self, package: Package, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if !package.enabled && self.confirming.as_ref() != Some(&package.digest) {
            self.confirming = Some(package.digest);
            return;
        }
        self.confirming = None;
        self.busy = true;
        self.execute(cx, move || {
            extensions::authorize(&package, !package.enabled)
        });
    }

    fn command(
        &mut self,
        package: &Package,
        device: &str,
        control: &str,
        value: Value,
        cx: &mut Context<Self>,
    ) {
        let (package, device, control) = (package.clone(), device.to_owned(), control.to_owned());
        self.execute(cx, move || {
            extensions::set(&package, &device, &control, value)
        });
    }

    fn device(&self, package: &Package, device: &Device, cx: &mut Context<Self>) -> gpui::Div {
        let instance = package.instance(device);
        let mut group = card(device.name.clone())
            .child(hint(format!("{} · {}", package.manifest.name, device.id)));
        if device.leds > 0 {
            group = group.child(hint(format!(
                "{} · {} LED",
                t!("hub.desk.title"),
                device.leds
            )));
        }
        let package = std::rc::Rc::new(package.clone());
        for control in &device.controls {
            let key = format!("{instance}:{}", control.id);
            let name = control.label.clone();
            let package = package.clone();
            let id = device.id.clone();
            let input = control.id.clone();
            match &control.widget {
                Widget::Text { value } => {
                    group = group.child(
                        row()
                            .gap_3()
                            .justify_between()
                            .child(name)
                            .child(hint(value.clone())),
                    )
                }
                Widget::Button => {
                    group = group.child(row().child(button(
                        key,
                        name,
                        !self.busy,
                        cx,
                        move |panel, cx| panel.command(&package, &id, &input, Value::Null, cx),
                    )))
                }
                Widget::Toggle { value } => {
                    let on = *value;
                    group = group.child(switch_enabled(
                        key,
                        name,
                        "",
                        on,
                        !self.busy,
                        cx,
                        move |panel, cx| panel.command(&package, &id, &input, json!(!on), cx),
                    ));
                }
                Widget::Slider { min, max, value } => {
                    let (low, range) = (*min, (*max - *min) as f32);
                    let value = self.edits.get(&key).map_or(*value, |v| v.1);
                    group = group.child(slider(
                        key.clone(),
                        name,
                        (value - low) as f32 / range,
                        value.to_string(),
                        ACCENT,
                        self,
                        cx,
                        move |panel, t, cx| {
                            let value = low + (t * range).round() as i32;
                            panel.revision += 1;
                            let revision = panel.revision;
                            panel.edits.insert(key.clone(), (revision, value));
                            let (key, p, id, input) =
                                (key.clone(), package.clone(), id.clone(), input.clone());
                            cx.spawn(async move |panel, cx| {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(180))
                                    .await;
                                let _ = panel.update(cx, |panel, cx| {
                                    if panel.edits.get(&key) == Some(&(revision, value)) {
                                        panel.edits.remove(&key);
                                        panel.command(&p, &id, &input, json!(value), cx);
                                    }
                                });
                            })
                            .detach();
                        },
                    ));
                }
            }
        }
        group
    }

    fn package(&self, package: &Package, cx: &mut Context<Self>) -> gpui::Div {
        let data = &package.manifest;
        let confirm = self.confirming.as_ref() == Some(&package.digest);
        let label = if package.enabled {
            t!("hub.sdk.stop")
        } else if confirm {
            t!("hub.sdk.allow")
        } else {
            t!("hub.sdk.enable")
        };
        let mut group = card(format!("{} · {}", data.name, data.vendor)).child(hint(format!(
            "{}\\provider.exe · SHA-256 {}…",
            data.id,
            &package.digest[..16]
        )));
        if confirm {
            group = group.child(warning(t!("hub.sdk.consent")));
        }
        if package.failed {
            group = group.child(warning(t!("hub.sdk.failure")));
        }
        let copy = package.clone();
        let mut actions = row().gap_2().child(button(
            format!("enable-{}", data.id),
            label,
            !self.busy,
            cx,
            move |panel, cx| panel.trust(copy.clone(), cx),
        ));
        if confirm {
            actions = actions.child(button(
                "cancel-sdk",
                t!("hub.sdk.cancel"),
                true,
                cx,
                |panel, _| panel.confirming = None,
            ));
        }
        group.child(actions)
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = extensions::catalog();
        let mut page = panel_page().child(
            heading(
                self.kind.map_or(t!("hub.sdk.title"), DeviceKind::label),
                t!("hub.sdk.intro"),
            )
            .child(button_with(
                "refresh-sdk",
                Icon::Undo,
                t!("hub.rgb.refresh"),
                !cx.global::<Inventory>().scanning,
                cx,
                |panel, cx| {
                    panel.failed = false;
                    Inventory::refresh(cx);
                },
            )),
        );
        if self.kind.is_none() {
            page = page.child(
                card("NGineHub SDK v1")
                    .child(hint(t!("hub.sdk.install")))
                    .child(hint(r"%LOCALAPPDATA%\NGineHub\integrations"))
                    .child(row().child(button(
                        "sdk-folder",
                        t!("hub.sdk.folder"),
                        true,
                        cx,
                        |panel, cx| {
                            panel.execute(cx, || {
                                let folder = extensions::directory()?;
                                std::fs::create_dir_all(&folder)?;
                                let root = std::env::var_os("SystemRoot")
                                    .ok_or(std::io::ErrorKind::NotFound)?;
                                std::process::Command::new(
                                    std::path::PathBuf::from(root).join("explorer.exe"),
                                )
                                .arg(folder)
                                .spawn()?;
                                Ok(())
                            })
                        },
                    ))),
            );
        }
        if self.failed || store.invalid > 0 {
            page = page.child(warning(t!("hub.sdk.failure")));
        }
        let mut count = 0;
        for package in &store.packages {
            if self.kind.is_none() {
                page = page.child(self.package(package, cx));
            }
            for device in &package.devices {
                if self.kind.is_some_and(|kind| kind.id() != device.kind)
                    || self
                        .selected
                        .as_ref()
                        .is_some_and(|id| id != &package.instance(device))
                {
                    continue;
                }
                count += 1;
                page = page.child(self.device(package, device, cx));
            }
        }
        if count == 0 && self.kind.is_some() {
            page = page.child(hint(t!("hub.hardware.none")));
        }
        device_page("external-sdk", page).track_focus(&self.focus)
    }
}
