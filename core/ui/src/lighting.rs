//! Edytor RGB. Galeria i formularz pracują na tym samym profilu co Studio.
//! Panel urządzenia i profil gry wskazują jedynie cel i sposób zapisu.
use crate::widgets::*;
use gpui::{Context, div, prelude::*, px};
use ngine_core::{
    config::Lighting,
    desk::{SyncMode, catalogue},
    layout::Element,
    t,
};
use std::rc::Rc;

pub(crate) mod gallery;
pub(crate) mod game;
#[cfg(debug_assertions)]
pub use game::stats::preview_game_stats;
#[cfg(windows)]
mod lightsync;
mod options;
pub(crate) mod reel;
#[cfg(windows)]
mod trust;

use gallery::{Choice, Gallery, Scope};
use options::Change;
pub(crate) use options::{backdrop_name, background, studio_options};

/// Co świeci. Od tego zależy, które opcje mają sens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub element: Element,
    /// Diody w jednej barwie nie mają kolorów do wyboru.
    pub single_colour: bool,
    /// Każda zmiana trafia do trwałej pamięci, więc ruch by ją zużył.
    pub still: bool,
}

impl Target {
    pub fn new(element: Element) -> Self {
        Self {
            element,
            single_colour: false,
            still: false,
        }
    }
}

pub(crate) fn target_label(name: &str) -> gpui::Div {
    row()
        .gap_2()
        .min_w_0()
        .child(card_title(t!("studio.target")))
        .child(div().min_w_0().truncate().child(name.to_owned()))
}

/// Oba wejścia mają identyczne proporcje i próg przełączenia na jedną kolumnę.
pub(crate) fn side_width(width: f32) -> Option<f32> {
    (width >= 660.).then(|| (width * 0.38).clamp(310., 520.))
}

/// Studio zajmuje całe okno, a urządzenie i gra są częścią dłuższej strony.
pub(crate) fn layout(
    width: f32,
    gallery: Gallery,
    settings: gpui::Div,
    full_page: bool,
) -> gpui::Div {
    let list = div().min_w_0().min_h_0().child(gallery);
    if let Some(side) = side_width(width) {
        let row = div().flex().gap_4().min_w_0().min_h_0();
        let right = column().w(px(side)).flex_none().min_h_0();
        if full_page {
            let controls = div().id("effect-side").flex_1().min_h_0().child(settings);
            return row
                .flex_1()
                .child(list.flex_1())
                .child(right.child(crate::spatial::scroll("effect-side-scroll", controls)));
        }
        return row
            .items_start()
            .child(list.flex_1().h(px(520.)))
            .child(right.child(settings));
    }
    let stacked = column()
        .gap_4()
        .child(list.h(px(460.)).flex_none())
        .child(settings);
    if full_page {
        let page = div()
            .id("effect-stack")
            .flex_1()
            .min_h_0()
            .child(stacked.pr(px(14.)));
        column()
            .min_h_0()
            .flex_1()
            .child(crate::spatial::scroll("effect-stack-scroll", page))
    } else {
        stacked
    }
}

fn choose(light: &mut Lighting, still: bool, choice: Choice<'_>) {
    let mut profile = light.profile();
    match choice {
        Choice::Built(mode) => {
            profile.mode = mode;
            if still && profile.backdrop.animated() {
                profile.backdrop = ngine_core::desk::Backdrop::Still;
            }
            light.set_profile(profile);
        }
        Choice::Script(entry) => {
            if let Ok(program) = &entry.program {
                let mode = SyncMode::Script(program.script());
                if profile.mode != mode {
                    profile.knobs = program.defaults();
                }
                profile.mode = mode;
                // Wpis biblioteki przeszedł już walidację, do urządzenia
                // zapisujemy całą treść do odtworzenia bez pliku źródłowego.
                let _ = light.set_script(profile, &entry.source);
            }
        }
        Choice::Saved(profile, source) => {
            if let Some(text) = source {
                let _ = light.set_script(*profile, text);
            } else {
                light.set_profile(*profile);
            }
        }
        Choice::Image { .. } => {}
    }
}

pub(crate) fn editor<P: WidgetHost>(
    id: &str,
    target: Target,
    light: &Lighting,
    width: Option<f32>,
    panel: &P,
    cx: &mut Context<P>,
    change: impl Fn(&mut P, &mut Context<P>, Change<'_>) + 'static,
) -> gpui::Div {
    let change = Rc::new(change);
    let select = change.clone();
    let scope = if width.is_some() {
        Scope::Device {
            still: target.still,
        }
    } else {
        Scope::GameProfile
    };
    let profile = light.profile();
    let gallery = Gallery::new(
        id.to_owned(),
        scope,
        profile,
        cx,
        move |panel, choice, cx| {
            select(panel, cx, &|light| choose(light, target.still, choice));
        },
    );
    let mode = profile.mode;
    let program = light.script_program();
    let title = program
        .and_then(|p| p.name())
        .unwrap_or_else(|| catalogue::effect_name(mode));
    let star = gallery::star(mode, id, cx, |panel, err| panel.favorite_failed = err);
    let settings = card_with(title.to_owned(), star)
        .when(panel.favorite_failed, |v| {
            v.child(warning(t!("hub.save_error")))
        })
        .children(options::options(
            id, target, light, panel, cx, change, program,
        ));
    layout(width.unwrap_or_default(), gallery, settings, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::{
        config::{Effect, Rgb},
        desk::{Backdrop, SyncProfile},
    };

    #[test]
    fn a_saved_look_copies_only_the_effect_and_survives_reopening() {
        let desk = SyncProfile {
            enabled: true,
            pc: true,
            mode: SyncMode::Effect(Effect::Aurora),
            brightness: 0.62,
            background: Rgb(23, 44, 99),
            backdrop: Backdrop::Tide,
            ..Default::default()
        };
        let mut light = Lighting::default();
        choose(&mut light, false, Choice::Saved(&desk, None));
        let encoded = serde_json::to_string(&light).unwrap();
        let mut reopened: Lighting = serde_json::from_str(&encoded).unwrap();
        let p = reopened.profile();
        assert_eq!(
            (p.mode, p.brightness, p.background, p.backdrop),
            (desk.mode, desk.brightness, desk.background, desk.backdrop)
        );
        assert_eq!(p.enabled, SyncProfile::default().enabled);
        choose(
            &mut reopened,
            true,
            Choice::Built(SyncMode::Effect(Effect::Gradient)),
        );
        assert!(!reopened.profile().animated());
    }

    #[test]
    fn both_columns_keep_enough_space_for_the_controls() {
        assert_eq!(side_width(540.), None);
        for width in [660., 732., 1052., 1380.] {
            let side = side_width(width).unwrap();
            assert!(side >= 310. && width - side - 16. >= 320.);
        }
    }
}
