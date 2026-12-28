//! Galeria efektów: katalog klawiatury ograniczony do wzorów, które potrafimy
//! policzyć na całym biurku. Miniatury liczy ten sam kod co diody.
use super::*;
use ngine_core::{
    desk::{Ambient, Favorites, Impact},
    i18n::label,
    layout::{HEIGHT, WIDTH},
};
use std::path::PathBuf;

const IMAGE: usize = Effect::GROUPS.len();
const GAME: usize = IMAGE + 1;
const SCRIPT: usize = GAME + 1;

fn available(index: usize) -> bool {
    match index {
        2 => ngine_platform::CAPABILITIES.key_events,
        3 => ngine_platform::CAPABILITIES.sound_capture,
        GAME => ngine_platform::CAPABILITIES.game_events,
        _ => true,
    }
}

fn group(index: usize) -> Vec<(SyncMode, &'static str)> {
    if !available(index) {
        return Vec::new();
    }
    if index == IMAGE {
        return vec![(SyncMode::Image, t!("hub.image.title"))];
    }
    if index == GAME {
        return vec![(SyncMode::Game, "GameSense")];
    }
    let mut list = Vec::new();
    if index == 1 {
        list.push((SyncMode::Wave, t!("hub.sync.wave")));
    }
    if index == 3 {
        list.push((SyncMode::Audio, t!("hub.sync.audio")));
    }
    for &(effect, name) in Effect::GROUPS[index].1 {
        if let Some(mode) = SyncMode::from_effect(effect) {
            let title = match mode {
                SyncMode::Desk => t!("hub.sync.desk"),
                SyncMode::Solid => t!("hub.sync.solid"),
                SyncMode::Effect(Effect::Wave) => t!("hub.sync.color_wave"),
                _ => label(name),
            };
            list.push((mode, title));
        }
    }
    if index == 2 {
        list.extend(Impact::ALL.map(|(effect, name)| (SyncMode::Impact(effect), label(name))));
    } else {
        let i = if index == 3 { 2 } else { index };
        list.extend(
            Ambient::GROUPS[i]
                .iter()
                .map(|&(effect, name)| (SyncMode::Ambient(effect), label(name))),
        );
    }
    list
}

/// Efekty, które da się włączyć samą nazwą, bez wskazywania pliku.
pub(super) fn catalogue() -> Vec<(SyncMode, &'static str)> {
    (0..IMAGE).flat_map(group).collect()
}

pub(super) fn effect_name(mode: SyncMode) -> &'static str {
    group(group_of(mode))
        .into_iter()
        .find(|(m, _)| *m == mode)
        .map_or_else(|| t!("studio.override"), |(_, name)| name)
}

fn group_of(mode: SyncMode) -> usize {
    let group = match mode {
        SyncMode::Solid | SyncMode::Breathe => 0,
        SyncMode::Wave | SyncMode::Sweep | SyncMode::Rainbow => 1,
        SyncMode::Desk | SyncMode::Impact(_) => 2,
        SyncMode::Ambient(effect) => {
            if effect.audio() {
                3
            } else if Ambient::GROUPS[0].iter().any(|&(e, _)| e == effect) {
                0
            } else {
                1
            }
        }
        SyncMode::Audio => 3,
        SyncMode::Game => GAME,
        SyncMode::Image => IMAGE,
        SyncMode::Script(_) => SCRIPT,
        SyncMode::Effect(e) => Effect::GROUPS
            .iter()
            .position(|(_, list)| list.iter().any(|(effect, _)| *effect == e))
            .unwrap_or(0),
    };
    if available(group) { group } else { 0 }
}

/// Co pokazuje galeria. Wyszukiwanie zawsze obejmuje wszystko.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Shelf {
    All,
    Favorites,
    Group(usize),
    Sources,
    Own,
}

pub(super) struct Gallery {
    shelf: Shelf,
    search: String,
    pub(super) favorites: Favorites,
    pub(super) reel: reel::Reel,
}

impl Default for Gallery {
    fn default() -> Self {
        Self {
            shelf: Shelf::All,
            search: String::new(),
            favorites: Favorites::load(),
            reel: Default::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Look {
    Built(SyncMode),
    Image,
    Screen,
    Script(PathBuf),
}

struct Card {
    title: String,
    look: Look,
}

/// Wyszukiwanie bez ogonków i akcentów: „tecza” znajduje „Tęcza”.
fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'ą' | 'à' | 'â' | 'ä' => 'a',
            'ć' | 'ç' => 'c',
            'ę' | 'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ł' => 'l',
            'ń' => 'n',
            'ó' | 'ô' | 'ö' => 'o',
            'ś' => 's',
            'ù' | 'û' | 'ü' => 'u',
            'ź' | 'ż' => 'z',
            '’' => '\'',
            c => c,
        })
        .collect()
}

/// Miniatura źródła, które dopiero trzeba wskazać.
fn emblem(symbol: Icon) -> gpui::Div {
    row()
        .size_full()
        .justify_center()
        .rounded_md()
        .bg(rgb(RAISED))
        .child(icon(symbol, 30., TEXT_DIM))
}

const GAP: f32 = 12.;

/// Rozmiar kafelków dla podanej szerokości. Miniatura ma proporcje mapy.
fn grid(width: f32) -> (usize, f32) {
    let columns = ((width + GAP) / (176. + GAP)).floor().max(2.);
    let card = ((width - GAP * (columns - 1.)) / columns).floor();
    (columns as usize, card)
}

/// Wspólny kafelek galerii: miniatura, nazwa i gwiazdka.
fn mode_card(
    id: String,
    name: impl Into<gpui::SharedString>,
    width: f32,
    selected: bool,
    sample: impl IntoElement,
    star: Option<gpui::AnyElement>,
    cx: &mut Context<Settings>,
) -> gpui::Stateful<gpui::Div> {
    let picture = ((width - 14.) * HEIGHT / WIDTH).floor();
    tile_box(id, selected, cx)
        .flex()
        .flex_col()
        .flex_none()
        .w(px(width))
        .p(px(6.))
        .gap_1()
        .child(
            div()
                .w_full()
                .h(px(picture))
                .overflow_hidden()
                .child(sample),
        )
        .child(
            row()
                .h(px(26.))
                .pl_1()
                .gap_1()
                .justify_between()
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(13.))
                        .truncate()
                        .child(name.into()),
                )
                .children(star),
        )
}

impl Settings {
    pub(super) fn choose(&mut self, mode: SyncMode, cx: &mut Context<Self>) {
        self.draft.mode = mode;
        if !ngine_platform::CAPABILITIES.screen_capture {
            self.draft.screen = false;
        }
        self.started.restart();
        self.notice = None;
        if mode.audio() && self.sources.is_empty() {
            self.read_sources(cx);
        }
    }

    fn pick(&mut self, look: &Look, cx: &mut Context<Self>) {
        match look {
            Look::Built(mode) => self.choose(*mode, cx),
            Look::Image | Look::Screen => {
                self.draft.screen = *look == Look::Screen;
                self.choose(SyncMode::Image, cx);
            }
            Look::Script(path) => self.pick_script(path.clone(), cx),
        }
    }

    fn is_picked(&self, look: &Look) -> bool {
        match look {
            Look::Built(mode) => self.draft.mode == *mode,
            Look::Image => self.draft.mode == SyncMode::Image && !self.draft.screen,
            Look::Screen => self.draft.mode == SyncMode::Image && self.draft.screen,
            Look::Script(path) => self.is_script(path),
        }
    }

    fn has_game(&self) -> bool {
        available(GAME)
            && (self.entries.iter().any(|entry| entry.game_events)
                || self.draft.mode == SyncMode::Game)
    }

    /// Półki z nagłówkami. Grupa urządzeń nie może mieć obrazu ani skryptu,
    /// bo te źródła są wspólne dla całego biurka.
    fn shelves(&self) -> Vec<(Shelf, &'static str, Vec<Card>)> {
        let built = |list: Vec<(SyncMode, &'static str)>| {
            let card = |(mode, name): (SyncMode, &str)| Card {
                title: name.to_owned(),
                look: Look::Built(mode),
            };
            list.into_iter().map(card).collect::<Vec<_>>()
        };
        let mut all: Vec<_> = Effect::GROUPS
            .iter()
            .enumerate()
            .filter(|(i, _)| available(*i))
            .map(|(i, (name, _))| (Shelf::Group(i), label(name), built(group(i))))
            .collect();
        if self.library.target.is_some() {
            return all;
        }
        let mut sources = vec![Card {
            title: t!("hub.image.title").to_owned(),
            look: Look::Image,
        }];
        if ngine_platform::CAPABILITIES.screen_capture {
            sources.push(Card {
                title: t!("studio.screen").to_owned(),
                look: Look::Screen,
            });
        }
        if self.has_game() {
            sources.extend(built(group(GAME)));
        }
        all.push((Shelf::Sources, t!("studio.sources"), sources));
        let own = self.script_titles();
        let own = own.map(|(path, title)| Card {
            title,
            look: Look::Script(path),
        });
        all.push((Shelf::Own, t!("scripts.title"), own.collect()));
        all
    }

    fn is_favorite(&self, look: &Look) -> bool {
        self.favorite_key(look)
            .is_some_and(|mode| self.gallery.favorites.contains(mode))
    }

    fn favorite_key(&self, look: &Look) -> Option<SyncMode> {
        match look {
            Look::Built(mode) => Some(*mode),
            Look::Script(path) => self.script_mode(path),
            Look::Image | Look::Screen => None,
        }
    }

    /// Obraz i ekran nie mają gwiazdki, bo bez źródła nie są osobnym efektem.
    pub(super) fn star(
        &self,
        mode: SyncMode,
        place: &str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if mode == SyncMode::Image {
            return div().into_any_element();
        }
        let on = self.gallery.favorites.contains(mode);
        let tip = if on {
            t!("studio.unfavorite")
        } else {
            t!("studio.favorite")
        };
        toggle_icon(
            format!("favorite-{place}-{mode:?}"),
            if on { Icon::StarFull } else { Icon::Star },
            tip,
            on,
            cx,
            move |view, _| {
                let saved = view.gallery.favorites.toggle(mode);
                view.notice = saved.is_err().then(|| t!("hub.save_error"));
            },
        )
    }

    fn visible_shelves(&self) -> Vec<(Shelf, &'static str, Vec<Card>)> {
        let query = plain(self.gallery.search.trim());
        let mut shelves = self.shelves();
        if !query.is_empty() {
            for (_, _, cards) in &mut shelves {
                cards.retain(|card| plain(&card.title).contains(&query));
            }
        } else {
            match self.gallery.shelf {
                Shelf::All => {}
                Shelf::Favorites => {
                    for (_, _, cards) in &mut shelves {
                        cards.retain(|card| self.is_favorite(&card.look));
                    }
                }
                chosen => shelves.retain(|(shelf, ..)| *shelf == chosen),
            }
        }
        shelves.retain(|(_, _, cards)| !cards.is_empty());
        shelves
    }

    /// Inny efekt z tego, co widać. Działa też na ulubionych i na wyszukanych.
    fn surprise(&mut self, cx: &mut Context<Self>) {
        let mut looks: Vec<_> = self
            .visible_shelves()
            .into_iter()
            .flat_map(|(_, _, cards)| cards)
            .map(|card| card.look)
            .filter(|look| self.favorite_key(look).is_some() && !self.is_picked(look))
            .collect();
        if looks.is_empty() {
            return;
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.subsec_nanos());
        let look = looks.swap_remove(seed as usize / 100 % looks.len());
        self.pick(&look, cx);
    }

    fn effect_card(&self, card: Card, width: f32, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Card { title, look } = card;
        let picture = match &look {
            Look::Built(mode) => self.gallery.reel.effect(*mode),
            Look::Image => emblem(Icon::Image),
            Look::Screen => emblem(Icon::Screen),
            Look::Script(path) => self.script_picture(path),
        };
        let key = self.favorite_key(&look);
        let star = key.map(|mode| self.star(mode, "card", cx));
        let selected = self.is_picked(&look);
        mode_card(
            format!("rgb-look-{look:?}"),
            title,
            width,
            selected,
            picture,
            star,
            cx,
        )
        .on_click(cx.listener(move |view, _, _, cx| {
            view.pick(&look, cx);
            cx.notify();
        }))
        .into_any_element()
    }

    pub(super) fn gallery(&self, width: f32, cx: &mut Context<Self>) -> gpui::Div {
        let is_searching = !self.gallery.search.trim().is_empty();
        let mut names = vec![
            (Shelf::All, t!("studio.all")),
            (Shelf::Favorites, t!("studio.favorites")),
        ];
        names.extend(
            self.shelves()
                .into_iter()
                .map(|(shelf, name, _)| (shelf, name)),
        );
        // Pusta półka własnych efektów nadal jest potrzebna do ich dodania.
        let chosen = if names.iter().any(|(shelf, _)| *shelf == self.gallery.shelf) {
            self.gallery.shelf
        } else {
            Shelf::All
        };
        let tools = row()
            .gap_2()
            .child(icon(Icon::Search, 17., TEXT_DIM))
            .child(div().flex_1().min_w_0().child(text_field(
                "effect-search",
                &self.gallery.search,
                t!("studio.search"),
                self,
                cx,
                |view, text, _| view.gallery.search = text,
            )))
            .when(is_searching, |v| {
                v.child(icon_button(
                    "effect-search-clear",
                    Icon::Close,
                    t!("studio.clear"),
                    true,
                    cx,
                    |view, _| {
                        view.gallery.search.clear();
                        view.field = None;
                    },
                ))
            })
            .child(button_with(
                "effect-surprise",
                Icon::Shuffle,
                t!("studio.surprise"),
                true,
                cx,
                Self::surprise,
            ));
        let chips = tiles("rgb-shelf", chosen, &names, cx, |view, shelf, _| {
            view.gallery.shelf = shelf;
            view.gallery.search.clear();
            view.field = None;
        });
        let width = width - 14.;
        let (_, card_width) = grid(width);
        let shelves = self.visible_shelves();
        let is_own = chosen == Shelf::Own && !is_searching;
        let has_titles = is_searching || matches!(chosen, Shelf::All | Shelf::Favorites);
        let mut list = column().gap_3().pr(px(14.)).pb_2();
        if shelves.is_empty() && !is_own {
            list = list.child(hint(if is_searching {
                t!("studio.nothing_found")
            } else {
                t!("studio.no_favorites")
            }));
        }
        if is_own {
            list = list.child(self.script_tools(cx));
        }
        for (_, name, cards) in shelves {
            let cards: Vec<_> = cards
                .into_iter()
                .map(|card| self.effect_card(card, card_width, cx))
                .collect();
            list = list
                .when(has_titles, |v| v.child(hint(name)))
                .child(div().flex().flex_wrap().gap(px(GAP)).children(cards));
        }
        let scroll = div().id("effect-list").flex_1().min_h_0().child(list);
        column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_3()
            .child(tools)
            .child(chips)
            .child(crate::spatial::scroll("effect-list-scroll", scroll))
    }
}

#[cfg(test)]
mod tests {
    use super::reel::sample;
    use super::*;
    use ngine_core::config::{Rgb, Tint};
    use ngine_core::desk::Point;

    #[test]
    fn thumbnails_move_and_tell_effects_apart() {
        let picture = |mode, seconds| -> Vec<Rgb> {
            let frame = sample(mode, seconds);
            let at = |i: usize| Point {
                x: (i % 16) as f32 * WIDTH / 15.,
                y: (i / 16) as f32 * HEIGHT / 8.,
            };
            (0..144).map(|i| frame.at(at(i))).collect()
        };
        let mut seen = Vec::new();
        for (mode, name) in catalogue() {
            let frames: Vec<_> = (0..12)
                .map(|n| picture(mode, 3. + n as f32 * 0.37))
                .collect();
            let is_lit = |c: &Rgb| c.0.max(c.1).max(c.2) > 40;
            // Burza i efekty po naciśnięciu świecą tylko chwilami, więc liczy
            // się najjaśniejsza klatka. Najmniej ma „Krzyż”: cztery iskry.
            let lit = |frame: &Vec<Rgb>| frame.iter().filter(|c| is_lit(c)).count();
            let best = frames.iter().map(lit).max().unwrap();
            assert!(best >= 4, "{name}: {best}");
            let moves = frames.windows(2).any(|pair| pair[0] != pair[1]);
            assert_eq!(moves, mode.animated(), "{name}");
            assert!(!seen.contains(&frames), "{name}");
            seen.push(frames);
        }
    }

    #[test]
    fn search_ignores_case_and_accents() {
        assert_eq!(plain("Tęcza ŻÓŁĆ Météores"), "tecza zolc meteores");
    }

    #[test]
    fn cards_fill_the_width_without_overflowing() {
        for width in [300., 402., 640., 1100., 2400.] {
            let (columns, card) = grid(width);
            let used = card * columns as f32 + GAP * (columns - 1) as f32;
            assert!(used <= width && width - used < columns as f32 + 0.1);
            assert!(card >= 144., "{width}: {card}");
        }
    }

    #[test]
    fn both_custom_palettes_override_presets_in_every_shared_mode() {
        let origin = desk::Point { x: 32., y: 18. };
        for (mode, _) in (0..=GAME).flat_map(group) {
            for tint in [Tint::Dual, Tint::Gradient] {
                let profile = SyncProfile {
                    mode,
                    tint,
                    palette: Palette::Forest,
                    color: Rgb(255, 0, 0),
                    accent: Rgb(0, 0, 255),
                    brightness: 1.,
                    ..Default::default()
                };
                let mut lit = false;
                for millis in [0, 170, 660, 1050, 1500, 3000, 4380] {
                    let event = desk::Impulse {
                        origin,
                        age: millis as f32 * 0.001,
                    };
                    let frame =
                        SyncFrame::from_impulses(profile, Layout::default(), vec![event], millis)
                            .with_game_level(Some(0.75))
                            .with_image((mode == SyncMode::Image).then(|| {
                                use desk::media::{ImageFrame, PIXELS};
                                ImageFrame::from_rgba(vec![255; PIXELS]).unwrap()
                            }));
                    for x in (0..=64).step_by(2) {
                        for y in (0..=36).step_by(3) {
                            let rgb = frame.at(desk::Point {
                                x: x as f32,
                                y: y as f32,
                            });
                            assert_eq!(rgb.1, 0, "{mode:?} {tint:?} ignored custom colors");
                            lit |= rgb.0 > 0 || rgb.2 > 0;
                        }
                    }
                }
                assert!(lit, "{mode:?} {tint:?} never lit");
            }
        }
    }

    #[test]
    fn initial_profile_and_imported_sources_match_platform_support() {
        let capabilities = ngine_platform::CAPABILITIES;
        let mut profile = SyncProfile::default();
        assert!(supported(&profile));
        assert!(catalogue().iter().any(|(mode, _)| *mode == profile.mode));
        profile.mode = SyncMode::Desk;
        assert_eq!(supported(&profile), capabilities.key_events);
        profile.mode = SyncMode::Audio;
        assert_eq!(supported(&profile), capabilities.sound_capture);
        profile.mode = SyncMode::Game;
        assert_eq!(supported(&profile), capabilities.game_events);
        profile.mode = SyncMode::Image;
        assert!(supported(&profile));
        profile.screen = true;
        assert_eq!(supported(&profile), capabilities.screen_capture);
        profile.mode = SyncMode::Script(desk::script::Script {
            id: 1,
            time: false,
            audio: true,
            presses: true,
        });
        assert_eq!(
            supported(&profile),
            capabilities.key_events && capabilities.sound_capture
        );
    }

    #[test]
    fn every_tile_selects_one_distinct_mode_in_its_own_group() {
        let mut seen = Vec::new();
        for index in 0..=GAME {
            let list = group(index);
            assert_eq!(!list.is_empty(), available(index));
            for (mode, title) in list {
                assert!(!title.is_empty() && !seen.contains(&mode));
                assert_eq!(group_of(mode), index);
                seen.push(mode);
            }
        }
        #[cfg(windows)]
        assert_eq!(seen.len(), 61);
        #[cfg(target_os = "linux")]
        assert!(!seen.iter().any(|mode| mode.audio() || mode.reactive()));
    }
}
