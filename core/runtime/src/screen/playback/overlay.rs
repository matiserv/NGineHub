//! Nakładki pochodzą z aktywnego źródła zewnętrznego. Nie zapisujemy
//! ich w bibliotece ekranów ani w historii przejść między stronami.
use crate::oled::{
    Align, Area, Font, Item, Kind, Page,
    render::{Bitmap, caption},
};
use std::time::Duration;

pub enum Overlay {
    Rows(Vec<u8>),
    Lines(Vec<Line>),
}

impl Overlay {
    pub fn bitmap(self, area: Area) -> Bitmap {
        match self {
            Self::Rows(data) => Bitmap::from_rows(area, data.into_iter()),
            Self::Lines(lines) => draw_lines(area, &lines),
        }
    }
}

pub enum Line {
    Text {
        text: String,
        bold: bool,
        wrap: usize,
    },
    Bar(f32),
}

fn draw_lines((width, height): Area, lines: &[Line]) -> Bitmap {
    let mut rows = Vec::new();
    for line in lines {
        match line {
            Line::Bar(value) => rows.push((None, *value)),
            Line::Text { text, bold, wrap } => {
                let columns = width / if *bold { 7 } else { 6 };
                let letters: Vec<char> = text.chars().collect();
                let mut parts: Vec<String> = letters
                    .chunks(columns.max(1))
                    .take(wrap.saturating_add(1))
                    .map(|part| part.iter().collect())
                    .collect();
                if parts.is_empty() {
                    parts.push(String::new());
                }
                rows.extend(parts.into_iter().map(|part| (Some((part, *bold)), 0.0)));
            }
        }
    }
    let step = (height / rows.len().max(1)).clamp(10, 18);
    let top = height.saturating_sub(step * rows.len()) / 2;
    let mut out = Bitmap::new(width, height);
    for (n, (text, value)) in rows.into_iter().enumerate() {
        let y = top + n * step;
        match text {
            Some((text, bold)) => out.stamp(&caption(&text, bold), 0, y as i32, false),
            None => {
                let tall = step.min(12) as i32 - 2;
                out.bar(0, y as i32 + 1, width as i32, tall, value);
            }
        }
    }
    out
}

pub(super) struct Text {
    pub value: String,
    pub since: Duration,
    pub page: Page,
}

impl Text {
    pub fn new(area: Area, value: &str, since: Duration) -> Self {
        Self {
            value: value.into(),
            since,
            page: text_page(area, value),
        }
    }
}

/// Każdy wiersz dostaje własny obszar. Za długie napisy przewija wspólny Painter.
fn text_page((width, height): Area, text: &str) -> Page {
    let lines = text.split('\n').take(4);
    let line_height = height / lines.clone().count();
    let items = lines
        .enumerate()
        .map(|(index, line)| {
            let chars = line.chars().count();
            let preferred = match chars {
                0..=12 => 20,
                13..=14 => 15,
                15..=18 => 13,
                _ => 10,
            };
            Item {
                kind: Kind::Text(line.into()),
                y: (index * line_height) as i16,
                w: width as u16,
                h: line_height as u16,
                font: Font::PixelBold,
                size: preferred.min(line_height as u8),
                align: Align::Center,
                ..Default::default()
            }
        })
        .collect();
    Page {
        items,
        ..Default::default()
    }
}
