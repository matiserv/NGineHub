//! Wspólna galeria Studio, urządzeń i profili gier. Właściciel szkicu
//! odbiera wybrany efekt i decyduje o zapisie.
use super::reel;
use crate::{
    field::{FieldEditor, text_field},
    widgets::*,
};
use gpui::{
    App, Context, Render, RenderOnce, StyleRefinement, Window, canvas, div, prelude::*, px, rgb,
};
use ngine_core::{
    config::Effect,
    desk::{
        Favorites, SyncMode, SyncProfile,
        catalogue::{self, Target},
        script::{Entry, Library},
    },
    i18n::{Language, label, language},
    layout::{HEIGHT, WIDTH},
    t,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

mod scripts;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Studio { game: bool },
    Group { game: bool },
    Device { still: bool },
    GameProfile,
}

impl Scope {
    fn target(self) -> Target {
        match self {
            Self::Studio { .. } => Target::Studio,
            Self::Group { .. } => Target::Group,
            Self::Device { still } => Target::Device { still },
            Self::GameProfile => Target::Device { still: false },
        }
    }

    fn accepts(self, profile: &SyncProfile) -> bool {
        catalogue::available(profile.mode, self.target())
            && (profile.mode != SyncMode::Game || self.game())
            && (!matches!(self, Self::Device { still: true }) || !profile.animated())
            && (self.scripts() || !matches!(profile.mode, SyncMode::Script(_)))
    }

    fn game(self) -> bool {
        matches!(
            self,
            Self::Studio { game: true } | Self::Group { game: true }
        ) && ngine_platform::CAPABILITIES.game_events
    }

    fn scripts(self) -> bool {
        matches!(self, Self::Studio { .. } | Self::Device { still: false })
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Choice<'a> {
    Built(SyncMode),
    Image { screen: bool },
    Script(&'a Entry),
    Saved(&'a SyncProfile, Option<&'a str>),
}

type Pick = Box<dyn Fn(Choice<'_>, &mut App)>;

#[derive(IntoElement)]
pub(crate) struct Gallery {
    id: gpui::SharedString,
    scope: Scope,
    mode: SyncMode,
    screen: bool,
    pick: Pick,
}

impl Gallery {
    pub(crate) fn new<P: 'static>(
        id: impl Into<gpui::SharedString>,
        scope: Scope,
        profile: SyncProfile,
        cx: &Context<P>,
        pick: impl Fn(&mut P, Choice<'_>, &mut Context<P>) + 'static,
    ) -> Self {
        let host = cx.weak_entity();
        Self {
            id: id.into(),
            scope,
            mode: profile.mode,
            screen: profile.screen,
            pick: Box::new(move |choice, cx| {
                let _ = host.update(cx, |host, cx| {
                    pick(host, choice, cx);
                    cx.notify();
                });
            }),
        }
    }
}

impl RenderOnce for Gallery {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Oddzielny widok pozwala zachować galerię przy odświeżaniu diod
        // i odświeżać miniatury niezależnie od formularza i rysunku sprzętu.
        let slot = window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.new(Browser::new));
        let view = slot.read(cx).clone();
        view.update(cx, |browser, cx| {
            if browser.scope != self.scope
                || browser.mode != self.mode
                || browser.screen != self.screen
                || browser.language != language()
            {
                if browser.scope != self.scope {
                    browser.shelf = Shelf::All;
                }
                browser.mode = self.mode;
                browser.screen = self.screen;
                browser.scope = self.scope;
                browser.language = language();
                browser.sync_script();
                cx.notify();
            }
            browser.pick = self.pick;
        });
        view.cached(StyleRefinement::default().size_full())
    }
}

#[derive(Default)]
struct Stars(Favorites);
impl gpui::Global for Stars {}

pub(crate) fn follow(old: SyncMode, new: SyncMode, cx: &mut App) {
    ensure_stars(cx);
    if cx.global::<Stars>().0.contains(old) {
        cx.global_mut::<Stars>().0.follow(old, new);
    }
}

#[cfg(windows)]
pub(crate) fn refresh_favorites(cx: &mut App) {
    cx.set_global(Stars(Favorites::load()));
    cx.refresh_windows();
}

fn ensure_stars(cx: &mut App) {
    if !cx.has_global::<Stars>() {
        cx.set_global(Stars(Favorites::load()));
    }
}

pub(crate) fn star<P: 'static>(
    mode: SyncMode,
    place: &str,
    cx: &mut Context<P>,
    failed: impl Fn(&mut P, bool) + 'static,
) -> gpui::AnyElement {
    if mode == SyncMode::Image {
        return div().into_any_element();
    }
    ensure_stars(cx);
    let on = cx.global::<Stars>().0.contains(mode);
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
        move |view, cx| {
            let result = cx.global_mut::<Stars>().0.toggle(mode);
            failed(view, result.is_err());
            // Gwiazdka występuje też w nagłówku ustawień poza galerią.
            if result.is_ok() {
                cx.refresh_windows();
            }
        },
    )
}

/// Co pokazuje galeria. Wyszukiwanie zawsze obejmuje wszystko.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Shelf {
    All,
    Favorites,
    Group(usize),
    Sources,
    Own,
}

struct Browser {
    controls: Controls<Self>,
    shelf: Shelf,
    search: String,
    reel: reel::Reel,
    scope: Scope,
    mode: SyncMode,
    screen: bool,
    pick: Pick,
    language: Language,
    width: f32,
    tick: bool,
    checking_files: bool,
    action_failed: bool,
    standalone: Option<ngine_core::scenes::Scenes>,
    scripts: scripts::Files,
}

impl std::ops::Deref for Browser {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}
impl std::ops::DerefMut for Browser {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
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
    let columns = ((width + GAP) / (176. + GAP))
        .floor()
        .max(if width < 284. { 1. } else { 2. });
    let card = ((width - GAP * (columns - 1.)) / columns).floor();
    (columns as usize, card)
}

const CAPTION: f32 = 26.;
const SPACING: f32 = 4.;

impl Browser {
    fn new(cx: &mut Context<Self>) -> Self {
        ensure_stars(cx);
        cx.observe_global::<Stars>(|_, cx| cx.notify()).detach();
        cx.on_release(|view: &mut Self, cx| {
            for image in view.reel.close() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        Self {
            controls: Controls::new(cx),
            shelf: Shelf::All,
            search: String::new(),
            reel: Default::default(),
            scope: Scope::Group { game: false },
            mode: SyncMode::Solid,
            screen: false,
            language: language(),
            pick: Box::new(|_, _| {}),
            width: 0.,
            tick: false,
            checking_files: false,
            action_failed: false,
            standalone: (!crate::in_hub(cx))
                .then(|| ngine_core::scenes::Scenes::load().unwrap_or_default()),
            scripts: Default::default(),
        }
    }

    fn pick(&mut self, look: &Look, cx: &mut Context<Self>) {
        match look {
            Look::Built(mode) => (self.pick)(Choice::Built(*mode), cx),
            Look::Image | Look::Screen => (self.pick)(
                Choice::Image {
                    screen: *look == Look::Screen,
                },
                cx,
            ),
            Look::Script(path) => self.pick_script(path.clone(), cx),
        }
    }
    fn is_picked(&self, look: &Look) -> bool {
        match look {
            Look::Built(mode) => self.mode == *mode,
            Look::Image => self.mode == SyncMode::Image && !self.screen,
            Look::Screen => self.mode == SyncMode::Image && self.screen,
            Look::Script(path) => self.is_script(path),
        }
    }

    fn shelves(&self) -> Vec<(Shelf, &'static str, Vec<Card>)> {
        let built = |i| {
            catalogue::group(i, self.scope.target())
                .into_iter()
                .map(|(mode, name)| Card {
                    title: name.to_owned(),
                    look: Look::Built(mode),
                })
                .collect::<Vec<_>>()
        };
        let mut all: Vec<_> = Effect::GROUPS
            .iter()
            .enumerate()
            .map(|(i, (name, _))| (Shelf::Group(i), label(name), built(i)))
            .filter(|(_, _, cards)| !cards.is_empty())
            .collect();
        let mut sources = Vec::new();
        let studio = matches!(self.scope, Scope::Studio { .. });
        if studio {
            sources.push(Card {
                title: t!("hub.image.title").to_owned(),
                look: Look::Image,
            });
            if ngine_platform::CAPABILITIES.screen_capture {
                sources.push(Card {
                    title: t!("studio.screen").to_owned(),
                    look: Look::Screen,
                });
            }
        }
        if self.scope.game() {
            sources.extend(built(catalogue::GAME));
        }
        if !sources.is_empty() {
            let title = if !studio {
                t!("hub.sync.game")
            } else if self.scope.game() {
                t!("studio.sources")
            } else {
                t!("hub.image.title")
            };
            all.push((Shelf::Sources, title, sources));
        }
        if self.scope.scripts() {
            let own = self.script_titles().map(|(path, title)| Card {
                title,
                look: Look::Script(path),
            });
            all.push((Shelf::Own, t!("scripts.title"), own.collect()));
        }
        all
    }

    fn favorite_key(&self, look: &Look) -> Option<SyncMode> {
        match look {
            Look::Built(mode) => Some(*mode),
            Look::Script(path) => self.script_mode(path),
            Look::Image | Look::Screen => None,
        }
    }

    fn visible_shelves(
        &self,
        mut shelves: Vec<(Shelf, &'static str, Vec<Card>)>,
        chosen: Shelf,
        cx: &App,
    ) -> Vec<(Shelf, &'static str, Vec<Card>)> {
        let query = plain(self.search.trim());

        if !query.is_empty() {
            for (_, _, cards) in &mut shelves {
                cards.retain(|card| plain(&card.title).contains(&query));
            }
        } else {
            match chosen {
                Shelf::All => {}
                Shelf::Favorites => {
                    for (_, _, cards) in &mut shelves {
                        cards.retain(|card| {
                            self.favorite_key(&card.look)
                                .is_some_and(|mode| cx.global::<Stars>().0.contains(mode))
                        });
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
            .visible_shelves(self.shelves(), self.shelf, cx)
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
        let picture = ((width - 14.) * HEIGHT / WIDTH).floor();
        let look = card.look.clone();
        let host = cx.weak_entity();
        // Wszystkie ramki mają stały rozmiar i są dostępne z klawiatury.
        // Tylko widoczne potrzebują układu podpisu, obrazu i gwiazdki.
        let content = canvas(
            move |bounds, window, cx| {
                if !window.content_mask().bounds.intersects(&bounds) {
                    return None;
                }
                let mut tile = host
                    .update(cx, |view, cx| view.contents(card, picture, cx))
                    .ok()?;
                tile.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
                Some(tile)
            },
            |_, tile, window, cx| {
                if let Some(mut tile) = tile {
                    tile.paint(window, cx);
                }
            },
        );
        tile_box(format!("rgb-look-{look:?}"), self.is_picked(&look), cx)
            .flex_none()
            .w(px(width))
            .p(px(6.))
            .child(content.w_full().h(px(picture + CAPTION + SPACING)))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.pick(&look, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    fn contents(&self, card: Card, height: f32, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Card { title, look } = card;
        let picture = match &look {
            Look::Built(SyncMode::Effect(Effect::Device)) => emblem(Icon::Keyboard),
            Look::Built(SyncMode::Effect(Effect::Off)) => emblem(Icon::Power),
            Look::Built(mode) => self.reel.effect(*mode),
            Look::Image => emblem(Icon::Image),
            Look::Screen => emblem(Icon::Screen),
            Look::Script(path) => self.script_picture(path),
        };
        let key = self.favorite_key(&look);
        let star =
            key.map(|mode| star(mode, "card", cx, |browser, err| browser.action_failed = err));
        column()
            .size_full()
            .gap(px(SPACING))
            .child(
                div()
                    .w_full()
                    .h(px(height))
                    .overflow_hidden()
                    .child(picture),
            )
            .child(
                row()
                    .h(px(CAPTION))
                    .pl_1()
                    .gap_1()
                    .justify_between()
                    .child(div().min_w_0().text_size(px(13.)).truncate().child(title))
                    .children(star),
            )
            .into_any_element()
    }

    /// Pobieramy parametry bez przekazywania sterowania całym biurkiem.
    fn saved(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if matches!(self.scope, Scope::Studio { .. }) {
            return None;
        }
        let scenes = self
            .standalone
            .as_ref()
            .map(|s| s.list.as_slice())
            .unwrap_or_else(|| crate::remote::saved_looks(cx));
        let options: Vec<_> = scenes
            .iter()
            .filter(|scene| self.scope.accepts(&scene.profile))
            .collect();
        if options.is_empty() {
            return None;
        }
        let titles = options
            .iter()
            .map(|scene| scene.name.clone().into())
            .collect();
        let profiles: Vec<_> = options.iter().map(|scene| scene.profile).collect();
        Some(select_marked(
            "rgb-saved",
            "",
            (t!("scenes.title").into(), None),
            titles,
            self,
            cx,
            move |view, idx, cx| {
                let Some(profile) = profiles.get(idx) else {
                    return;
                };
                if !view.scope.accepts(profile) {
                    return;
                }
                let source = if let SyncMode::Script(script) = profile.mode {
                    let Ok(text) = script.load() else {
                        view.action_failed = true;
                        return;
                    };
                    Some(text)
                } else {
                    None
                };
                view.action_failed = false;
                (view.pick)(Choice::Saved(profile, source.as_deref()), cx);
            },
        ))
    }

    fn gallery(&self, width: f32, cx: &mut Context<Self>) -> gpui::Div {
        let is_searching = !self.search.trim().is_empty();
        let all = self.shelves();
        let mut names = vec![
            (Shelf::All, t!("studio.all")),
            (Shelf::Favorites, t!("studio.favorites")),
        ];
        names.extend(all.iter().map(|(shelf, name, _)| (*shelf, *name)));
        // Pusta półka własnych efektów nadal jest potrzebna do ich dodania.
        let chosen = if names.iter().any(|(shelf, _)| *shelf == self.shelf) {
            self.shelf
        } else {
            Shelf::All
        };
        let tools = row()
            .gap_2()
            .child(icon(Icon::Search, 17., TEXT_DIM))
            .child(div().flex_1().min_w_0().child(text_field(
                "effect-search",
                &self.search,
                t!("studio.search"),
                self,
                cx,
                |view, text, _| view.search = text,
            )))
            .when(is_searching, |v| {
                v.child(icon_button(
                    "effect-search-clear",
                    Icon::Close,
                    t!("studio.clear"),
                    true,
                    cx,
                    |view, _| {
                        view.search.clear();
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
            view.shelf = shelf;
            view.search.clear();
            view.field = None;
        });
        let width = (width - 16.).max(100.);
        let (_, card_width) = grid(width);
        let shelves = self.visible_shelves(all, chosen, cx);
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
            .size_full()
            .min_w_0()
            .min_h_0()
            .gap_3()
            .child(tools)
            .when(self.action_failed, |v| {
                v.child(warning(t!("hub.save_error")))
            })
            .child(chips)
            .children(self.saved(cx))
            .child(crate::spatial::scroll("effect-list-scroll", scroll))
    }
}

impl Browser {
    /// Poza obszarem przewijania nie zamawiamy nawet następnego odrysowania.
    fn schedule(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.tick
            && let Some(pause) = self.reel.delay(window.is_window_active())
        {
            self.tick = true;
            crate::motion::after(pause, window, cx, |browser, cx| {
                browser.tick = false;
                cx.notify();
            });
        }
        // Statyczny filtr nie musi czekać na kolejny odczyt plików, by uruchomić animacje.
        if self.scope.scripts() && !self.checking_files {
            self.checking_files = true;
            cx.spawn(async move |browser, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = browser.update(cx, |browser, cx| {
                    browser.checking_files = false;
                    if !browser.tick {
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
}

impl Render for Browser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.scope.scripts() && self.scripts.refresh() {
            self.sync_script();
        }
        let entity = cx.weak_entity();
        let animation = entity.clone();
        let ruler = canvas(
            move |bounds, _, cx| {
                let width = f32::from(bounds.size.width);
                if entity
                    .upgrade()
                    .is_some_and(|e| (e.read(cx).width - width).abs() > 0.5)
                {
                    cx.defer(move |cx| {
                        let _ = entity.update(cx, |v, cx| {
                            v.width = width;
                            cx.notify();
                        });
                    });
                }
            },
            move |bounds, _, window, cx| {
                if window.content_mask().bounds.intersects(&bounds) {
                    let _ = animation.update(cx, |browser, cx| browser.schedule(window, cx));
                }
            },
        )
        .absolute()
        .size_full();
        self.gallery(self.width.max(210.), cx)
            .relative()
            .child(ruler)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|browser, event, _, cx| {
                if browser.field_key(event, cx) {
                    cx.stop_propagation();
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::reel::sample;
    use super::*;
    use ngine_core::{
        config::{Palette, Rgb, Tint},
        desk::{
            self, SyncFrame,
            catalogue::{GAME, catalogue, group_of, supported},
        },
        layout::Layout,
    };
    fn group(i: usize) -> Vec<(SyncMode, &'static str)> {
        catalogue::group(i, Target::Studio)
    }
    use ngine_core::desk::Point;

    #[test]
    fn saved_looks_respect_the_destination_and_background() {
        let device = Scope::Device { still: false };
        let memory = Scope::Device { still: true };
        let group = Scope::Group { game: true };
        let mut p = SyncProfile {
            mode: SyncMode::Effect(Effect::Gradient),
            ..Default::default()
        };
        assert!(memory.accepts(&p));
        p.backdrop = desk::Backdrop::Tide;
        p.background_brightness = 1.;
        assert!(device.accepts(&p) && group.accepts(&p));
        assert!(!memory.accepts(&p));
        p.mode = SyncMode::Image;
        assert!(!device.accepts(&p) && !group.accepts(&p));
        p.mode = SyncMode::Game;
        assert!(!device.accepts(&p) && !Scope::GameProfile.accepts(&p));
        assert!(!Scope::Group { game: false }.accepts(&p));
        assert_eq!(group.accepts(&p), ngine_platform::CAPABILITIES.game_events);
        assert_eq!(group.accepts(&p), Scope::Studio { game: true }.accepts(&p));
        let program = desk::script::Program::parse("color = color1").unwrap();
        p.mode = SyncMode::Script(program.script());
        assert!(device.accepts(&p));
        assert!(!Scope::GameProfile.accepts(&p));
        assert!(!group.accepts(&p));
        assert!(!memory.accepts(&p));
    }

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
