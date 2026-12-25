//! Znak programu rysowany w kodzie: kierownica z trzema ramionami. Używają go
//! zasobnik i `build.rs` obu programów.

/// Zwraca piksele RGBA kwadratowej ikony.
pub fn rgba(size: u32, active: bool) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let (rim, spokes) = if active {
        ([255, 107, 44], [255, 255, 255])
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
                let distance = u.hypot(v);
                if (0.37..0.48).contains(&distance) {
                    first += 1;
                } else if distance < 0.37 && spoke(u, v, distance) {
                    second += 1;
                }
            }
            let total = SAMPLES * SAMPLES;
            out.extend(if second >= first { spokes } else { rim });
            out.push(((first + second) * 255 / total) as u8);
        }
    }
    out
}

/// Piasta i ramiona: dwa na boki, jedno w dół.
fn spoke(u: f32, v: f32, distance: f32) -> bool {
    distance < 0.13 || v.abs() < 0.045 || (u.abs() < 0.045 && v > 0.0)
}
