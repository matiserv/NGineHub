//! A reproducible CPU-only check. No driver, SDK, sensor, display or file input.
use ngine_core::screen::{Display, Kind, Layout, Renderer, Widget};
use std::{hint::black_box, time::Instant};

fn main() {
    for (width, height, mono, round) in [
        (128, 40, true, false),
        (320, 240, false, false),
        (480, 480, false, true),
    ] {
        let display = Display {
            width,
            height,
            round,
            mono,
        };
        let mut renderer = Renderer::default();
        let mut layout = Layout {
            widgets: vec![Widget {
                kind: Kind::Text,
                text: "12:34:56".into(),
                ..Widget::default()
            }],
            ..Default::default()
        };
        if !mono {
            layout.widgets.insert(
                0,
                Widget {
                    color: [32, 60, 130],
                    ..Widget::new(Kind::Gradient)
                },
            );
        }
        let label = layout.widgets.last_mut().unwrap().text.clone();
        let bytes = renderer.render(&layout, display).rgb.len();
        assert_eq!(bytes, width as usize * height as usize * 3);
        for changing in [false, true] {
            let mut timings = Vec::new();
            for i in 0..60 {
                if changing {
                    layout.widgets.last_mut().unwrap().text = format!("12:34:{i:02}");
                }
                let start = Instant::now();
                black_box(renderer.render(&layout, display));
                timings.push(start.elapsed().as_micros());
            }
            timings.sort_unstable();
            println!(
                "{width}x{height} rgb={bytes} changing={changing} p50={}us p95={}us",
                timings[29], timings[56]
            );
        }
        assert_ne!(label, layout.widgets.last().unwrap().text);
    }
}
