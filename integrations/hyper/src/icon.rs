//! Ikony rysowane w kodzie: `app` trafia do pliku .exe (`build.rs`),
//! a `tray` do zasobnika.
#![allow(dead_code)]

type Color = [u8; 3];

/// Mikrofon w pomarańczowym pierścieniu, do pary z ikoną Steru.
pub fn app(size: u32) -> Vec<u8> {
    render(size, |u, v| {
        let around = (u - 0.5).hypot(v - 0.5);
        let inside = |p: f32| (p - 0.5) / 0.62 + 0.5;
        if around > 0.49 {
            None
        } else if around > 0.40 {
            Some([0xff, 0x6b, 0x2c])
        } else if microphone(inside(u), inside(v)) {
            Some([0xee, 0xf0, 0xf2])
        } else {
            Some([0x16, 0x18, 0x1b])
        }
    })
}

/// Sam mikrofon w jednym kolorze. Przekreślony znaczy „wyciszony”.
pub fn tray(size: u32, color: Color, crossed: bool) -> Vec<u8> {
    render(size, |u, v| {
        let across = ((u - v) / std::f32::consts::SQRT_2).abs();
        let line = across < 0.05 && (0.08..0.92).contains(&u);
        let gap = across < 0.13;
        let shown = if crossed {
            line || (!gap && microphone(u, v))
        } else {
            microphone(u, v)
        };
        shown.then_some(color)
    })
}

/// Piksele RGBA kwadratu, w którym `paint` mówi, jaki kolor jest w punkcie.
fn render(size: u32, paint: impl Fn(f32, f32) -> Option<Color>) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut sum, mut hits) = ([0u32; 3], 0);
            for sample in 0..SAMPLES * SAMPLES {
                let at =
                    |p: u32, s: u32| (p as f32 + (s as f32 + 0.5) / SAMPLES as f32) / size as f32;
                if let Some(color) = paint(at(x, sample % SAMPLES), at(y, sample / SAMPLES)) {
                    hits += 1;
                    for (sum, part) in sum.iter_mut().zip(color) {
                        *sum += part as u32;
                    }
                }
            }
            out.extend(sum.map(|part| (part / hits.max(1)) as u8));
            out.push((hits * 255 / (SAMPLES * SAMPLES)) as u8);
        }
    }
    out
}

fn microphone(u: f32, v: f32) -> bool {
    let dx = (u - 0.5).abs();
    let capsule = dx.hypot(v - v.clamp(0.24, 0.44)) < 0.17;
    // Uchwyt w kształcie litery U
    let ring = dx.hypot((v - 0.44).max(0.0));
    let holder = (0.25..0.32).contains(&ring) && v > 0.40;
    let stem = dx < 0.035 && (0.74..0.90).contains(&v);
    let foot = dx < 0.18 && (0.87..0.94).contains(&v);
    capsule || holder || stem || foot
}
