//! Zewnętrzny program zgłasza dane. Każdą kontrolkę tworzy ten sam panel GPUI.
use crate::{
    DetectedDevice, DeviceKind, DirectLights, Integration, Inventory, Navigation, RgbSupport,
    artwork,
    device_panel::{self, Editor, Lights},
    widgets::*,
};
use gpui::{AnyView, App, Context, IntoElement, Render, Window, prelude::*};
use ngine_core::{
    adapters::{HardwareSnapshot, UsbDescription},
    device,
    extensions::{self, Device, Link, Package, Widget},
    lights::Output,
    live::Frame,
    t,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

pub const ID: &str = "external-sdk";

pub const INTEGRATION: Integration = Integration {
    id: ID,
    devices: &DeviceKind::ALL,
    detect: |scan| {
        let catalog = extensions::scan();
        artwork::use_packages(&catalog);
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
            devices.extend(
                described(package, scan.usb_descriptions()).map(|(device, _)| DetectedDevice {
                    name: device.name,
                    kind: device.kind,
                    shared_rgb: false,
                    instance: Some(device.instance),
                }),
            );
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
    rgb: Some(RgbSupport::Direct(open_lights)),
    input_profiles: false,
    game_events: false,
    sound: None,
    settings: None,
    batteries: Some(|_| {
        Box::new(|| {
            let mut devices = devices();
            devices.retain(|(_, has_battery)| *has_battery);
            crate::ask_batteries(devices.into_iter().map(|(device, _)| device).collect())
        })
    }),
    artwork: &[],
};

struct Panel {
    widgets: Controls<Self>,
    /// Zakładka na stronie urządzenia zamiast listy paczek.
    controls_only: bool,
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

/// Podłączone urządzenia, które paczka opisuje samym plikiem.
fn described<'a>(
    package: &Package,
    usb: &'a [UsbDescription],
) -> impl Iterator<Item = (device_panel::Device, bool)> + use<'a> {
    let known = package.hardware();
    usb.iter().filter_map(move |device| {
        let model = known.iter().find(|model| model.matches(device))?;
        let found = device_panel::Device {
            kind: DeviceKind::from_id(&model.kind)?,
            name: model.name.clone(),
            connection: model.connect(&device.usb.id),
            instance: device.usb.id.clone(),
            lights: None,
            note: String::new(),
        };
        Some((found, model.has_battery()))
    })
}

/// Zatwierdzone urządzenia i to, czy mają baterię.
fn devices() -> Vec<(device_panel::Device, bool)> {
    let catalog = extensions::catalog();
    let scan = HardwareSnapshot::default();
    let all = catalog.packages.iter().flat_map(|package| {
        package.devices.iter().filter_map(|device| {
            let kind = DeviceKind::from_id(&device.kind)?;
            let instance = package.instance(device);
            let found = device_panel::Device {
                kind,
                name: device.name.clone(),
                connection: Some(Arc::new(Link::new(instance.clone()))),
                instance,
                lights: device.shape(kind.art()).map(|shape| Lights {
                    shape,
                    single_colour: device.single_colour,
                    still: device.still,
                }),
                note: device.note.clone(),
            };
            Some((found, device.battery))
        })
    });
    let packages = catalog.packages.iter();
    let described = packages.flat_map(|package| described(package, scan.usb_descriptions()));
    all.chain(described)
        .chain(
            crate::windows_devices::panels()
                .into_iter()
                .map(|d| (d, false)),
        )
        .collect()
}

/// Klatki idą przez program z paczki, a on wysyła je do sprzętu.
struct Lamp(String);

impl Lamp {
    fn send(&self, colours: &[ngine_core::config::Rgb]) -> Result<(), device::Error> {
        extensions::rgb(&self.0, colours).map_err(|_| device::Error::Unavailable)
    }
}

impl Output for Lamp {
    fn send(&mut self, frame: &Frame) -> Result<(), device::Error> {
        Lamp::send(self, &frame.zones)
    }

    fn release(&mut self) -> Result<(), device::Error> {
        Lamp::send(self, &[])
    }
}

fn open_lights(instance: &str) -> Option<DirectLights> {
    if instance.starts_with("lamp-array/") {
        return crate::windows_devices::open(instance);
    }
    let mut devices = devices().into_iter();
    let (device, _) = devices.find(|(device, _)| device.instance == instance)?;
    Some(DirectLights {
        element: device.kind.art(),
        shape: device.lights?.shape,
        output: Box::new(Lamp(device.instance)),
    })
}

/// Strona urządzenia jest taka sama jak w markach wbudowanych. Kontrolki
/// spoza wspólnego opisu mają na niej własną zakładkę.
fn mount(tab: Option<&str>, _: Navigation, cx: &mut App) -> AnyView {
    if tab.is_some() {
        let kind = tab.and_then(DeviceKind::from_id);
        let has_controls = extensions::catalog().packages.iter().any(|package| {
            let mut devices = package.devices.iter();
            devices.any(|device| {
                !device.controls.is_empty() && kind.is_none_or(|kind| kind.id() == device.kind)
            })
        });
        let editors = has_controls.then(|| Editor {
            id: "sdk-controls",
            title: "Ustawienia producenta",
            icon: Icon::Dial,
            kinds: &[],
            joins: None,
            view: panel(true, cx),
        });
        let list = || devices().into_iter().map(|(device, _)| device).collect();
        let editors = editors.into_iter().collect();
        return device_panel::mount_with(&INTEGRATION, list, tab, editors, cx);
    }
    panel(false, cx)
}

fn panel(controls_only: bool, cx: &mut App) -> AnyView {
    cx.new(|cx| Panel {
        widgets: Controls::new(cx),
        controls_only,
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
        } else if confirm && package.file_only {
            t!("hub.sdk.allow_file")
        } else if confirm {
            t!("hub.sdk.allow")
        } else {
            t!("hub.sdk.enable")
        };
        let file = if package.file_only {
            "integration.json"
        } else {
            "provider.exe"
        };
        let mut group = card(format!("{} · {}", data.name, data.vendor)).child(hint(format!(
            "{}\\{file} · SHA-256 {}…",
            data.id,
            &package.digest[..16]
        )));
        if confirm {
            group = group.child(warning(if package.file_only {
                t!("hub.sdk.consent_file")
            } else {
                t!("hub.sdk.consent")
            }));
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
        let devices = package.devices.iter().filter_map(|device| {
            let kind = DeviceKind::from_id(&device.kind)?;
            let instance = package.instance(device);
            let open = button_with(
                instance.clone(),
                Icon::Right,
                t!("hub.devices.open"),
                true,
                cx,
                move |_: &mut Self, cx| {
                    let mut reports = cx.global::<Inventory>().reports.iter();
                    let report = reports
                        .find(|report| report.device.instance.as_ref() == Some(&instance))
                        .cloned();
                    if let Some(report) = report {
                        cx.global::<Navigation>().manage(&report);
                    }
                },
            );
            Some(
                row()
                    .gap_3()
                    .child(icon(kind.icon(), 18., ACCENT))
                    .child(gpui::div().flex_1().child(device.name.clone()))
                    .child(open),
            )
        });
        let devices: Vec<_> = devices.collect();
        group.child(actions).children(devices)
    }
}

impl Panel {
    /// Kontrolki urządzenia, które pokazuje teraz wspólna strona.
    fn controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let store = extensions::catalog();
        let selected = crate::selected_device(cx).map(str::to_owned);
        let mut page = column().gap_4();
        if self.failed {
            page = page.child(warning(t!("hub.sdk.failure")));
        }
        for package in &store.packages {
            let chosen = package.devices.iter().find(|device| {
                !device.controls.is_empty() && Some(package.instance(device)) == selected
            });
            if let Some(device) = chosen {
                return page.child(self.device(package, device, cx));
            }
        }
        page.child(hint(t!("hub.sdk.no_controls")))
    }

    fn folder(&self, cx: &mut Context<Self>) -> gpui::Div {
        card("NGineHub SDK")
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
                        let root =
                            std::env::var_os("SystemRoot").ok_or(std::io::ErrorKind::NotFound)?;
                        let root = std::path::PathBuf::from(root);
                        std::process::Command::new(root.join("explorer.exe"))
                            .arg(folder)
                            .spawn()?;
                        Ok(())
                    })
                },
            )))
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.controls_only {
            return self.controls(cx).into_any_element();
        }
        let store = extensions::catalog();
        let refresh = button_with(
            "refresh-sdk",
            Icon::Refresh,
            t!("hub.rgb.refresh"),
            !cx.global::<Inventory>().scanning,
            cx,
            |panel: &mut Self, cx| {
                panel.failed = false;
                Inventory::refresh(cx);
            },
        );
        let mut page = panel_page()
            .child(heading(t!("hub.sdk.title"), t!("hub.sdk.intro")).child(refresh))
            .child(self.folder(cx));
        if self.failed || store.invalid > 0 {
            page = page.child(warning(t!("hub.sdk.failure")));
        }
        for package in &store.packages {
            page = page.child(self.package(package, cx));
        }
        device_page(ID, page)
            .track_focus(&self.focus)
            .into_any_element()
    }
}
