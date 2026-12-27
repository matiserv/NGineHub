//! One surface for every panel. Input and selection use logical, unrotated
//! thousandths. Physical clipping and pixel formats belong to the renderer.
use super::*;
use gpui::{IntoElement, KeyDownEvent, Render, Window, canvas, div, img, rgb};
use ngine_core::oled::Scene;
use std::time::Instant;

const SIDEBAR: f32 = 310.;
const SPLIT: f32 = 870.;

pub(super) fn quick(display: Display) -> [Kind; 6] {
    use Kind::*;
    if display.mono {
        [
            Clock,
            Motion(Scene::Eyes),
            Binary,
            Motion(Scene::Cube),
            CpuGraph,
            Motion(Scene::Stars),
        ]
    } else {
        [
            Gradient,
            Aurora,
            Clock,
            CpuGraph,
            Motion(Scene::Waves),
            Analog,
        ]
    }
}

fn dimensions(d: Display, room: f32) -> (f32, f32) {
    let factor = ((room - 56.).max(40.) / d.width as f32).min(330. / d.height as f32);
    let factor = if d.mono && factor > 1. {
        factor.floor().min(7.)
    } else {
        factor.min(8.)
    };
    (d.width as f32 * factor, d.height as f32 * factor)
}

// Paint whole physical pixels. GPUI image sampling is linear and would
// soften both the edges of a lit dot and the single-pixel gaps in a glyph.
fn pixel_grid(frame: Arc<screen::Frame>, mono: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let dpi = window.scale_factor();
            let pitch = f32::from(bounds.size.width) * dpi / frame.width as f32;
            let origin_x = (f32::from(bounds.origin.x) * dpi).round();
            let origin_y = (f32::from(bounds.origin.y) * dpi).round();
            let gap = if mono && pitch >= 5. { 1. } else { 0. };
            let at = |origin: f32, n: u32| (origin + n as f32 * pitch).round();
            for (i, pixel) in frame.rgb.as_chunks::<3>().0.iter().enumerate() {
                if *pixel == [0, 0, 0] {
                    continue;
                }
                let x = i as u32 % frame.width;
                let y = i as u32 / frame.width;
                let (left, top) = (at(origin_x, x), at(origin_y, y));
                let (right, bottom) = (at(origin_x, x + 1), at(origin_y, y + 1));
                let rect = gpui::Bounds::new(
                    gpui::point(px(left / dpi), px(top / dpi)),
                    gpui::size(
                        px((right - left - gap) / dpi),
                        px((bottom - top - gap) / dpi),
                    ),
                );
                let color = u32::from_be_bytes([0, pixel[0], pixel[1], pixel[2]]);
                window.paint_quad(gpui::fill(rect, rgb(color)));
            }
        },
    )
    .size_full()
}

fn rotate((x, y): (f32, f32), angle: u16) -> (f32, f32) {
    match angle {
        90 => (1. - y, x),
        180 => (1. - x, 1. - y),
        270 => (y, 1. - x),
        _ => (x, y),
    }
}

#[derive(Clone, Copy)]
pub(super) enum Grab {
    Move(i32, i32),
    Resize,
}

fn masked(x: f32, y: f32, round: bool) -> bool {
    round && (x - 0.5).powi(2) + (y - 0.5).powi(2) > 0.25
}

fn hit(
    widgets: &[Widget],
    selected: usize,
    (x, y): (i32, i32),
    size: (f32, f32),
) -> Option<(usize, Grab)> {
    if let Some(w) = widgets.get(selected)
        && (x - i32::from(w.x + w.width)).abs() as f32 * size.0 < 9000.
        && (y - i32::from(w.y + w.height)).abs() as f32 * size.1 < 9000.
    {
        return Some((selected, Grab::Resize));
    }
    widgets
        .iter()
        .enumerate()
        .filter(|(_, w)| {
            (i32::from(w.x)..i32::from(w.x + w.width)).contains(&x)
                && (i32::from(w.y)..i32::from(w.y + w.height)).contains(&y)
        })
        .min_by_key(|(i, w)| {
            (
                u32::from(w.width) * u32::from(w.height),
                std::cmp::Reverse(*i),
            )
        })
        .map(|(i, w)| (i, Grab::Move(x - i32::from(w.x), y - i32::from(w.y))))
}

fn move_widget(w: &mut Widget, grab: Grab, x: i32, y: i32) {
    match grab {
        Grab::Move(a, b) => {
            let axis = |position: i32, length: u16| {
                let max = 1000i32.saturating_sub(i32::from(length)).max(0);
                let clamped = position.clamp(0, max);
                if (clamped - max / 2).abs() <= 7 {
                    max / 2
                } else {
                    clamped
                }
            };
            w.x = axis(x - a, w.width) as u16;
            w.y = axis(y - b, w.height) as u16;
        }
        Grab::Resize => {
            w.width = (x - i32::from(w.x)).clamp(1, 1000 - i32::from(w.x)) as u16;
            w.height = (y - i32::from(w.y)).clamp(1, 1000 - i32::from(w.y)) as u16;
        }
    }
}

fn symbol(kind: Kind) -> Icon {
    match kind {
        Kind::Instrument(screen::Instrument::Battery) => Icon::Battery,
        Kind::Clock | Kind::TrackTime => Icon::Clock,
        Kind::Analog => Icon::Analog,
        Kind::Binary => Icon::Binary,
        Kind::Date => Icon::Calendar,
        Kind::Text => Icon::Text,
        Kind::Track | Kind::Artist | Kind::TrackBar => Icon::Note,
        Kind::Media => Icon::Image,
        Kind::Rgb | Kind::Gradient => Icon::Lamp,
        Kind::Motion(_) | Kind::Aurora => Icon::Motion,
        _ => Icon::Graph,
    }
}

impl Studio {
    fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.history.pop() {
            self.draft = old;
            self.observed = self.draft.clone();
            self.last_edit = None;
            self.changed_page();
            cx.notify();
        }
    }

    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if self.field.is_some() {
            return self.field_key(e, cx);
        }
        if !self.chosen || self.mode != Mode::Canvas {
            return false;
        }
        let key = &e.keystroke;
        if key.modifiers.control && key.key == "z" {
            self.undo(cx);
            return true;
        }
        let Some(w) = self.draft.widgets.get_mut(self.selected) else {
            return false;
        };
        let Display { width, height, .. } = self.target.2;
        let delta = if key.modifiers.shift { 8. } else { 1. };
        let angle = self.draft.rotation;
        let step = |size| (delta * 1000.0_f32 / size as f32).round().max(1.) as i32;
        let (dx, dy) = match key.key.as_str() {
            "left" => (-step(width), 0),
            "right" => (step(width), 0),
            "up" => (0, -step(height)),
            "down" => (0, step(height)),
            "delete" => {
                self.draft.widgets.remove(self.selected);
                self.selected = self.selected.saturating_sub(1);
                cx.notify();
                return true;
            }
            _ => return false,
        };
        let (dx, dy) = match angle {
            90 => (dy, -dx),
            180 => (-dx, -dy),
            270 => (-dy, dx),
            _ => (dx, dy),
        };
        w.x = (i32::from(w.x) + dx).clamp(0, i32::from(1000 - w.width)) as u16;
        w.y = (i32::from(w.y) + dy).clamp(0, i32::from(1000 - w.height)) as u16;
        cx.notify();
        true
    }

    fn stage(&self, room: f32, cx: &mut Context<Self>) -> gpui::Div {
        let display = self.target.2;
        let can_zoom = display.width as f32 / self.dpi + 56. <= room;
        let (width, height) = if self.native_size && can_zoom {
            (
                display.width as f32 / self.dpi,
                display.height as f32 / self.dpi,
            )
        } else {
            dimensions(display, room)
        };
        let angle = self.draft.rotation;
        let mut area = div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .bg(rgb(0))
            .overflow_hidden()
            .when(display.round, |v| v.rounded_full());
        if let Some(preview) = &self.image {
            area = if let Some(frame) = &preview.dots
                && width * self.dpi >= display.width as f32
            {
                area.child(pixel_grid(frame.clone(), display.mono))
            } else {
                area.child(img(preview.image.clone()).size_full())
            };
        } else {
            area = area.child(
                row()
                    .size_full()
                    .justify_center()
                    .child(hint(format!("{}…", t!("screenui.preview")))),
            );
        }
        if let Some(w) = self.draft.widgets.get(self.selected) {
            let (x, y) = rotate((w.x as f32 / 1000., w.y as f32 / 1000.), angle);
            let (a, b) = rotate(
                (
                    (w.x + w.width) as f32 / 1000.,
                    (w.y + w.height) as f32 / 1000.,
                ),
                angle,
            );
            let circle = display.round && w.width == 1000 && w.height == 1000;
            area = area
                .child(
                    div()
                        .absolute()
                        .left(px(x.min(a) * width))
                        .top(px(y.min(b) * height))
                        .w(px((x - a).abs() * width))
                        .h(px((y - b).abs() * height))
                        .border_1()
                        .border_color(rgb(ACCENT))
                        .when(circle, |v| v.rounded_full()),
                )
                .when(!masked(a, b, display.round), |v| {
                    v.child(
                        div()
                            .absolute()
                            .left(px((a * width - 5.).clamp(0., (width - 10.).max(0.))))
                            .top(px((b * height - 5.).clamp(0., (height - 10.).max(0.))))
                            .size(px(10.))
                            .rounded_sm()
                            .bg(rgb(ACCENT)),
                    )
                });
        }
        let moving = self.dragging.as_deref() == Some("screen-grab");
        area = area
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|v, _, window, cx| window.focus(&v.focus, cx)),
            )
            .child(drag_area(
                "screen-grab".into(),
                0.,
                self,
                cx,
                move |v, (x, y), cx| {
                    let (u, t) = rotate((x, y), 360 - angle);
                    let point = ((1000. * u).round() as i32, (1000. * t).round() as i32);
                    if !moving {
                        v.grab = None;
                        if masked(x, y, display.round) {
                            return;
                        }
                        let size = if angle.is_multiple_of(180) {
                            (width, height)
                        } else {
                            (height, width)
                        };
                        if let Some((index, grab)) = hit(&v.draft.widgets, v.selected, point, size)
                        {
                            v.selected = index;
                            v.grab = Some(grab);
                            v.field = None;
                            v.last_edit = None;
                        }
                    } else if let Some(grab) = v.grab
                        && let Some(w) = v.draft.widgets.get_mut(v.selected)
                    {
                        move_widget(w, grab, point.0, point.1);
                    }
                    cx.notify();
                },
            ));
        let footer = row()
            .gap_3()
            .justify_between()
            .child(div().flex_1().min_w_0().child(hint(t!("screenui.drag"))))
            .children(can_zoom.then(|| {
                tile("screen-1to1", "1∶1", self.native_size, cx, |v, cx| {
                    v.native_size = !v.native_size;
                    cx.notify();
                })
            }))
            .child(icon_button(
                "screen-undo",
                Icon::Undo,
                t!("oled.editor.undo"),
                !self.history.is_empty(),
                cx,
                Self::undo,
            ));
        panel_box()
            .bg(rgb(BACKGROUND))
            .gap_2()
            .child(
                row().justify_center().py_3().child(
                    div()
                        .p_2()
                        .bg(rgb(0))
                        .border_1()
                        .border_color(rgb(TRACK))
                        .when(display.round, |v| v.rounded_full())
                        .when(!display.round, |v| v.rounded_lg())
                        .child(area),
                ),
            )
            .child(footer)
    }

    fn page_name(&self, i: usize) -> String {
        self.draft
            .page(i)
            .map(|p| p.name)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{} {}", t!("oled.page.details"), i + 1))
    }

    fn pages(&self, cx: &mut Context<Self>) -> gpui::Div {
        let index = self.draft.active_page;
        let count = self.draft.page_count();
        let tools = row()
            .gap_1()
            .flex_wrap()
            .child(icon_button(
                "page-left",
                Icon::Left,
                t!("oled.page.left"),
                index > 0,
                cx,
                move |v, cx| {
                    if v.draft.move_page(index.saturating_sub(1)) {
                        v.changed_page();
                        cx.notify();
                    }
                },
            ))
            .child(icon_button(
                "page-right",
                Icon::Right,
                t!("oled.page.right"),
                index + 1 < count,
                cx,
                move |v, cx| {
                    if v.draft.move_page(index + 1) {
                        v.changed_page();
                        cx.notify();
                    }
                },
            ))
            .child(icon_button(
                "page-copy",
                Icon::Copy,
                t!("oled.page.copy"),
                count < screen::MAX_PAGES,
                cx,
                move |v, cx| {
                    let name = format!("{}{}", v.page_name(index), t!("oled.page.copy_suffix"));
                    if v.draft.duplicate_page(name.chars().take(64).collect()) {
                        v.changed_page();
                        cx.notify();
                    }
                },
            ))
            .child(icon_button(
                "page-delete",
                Icon::Trash,
                t!("oled.page.delete"),
                count > 1,
                cx,
                |v, cx| {
                    if v.draft.remove_page() {
                        v.changed_page();
                        cx.notify();
                    }
                },
            ))
            .child(button_with(
                "page-add",
                Icon::Plus,
                t!("oled.page.add"),
                count < screen::MAX_PAGES,
                cx,
                |v, cx| {
                    if v.draft.add_page(String::new()) {
                        v.changed_page();
                        cx.notify();
                    }
                },
            ));
        let d = self.target.2;
        let scale = (128. / d.width as f32).min(64. / d.height as f32).min(1.);
        let pages = (0..count)
            .map(|i| {
                let active = index == i;
                let preview = if active {
                    self.image.as_ref().map(|f| &f.image)
                } else {
                    self.thumbnails.get(i)
                };
                tile_box(format!("screen-page-{i}"), active, cx)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.draft.active_page != i && v.draft.select_page(i) {
                            v.changed_page();
                            cx.notify();
                        }
                    }))
                    .child(
                        column()
                            .items_center()
                            .gap_1()
                            .w(px(128.))
                            .child(
                                row()
                                    .justify_center()
                                    .bg(rgb(0))
                                    .w_full()
                                    .h(px(64.))
                                    .rounded_md()
                                    .children(preview.map(|p| {
                                        img(p.clone())
                                            .w(px(scale * d.width as f32))
                                            .h(px(scale * d.height as f32))
                                    })),
                            )
                            .child(hint(self.page_name(i)).max_w(px(116.)).truncate()),
                    )
            })
            .collect::<Vec<_>>();
        panel_box()
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .flex_wrap()
                    .child(card_title(t!("oled.page.title")))
                    .child(tools),
            )
            .child(row().gap_2().flex_wrap().children(pages))
    }

    fn layers(&self, cx: &mut Context<Self>) -> gpui::Div {
        let selected = self.selected;
        let layers = self
            .draft
            .widgets
            .iter()
            .enumerate()
            .rev()
            .map(|(i, w)| {
                let reading = self
                    .image
                    .as_ref()
                    .and_then(|p| p.readings.get(i))
                    .and_then(|s| s.clone());
                navigation_item(
                    format!("screen-layer-{i}"),
                    label(w.kind),
                    symbol(w.kind),
                    selected == i,
                    cx,
                    move |v, cx| {
                        v.selected = i;
                        v.field = None;
                        cx.notify();
                    },
                )
                .child(div().flex_1())
                .children(reading.map(|value| {
                    hint(value)
                        .max_w(px(112.))
                        .truncate()
                        .text_color(rgb(if selected == i { TEXT } else { TEXT_DIM }))
                }))
                .when(!self.target.2.mono, |row| {
                    row.child(div().flex_none().size(px(9.)).rounded_full().bg(rgb(
                        u32::from_be_bytes([0, w.color[0], w.color[1], w.color[2]]),
                    )))
                })
            })
            .collect::<Vec<_>>();
        let name = text_field(
            "screen-page-name",
            &self.draft.page_name,
            t!("oled.page.untitled"),
            self,
            cx,
            |v, name, _| {
                v.draft.page_name = name.chars().filter(|c| !c.is_control()).take(64).collect();
            },
        );
        panel_box()
            .gap_3()
            .child(card_title(t!("oled.page.details")))
            .child(labeled(t!("oled.page.name"), name))
            .child(
                column()
                    .gap_1()
                    .child(hint(t!("oled.page.layers")))
                    .children(layers),
            )
            .child(divider())
            .child(self.edit_widget(cx))
    }

    fn palette(&self, cx: &mut Context<Self>) -> gpui::Div {
        let items = self
            .samples
            .iter()
            .enumerate()
            .map(|(i, (kind, sample))| {
                let kind = *kind;
                tile_box(format!("quick-{i}"), false, cx)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.draft.widgets.len() >= 64 {
                            return;
                        }
                        let mut w = Widget::new(kind);
                        if !v.target.2.mono {
                            w.color = [67, 220, 183];
                        }
                        if matches!(kind, Kind::Gradient | Kind::Aurora) {
                            v.selected = 0;
                            v.draft.widgets.insert(0, w);
                        } else {
                            if !v.draft.widgets.is_empty() {
                                w.width = 500;
                                w.height = 500;
                                w.x = 250;
                                w.y = 250;
                            }
                            v.selected = v.draft.widgets.len();
                            v.draft.widgets.push(w);
                        }
                        v.field = None;
                        cx.notify();
                    }))
                    .child(
                        column()
                            .w(px(100.))
                            .gap_1()
                            .items_center()
                            .child(img(sample.clone()).w(px(100.)).h(px(50.)).rounded_md())
                            .child(hint(label(kind)).max_w(px(100.)).truncate()),
                    )
            })
            .collect::<Vec<_>>();
        card(t!("screenui.new")).child(row().flex_wrap().gap_2().children(items))
    }
}

impl Studio {
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.grab.is_some() && self.dragging.is_none() {
            self.grab = None;
        }
        if self.observed != self.draft {
            if self
                .last_edit
                .is_none_or(|t| t.elapsed() > Duration::from_millis(600))
            {
                if self.history.len() >= 24 {
                    self.history.remove(0);
                }
                self.history.push(std::mem::take(&mut self.observed));
            }
            self.observed.clone_from(&self.draft);
            self.last_edit = Some(Instant::now());
        }
        if self.tick {
            return;
        }
        if !self.target.0.starts_with("demo/")
            && self
                .lease_checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.lease_checked = Some(Instant::now());
            let id = self.target.0.clone();
            cx.spawn(async move |entity, cx| {
                let (id, active) = cx
                    .background_spawn(async move {
                        let active = screen::overridden(&id);
                        (id, active)
                    })
                    .await;
                let _ = entity.update(cx, |v, cx| {
                    if v.target.0 == id && v.overridden != active {
                        v.overridden = active;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        if let Ok(mut preview) = self.frames.try_recv()
            && preview.revision == self.revision
        {
            if !preview.samples.is_empty() {
                self.samples = std::mem::take(&mut preview.samples);
            }
            if !preview.thumbnails.is_empty() {
                self.thumbnails = std::mem::take(&mut preview.thumbnails);
            }
            self.image = Some(preview);
        }
        if self.mode == Mode::Canvas && self.draft.valid() {
            let refresh = self.samples.is_empty()
                || self.draft.page_count() > 1 && self.thumbnails.is_empty();
            let layout = if refresh {
                self.draft.clone()
            } else {
                self.draft.preview()
            };
            let _ = self
                .request
                .try_send((self.revision, layout, self.target.2, refresh));
        }
        self.tick = true;
        cx.spawn(async move |entity, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let _ = entity.update(cx, |v, cx| {
                v.tick = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn header(
        &self,
        list: Vec<Target>,
        connected: bool,
        demo: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let d = self.target.2;
        let mut detail = format!(
            "{} × {}  ·  {}",
            d.width,
            d.height,
            if d.mono {
                t!("screenui.dither")
            } else {
                t!("screenui.color")
            }
        );
        if d.round {
            detail.push_str("  ·  ");
            detail.push_str(t!("screenui.round"));
        }
        let name = if self.chosen {
            caption(&self.target)
        } else {
            t!("screenui.choose_display").to_owned()
        };
        let chooser = select(
            "display",
            "",
            name,
            list.iter().map(|t| caption(t).into()).collect(),
            self,
            cx,
            move |v, i, cx| {
                if let Some(t) = list.get(i)
                    && v.target.0 != t.0
                {
                    v.choose(t.clone(), cx);
                    cx.notify();
                }
            },
        );
        let header = heading(
            t!("screenui.title"),
            if self.chosen {
                detail
            } else {
                t!("screenui.choose_display").to_owned()
            },
        )
        .flex_wrap()
        .child(div().min_w_0().w(px(400.)).max_w_full().child(chooser));
        if !self.chosen {
            return column().gap_3().child(header);
        }
        let mut actions = row().gap_2().flex_wrap();
        let finite = !demo && screen::upload_only(&self.target.0);
        if finite {
            let frame = self
                .image
                .as_ref()
                .filter(|p| !p.failed && p.revision == self.revision)
                .and_then(|p| p.dots.clone());
            let ready = connected
                && !self.damaged
                && !self.uploading
                && frame.is_some()
                && self.draft.valid()
                && self.draft == self.observed;
            actions = actions.child(hint(t!("screenui.transfer_hint")));
            let id = self.target.0.clone();
            for clock in [false, true] {
                if clock && !screen::has_clock(&id) {
                    continue;
                }
                let frame = frame.clone();
                let expected = id.clone();
                let revision = self.revision;
                let label = if clock {
                    t!("screenui.show_clock")
                } else if self.uploading {
                    t!("screenui.transferring")
                } else {
                    t!("screenui.transfer")
                };
                actions = actions.child(button(
                    if clock {
                        "screen-clock"
                    } else {
                        "screen-transfer"
                    },
                    label,
                    if clock {
                        connected && !self.uploading
                    } else {
                        ready
                    },
                    cx,
                    move |v: &mut Self, cx| {
                        if v.uploading
                            || v.target.0 != expected
                            || (!clock && v.revision != revision)
                        {
                            return;
                        }
                        let (id, _, display) = v.target.clone();
                        let layout = v.draft.clone();
                        let pixels = frame.clone();
                        v.uploading = true;
                        v.notice = None;
                        cx.spawn(async move |this, cx| {
                            let key = id.clone();
                            let result = cx
                                .background_spawn(async move {
                                    if clock {
                                        screen::sync_clock(&key).is_ok()
                                    } else {
                                        pixels.is_some_and(|frame| {
                                            screen::upload(&key, display, &layout, (*frame).clone())
                                                .is_ok()
                                        })
                                    }
                                })
                                .await;
                            let _ = this.update(cx, |v, cx| {
                                v.uploading = false;
                                if v.target.0 == id {
                                    v.notice = Some(if result {
                                        t!("screenui.sent")
                                    } else {
                                        t!("screenui.transfer_failed")
                                    });
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                        cx.notify();
                    },
                ));
            }
        } else if !demo {
            actions = actions.child(hint(t!("screenui.use"))).child(toggle(
                "screen-enable",
                self.draft.enabled,
                cx,
                |v, _| {
                    v.draft.enabled = !v.draft.enabled;
                    if !v.draft.enabled {
                        v.draft.app_content = false;
                    }
                },
            ));
        }
        actions = actions.child(icon_button(
            "screen-reload",
            Icon::Refresh,
            t!("screenui.reset"),
            true,
            cx,
            |v, cx| {
                v.reset(cx);
                cx.notify();
            },
        ));
        if !demo && !self.damaged {
            let apply = |v: &mut Self, cx: &mut Context<Self>| {
                let still_here = screen::displays()
                    .iter()
                    .any(|d| d.0 == v.target.0 && d.2 == v.target.2);
                v.notice = Some(if !still_here {
                    t!("screenui.offline")
                } else {
                    match screen::save_if_unchanged(
                        &v.target.0,
                        v.existed.then_some(&v.before),
                        &v.draft,
                    ) {
                        Ok(true) => {
                            v.before.clone_from(&v.draft);
                            v.imported = None;
                            v.existed = true;
                            t!("screenui.ok")
                        }
                        Ok(false) => t!("screenui.conflict"),
                        Err(_) => t!("screenui.fail"),
                    }
                });
                cx.notify();
            };
            actions = actions.child(
                if connected
                    && self.draft.valid()
                    && (self.draft != self.before || self.imported.is_some())
                {
                    primary("screen-save", Icon::Save, t!("screenui.save"), cx, apply)
                } else {
                    button_with(
                        "screen-save",
                        Icon::Save,
                        t!("screenui.save"),
                        false,
                        cx,
                        apply,
                    )
                },
            );
        }
        let menu = local_tabs(
            "screen-tabs",
            self.mode,
            [
                (Mode::Canvas, t!("screenui.layout"), Icon::Grid),
                (Mode::Settings, t!("screenui.display_settings"), Icon::Gear),
            ],
            cx,
            |v, mode, cx| {
                v.mode = mode;
                v.field = None;
                cx.notify();
            },
        );
        let bar = row()
            .flex_wrap()
            .justify_between()
            .gap_2()
            .child(menu)
            .child(actions);
        let mut body = column().gap_2().child(header).child(bar);
        let message = if self.damaged {
            Some(t!("screenui.damaged"))
        } else if !connected {
            Some(t!("screenui.offline"))
        } else if demo {
            Some(t!("screenui.empty"))
        } else if self.image.as_ref().is_some_and(|p| p.failed) {
            Some(t!("screenui.bad"))
        } else if let Some(note) = self.notice
            && (note != t!("screenui.ok") || self.draft == self.before)
        {
            Some(note)
        } else if self.overridden {
            Some(t!("screenui.busy"))
        } else if self.draft != self.before {
            Some(t!("screenui.pending"))
        } else {
            None
        };
        if let Some(msg) = message {
            body = body.child(hint(msg));
        }
        if let Some(skipped) = self.imported {
            let text = if skipped == 0 {
                t!("screenui.imported").to_owned()
            } else {
                format!(
                    "{}  ·  {} {}",
                    t!("screenui.imported"),
                    t!("screenui.skipped"),
                    skipped
                )
            };
            body = body.child(hint(text).when(skipped > 0, |v| v.text_color(rgb(WARNING))));
        }
        body
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.dpi = window.scale_factor();
        let mut targets = targets();
        if !self.chosen
            && let Some(instance) = crate::selected_device(cx)
        {
            let ids = screen::display_ids(instance);
            if !ids.is_empty() {
                targets.retain(|d| ids.contains(&d.0));
            }
        }
        // The shell can be opened before the first inventory scan finishes.
        if self.target.0.starts_with("demo/")
            && targets.first().is_some_and(|t| !t.0.starts_with("demo/"))
            && self.draft == self.before
        {
            if let [only] = targets.as_slice() {
                self.choose(only.clone(), cx);
            } else {
                self.chosen = false;
                self.target.0.clear();
            }
        }
        let demo = self.target.0.starts_with("demo/");
        let connected = targets
            .iter()
            .any(|t| t.0 == self.target.0 && t.2 == self.target.2);
        if self.chosen {
            self.refresh(cx);
        }
        let entity = cx.weak_entity();
        let ruler = canvas(
            move |bounds, _, cx| {
                let width = f32::from(bounds.size.width);
                if let Some(view) = entity.upgrade()
                    && (view.read(cx).width - width).abs() > 0.5
                {
                    cx.defer(move |cx| {
                        view.update(cx, |v, cx| {
                            v.width = width;
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let mut body = column()
            .relative()
            .gap_3()
            .w_full()
            .max_w(px(1520.))
            .child(ruler)
            .child(self.header(targets.clone(), connected, demo, cx));
        if !self.chosen {
            let choices = targets.into_iter().enumerate().map(|(i, t)| {
                let d = t.2;
                let caption_text = caption(&t);
                let scale = (132. / d.width as f32).min(76. / d.height as f32);
                tile_box(format!("display-{i}"), false, cx)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.choose(t.clone(), cx);
                        cx.notify();
                    }))
                    .child(
                        column()
                            .items_center()
                            .gap_2()
                            .w(px(224.))
                            .child(
                                row().h(px(90.)).justify_center().child(
                                    row()
                                        .justify_center()
                                        .w(px(d.width as f32 * scale))
                                        .h(px(d.height as f32 * scale))
                                        .bg(rgb(0))
                                        .border_1()
                                        .border_color(rgb(TRACK))
                                        .when(d.round, |v| v.rounded_full())
                                        .when(!d.round, |v| v.rounded_md())
                                        .child(icon(
                                            Icon::Screen,
                                            22.,
                                            if d.mono { TEXT } else { GOOD },
                                        )),
                                ),
                            )
                            .child(hint(caption_text)),
                    )
            });
            body = body.child(row().gap_3().flex_wrap().children(choices));
        } else if self.mode == Mode::Settings {
            body = body
                .child(self.settings(cx))
                .child(hint(t!("screenui.missing")));
        } else if self.width > 0. {
            let wide = self.width >= SPLIT;
            let room = self.width - if wide { SIDEBAR + 16. } else { 0. };
            let preview = column()
                .min_w_0()
                .gap_3()
                .when(wide, |v| v.flex_1())
                .when(!wide, |v| v.w_full())
                .child(self.stage(room, cx))
                .child(self.pages(cx))
                .child(self.palette(cx));
            let inspector = self
                .layers(cx)
                .flex_none()
                .when(wide, |v| v.w(px(SIDEBAR)))
                .when(!wide, |v| v.w_full());
            body = body.child(
                div()
                    .flex()
                    .gap_4()
                    .items_start()
                    .when(!wide, |v| v.flex_col())
                    .child(preview)
                    .child(inspector),
            );
        }
        device_page("screens", panel_page().items_center().child(body))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|v, e, _, cx| {
                if v.key(e, cx) {
                    cx.stop_propagation();
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_orientations_have_an_inverse_and_round_displays_reject_corners() {
        for angle in [0, 90, 180, 270] {
            let p = (0.125, 0.75);
            assert_eq!(rotate(rotate(p, angle), 360 - angle), p);
        }
        assert!(masked(0., 0., true));
        assert!(!masked(0.5, 0.5, true));
        assert!(!masked(0., 0., false));
    }

    #[test]
    fn selection_prefers_small_layers_and_does_not_drag_them_out_of_view() {
        let mut small = Widget::new(Kind::Clock);
        small.width = 300;
        small.height = 200;
        let (_, grab) = hit(
            &[Widget::default(), small.clone()],
            0,
            (123, 50),
            (640., 200.),
        )
        .filter(|(index, _)| *index == 1)
        .unwrap();
        move_widget(&mut small, grab, 1000, 1000);
        assert_eq!((small.x, small.y), (700, 800));
        move_widget(&mut small, Grab::Resize, 0, 0);
        assert_eq!((small.width, small.height), (1, 1));
    }

    #[test]
    fn palette_and_size_follow_capabilities_without_brand_branching() {
        for d in [
            Display {
                width: 128,
                height: 40,
                mono: true,
                round: false,
            },
            Display {
                width: 480,
                height: 480,
                round: true,
                mono: false,
            },
        ] {
            assert_eq!(options(d).contains(&Kind::Gradient), !d.mono);
            assert!(options(d).contains(&Kind::CpuGraph));
            assert!(quick(d).iter().all(|effect| options(d).contains(effect)));
            for room in [360., 560., 960., 1450.] {
                let (w, h) = dimensions(d, room);
                assert!(w + 55. <= room && h <= 331.);
                assert!((w / h - d.width as f32 / d.height as f32).abs() < 0.01);
            }
        }
    }
}
