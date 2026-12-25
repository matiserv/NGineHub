//! Wspólny panel integracji udostępniających telemetrię i kontrolery RGB.
//! Odczyt i zapis są oddzielne. Żadna operacja sprzętowa nie blokuje GPUI.
mod driver;
use crate::{Integration, field::FieldEditor, widgets::*};
use gpui::{AnyView, App, Context, IntoElement, Render, Window, div, prelude::*, px, rgb};
use ngine_core::{
    config::Rgb,
    openrgb::{Controller, Family, Session, StartError},
    t,
};
use std::sync::Arc;

pub struct Reading {
    pub name: String,
    pub detail: String,
    /// Edytowalna etykieta nie ma wpływu na wybór kontrolera.
    pub alias: Option<Alias>,
}

pub struct Alias {
    pub id: String,
    pub name: &'static str,
    pub label: &'static str,
    pub explanation: &'static str,
}

pub struct Hardware {
    pub family: Family,
    pub read: fn() -> Result<Vec<Reading>, &'static str>,
    pub matches: fn(&Controller) -> bool,
}

#[derive(Default)]
struct Snapshot {
    readings: Vec<Reading>,
    error: Option<&'static str>,
    devices: Vec<Controller>,
    session: Option<Arc<Session>>,
    failure: Option<StartError>,
}

enum State {
    Reading,
    Connecting,
    Ready,
    Applying(usize),
    Sent(usize),
    Error(usize),
}

struct Panel {
    integration: &'static Integration,
    hardware: Hardware,
    controls: Controls<Self>,
    snapshot: Snapshot,
    state: State,
    driver: driver::Driver,
    color: Rgb,
    labels: std::collections::BTreeSet<String>,
    save_failed: bool,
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

fn settings() -> std::io::Result<std::path::PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("device-labels.txt"))
}

pub fn mount(integration: &'static Integration, hardware: Hardware, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let labels = settings()
            .and_then(std::fs::read_to_string)
            .unwrap_or_default();
        let mut panel = Panel {
            integration,
            hardware,
            controls: Controls::new(cx),
            snapshot: Snapshot::default(),
            state: State::Ready,
            driver: driver::Driver::new(),
            color: Rgb(255, 108, 48),
            labels: labels.lines().map(String::from).collect(),
            save_failed: false,
        };
        panel.refresh(cx);
        panel
    })
    .into()
}

impl Panel {
    fn busy(&self) -> bool {
        self.driver.busy()
            || matches!(
                self.state,
                State::Reading | State::Connecting | State::Applying(_)
            )
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.state = State::Reading;
        let read = self.hardware.read;
        cx.spawn(async move |panel, cx| {
            let readings = cx.background_spawn(async move { read() }).await;
            let _ = panel.update(cx, |panel, cx| {
                panel.snapshot.error = readings.as_ref().err().copied();
                panel.snapshot.readings = readings.unwrap_or_default();
                panel.state = State::Ready;
                if panel.snapshot.session.is_some() {
                    panel.connect(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Samo oglądanie telemetrii nie uruchamia detektorów. Podczas
    /// inicjalizacji niektóre płyty resetują ustawienia kontrolera RGB.
    fn connect(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.state = State::Connecting;
        let Hardware {
            family, matches, ..
        } = self.hardware;
        let existing = self.snapshot.session.take();
        cx.spawn(async move |panel, cx| {
            let result = cx
                .background_spawn(async move {
                    let session = match existing {
                        Some(session) => session,
                        None => Arc::new(Session::open(family)?),
                    };
                    let mut devices = session.discover().map_err(|_| StartError::Server)?;
                    devices.retain(|device| device.leds > 0 && matches(device));
                    Ok((session, devices))
                })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                match result {
                    Ok((session, devices)) => {
                        panel.snapshot.session = Some(session);
                        panel.snapshot.devices = devices;
                        panel.snapshot.failure = None;
                    }
                    Err(error) => {
                        panel.snapshot.failure = Some(error);
                        panel.snapshot.devices.clear();
                    }
                }
                panel.state = State::Ready;
                cx.notify();
            });
        })
        .detach();
    }

    fn send(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(device) = self.snapshot.devices.get(index).cloned() else {
            return;
        };
        let Some(session) = self.snapshot.session.clone() else {
            return;
        };
        let color = self.color;
        self.state = State::Applying(index);
        cx.spawn(async move |panel, cx| {
            let sent = cx
                .background_spawn(async move { session.set_color(&device, color).is_ok() })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                panel.state = if sent {
                    State::Sent(index)
                } else {
                    State::Error(index)
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_label(&mut self, id: &str) {
        let mut labels = self.labels.clone();
        if !labels.remove(id) {
            labels.insert(id.to_owned());
        }
        let text = labels.iter().cloned().collect::<Vec<_>>().join("\n");
        self.save_failed = settings()
            .and_then(|path| std::fs::write(path, text))
            .is_err();
        if !self.save_failed {
            self.labels = labels;
        }
    }

    fn hardware(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut rows = card(t!("hub.hardware.title"));
        if let Some(error) = self.snapshot.error {
            return rows.child(warning(error));
        }
        if self.snapshot.readings.is_empty() {
            return rows.child(hint(t!("hub.hardware.none")));
        }
        for item in &self.snapshot.readings {
            let alias = item.alias.as_ref();
            let selected = alias.filter(|label| self.labels.contains(&label.id));
            let name = selected.map_or_else(
                || item.name.clone(),
                |label| format!("{} · {}", label.name, item.name),
            );
            rows = rows.child(
                column()
                    .gap_1()
                    .child(card_title(name))
                    .child(hint(item.detail.clone())),
            );
            if let Some(label) = alias {
                let id = label.id.clone();
                rows = rows.child(switch(
                    id.clone(),
                    label.label,
                    label.explanation,
                    selected.is_some(),
                    cx,
                    move |panel, _| panel.toggle_label(&id),
                ));
            }
        }
        rows.when(self.save_failed, |v| v.child(warning(t!("hub.save_error"))))
    }

    fn lighting(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut rows = card(t!("hub.rgb.title"));
        if matches!(self.state, State::Connecting) {
            return rows.child(hint(t!("hub.rgb.connecting")));
        }
        if self.snapshot.session.is_none() {
            if let Some(error) = &self.snapshot.failure {
                let message = match error {
                    StartError::Package => t!("hub.rgb.package"),
                    StartError::Server => t!("hub.rgb.offline"),
                };
                rows = rows.child(warning(message));
            }
            return rows
                .child(hint(t!("hub.rgb.automatic")))
                .child(row().child(button_with(
                    "connect",
                    Icon::Motion,
                    t!("hub.rgb.connect"),
                    !self.busy(),
                    cx,
                    Self::connect,
                )));
        }
        if self.snapshot.devices.is_empty() {
            return rows.child(hint(t!("hub.rgb.none")));
        }
        rows = rows.child(hint(t!("hub.rgb.info"))).child(labeled(
            t!("hub.rgb.color"),
            color_field("color", self.color, self, cx, |panel, color, _| {
                panel.color = color;
                if !panel.busy() {
                    panel.state = State::Ready;
                }
            }),
        ));
        for (i, device) in self.snapshot.devices.iter().enumerate() {
            let text = format!("{} · {} LED", device.location, device.leds);
            rows = rows.child(divider()).child(
                row()
                    .gap_4()
                    .justify_between()
                    .child(
                        column()
                            .min_w_0()
                            .child(device.name.clone())
                            .child(hint(text)),
                    )
                    .child(button(
                        format!("apply-{i}"),
                        t!("hub.rgb.apply"),
                        !self.busy(),
                        cx,
                        move |panel, cx| panel.send(i, cx),
                    )),
            );
            rows = match self.state {
                State::Sent(n) if n == i => {
                    rows.child(hint(t!("hub.rgb.sent")).text_color(rgb(GOOD)))
                }
                State::Error(n) if n == i => rows.child(warning(t!("hub.rgb.error"))),
                State::Applying(n) if n == i => rows.child(hint("…")),
                _ => rows,
            };
        }
        rows
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let head =
            heading(self.integration.name, (self.integration.description)()).child(button_with(
                "refresh",
                Icon::Undo,
                t!("hub.rgb.refresh"),
                !self.busy(),
                cx,
                Self::refresh,
            ));
        let content = column().gap_4().p(px(32.)).child(head);
        let content = if matches!(self.state, State::Reading) {
            content.child(hint(t!("hub.rgb.read")))
        } else {
            content
                .child(self.hardware(cx))
                .child(self.lighting(cx))
                .when(
                    self.hardware.family == Family::Gigabyte
                        && self.snapshot.session.is_some()
                        && self.snapshot.devices.is_empty(),
                    |content| content.child(self.driver_options(cx)),
                )
        };
        let scroll = div()
            .id("device-view")
            .size_full()
            .overflow_y_scroll()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|panel, event: &gpui::KeyDownEvent, _, cx| {
                if panel.driver.confirming() {
                    if event.keystroke.key == "escape" {
                        panel.driver.cancel();
                        cx.notify();
                    }
                    cx.stop_propagation();
                } else if panel.field_key(event, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(content);
        div()
            .relative()
            .size_full()
            .child(scroll)
            .when(self.driver.confirming(), |root| {
                root.child(self.driver_dialog(cx))
            })
    }
}
