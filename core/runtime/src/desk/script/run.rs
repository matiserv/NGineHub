//! Wykonanie programu wierszami mapy. Każdy krok liczy od razu 64 punkty,
//! więc koszt interpretera rozkłada się na cały wiersz, a pętle mieszczą się
//! w rejestrach SIMD. Własne przybliżenia funkcji dają ten sam obraz w każdym
//! procesie, niezależnie od biblioteki systemowej i liczby urządzeń.
use super::compile::{Code, Reg, Step};
use crate::desk::media::{HEIGHT, WIDTH};
use std::f32::consts::{LN_2, LOG2_E, TAU};

pub(super) type Row = [f32; WIDTH];

/// Wszystkie wyniki mieszczą się w tym zakresie. Dzięki temu skrypt nie może
/// wytworzyć nieskończoności ani NaN, także przez dzielenie przez zero.
const LIMIT: f32 = 1e9;

#[inline(always)]
fn tame(v: f32) -> f32 {
    v.clamp(-LIMIT, LIMIT)
}

/// Dodanie tej liczby zostawia w mantysie samą część całkowitą. Podstawowe
/// SSE2 nie ma zaokrągleń, a zwykłe rzutowanie na i32 blokuje wektoryzację.
const SHIFT: f32 = 12_582_912.;
/// Powyżej tej wartości f32 nie rozróżnia już wygodnie części ułamkowych.
const EXACT: f32 = 4_000_000.;

#[inline(always)]
fn floor(v: f32) -> f32 {
    let near = (v + SHIFT) - SHIFT;
    let down = near - f32::from(u8::from(near > v));
    if v.abs() < EXACT { down } else { v }
}

/// Numer pola siatki. Sąsiednie liczby całkowite różnią się o jeden.
#[inline(always)]
fn whole(v: f32) -> u32 {
    (v.clamp(-EXACT, EXACT) + SHIFT).to_bits()
}

#[inline(always)]
fn fract(v: f32) -> f32 {
    v - floor(v)
}

/// Sinus kąta w pełnych obrotach, błąd poniżej 0,00001.
#[inline(always)]
fn sin_turns(t: f32) -> f32 {
    let t = t - floor(t + 0.5);
    let folded = if t > 0.25 {
        0.5 - t
    } else if t < -0.25 {
        -0.5 - t
    } else {
        t
    };
    let x = folded * TAU;
    let s = x * x;
    x * (1. - s * (1. / 6. - s * (1. / 120. - s * (1. / 5040. - s / 362_880.))))
}

#[inline(always)]
fn exp2(v: f32) -> f32 {
    let v = v.clamp(-126., 30.);
    let power = floor(v);
    let f = v - power;
    let part = 1.
        + f * (LN_2 + f * (0.240_226_5 + f * (0.055_504_1 + f * (0.009_618_1 + f * 0.001_333_4))));
    f32::from_bits(whole(power).wrapping_sub(whole(0.)).wrapping_add(127) << 23) * part
}

#[inline(always)]
fn log2(v: f32) -> f32 {
    let bits = v.to_bits() as i32;
    let power = ((bits >> 23) - 127) as f32;
    let m = f32::from_bits((bits & 0x7f_ffff | 0x3f80_0000) as u32);
    // Szereg atanh dla mantysy 1–2.
    let t = (m - 1.) / (m + 1.);
    let s = t * t;
    power + t * (2.885_39 + s * (0.961_797 + s * (0.577_078 + s * (0.412_199 + s * 0.4))))
}

#[inline(always)]
fn pow(a: f32, b: f32) -> f32 {
    let value = exp2(b * log2(a.max(1e-30)));
    if a > 0. {
        value
    } else if b == 0. {
        1.
    } else {
        0.
    }
}

/// Kierunek w obrotach 0–1. Zero wskazuje w prawo, 0,25 w dół mapy.
#[inline(always)]
fn angle(x: f32, y: f32) -> f32 {
    let (ax, ay) = (x.abs(), y.abs());
    let (low, high) = (ax.min(ay), ax.max(ay));
    let t = low / high.max(1e-30);
    let s = t * t;
    let atan = t
        * (0.999_978
            + s * (-0.332_623 + s * (0.193_54 + s * (-0.116_43 + s * (0.057_12 - s * 0.013_48)))));
    let turn = atan * (1. / TAU);
    let turn = if ay > ax { 0.25 - turn } else { turn };
    let turn = if x < 0. { 0.5 - turn } else { turn };
    if y < 0. { 1. - turn } else { turn }
}

#[inline(always)]
fn hash(x: u32, y: u32, z: u32) -> f32 {
    let mut h =
        x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77) ^ z.wrapping_mul(0xc2b2_ae3d);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    ((h ^ (h >> 15)) >> 8) as i32 as f32 / 16_777_216.
}

/// Pola siatki i wygładzone położenie wewnątrz nich dla całego wiersza.
type Cells = ([u32; WIDTH], Row);

#[inline(always)]
fn cells(row: &Row) -> Cells {
    let mut cells = [0; WIDTH];
    let mut inside = [0.; WIDTH];
    for i in 0..WIDTH {
        let start = floor(row[i]);
        let f = row[i] - start;
        cells[i] = whole(start);
        inside[i] = f * f * (3. - 2. * f);
    }
    (cells, inside)
}

/// Jedna warstwa szumu. Osobne, krótkie pętle kompilator zamienia na działania
/// na wielu punktach naraz, jednej długiej już nie.
#[inline(always)]
fn noise((x, u): &Cells, (y, v): &Cells, z: &[u32; WIDTH], layer: u32) -> Row {
    let mut out = [0.; WIDTH];
    for i in 0..WIDTH {
        let (x, y, z) = (x[i], y[i], z[i].wrapping_add(layer));
        let (right, below) = (x.wrapping_add(1), y.wrapping_add(1));
        let top = hash(x, y, z) * (1. - u[i]) + hash(right, y, z) * u[i];
        let bottom = hash(x, below, z) * (1. - u[i]) + hash(right, below, z) * u[i];
        out[i] = top * (1. - v[i]) + bottom * v[i];
    }
    out
}

#[inline(always)]
fn hue(h: f32, shift: f32) -> f32 {
    ((fract(h + shift) * 6. - 3.).abs() - 1.).clamp(0., 1.)
}

#[inline(always)]
fn one(a: &Row, f: impl Fn(f32) -> f32) -> Row {
    let mut out = [0.; WIDTH];
    for i in 0..WIDTH {
        out[i] = f(a[i]);
    }
    out
}

#[inline(always)]
fn two(a: &Row, b: &Row, f: impl Fn(f32, f32) -> f32) -> Row {
    let mut out = [0.; WIDTH];
    for i in 0..WIDTH {
        out[i] = f(a[i], b[i]);
    }
    out
}

#[inline(always)]
fn three(a: &Row, b: &Row, c: &Row, f: impl Fn(f32, f32, f32) -> f32) -> Row {
    let mut out = [0.; WIDTH];
    for i in 0..WIDTH {
        out[i] = f(a[i], b[i], c[i]);
    }
    out
}

#[inline(always)]
fn truth(v: bool) -> f32 {
    f32::from(u8::from(v))
}

/// Zestaw kolorów policzony raz na klatkę, od 0 do 1 z powrotem do początku.
pub(super) type Shades = [[f32; 3]; 256];

pub(super) fn run(steps: &[Step], regs: &mut [Row], shades: &Shades) {
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: procesor zgłosił obsługę AVX2.
        return unsafe { run_avx2(steps, regs, shades) };
    }
    run_steps(steps, regs, shades);
}

/// Te same działania w szerszych rejestrach. Kompilator nie łączy mnożenia
/// z dodawaniem, więc wynik jest identyczny co do bitu.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn run_avx2(steps: &[Step], regs: &mut [Row], shades: &Shades) {
    run_steps(steps, regs, shades);
}

#[inline(always)]
fn run_steps(steps: &[Step], regs: &mut [Row], shades: &Shades) {
    for step in steps {
        let [a, b, c] = step.args.map(|r| &regs[r as usize]);
        let out = match step.code {
            Code::Copy => *a,
            Code::Add => two(a, b, |a, b| tame(a + b)),
            Code::Sub => two(a, b, |a, b| tame(a - b)),
            Code::Mul => two(a, b, |a, b| tame(a * b)),
            Code::Div => two(a, b, |a, b| {
                let safe = if b == 0. { 1e-30 } else { b };
                tame(a / safe)
            }),
            Code::Mod => two(a, b, |a, b| {
                let safe = if b == 0. { 1. } else { b };
                let rest = tame(a - floor(tame(a / safe)) * safe);
                if b == 0. { 0. } else { rest }
            }),
            Code::Min => two(a, b, |a, b| if a < b { a } else { b }),
            Code::Max => two(a, b, |a, b| if a > b { a } else { b }),
            Code::Pow => two(a, b, pow),
            Code::Less => two(a, b, |a, b| truth(a < b)),
            Code::LessEqual => two(a, b, |a, b| truth(a <= b)),
            Code::Equal => two(a, b, |a, b| truth(a == b)),
            Code::Not => one(a, |a| truth(a == 0.)),
            Code::Truth => one(a, |a| truth(a != 0.)),
            Code::Select => three(a, b, c, |a, b, c| if a != 0. { b } else { c }),
            Code::Mix => three(a, b, c, |a, b, c| tame(a + (b - a) * c.clamp(0., 1.))),
            Code::Smooth => three(a, b, c, |a, b, c| {
                let span = if a == b { 1e-9 } else { b - a };
                let t = ((c - a) / span).clamp(0., 1.);
                t * t * (3. - 2. * t)
            }),
            Code::Clamp => one(a, |a| a.clamp(0., 1.)),
            Code::Abs => one(a, f32::abs),
            Code::Floor => one(a, floor),
            Code::Fract => one(a, fract),
            Code::Sqrt => one(a, |a| a.max(0.).sqrt()),
            Code::Exp => one(a, |a| exp2(a * LOG2_E)),
            Code::Sin => one(a, |a| sin_turns(a * (1. / TAU))),
            Code::Cos => one(a, |a| sin_turns(a * (1. / TAU) + 0.25)),
            Code::Wave => one(a, |a| 0.5 - 0.5 * sin_turns(a + 0.25)),
            Code::Triangle => one(a, |a| 1. - (2. * fract(a) - 1.).abs()),
            Code::Length => two(a, b, |a, b| (a * a + b * b).sqrt()),
            Code::Angle => two(a, b, angle),
            Code::Random => two(a, b, |a, b| hash(whole(floor(a)), whole(floor(b)), 0)),
            Code::Noise => noise(&cells(a), &cells(b), &[0; WIDTH], 0),
            Code::Noise3 => {
                let (x, y, (z, w)) = (cells(a), cells(b), cells(c));
                three(
                    &noise(&x, &y, &z, 0),
                    &noise(&x, &y, &z, 1),
                    &w,
                    |a, b, w| a + (b - a) * w,
                )
            }
            Code::Hsv => {
                let mut rgb = [[0.; WIDTH]; 3];
                for (row, shift) in rgb.iter_mut().zip([0., 2. / 3., 1. / 3.]) {
                    for i in 0..WIDTH {
                        let strength = b[i].clamp(0., 1.);
                        row[i] = tame(c[i] * (1. - strength + strength * hue(a[i], shift)));
                    }
                }
                regs[step.out as usize..][..3].copy_from_slice(&rgb);
                continue;
            }
            Code::Palette => {
                let mut rgb = [[0.; WIDTH]; 3];
                for i in 0..WIDTH {
                    let [r, g, b] = shades[(fract(a[i]) * 256.) as usize & 255];
                    (rgb[0][i], rgb[1][i], rgb[2][i]) = (r, g, b);
                }
                regs[step.out as usize..][..3].copy_from_slice(&rgb);
                continue;
            }
        };
        regs[step.out as usize] = out;
    }
}

pub(super) fn store(pixels: &mut [u8], y: usize, regs: &[Row], channels: [Reg; 4]) {
    debug_assert!(y < HEIGHT);
    let row = &mut pixels[y * WIDTH * 4..][..WIDTH * 4];
    for (i, reg) in channels.into_iter().enumerate() {
        for (pixel, v) in row
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(&regs[reg as usize])
        {
            pixel[i] = (v.clamp(0., 1.) * 255. + 0.5) as i32 as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_functions_stay_close_to_the_standard_ones() {
        for i in -4000..4000 {
            let v = i as f32 * 0.01;
            assert!((sin_turns(v / TAU) - v.sin()).abs() < 1e-4, "sin {v}");
            assert_eq!(floor(v), v.floor());
            let exp = v * 0.5;
            assert!(
                (exp2(exp) / exp.exp2() - 1.).abs() < 1e-3 || exp > 30.,
                "exp2 {exp}"
            );
            if v > 0. {
                assert!((log2(v) - v.log2()).abs() < 2e-3, "log2 {v}");
            }
            let (x, y) = (v.sin() * 3., v.cos() * 3.);
            let turn = (y.atan2(x) / TAU).rem_euclid(1.);
            let error = (angle(x, y) - turn).abs();
            assert!(error < 1e-3 || error > 0.999, "angle {x} {y}");
        }
        assert_eq!(floor(-4e9), -4e9);
        assert_eq!(whole(3.).wrapping_sub(whole(-2.)), 5);
        assert_eq!(pow(0., 2.), 0.);
    }
    /// Komputer bez AVX2 i komputer z AVX2 widzą ten sam obraz.
    #[test]
    fn wide_registers_do_not_change_the_result() {
        let codes = [
            Code::Div,
            Code::Mod,
            Code::Pow,
            Code::Mix,
            Code::Smooth,
            Code::Exp,
            Code::Sin,
            Code::Angle,
            Code::Random,
            Code::Noise,
            Code::Noise3,
            Code::Hsv,
            Code::Palette,
        ];
        let steps: Vec<_> = (0..)
            .zip(codes)
            .map(|(i, code)| Step {
                code,
                out: 3 + i * 3,
                args: [i * 3, 1, 2],
            })
            .collect();
        let mut regs = vec![[0.; WIDTH]; 3 + codes.len() * 3];
        for (i, row) in regs[..3].iter_mut().enumerate() {
            for (x, v) in row.iter_mut().enumerate() {
                *v = (x as f32 - 20.3) * (0.7 + i as f32);
            }
        }
        let shades = std::array::from_fn(|i| [i as f32 / 255., 0.5, 1.]);
        let mut wide = regs.clone();
        run(&steps, &mut wide, &shades);
        run_steps(&steps, &mut regs, &shades);
        let bits =
            |regs: &[Row]| -> Vec<_> { regs.iter().flatten().map(|v| v.to_bits()).collect() };
        assert_eq!(bits(&wide), bits(&regs));
    }
}
