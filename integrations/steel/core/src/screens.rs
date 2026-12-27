//! Ekran dostępny przez dotychczasowe raporty SteelSeries.
use crate::{
    keyboards, nova,
    oled::{Area, KEYBOARD, STATION},
};
use ngine_core::screen::Display;

pub const PREFIX: &str = "steelseries-oled:";

pub fn id(instance: &str) -> String {
    format!("{PREFIX}{}", ngine_core::adapters::interface_key(instance))
}

pub fn display((width, height): Area) -> Display {
    Display {
        width: width as u32,
        height: height as u32,
        round: false,
        mono: true,
    }
}

pub fn area(pid: u16) -> Option<Area> {
    if nova::name(pid).is_some() {
        Some(STATION)
    } else {
        keyboards::find(pid)
            .filter(|m| m.screen != keyboards::Screen::None)
            .map(|_| KEYBOARD)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_known_oled_report_is_advertised() {
        for model in nova::MODELS {
            assert_eq!(area(model.pid), Some((128, 64)));
        }
        for model in keyboards::MODELS {
            assert_eq!(
                area(model.pid),
                (model.screen != keyboards::Screen::None).then_some((128, 40))
            );
        }
        assert!(area(0xffff).is_none());
        for shape in [STATION, KEYBOARD] {
            let d = display(shape);
            assert!(d.valid() && d.mono && !d.round);
        }
    }
}
