//! Znak programu rysowany w kodzie: dwa suwaki w pierścieniu, czyli ChatMix.
//! Używają go zasobnik i `build.rs` obu programów.

/// Zwraca piksele RGBA kwadratowej ikony.
pub fn rgba(size: u32, active: bool) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let (ring, knobs) = if active {
        ([255, 82, 0], [255, 255, 255])
    } else {
        ([130, 130, 138], [200, 200, 206])
    };
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut first, mut second) = (0, 0);
            for sample in 0..SAMPLES * SAMPLES {
                let at = |p: u32, s: u32| {
                    (p as f32 + (s as f32 + 0.5) / SAMPLES as f32) / size as f32 - 0.5
                };
                let (u, v) = (at(x, sample % SAMPLES), at(y, sample / SAMPLES));
                if slider(u + 0.13, v, 0.08) || slider(u - 0.13, v, -0.1) {
                    second += 1;
                } else if (0.37..0.48).contains(&u.hypot(v)) {
                    first += 1;
                }
            }
            let total = SAMPLES * SAMPLES;
            out.extend(if second >= first { knobs } else { ring });
            out.push(((first + second) * 255 / total) as u8);
        }
    }
    out
}

fn slider(u: f32, v: f32, knob: f32) -> bool {
    (u.abs() < 0.03 && v.abs() < 0.24) || u.hypot(v - knob) < 0.09
}
