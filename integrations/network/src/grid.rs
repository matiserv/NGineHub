//! Ułożenie diod. Długi pasek dzieli się na odcinki, bo strona rysuje każdy
//! punkt osobno, a efektu i tak nie widać co do jednej diody.

use ngine_core::{
    config::Rgb,
    lights::{Shape, Spot},
};

pub const MOST_SPOTS: u32 = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub leds: u32,
    /// Szerokość i wysokość matrycy. Diody idą rzędami od lewej u góry.
    pub matrix: Option<(u16, u16)>,
}

impl Grid {
    /// Matryca musi obejmować wszystkie diody, inaczej jest zwykłym paskiem.
    pub fn new(leds: u32, matrix: Option<(u16, u16)>) -> Self {
        let fits = |(w, h): &(u16, u16)| *w > 1 && *h > 1 && u32::from(*w) * u32::from(*h) == leds;
        Self {
            leds,
            matrix: matrix.filter(fits),
        }
    }

    /// Ile diod w każdą stronę zajmuje jeden punkt.
    fn step(self) -> u32 {
        let (w, h) = self.size();
        let count = |step: u32| w.div_ceil(step) * h.div_ceil(step);
        (1..).find(|step| count(*step) <= MOST_SPOTS).unwrap_or(1)
    }

    fn size(self) -> (u32, u32) {
        self.matrix
            .map_or((self.leds, 1), |(w, h)| (w.into(), h.into()))
    }

    pub fn shape(self) -> Shape {
        let ((w, h), step) = (self.size(), self.step());
        let (columns, rows) = (w.div_ceil(step), h.div_ceil(step));
        let middle = |n: u32, count: u32| (n as f32 + 0.5) / count as f32;
        Shape::zones(
            (0..rows)
                .flat_map(|y| (0..columns).map(move |x| (x, y)))
                .map(|(x, y)| Spot::new(middle(x, columns), middle(y, rows))),
        )
    }

    /// Kolor każdej diody. Brakujące punkty są zgaszone.
    pub fn colors(self, zones: &[Rgb]) -> impl Iterator<Item = Rgb> + '_ {
        let ((w, _), step) = (self.size(), self.step());
        let columns = w.div_ceil(step);
        (0..self.leds).map(move |led| {
            let spot = led / w / step * columns + led % w / step;
            zones.get(spot as usize).copied().unwrap_or(Rgb(0, 0, 0))
        })
    }

    pub fn expand(self, zones: &[Rgb]) -> Vec<Rgb> {
        self.colors(zones).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(count: usize) -> Vec<Rgb> {
        (0..count)
            .map(|n| Rgb((n >> 8) as u8, n as u8, 0))
            .collect()
    }

    #[test]
    fn a_short_strip_keeps_every_led() {
        let grid = Grid::new(3, None);
        assert_eq!(grid.shape().spots().len(), 3);
        assert_eq!(grid.shape().spots()[0].y, 0.5);
        assert_eq!(grid.expand(&numbered(3)), numbered(3));
        assert_eq!(grid.expand(&numbered(1))[2], Rgb(0, 0, 0));
    }

    #[test]
    fn a_long_strip_is_divided_into_equal_pieces() {
        let grid = Grid::new(1500, None);
        let spots = grid.shape().spots().len();
        assert_eq!(spots, 500);
        let leds = grid.expand(&numbered(spots));
        assert_eq!(leds.len(), 1500);
        assert_eq!((leds[2], leds[3]), (Rgb(0, 0, 0), Rgb(0, 1, 0)));
        assert_eq!(leds[1499], numbered(500)[499]);
    }

    #[test]
    fn a_matrix_is_read_row_by_row_and_shrinks_in_both_directions() {
        let small = Grid::new(6, Some((3, 2)));
        let shape = small.shape();
        assert_eq!(shape.spots()[3], Spot::new(0.5 / 3., 0.75));
        assert_eq!(small.expand(&numbered(6)), numbered(6));
        let big = Grid::new(32 * 32, Some((32, 32)));
        assert_eq!(big.shape().spots().len(), 256);
        let leds = big.expand(&numbered(256));
        // Sąsiednie diody w obu osiach mają jeden punkt.
        assert_eq!([leds[0], leds[1], leds[32], leds[33]], [Rgb(0, 0, 0); 4]);
        assert_eq!(leds[64], numbered(17)[16]);
        assert_eq!(leds[1023], numbered(256)[255]);
    }

    #[test]
    fn a_matrix_that_does_not_cover_the_leds_is_a_strip() {
        assert_eq!(Grid::new(100, Some((8, 8))).matrix, None);
        assert_eq!(Grid::new(100, Some((100, 1))).matrix, None);
    }
}
