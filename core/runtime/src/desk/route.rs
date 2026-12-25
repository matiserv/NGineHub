//! Kierunek i zasięg efektu na mapie. Tło jest zawsze próbkowane w miejscu
//! rzeczywistej diody, nawet gdy trasa obraca lub skraca wzór.
use super::Point;
use crate::layout::{HEIGHT, WIDTH};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Route {
    pub enabled: bool,
    pub start: Point,
    pub end: Point,
    pub width: f32,
}

impl Default for Route {
    fn default() -> Self {
        Self {
            enabled: false,
            start: Point { x: 18., y: 25. },
            end: Point { x: 46., y: 25. },
            width: 0.25,
        }
    }
}

impl Route {
    pub fn radius(self) -> f32 {
        1. + self.width * 23.
    }

    pub(super) fn valid(self) -> bool {
        (0.0..=1.0).contains(&self.width)
            && [self.start, self.end]
                .iter()
                .all(|p| (0.0..=WIDTH).contains(&p.x) && (0.0..=HEIGHT).contains(&p.y))
    }

    /// Wyznaczamy wersor tylko raz na klatkę lub impuls.
    pub(super) fn lane(self, origin: Point) -> Lane {
        let dx = self.end.x - origin.x;
        let dy = self.end.y - origin.y;
        let length = dx.hypot(dy);
        let (x, y) = if length < 0.001 {
            (1., 0.)
        } else {
            (dx / length, dy / length)
        };
        Lane {
            origin,
            x,
            y,
            length,
            radius: self.radius(),
        }
    }
}

#[derive(Debug)]
pub(super) struct Lane {
    origin: Point,
    x: f32,
    y: f32,
    length: f32,
    radius: f32,
}

impl Lane {
    /// Przestrzeń lokalna biegnie od początku do celu. Niewielki margines
    /// na końcach pozwala oświetlić również diody wokół wybranego punktu.
    pub fn project(&self, at: Point) -> (Point, f32) {
        let dx = at.x - self.origin.x;
        let dy = at.y - self.origin.y;
        let forward = dx * self.x + dy * self.y;
        let side = dy * self.x - dx * self.y;
        let past = (-forward).max(forward - self.length).max(0.);
        let edge = |d: f32, radius: f32| ((1. - d / radius) * 4.).clamp(0., 1.);
        let (u, level) = if self.length < 0.001 {
            (0.5, edge(dx.hypot(dy), self.radius))
        } else {
            let strength = edge(side.abs(), self.radius) * edge(past, self.radius.min(2.));
            ((forward / self.length).clamp(0., 1.), strength)
        };
        let v = (0.5 + side / (self.radius * 2.)).clamp(0., 1.);
        (
            Point {
                x: u * WIDTH,
                y: v * HEIGHT,
            },
            level,
        )
    }
}
