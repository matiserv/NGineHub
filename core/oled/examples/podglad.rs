//! Zapisuje wszystkie szablony obu ekranów jako jeden obraz.

use std::time::Duration;

use ngine_core::oled::{KEYBOARD, Live, STATION, templates};
use ngine_oled::Painter;

fn main() {
    let path = std::env::args().nth(1).expect("podaj plik .png");
    const SCALE: u32 = 3;
    const COLUMNS: u32 = 4;
    let (cell_w, cell_h) = (134 * SCALE, 70 * SCALE);
    let pages = [STATION, KEYBOARD].map(|area| (area, templates(area)));
    let rows = pages
        .iter()
        .map(|(_, p)| (p.len() as u32).div_ceil(COLUMNS))
        .sum::<u32>();
    let mut out = image::GrayImage::from_pixel(cell_w * COLUMNS, cell_h * rows, image::Luma([70]));
    let mut row = 0;
    for (area, pages) in pages {
        for (n, page) in pages.iter().enumerate() {
            let mut painter = Painter::default();
            for step in 0..140 {
                let mut live = Live::example();
                live.stats.cpu = 0.5 + 0.4 * (step as f32 * 0.2).sin();
                live.stats.download = 10f32.powf(5.5 + (step as f32 * 0.13).sin() * 1.8);
                painter.remember(&live, Duration::from_millis(step * 500));
            }
            let bitmap = painter.page(area, page, &Live::example(), Duration::from_secs(70));
            let left = (n as u32 % COLUMNS) * cell_w + 3 * SCALE;
            let top = (row + n as u32 / COLUMNS) * cell_h + 3 * SCALE;
            for y in 0..area.1 as u32 * SCALE {
                for x in 0..area.0 as u32 * SCALE {
                    let on = bitmap.get((x / SCALE) as usize, (y / SCALE) as usize);
                    out.put_pixel(left + x, top + y, image::Luma([if on { 255 } else { 0 }]));
                }
            }
        }
        row += (pages.len() as u32).div_ceil(COLUMNS);
    }
    out.save(path).unwrap();
}
