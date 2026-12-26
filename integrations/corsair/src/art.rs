//! Unbranded full-size shell. The interactive keys use the hub layout.
use gpui::{
    AnyElement, IntoElement, ParentElement, Styled, div, linear_color_stop, linear_gradient, px,
    rgb,
};
use ngine_core::config::Rgb;
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, Keys, Picture, Preview},
    widgets::{hex, row},
};

const W: f32 = 24.75;
const H: f32 = 9.15;
const TOP: f32 = 1.18;
pub const ALL: &[Artwork] = &[Artwork::new(
    DeviceKind::Keyboard,
    &["K55 RGB"],
    (W, H),
    Picture::Drawn(case),
)
.keys(Keys {
    x: 1.9 / W,
    y: TOP / H,
    width: 22.5 / W,
    columns: 22.5,
})];

fn case(p: &Preview) -> AnyElement {
    let u = p.width / W;
    let rect = |x: f32, y: f32, w: f32, h: f32| {
        div()
            .absolute()
            .left(px(x * u))
            .top(px(y * u))
            .w(px(w * u))
            .h(px(h * u))
    };
    let gradient = |a, b| {
        linear_gradient(
            180.,
            linear_color_stop(rgb(a), 0.),
            linear_color_stop(rgb(b), 1.),
        )
    };
    let mut body = div()
        .flex_none()
        .relative()
        .w(px(p.width))
        .h(px(p.height))
        .child(
            rect(0.18, 7.23, W - 0.36, 1.92)
                .rounded(px(0.3 * u))
                .bg(gradient(0x34373b, 0x151619)),
        )
        .child(
            rect(0., 0., W, 7.5)
                .rounded(px(0.26 * u))
                .border_1()
                .border_color(rgb(0x50545c))
                .bg(gradient(0x303338, 0x101114)),
        )
        .child(
            rect(0.1, 0.07, W - 0.2, 0.95)
                .rounded(px(0.16 * u))
                .bg(gradient(0x151619, 0x08090a)),
        )
        .child(rect(1.69, TOP, 0.045, 5.92).bg(rgb(0x4a4b51)))
        .child(rect(0.4, 7.64, W - 0.8, 0.03).bg(rgb(0x131518)));
    if u < 10. {
        return body
            .children((0..6).map(|i| rect(0.45, TOP + i as f32, 0.89, 0.84).bg(rgb(0x616268))))
            .into_any_element();
    }
    for i in 0..7 {
        body = body.child(rect(0.58, 7.86 + 0.14 * i as f32, W - 1.16, 0.032).bg(rgb(0x17191b)));
    }
    let left = p
        .lights
        .iter()
        .find(|((x, _), _)| *x < 0.33)
        .map(|(_, c)| *c)
        .unwrap_or(Rgb(37, 39, 44));
    for n in 0..6 {
        let item = row()
            .size_full()
            .justify_center()
            .rounded(px(0.12 * u))
            .border_1()
            .border_color(rgb(hex(Rgb(69, 72, 81).mix(left, 0.55))))
            .bg(rgb(hex(Rgb(24, 25, 29).mix(left, 0.25))))
            .text_color(rgb(0xd0d5da))
            .text_size(px((0.3 * u).clamp(7., 13.)))
            .child(format!("G{}", n + 1));
        body = body.child(rect(0.38, TOP + n as f32, 0.95, 0.9).child(item));
    }
    for (n, label) in ["MR", "☼", "⊞", "◀◀", "▶Ⅱ", "▶▶", "−", "+", "×"]
        .into_iter()
        .enumerate()
    {
        let x = if n < 3 {
            0.52 + 1.04 * n as f32
        } else {
            18.66 + 0.95 * (n - 3) as f32
        };
        let button = row()
            .size_full()
            .justify_center()
            .rounded(px(u * 0.15))
            .border_1()
            .border_color(rgb(0x484b51))
            .bg(gradient(0x373a40, 0x17181a))
            .text_color(rgb(0xb7bdc8))
            .text_size(px((u * 0.24).clamp(6., 11.)))
            .child(label);
        body = body.child(rect(x, 0.25, 0.84, 0.55).child(button));
    }
    for n in 0..3 {
        body = body.child(
            rect(16.48 + 0.44 * n as f32, 0.46, 0.13, 0.13)
                .rounded_full()
                .bg(rgb(if n == 0 { 0xcad3dc } else { 0x3f454b })),
        );
    }
    body.into_any_element()
}
