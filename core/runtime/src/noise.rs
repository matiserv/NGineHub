//! Liczby, które wyglądają na losowe, ale dla tych samych danych są te same.
//! Dzięki temu efekt nie musi pamiętać położenia każdej iskry.

/// Od 0.0 do 1.0.
pub fn rnd(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_add(0x7F4A_7C15).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0xff_ffff) as f32 / 0x100_0000 as f32
}

/// Gładki szum: sąsiednie miejsca mają podobne wartości.
pub fn smooth(x: f32, y: f32) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty) = (ease(x - left), ease(y - top));
    let at = |dx: i32, dy: i32| rnd((left as i32 + dx) as u32, (top as i32 + dy) as u32);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    mix(mix(at(0, 0), at(1, 0), tx), mix(at(0, 1), at(1, 1), tx), ty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_spread_evenly_and_repeat() {
        let mean = (0..4000).map(|n| rnd(n / 60, n % 60)).sum::<f32>() / 4000.0;
        assert!((mean - 0.5).abs() < 0.03, "{mean}");
        assert_eq!(rnd(7, 9), rnd(7, 9));
        assert!((smooth(3.2, -4.7) - smooth(3.21, -4.7)).abs() < 0.05);
    }
}
