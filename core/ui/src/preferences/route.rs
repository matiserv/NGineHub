//! Uchwyty mapy edytują profil roboczy. Dopiero Zastosuj uruchamia trasę na urządzeniach.
use super::*;
use gpui::{PathBuilder, canvas, fill, point, size};
use ngine_core::{
    desk::Point,
    layout::{HEIGHT, WIDTH},
};

pub(super) fn origin(frame: &SyncFrame, demo: Option<Point>) -> Point {
    let start = frame.profile.route.start;
    if frame.profile.mode.reactive() {
        frame
            .events
            .iter()
            .min_by(|a, b| a.age.total_cmp(&b.age))
            .map(|event| event.origin)
            .or(demo)
            .unwrap_or(start)
    } else {
        start
    }
}

impl Settings {
    pub(super) fn route_preview(
        &self,
        frame: &SyncFrame,
        start: Point,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let map = studio::sync_preview(frame, scale);
        let route = self.draft.route;
        if !route.enabled {
            return map;
        }
        let editing_start = self.move_start && !self.draft.mode.reactive();
        let endpoints = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let at = |p: Point| {
                    point(
                        bounds.left() + px(p.x * scale),
                        bounds.top() + px(p.y * scale),
                    )
                };
                let a = at(start);
                let b = at(route.end);
                let angle = (route.end.y - start.y).atan2(route.end.x - start.x);
                let (y, x) = angle.sin_cos();
                let mut line = |width: f32, color, arrow: bool| {
                    let mut path = PathBuilder::stroke(px(width));
                    path.move_to(a);
                    path.line_to(b);
                    if arrow {
                        for side in [-1., 1.] {
                            path.move_to(b);
                            path.line_to(point(
                                b.x - px(11. * x + side * 6. * y),
                                b.y - px(11. * y - side * 6. * x),
                            ));
                        }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, gpui::rgba(color));
                    }
                };
                if a != b {
                    line(route.radius() * scale * 2., (ACCENT << 8) | 0x29, false);
                    line(3.5, 0x151821df, true);
                    line(1.5, 0xf2f5ffff, true);
                }
                for (pos, active) in [(a, editing_start), (b, !editing_start)] {
                    let radius = px(if active { 5. } else { 3. });
                    let pos = point(pos.x - radius, pos.y - radius);
                    let bounds = gpui::Bounds::new(pos, size(radius * 2., radius * 2.));
                    let color = if active { ACCENT } else { 0xf2f5ff };
                    window.paint_quad(fill(bounds, rgb(color)).corner_radii(radius));
                }
            },
        )
        .absolute()
        .size_full();
        map.child(endpoints).child(drag_area(
            "route-map".into(),
            0.,
            self,
            cx,
            move |view, (u, v), _| {
                let at = Point {
                    x: u * WIDTH,
                    y: v * HEIGHT,
                };
                let route = &mut view.draft.route;
                if editing_start {
                    route.start = at;
                } else {
                    route.end = at;
                }
                view.notice = None;
            },
        ))
    }

    pub(super) fn route_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = self.draft;
        let mut controls = card(t!("hub.path.title")).child(switch(
            "route",
            t!("hub.path.enabled"),
            "",
            p.route.enabled,
            cx,
            |view, _| {
                view.draft.route.enabled = !view.draft.route.enabled;
                view.notice = None;
                view.started = Instant::now();
            },
        ));
        if p.route.enabled {
            if p.mode.reactive() {
                controls = controls.child(hint(t!("hub.path.reactive")));
            } else {
                controls = controls
                    .child(tiles(
                        "move-point",
                        self.move_start,
                        &[(true, t!("hub.path.start")), (false, t!("hub.path.end"))],
                        cx,
                        |view, v, _| view.move_start = v,
                    ))
                    .child(hint(t!("hub.path.drag")));
            }
            controls = controls.child(slider(
                "route-width",
                t!("hub.path.width"),
                p.route.width,
                format!("≈ {:.0} cm", studio::centimeters(p.route.radius() * 2.)),
                ACCENT,
                self,
                cx,
                |view, v, _| view.draft.route.width = v,
            ));
        }
        controls.child(slider(
            "effect-power",
            t!("hub.path.power"),
            p.intensity,
            percent(p.intensity),
            ACCENT,
            self,
            cx,
            |view, v, _| view.draft.intensity = v,
        ))
    }
}
