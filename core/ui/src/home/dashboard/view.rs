use super::*;
use gpui::{CursorStyle, DragMoveEvent};
use std::{cell::Cell, collections::BTreeMap, rc::Rc};

impl Kind {
    fn title(&self) -> &'static str {
        match self {
            Self::Lighting => t!("studio.title"),
            Self::Batteries => t!("hub.dashboard.batteries"),
            Self::Actions => t!("hub.dashboard.actions"),
            Self::Devices => t!("hub.devices.title"),
            Self::Pinned(_) => t!("hub.dashboard.pinned"),
            Self::Metric(metric) => metric.label(),
        }
    }

    fn icon(&self) -> Icon {
        match self {
            Self::Lighting => Icon::Lamp,
            Self::Batteries => Icon::Battery,
            Self::Actions => Icon::Bolt,
            Self::Devices => Icon::Grid,
            Self::Pinned(_) => Icon::Front,
            Self::Metric(_) => Icon::Graph,
        }
    }
}

struct Reorder(usize);
struct Resize {
    index: usize,
    span: u8,
    start: Rc<Cell<f32>>,
}
struct Ghost(&'static str);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .rounded_md()
            .bg(rgb(RAISED))
            .border_1()
            .border_color(rgb(ACCENT))
            .px_3()
            .py_2()
            .child(card_title(self.0))
    }
}

impl Resize {
    fn span(&self, x: f32, columns: usize) -> u8 {
        let start = usize::from(self.span).min(columns) as f32;
        // A short deliberate drag snaps by one column. Relative pointer
        // travel stays stable even when the widget moves to a new row.
        (start + ((x - self.start.get()) / 110.).round()).clamp(1., columns as f32) as u8
    }
}

pub(super) fn identities(items: &[DeviceItem]) -> BTreeMap<String, Option<usize>> {
    let mut keys = BTreeMap::new();
    for (i, item) in items.iter().enumerate() {
        let report = &item.report;
        if let Some(key) = Kind::key(report.entry.id, report.device.instance.as_deref()) {
            keys.entry(key)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(i));
        }
    }
    keys
}

impl Home {
    fn dashboard_header(
        &self,
        connected: usize,
        loading: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let editing = self.dashboard.draft.is_some();
        let busy = self.dashboard.stage == Stage::Saving;
        let mut actions = row().gap_2().flex_wrap();
        if editing {
            actions = actions
                .child(button_with(
                    "dashboard-reset",
                    Icon::Undo,
                    t!("hub.dashboard.reset"),
                    !busy,
                    cx,
                    |v, cx| v.edit(Edit::Reset, cx),
                ))
                .child(button(
                    "dashboard-cancel",
                    t!("hub.sdk.cancel"),
                    !busy,
                    cx,
                    |v, cx| {
                        let conflict = v.dashboard.stage == Stage::Conflict;
                        forget(cx);
                        v.dashboard.draft = None;
                        v.dashboard.stage = Stage::Ready;
                        v.expanded = None;
                        if conflict {
                            v.dashboard.load(cx);
                        }
                    },
                ));
            actions = if busy {
                actions.child(hint(t!("hub.dashboard.saving")))
            } else {
                actions.child(primary(
                    "dashboard-save",
                    Icon::Save,
                    t!("studio.save"),
                    cx,
                    Self::save_dashboard,
                ))
            };
        } else {
            actions = actions
                .child(icon_button(
                    "scan",
                    Icon::Refresh,
                    t!("hub.rgb.refresh"),
                    !loading && self.dashboard.stage != Stage::Loading,
                    cx,
                    |home, cx| {
                        Inventory::refresh(cx);
                        OpenRgbPackage::check(cx);
                        if !home.isolated {
                            home.dashboard.load(cx);
                        }
                    },
                ))
                .child(button_with(
                    "dashboard-edit",
                    Icon::Grid,
                    t!("hub.dashboard.edit"),
                    !matches!(self.dashboard.stage, Stage::Loading | Stage::ReadFailed),
                    cx,
                    |v, _| {
                        v.expanded = None;
                        v.dashboard.draft = Some(v.dashboard.saved.clone());
                        v.dashboard.stage = Stage::Ready;
                    },
                ));
        }
        let summary = if editing {
            t!("hub.dashboard.instructions").to_owned()
        } else if loading {
            t!("hub.rgb.read").to_owned()
        } else {
            t!("hub.dashboard.connected", connected)
        };
        let mut top = column().gap_2().child(
            row()
                .justify_between()
                .gap_3()
                .flex_wrap()
                .child(
                    div()
                        .font_family(DISPLAY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(27.))
                        .child(t!("hub.dashboard.title")),
                )
                .child(actions),
        );
        top = top.child(hint(summary));
        match self.dashboard.stage {
            Stage::ReadFailed => top.child(warning(t!("hub.dashboard.read_error"))),
            Stage::WriteFailed => top.child(warning(t!("hub.dashboard.save_error"))),
            Stage::Conflict => top.child(warning(t!("hub.dashboard.conflict"))),
            Stage::Saved => top.child(hint(t!("hub.dashboard.saved")).text_color(rgb(GOOD))),
            _ => top,
        }
    }

    fn gallery(
        &self,
        items: &[DeviceItem],
        keys: &BTreeMap<String, Option<usize>>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let grid = self.dashboard.grid();
        if grid.widgets.len() >= MAX_WIDGETS {
            return hint(t!("hub.dashboard.limit", MAX_WIDGETS));
        }
        let mut gallery = panel_box()
            .gap_2()
            .p_3()
            .child(card_title(t!("hub.dashboard.add")));
        let mut options = row().flex_wrap().gap_2();
        for (i, kind) in Kind::STANDARD
            .into_iter()
            .chain(Metric::ALL.into_iter().map(Kind::Metric))
            .enumerate()
        {
            if grid.can_add(&kind) {
                options = options.child(button_with(
                    format!("dashboard-add-{i}"),
                    kind.icon(),
                    kind.title(),
                    true,
                    cx,
                    move |v, cx| v.edit(Edit::Add(kind.clone()), cx),
                ));
            }
        }
        gallery = gallery.child(options);
        let mut pins = row().flex_wrap().gap_2();
        let mut any = false;
        for (key, slot) in keys {
            let Some(i) = *slot else { continue };
            let kind = Kind::Pinned(key.clone());
            let item = &items[i];
            if item.connected && grid.can_add(&kind) {
                any = true;
                pins = pins.child(
                    tile_box(format!("dashboard-pin-{i}"), false, cx)
                        .max_w(px(280.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(icon(item.report.device.kind.icon(), 16., TEXT_DIM))
                        .child(div().min_w_0().truncate().child(item.name.clone()))
                        .child(icon(Icon::Plus, 15., ACCENT))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.edit(Edit::Add(kind.clone()), cx);
                            cx.notify();
                        })),
                );
            }
        }
        gallery.when(any, |v| v.child(hint(t!("hub.dashboard.pin"))).child(pins))
    }

    fn widget_controls(
        &self,
        i: usize,
        widget: &Widget,
        columns: usize,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let title = widget.kind.title();
        let count = self.dashboard.grid().widgets.len();
        let current = widget.span(columns) as u8;
        let resize = Resize {
            index: i,
            span: current,
            start: Rc::new(Cell::new(0.)),
        };
        let next = current % columns as u8 + 1;
        let handle = row()
            .spatial_id(("widget-size", i), cx)
            .gap_1()
            .px_2()
            .h(px(30.))
            .rounded_md()
            .cursor(CursorStyle::ResizeLeftRight)
            .hover(|style| style.bg(rgb(TRACK)))
            .tooltip(|_, cx| tooltip(t!("hub.dashboard.resize").into(), cx))
            .on_drag(resize, |resize, _, window, cx| {
                resize.start.set(f32::from(window.mouse_position().x));
                cx.new(|_| Ghost(t!("hub.dashboard.resize")))
            })
            .on_click(cx.listener(move |home, _, _, cx| {
                home.edit(Edit::Resize(i, next), cx);
                cx.notify();
            }))
            .child(icon(Icon::Frame, 16., TEXT_DIM))
            .child(hint(current.to_string()));
        row()
            .gap_1()
            .child(
                row()
                    .id(("widget-drag", i))
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .h(px(30.))
                    .cursor(CursorStyle::OpenHand)
                    .tooltip(|_, cx| tooltip(t!("hub.dashboard.drag").into(), cx))
                    .on_drag(Reorder(i), move |_, _, _, cx| cx.new(|_| Ghost(title)))
                    .child(icon(Icon::Grid, 17., ACCENT))
                    .child(hint(title).min_w_0().truncate()),
            )
            .child(icon_button(
                format!("widget-left-{i}"),
                Icon::Left,
                t!("hub.dashboard.earlier"),
                i > 0,
                cx,
                move |v, cx| v.edit(Edit::Move(i, i.saturating_sub(1)), cx),
            ))
            .child(icon_button(
                format!("widget-right-{i}"),
                Icon::Right,
                t!("hub.dashboard.later"),
                i + 1 < count,
                cx,
                move |v, cx| v.edit(Edit::Move(i, i + 1), cx),
            ))
            .child(icon_button(
                format!("widget-delete-{i}"),
                Icon::Trash,
                t!("studio.remove"),
                true,
                cx,
                move |v, cx| v.edit(Edit::Remove(i), cx),
            ))
            .when(columns > 1, |v| v.child(handle))
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A phone can send an already checked release to the dashboard. The
        // PC user still has to press the same verified installer button.
        #[cfg(windows)]
        if !self.isolated && !matches!(self.update, crate::home::Updates::Downloading)
            && cx.has_global::<crate::home::PendingUpdate>()
        {
            let request = cx.remove_global::<crate::home::PendingUpdate>();
            self.update = crate::home::Updates::Result(Ok(crate::update::Status::Available(request.0)));
        }
        self.monitor(cx);
        self.animate(window, cx);
        let items = device_items(cx);
        let inventory = cx.global::<Inventory>();
        let loading = !inventory.scanned || inventory.scanning;
        let connected = items.iter().filter(|item| item.connected).count();
        let head = self.dashboard_header(connected, loading, cx);
        let grid = self.dashboard.grid();
        let editing = self.dashboard.draft.is_some() && self.dashboard.stage != Stage::Saving;
        let keys = if editing
            || grid
                .widgets
                .iter()
                .any(|w| matches!(w.kind, Kind::Pinned(_)))
        {
            identities(&items)
        } else {
            BTreeMap::new()
        };
        let mut page = panel_page().child(head);
        if editing {
            page = page.child(self.gallery(&items, &keys, cx));
        }
        if grid.widgets.is_empty() {
            page = page.child(panel_box().child(hint(t!("hub.dashboard.empty"))));
        }
        let width = f32::from(window.viewport_size().width);
        let count = columns(width);
        let usable = (width - SIDEBAR_WIDTH).min(1440.) - 48.;
        let mut tiles = div().grid().grid_cols(count as u16).gap_4().w_full();
        let readings = crate::status::shown(cx);
        let hide = grid.hide_battery(editing, readings.len());
        for (i, widget) in grid.widgets.iter().enumerate() {
            let span = match widget.kind {
                Kind::Batteries if hide => continue,
                Kind::Lighting if hide && widget.span.is_none() => count.saturating_sub(1).max(1),
                Kind::Actions if hide && widget.span.is_none() => 1,
                _ => widget.span(count),
            };
            let area =
                (usable + 16.) * span as f32 / count as f32 - 16. - if editing { 18. } else { 0. };
            let body = match &widget.kind {
                Kind::Devices => self
                    .devices_widget(i, &items, loading, area, cx)
                    .into_any_element(),
                Kind::Lighting => self.lighting_widget(area, cx).into_any_element(),
                Kind::Batteries => self.batteries_widget(&readings, cx).into_any_element(),
                Kind::Actions => self.actions_widget(area, cx).into_any_element(),
                Kind::Metric(metric) => self.metric_widget(*metric).into_any_element(),
                Kind::Pinned(key) => match keys.get(key).copied().flatten() {
                    Some(index) => self.item(i, index, &items[index], cx),
                    None => panel_box()
                        .child(card_title(widget.kind.title()))
                        .child(hint(t!("hub.dashboard.missing")))
                        .into_any_element(),
                },
            };
            let mut cell = column().min_w_0().col_span(span as u16);
            if editing {
                cell =
                    cell.rounded_xl()
                        .border_1()
                        .border_color(rgb(TRACK))
                        .bg(rgb(SIDEBAR))
                        .p_2()
                        .gap_2()
                        .drag_over::<Reorder>(|style, _, _, _| {
                            style.border_color(rgb(ACCENT)).bg(faded(ACCENT, 0.12))
                        })
                        .on_drop(cx.listener(move |v, from: &Reorder, _, cx| {
                            v.edit(Edit::Move(from.0, i), cx);
                            cx.notify();
                        }))
                        .on_drag_move::<Resize>(cx.listener(
                            move |v, event: &DragMoveEvent<Resize>, _, cx| {
                                let resize = event.drag(cx);
                                let span = resize.span(f32::from(event.event.position.x), count);
                                if count > 1
                                    && resize.index == i
                                    && v.dashboard.grid().widgets.get(i).is_some_and(|widget| {
                                        widget.span(count) != usize::from(span)
                                    })
                                {
                                    v.edit(Edit::Resize(i, span), cx);
                                    cx.notify();
                                }
                            },
                        ))
                        .child(self.widget_controls(i, widget, count, cx));
            }
            tiles = tiles.child(cell.child(body));
        }
        let content = page
            .child(tiles)
            .child(self.footer(cx))
            .w_full()
            .max_w(px(1440.));
        device_page("dashboard", div().flex().justify_center().child(content))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_resizes_in_both_directions_and_stops_at_column_limits() {
        let drag = Resize {
            index: 0,
            span: 2,
            start: Rc::new(Cell::new(500.)),
        };
        assert_eq!(drag.span(480., 3), 2);
        assert_eq!(drag.span(320., 3), 1);
        assert_eq!(drag.span(720., 3), 3);
        assert_eq!(drag.span(720., 2), 2);
    }
}
