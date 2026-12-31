//! Podpisy odpowiadają fizycznym strefom, niezależnie od długości taśm.
//! Współrzędne na ilustracji nie określają kolejności wysyłania kolorów.
use super::*;
use ngine_core::openrgb::LedZone;

const PAGE: usize = 32;

fn ranges_match(zones: &[LedZone], total: usize) -> bool {
    if zones.is_empty() || zones.len() > 24 {
        return false;
    }
    let mut next = 0;
    for zone in zones {
        if zone.start != next || zone.count > total - next {
            return false;
        }
        next += zone.count;
    }
    next == total
}

fn board_place(name: &str, index: usize, total: usize) -> Place {
    match name {
        "D_LED1" => Place::right(0.79, 0.91),
        "D_LED2" => Place::right(0.79, 0.09),
        "LED_C1" => Place::left(0.38, 0.91),
        "LED_C2" => Place::left(0.38, 0.09),
        "LED_CPU" => Place::right(0.53, 0.34),
        "PCI-E Accent" => Place::left(0.34, 0.68),
        "I/O Cover" => Place::left(0.13, 0.29),
        _ => {
            let y = (index / 2) as f32 + 0.5;
            let height = total.div_ceil(2).max(1) as f32;
            if index.is_multiple_of(2) {
                Place::left(0.22, y / height)
            } else {
                Place::right(0.70, y / height)
            }
        }
    }
}

fn range_color(frame: &[Rgb], zone: &LedZone) -> Option<Rgb> {
    let colors = frame.get(zone.start..zone.start.checked_add(zone.count)?)?;
    if colors.is_empty() {
        return None;
    }
    let mut sum = [0u32; 3];
    for &Rgb(r, g, b) in colors {
        sum[0] += r as u32;
        sum[1] += g as u32;
        sum[2] += b as u32;
    }
    let [r, g, b] = sum.map(|v| (v / colors.len() as u32) as u8);
    Some(Rgb(r, g, b))
}

impl Panel {
    pub(super) fn board_zones(
        &self,
        total: usize,
        width: f32,
        paintable: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let zones = self.physical_zones();
        if !ranges_match(zones, total) {
            return None;
        }
        let mut scene = Scene {
            visibility: self.rgb_visible.clone(),
            element: Element::Motherboard,
            artwork: self.artwork,
            lights_only: self.light.has_hidden_outputs(),
            gpu_strip: None,
            accent: stage::UNLIT,
            lights: Vec::with_capacity(zones.len()),
            width,
        };
        let mut spots = Vec::with_capacity(zones.len());
        for (i, zone) in zones.iter().enumerate() {
            if zone.count > 0 && !self.light.visible(zone.start) {
                continue;
            }
            let place = board_place(&zone.name, i, zones.len());
            let colour = range_color(&self.light.frame.zones, zone).unwrap_or(stage::UNLIT);
            scene.lights.push(((place.x, place.y), colour));
            let label = self.zone_title(&zone.name);
            let value = match zone.count {
                0 => t!("studio.unknown").into(),
                1 if label == zone.name => SharedString::default(),
                1 => zone.name.clone().into(),
                n => format!("{n} LED").into(),
            };
            spots.push(Hotspot {
                target: (i, zone.start, zone.count),
                place,
                label: label.into(),
                value,
                colour: Some(colour),
                enabled: self.aliases.editing() || (paintable && zone.count > 0),
            });
        }
        Some(stage::scene(
            &self.id("board-zone"),
            scene,
            spots,
            None,
            cx,
            |panel, (index, start, count), _| {
                if !panel.select_output_alias(index) {
                    if count > 1 {
                        panel.light.zone_detail = Some((index, 0));
                    }
                    panel.light.paint_range(start, count);
                }
            },
        ))
    }

    /// Wyświetlamy jedną stronę naraz nawet dla bardzo długich taśm.
    pub(super) fn led_detail(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let zones = self.physical_zones();
        let mut tabs = row().gap_2().flex_wrap();
        let mut any = false;
        for (i, zone) in zones
            .iter()
            .enumerate()
            .filter(|(_, z)| z.count > 1 && self.light.visible(z.start))
        {
            any = true;
            let selected = self.light.zone_detail.is_some_and(|(id, _)| id == i);
            tabs = tabs.child(tile(
                self.id(format_args!("detail-{i}")),
                self.zone_title(&zone.name),
                selected,
                cx,
                move |panel, _| panel.light.zone_detail = (!selected).then_some((i, 0)),
            ));
        }
        if !any {
            return None;
        }
        let mut panel = column().gap_2().child(hint(t!("studio.led_hint"))).child(
            row()
                .flex_wrap()
                .gap_3()
                .child(card_title(t!("studio.leds")))
                .child(tabs),
        );
        let Some((id, page)) = self.light.zone_detail else {
            return Some(panel);
        };
        let Some(zone) = zones
            .get(id)
            .filter(|z| z.count > 1 && self.light.visible(z.start))
        else {
            return Some(panel);
        };
        let pages = zone.count.div_ceil(PAGE);
        let page = page.min(pages - 1);
        if pages > 1 {
            panel = panel.child(
                row()
                    .gap_2()
                    .child(button("led-prev", "−", page > 0, cx, move |view, _| {
                        view.light.zone_detail = Some((id, page.saturating_sub(1)))
                    }))
                    .child(hint(format!("{} / {}", page + 1, pages)))
                    .child(button(
                        "led-next",
                        "+",
                        page + 1 < pages,
                        cx,
                        move |view, _| view.light.zone_detail = Some((id, page + 1)),
                    )),
            );
        }
        let mut leds = row().gap_2().flex_wrap();
        for n in page * PAGE..((page + 1) * PAGE).min(zone.count) {
            let index = zone.start + n;
            let color = self
                .light
                .frame
                .zones
                .get(index)
                .copied()
                .unwrap_or(stage::UNLIT);
            use gpui::StatefulInteractiveElement;
            let led = tile_box(
                self.id(format_args!("diode-{index}")),
                self.light.look.zones.contains_key(&(index as u16)),
                cx,
            )
            .child(
                row()
                    .gap_2()
                    .child(div().size(px(14.)).rounded_full().bg(rgb(hex(color))))
                    .child((n + 1).to_string()),
            )
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |v, _, _, cx| {
                    v.light.begin_stroke();
                    v.pick_zone(index);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |v, event: &gpui::MouseMoveEvent, _, cx| {
                if v.light.painting() && event.pressed_button == Some(gpui::MouseButton::Left) {
                    v.pick_zone(index);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |v, event: &gpui::ClickEvent, _, cx| {
                if matches!(event, gpui::ClickEvent::Keyboard(_)) {
                    v.pick_zone(index);
                    cx.notify();
                }
            }));
            leds = leds.child(led);
        }
        Some(panel.child(leds.relative().child(self.rgb_visible.marker())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn zones(counts: &[usize]) -> Vec<LedZone> {
        let mut next = 0;
        counts
            .iter()
            .map(|&count| {
                let zone = LedZone {
                    name: String::new(),
                    start: next,
                    count,
                };
                next += count;
                zone
            })
            .collect()
    }

    #[test]
    fn both_boards_keep_their_connector_labels_with_empty_and_long_strips() {
        for fixed in [3, 5] {
            for length in [0, 1, 14, 512, 1024] {
                let mut counts = vec![0, length];
                counts.resize(fixed + 2, 1);
                assert!(ranges_match(&zones(&counts), fixed + length));
            }
        }
        for name in ["D_LED1", "D_LED2", "LED_C1", "LED_C2", "LED_CPU"] {
            assert_eq!(board_place(name, 0, 5), board_place(name, 3, 7));
        }
    }

    #[test]
    fn stale_ranges_do_not_cover_other_outputs() {
        let mut ports = zones(&[0, 2, 1]);
        let frame = [Rgb(120, 0, 0), Rgb(20, 0, 0), Rgb(0, 0, 255)];
        assert_eq!(range_color(&frame, &ports[0]), None);
        assert_eq!(range_color(&frame, &ports[1]), Some(Rgb(70, 0, 0)));
        assert_eq!(range_color(&frame, &ports[2]), Some(Rgb(0, 0, 255)));
        ports[2].start = 1;
        assert!(!ranges_match(&ports, frame.len()));
        assert!(!ranges_match(&zones(&[2, 2]), frame.len()));
    }
}
