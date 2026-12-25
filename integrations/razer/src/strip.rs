//! Ustawienia złączy są dostępne przed uruchomieniem OpenRGB. W pierwszej
//! sesji kontroler zwraca pusty bufor i nie trafiłby do listy źródeł światła.
use gpui::{AnyView, App, Context, IntoElement, Render, Window, prelude::*};
use ngine_core::{
    openrgb::{
        Family,
        razer_strip::{Lengths, MAX_CHANNEL, MAX_TOTAL, NAME},
    },
    t,
};
use ngine_ui::{DeviceKind, Inventory, hardware, widgets::*};

pub(crate) fn mount(
    cx: &mut App,
    kind: Option<DeviceKind>,
    instance: Option<&str>,
) -> Option<AnyView> {
    if !matches!(kind, None | Some(DeviceKind::Strip)) {
        return None;
    }
    Some(
        cx.new(|cx| {
            let mut panel = Panel {
                controls: Controls::new(cx),
                selected: instance.map(str::to_owned),
                target: Target::Missing,
                draft: Lengths::default(),
                saved: None,
                status: Status::Editing,
            };
            cx.observe_global::<Inventory>(Panel::refresh).detach();
            panel.refresh(cx);
            panel
        })
        .into(),
    )
}

pub(crate) fn combine(
    cx: &mut App,
    strip: Option<AnyView>,
    other: Option<AnyView>,
) -> Option<AnyView> {
    match (strip, other) {
        (Some(a), Some(b)) => Some(cx.new(|_| Group(a, b)).into()),
        (a, b) => a.or(b),
    }
}

struct Group(AnyView, AnyView);

impl Render for Group {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        column().gap_4().child(self.0.clone()).child(self.1.clone())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Target {
    Missing,
    Multiple,
    One(String),
}

fn target(inventory: &Inventory, selected: Option<&str>) -> Target {
    let ids = inventory
        .devices(DeviceKind::Strip)
        .filter(|report| report.entry.id == crate::INTEGRATION.id)
        .filter(|report| {
            let model = report.device.name.split(" #").next().unwrap_or_default();
            model.strip_prefix("Razer ") == Some(NAME)
        })
        .filter_map(|report| report.device.instance.as_deref());
    let mut found = None;
    let mut multiple = false;
    let mut visible = selected.is_none();
    for id in ids {
        visible |= selected == Some(id);
        multiple |= found.replace(id).is_some();
    }
    match found {
        Some(_) if visible && multiple => Target::Multiple,
        Some(id) if visible => Target::One(id.to_owned()),
        _ => Target::Missing,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Editing,
    Saved,
    SaveFailed,
    ReadFailed,
}

struct Panel {
    controls: Controls<Self>,
    selected: Option<String>,
    target: Target,
    draft: Lengths,
    saved: Option<Lengths>,
    status: Status,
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
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let inventory = cx.global::<Inventory>();
        if !inventory.scanned || inventory.scanning {
            return;
        }
        let next = target(inventory, self.selected.as_deref());
        if self.target == next {
            return;
        }
        self.target = next;
        self.dragging = None;
        self.status = Status::Editing;
        self.saved = match &self.target {
            Target::One(id) => Lengths::load(id).unwrap_or_else(|_| {
                self.status = Status::ReadFailed;
                None
            }),
            _ => None,
        };
        self.draft = self.saved.unwrap_or_default();
        cx.notify();
    }

    fn set(&mut self, index: usize, count: u8) {
        self.draft.channels[index] = count.min(MAX_CHANNEL);
        self.status = Status::Editing;
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Target::One(id) = &self.target else {
            return;
        };
        let inventory = cx.global::<Inventory>();
        if !self.draft.valid()
            || inventory.scanning
            || self.target != target(inventory, self.selected.as_deref())
        {
            return;
        }
        if self.draft.save(id).is_ok() {
            self.saved = Some(self.draft);
            self.status = Status::Saved;
            hardware::rescan(Family::Razer, cx);
        } else {
            self.status = Status::SaveFailed;
        }
        cx.notify();
    }

    fn channel(&self, index: usize, count: u8, cx: &mut Context<Self>) -> gpui::Div {
        row()
            .gap_2()
            .child(column().flex_1().min_w_0().child(slider(
                format!("strip-{index}"),
                t!("razer.strip.channel", index + 1),
                f32::from(count) / f32::from(MAX_CHANNEL),
                format!("{count} LED"),
                crate::INTEGRATION.accent,
                self,
                cx,
                move |panel, value, _| {
                    panel.set(index, (value * f32::from(MAX_CHANNEL)).round() as u8)
                },
            )))
            .child(icon_button(
                format!("strip-less-{index}"),
                Icon::Minus,
                t!("razer.strip.less"),
                count > 0,
                cx,
                move |panel, _| panel.set(index, count.saturating_sub(1)),
            ))
            .child(icon_button(
                format!("strip-more-{index}"),
                Icon::Plus,
                t!("razer.strip.more"),
                count < MAX_CHANNEL,
                cx,
                move |panel, _| panel.set(index, count.saturating_add(1)),
            ))
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = format!("Razer {NAME}");
        match self.target {
            Target::Missing => return column(),
            Target::Multiple => return card(title).child(warning(t!("razer.strip.duplicate"))),
            Target::One(_) => {}
        }
        let total = self.draft.total();
        let mut view = card_with(title, hint(format!("{total} / {MAX_TOTAL} LED")))
            .child(hint(t!("razer.strip.help")));
        for (index, count) in self.draft.channels.into_iter().enumerate() {
            view = view.child(self.channel(index, count, cx));
        }
        let valid = self.draft.valid();
        if !valid {
            view = view.child(warning(t!("razer.strip.limit", MAX_TOTAL)));
        } else {
            view = match self.status {
                Status::Editing => view,
                Status::Saved => view.child(hint(t!("razer.strip.saved"))),
                Status::ReadFailed => view.child(warning(t!("razer.strip.read_failed"))),
                Status::SaveFailed => view.child(warning(t!("razer.strip.save_failed"))),
            };
        }
        let changed = self.saved != Some(self.draft)
            && (self.saved.is_some() || total > 0 || self.status == Status::ReadFailed);
        let ready = !cx.global::<Inventory>().scanning;
        view.child(
            row()
                .gap_2()
                .flex_wrap()
                .child(button_with(
                    "strip-save",
                    Icon::Save,
                    t!("razer.strip.save"),
                    ready && valid && changed,
                    cx,
                    Self::save,
                ))
                .child(button(
                    "strip-reset",
                    t!("razer.strip.reset"),
                    total != 0,
                    cx,
                    |panel, _| {
                        panel.draft = Lengths::default();
                        panel.status = Status::Editing;
                    },
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::adapters::UsbInstance;
    use ngine_ui::Report;

    #[test]
    fn only_the_selected_argb_board_has_channel_controls() {
        let board = |pid, id: &str| Report {
            entry: &crate::INTEGRATION,
            device: crate::device(&UsbInstance {
                vid: crate::catalog::VID,
                pid,
                id: id.into(),
            })
            .unwrap(),
        };
        let mut inventory = Inventory::default();
        inventory.reports.push(board(0x0f09, "fixed"));
        assert_eq!(target(&inventory, None), Target::Missing);
        inventory.reports.push(board(0x0f1f, "a"));
        assert_eq!(target(&inventory, None), Target::One("a".into()));
        assert_eq!(target(&inventory, Some("a")), Target::One("a".into()));
        assert_eq!(target(&inventory, Some("fixed")), Target::Missing);
        assert_eq!(target(&inventory, Some("b")), Target::Missing);
        inventory.reports.push(board(0x0f1f, "b"));
        Inventory::organize(&mut inventory.reports);
        assert_eq!(target(&inventory, None), Target::Multiple);
        assert_eq!(target(&inventory, Some("a")), Target::Multiple);
        assert_eq!(target(&inventory, Some("fixed")), Target::Missing);
    }
}
