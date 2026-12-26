//! Długości wyjść ARGB są częścią geometrii, niezależną od wybranego efektu.
use super::{Device, Panel};
use crate::{hardware, widgets::*};
use gpui::{App, Context, Div, div, prelude::*, rgb};
use ngine_core::{
    lights::zone_map,
    openrgb::{Family, Session, digital::Digital},
    t,
};
use std::sync::Arc;

pub(super) struct Editor {
    family: Family,
    session: Arc<Session>,
    map: Digital,
    draft: Vec<u32>,
    pub pending: bool,
    failed: bool,
}

impl Editor {
    pub fn updated(
        previous: Option<Self>,
        entry: &crate::Integration,
        device: &Device,
        cx: &App,
    ) -> Option<Self> {
        let crate::RgbSupport::Controller(hardware) = entry.rgb? else {
            return None;
        };
        let family = hardware.family;
        let (session, map) = hardware::digital(family, device, cx)?;
        if let Some(editor) = previous
            && editor.map == map
            && Arc::ptr_eq(&session, &editor.session)
        {
            return Some(editor);
        }
        Some(Self {
            family,
            session,
            draft: map.counts(),
            map,
            pending: false,
            failed: false,
        })
    }

    pub fn poll(&self, cx: &App) {
        // Własny serwer użytkownika może zmienić rozmiary bez zmiany liczby
        // kontrolerów. Pytamy wyłącznie o listę, nie ponawiamy skanu Gen2.
        if self.session.attached() {
            hardware::rescan(self.family, cx);
        }
    }

    pub fn changed(&self) -> bool {
        self.map
            .ports()
            .iter()
            .map(|p| p.count)
            .ne(self.draft.iter().copied())
    }
}

impl Panel {
    pub(super) fn update_zone_map(&mut self) {
        if self.digital.is_some() {
            self.light.zone_map = zone_map::layout(self.physical_zones());
            self.light.look.align_zones(&self.light.zone_map);
        } else {
            self.light.zone_map.clear();
        }
    }

    fn set_count(&mut self, n: usize, count: u32) {
        if let Some(editor) = &mut self.digital
            && !editor.pending
            && !editor.session.attached()
            && let Some(port) = editor.map.ports().get(n)
            && !port.detected
        {
            editor.draft[n] = count.clamp(port.min, port.max);
            editor.failed = false;
        }
    }

    fn apply_counts(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.digital else {
            return;
        };
        let family = editor.family;
        let Some((session, map)) = hardware::digital(family, &self.device, cx) else {
            return;
        };
        if session.attached()
            || editor.pending
            || self.busy
            || !editor.changed()
            || !Arc::ptr_eq(&session, &editor.session)
            || map != editor.map
        {
            return;
        }
        self.light.save();
        if self.light.save_failed {
            editor.failed = true;
            return;
        }
        editor.pending = true;
        let counts = editor.draft.clone();
        let target = session.clone();
        let before = map.clone();
        cx.spawn(async move |panel, cx| {
            let result = cx
                .background_spawn(async move { session.resize_digital(&map, &counts) })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                if let Some(editor) = &mut panel.digital
                    && editor.map == before
                    && Arc::ptr_eq(&target, &editor.session)
                    && result.is_err()
                {
                    editor.failed = true;
                    editor.pending = false;
                    cx.notify();
                }
            });
            // Dopiero ponowny skan udostępnia nowy układ i odblokowuje edycję.
            cx.update(|cx| hardware::rescan(family, cx));
        })
        .detach();
    }

    pub(super) fn digital_controls(&self, cx: &mut Context<Self>) -> Option<Div> {
        let editor = self.digital.as_ref()?;
        let external = editor.session.attached();
        let adjustable = !external && editor.map.ports().iter().any(|p| !p.detected);
        let mut controls = column().gap_3();
        for (n, port) in editor.map.ports().iter().enumerate() {
            let title = self.zone_title(port.name);
            let count = editor.draft[n];
            let value = if port.detected {
                t!("device.argb.detected", port.count)
            } else if port.count == 0 {
                t!("device.argb.empty").to_owned()
            } else {
                t!("device.argb.configured", port.count)
            };
            let can_paint = self.light.look.is_ours() && port.count > 0 && !editor.pending;
            let (start, length) = (port.start, port.count as usize);
            let mut line = row().gap_3();
            if !external && !port.detected {
                let (min, max) = (port.min, port.max);
                let position = (count - min) as f32 / (max - min) as f32;
                let scale = slider(
                    self.id(format!("argb-slider-{n}")),
                    title,
                    position,
                    format!("{} · {}", value, t!("device.argb.limit", max)),
                    ACCENT,
                    self,
                    cx,
                    move |panel, value, _| {
                        panel.set_count(n, min + ((max - min) as f32 * value).round() as u32);
                    },
                );
                line = line
                    .child(div().flex_1().min_w_0().child(scale))
                    .child(stepper(
                        &self.id(format!("argb-count-{n}")),
                        "LED",
                        count as i32,
                        (min as i32, max as i32),
                        cx,
                        move |panel, count, _| panel.set_count(n, count as u32),
                    ));
            } else {
                line = line.child(div().flex_1().min_w_0().child(title)).child(
                    hint(value).text_color(rgb(if port.detected { GOOD } else { TEXT_DIM })),
                );
            }
            if self.light.look.is_ours() {
                line = line.child(button(
                    self.id(format!("argb-paint-{n}")),
                    if self.light.erasing {
                        t!("lights.eraser")
                    } else {
                        t!("lights.brush")
                    },
                    can_paint,
                    cx,
                    move |panel, _| panel.light.paint_range(start, length),
                ));
            }
            controls = controls.child(line);
        }
        let mut card = card("Digital LED · ARGB").child(controls);
        if external {
            card = card.child(hint(t!("device.argb.external")));
        } else if adjustable {
            let info = if editor.failed {
                warning(t!("device.argb.failed"))
            } else if editor.pending {
                hint(t!("device.busy"))
            } else {
                hint(t!("device.argb.help"))
            };
            card = card.child(
                row()
                    .gap_3()
                    .justify_between()
                    .child(div().min_w_0().child(info))
                    .child(button_with(
                        "apply-argb",
                        Icon::Save,
                        t!("device.argb.apply"),
                        !self.busy && !editor.pending && editor.changed(),
                        cx,
                        Self::apply_counts,
                    )),
            );
        }
        Some(card)
    }
}
