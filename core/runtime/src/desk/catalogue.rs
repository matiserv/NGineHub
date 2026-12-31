//! Identyfikator efektu to serializowany SyncMode, także w ulubionych.
//! Nazwa, kolejność i wymagania są wspólne dla Studio i pojedynczej lampy.
use super::{Ambient, Impact, Impulse, Point, SyncFrame, SyncMode, SyncProfile, script::Uses};
use crate::{
    config::{Effect, Palette, Tint},
    game::View,
    i18n::label,
    layout::{HEIGHT, Layout, WIDTH},
    noise::rnd,
    t,
};

pub const IMAGE: usize = Effect::GROUPS.len();
pub const GAME: usize = IMAGE + 1;
pub const SCRIPT: usize = GAME + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Studio,
    Group,
    Device { still: bool },
}

/// Wzory, które wymagają historii lokalnych klawiszy, widma lub oddania
/// sterowania urządzeniu. Nie trafiają do zapisu profilu biurka.
pub fn local_only(mode: SyncMode) -> bool {
    matches!(mode, SyncMode::Effect(e) if SyncMode::from_effect(e).is_none())
}

pub fn supported(profile: &SyncProfile) -> bool {
    let capabilities = ngine_platform::CAPABILITIES;
    let mode = profile.mode;
    (!mode.audio() || capabilities.sound_capture)
        && (!mode.reactive() || capabilities.key_events)
        && (mode != SyncMode::Game || capabilities.game_events)
        && (mode != SyncMode::Image || !profile.screen || capabilities.screen_capture)
}

pub fn available(mode: SyncMode, target: Target) -> bool {
    let p = SyncProfile {
        mode,
        ..Default::default()
    };
    if !supported(&p) {
        return false;
    }
    if let SyncMode::Effect(e) = mode
        && SyncMode::from_effect(e).is_some_and(|id| id != mode)
    {
        return false;
    }
    match target {
        Target::Studio => !local_only(mode),
        Target::Group => p.valid_group_effect(),
        // Obraz i dane gry są dostarczane przez aktywny profil biurka.
        Target::Device { still } => {
            !matches!(mode, SyncMode::Image | SyncMode::Game)
                && (!still || (!mode.animated() && !matches!(mode, SyncMode::Script(_))))
        }
    }
}

type Entry = (SyncMode, &'static str);

/// Nie scalać dwóch fal. Fala jasności Studio i fala kolorów mają
/// różne identyfikatory i różne ustawienia również w starych profilach.
fn entries(index: usize) -> impl Iterator<Item = Entry> {
    let first = match index {
        1 => Some((SyncMode::Wave, t!("hub.sync.wave"))),
        3 => Some((SyncMode::Audio, t!("hub.sync.audio"))),
        IMAGE => Some((SyncMode::Image, t!("hub.image.title"))),
        GAME => Some((SyncMode::Game, t!("hub.sync.game"))),
        _ => None,
    };
    let effects = Effect::GROUPS.get(index).map_or(&[][..], |(_, list)| *list);
    let base = effects.iter().map(|&(effect, name)| {
        let mode = SyncMode::from_effect(effect).unwrap_or(SyncMode::Effect(effect));
        let title = match mode {
            SyncMode::Desk => t!("hub.sync.desk"),
            SyncMode::Solid => t!("hub.sync.solid"),
            SyncMode::Effect(Effect::Wave) => t!("hub.sync.color_wave"),
            _ => label(name),
        };
        (mode, title)
    });
    let impacts = (index == 2)
        .then_some(Impact::ALL)
        .into_iter()
        .flatten()
        .map(|(effect, name)| (SyncMode::Impact(effect), label(name)));
    let ambient = match index {
        0 | 1 => Ambient::GROUPS[index],
        3 => Ambient::GROUPS[2],
        _ => &[],
    };
    first.into_iter().chain(base).chain(impacts).chain(
        ambient
            .iter()
            .map(|&(effect, name)| (SyncMode::Ambient(effect), label(name))),
    )
}

pub fn group(index: usize, target: Target) -> Vec<Entry> {
    entries(index)
        .filter(|(mode, _)| available(*mode, target))
        .collect()
}

/// Publiczne API przyjmuje nazwy efektów Studio niewymagających źródła.
pub fn catalogue() -> Vec<Entry> {
    (0..IMAGE).flat_map(|i| group(i, Target::Studio)).collect()
}

pub fn group_of(mode: SyncMode) -> usize {
    if matches!(mode, SyncMode::Script(_)) {
        return SCRIPT;
    }
    (0..=GAME)
        .find(|&index| entries(index).any(|(id, _)| id == mode))
        .unwrap_or(0)
}

pub fn effect_name(mode: SyncMode) -> &'static str {
    if matches!(mode, SyncMode::Script(_)) {
        return t!("scripts.title");
    }
    (0..=GAME)
        .flat_map(entries)
        .find(|(id, _)| *id == mode)
        .map_or_else(|| t!("studio.override"), |(_, name)| name)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parameters {
    pub tint: bool,
    pub palette: bool,
    pub color: bool,
    pub accent: bool,
    pub brightness: bool,
    pub speed: bool,
    pub size: bool,
    pub intensity: bool,
    pub axis: bool,
    pub reverse: bool,
    pub background: bool,
    pub animated_background: bool,
}

/// Wspólny formularz pokazuje tylko parametry użyte podczas próbkowania.
pub fn parameters(
    profile: &SyncProfile,
    uses: Option<Uses>,
    image_animated: bool,
    single_colour: bool,
    still: bool,
) -> Parameters {
    use crate::config::Effect as E;
    use SyncMode::*;
    let mode = profile.mode;
    if matches!(mode, Effect(E::Device | E::Off)) {
        return Parameters::default();
    }
    let pattern = matches!(mode, Effect(_) if !mode.reactive() || local_only(mode));
    let extended = matches!(mode, Impact(_) | Ambient(_));
    let game_picture = mode == Game && profile.game_view == View::Lighting;
    let meter = mode == Game && profile.game_view == View::Level;
    let tint = !single_colour && !still && !game_picture;
    let custom = tint && profile.tint != Tint::Original;
    let palette =
        !single_colour && !custom && (extended || pattern || uses.is_some_and(|uses| uses.palette));
    let own = palette && profile.palette == Palette::Own;
    let color = !single_colour
        && (custom
            || uses.map_or(
                !game_picture && !matches!(mode, Rainbow | Image) && (!palette || own),
                |uses| uses.color1 || own,
            ));
    let accent = !single_colour
        && (custom
            || uses.map_or(
                color
                    && (meter
                        || extended
                        || pattern && !matches!(mode, Effect(E::Comet | E::Radar))),
                |uses| uses.color2 || own,
            ));
    let background = !single_colour && mode != Solid;
    Parameters {
        tint,
        palette,
        color,
        accent,
        brightness: true,
        speed: !still
            && mode.animated()
            && !matches!(
                mode,
                Game | Effect(E::Typing | E::Usage | E::Spectrum | E::Bands)
            )
            && (mode != Image || (!profile.screen && image_animated)),
        size: extended
            || matches!(
                mode,
                Sweep
                    | Effect(
                        E::Aurora
                            | E::Lava
                            | E::Ocean
                            | E::Plasma
                            | E::Wave
                            | E::Stripes
                            | E::Comet
                            | E::Swirl
                            | E::Radar
                            | E::Ripple
                            | E::Beats
                    )
            )
            || uses.is_some_and(|uses| uses.size),
        intensity: !local_only(mode),
        axis: !profile.route.enabled
            && (custom
                || meter
                || uses.is_some_and(|uses| uses.axis)
                || matches!(
                    mode,
                    Wave | Rainbow
                        | Sweep
                        | Effect(E::Gradient | E::Wave | E::Stripes | E::Comet | E::Typing)
                )),
        reverse: matches!(
            mode,
            Wave | Rainbow
                | Image
                | Ambient(_)
                | Effect(
                    E::Gradient
                        | E::Cycle
                        | E::Wave
                        | E::Stripes
                        | E::Comet
                        | E::Swirl
                        | E::Radar
                        | E::Rain
                )
        ) || uses.is_some_and(|uses| uses.reverse),
        background,
        animated_background: background && !still && !local_only(mode),
    }
}

/// Dwa przykładowe naciśnięcia na mapie. Zachowujemy wiek przed zmianą
/// tempa, tak jak w danych dla urządzeń i grup.
pub(super) fn gallery_impulses(mode: SyncMode, seconds: f32) -> Vec<Impulse> {
    if !mode.reactive() {
        return Vec::new();
    }
    const PAUSE: f32 = 1.3;
    [0., PAUSE]
        .into_iter()
        .map(|shift| {
            let turn = (seconds + shift) / (2. * PAUSE);
            let n = turn as u32 * 2 + u32::from(shift > 0.);
            Impulse {
                origin: Point {
                    x: WIDTH * (0.2 + 0.6 * rnd(n, 1)),
                    y: HEIGHT * (0.25 + 0.5 * rnd(n, 2)),
                },
                age: turn.fract() * 2. * PAUSE,
            }
        })
        .collect()
}

/// Miniatury używają tego samego zegara i obliczeń co podgląd urządzenia.
/// Przykładowe wejścia nie wymagają nasłuchu ani uruchomienia gry.
pub fn gallery_frame(profile: SyncProfile, seconds: f32) -> SyncFrame {
    let events = gallery_impulses(profile.mode, seconds);
    let frame =
        SyncFrame::from_impulses(profile, Layout::default(), events, (seconds * 1000.) as u64);
    if profile.mode == SyncMode::Game {
        frame.with_game_level(Some(0.5 + 0.45 * (seconds * 1.3).sin()))
    } else {
        frame
    }
}

/// Syntetyczne źródła miniaturek. Nie otwierają klawiatury ani audio.
pub fn local_sample(profile: &SyncProfile, seconds: f32) -> Option<crate::live::Frame> {
    use crate::{
        layout::Element,
        lights::{Look, Shape},
    };
    if !local_only(profile.mode) {
        return None;
    }
    let mut look = Look::default();
    look.lighting.set_profile(*profile);
    let moment = sample_moment(profile, seconds);
    crate::lights::paint(
        &moment,
        Element::Keyboard,
        &Shape::Keys { full: true },
        &look,
    )
}

/// Synthetic keys and spectrum for the gallery and device draft previews.
/// This never polls input devices or starts capture.
pub fn sample_moment(profile: &SyncProfile, seconds: f32) -> crate::moment::Moment {
    use crate::{
        keys::KEYS,
        moment::{Input, Moment},
    };
    let mut moment = Moment::default();
    let tick = ((seconds.rem_euclid(60.) * 4.) as usize) % KEYS.len();
    let beat = (seconds * 1.5).rem_euclid(1.);
    let bands = (0..32)
        .map(|i| {
            let wave = (seconds * 5. + i as f32 * 0.41).sin();
            (120. + 70. * wave + 64. * (1. - beat)) as u8
        })
        .collect();
    moment.step(
        0.,
        Input {
            down: |key: &crate::keys::Key| (usize::from(key.hid) + tick) % 17 < 2 + tick % 5,
            click: false,
            spectrum: bands,
            cooling: profile.speed,
        },
    );
    moment.time = seconds;
    for (n, heat) in moment.usage.iter_mut().enumerate() {
        *heat = ((n + tick) % 13) as f32 / 16.;
    }
    for press in &mut moment.presses {
        press.age = beat * 0.9;
    }
    for event in &mut moment.beats {
        event.age = beat;
    }
    moment
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shared_pattern_has_the_same_identifier_and_title_on_a_device() {
        let device = Target::Device { still: false };
        let mut seen = Vec::new();
        for i in 0..IMAGE {
            let local = group(i, device);
            let studio = group(i, Target::Studio);
            assert_eq!(studio, group(i, Target::Group));
            let common: Vec<_> = local
                .iter()
                .copied()
                .filter(|(m, _)| !local_only(*m))
                .collect();
            assert_eq!(common, studio);
            for (mode, title) in local {
                assert_eq!(group_of(mode), i);
                assert_eq!(effect_name(mode), title);
                assert!(!title.is_empty() && !seen.contains(&mode));
                seen.push(mode);
            }
        }
        assert!(seen.contains(&SyncMode::Wave));
        assert!(seen.contains(&SyncMode::Effect(Effect::Wave)));
        assert!(!available(SyncMode::Image, device));
        assert!(!available(SyncMode::Game, device));
        assert!(!available(SyncMode::Image, Target::Group));
    }

    #[test]
    fn game_uses_the_same_tile_but_only_editable_colours_for_each_view() {
        assert_eq!(effect_name(SyncMode::Game), t!("hub.sync.game"));
        assert_eq!(group(GAME, Target::Studio), group(GAME, Target::Group));
        let fields = |game_view, tint| {
            let profile = SyncProfile {
                mode: SyncMode::Game,
                game_view,
                tint,
                ..Default::default()
            };
            parameters(&profile, None, false, false, false)
        };
        let level = fields(View::Level, Tint::Original);
        assert!(level.color && level.accent && level.axis);
        let action = fields(View::Action, Tint::Original);
        assert!(action.color && !action.accent && !action.axis);
        let picture = fields(View::Lighting, Tint::Gradient);
        assert!(!picture.tint && !picture.color && !picture.accent && !picture.axis);
        assert!(picture.brightness && picture.intensity && picture.animated_background);
    }

    #[test]
    fn static_hardware_never_offers_live_patterns_or_sources() {
        let still = Target::Device { still: true };
        let modes: Vec<_> = (0..=GAME)
            .flat_map(|i| group(i, still))
            .map(|(m, _)| m)
            .collect();
        assert_eq!(
            modes,
            [
                SyncMode::Effect(Effect::Device),
                SyncMode::Effect(Effect::Off),
                SyncMode::Solid,
                SyncMode::Effect(Effect::Gradient),
            ]
        );
        let script = super::super::script::Program::parse("color = color1").unwrap();
        let mode = SyncMode::Script(script.script());
        assert!(!available(mode, still));
        assert!(!available(mode, Target::Group));
        assert!(available(mode, Target::Device { still: false }));
        let p = SyncProfile {
            mode: SyncMode::Effect(Effect::Gradient),
            ..Default::default()
        };
        let fields = parameters(&p, None, false, false, true);
        assert!(!fields.speed && !fields.animated_background && !fields.tint);
        let red = parameters(&p, None, false, true, false);
        assert!(
            red.brightness
                && !red.tint
                && !red.background
                && !red.palette
                && !red.color
                && !red.accent
        );
    }

    #[test]
    fn local_thumbnails_use_synthetic_keys_and_audio() {
        for &(e, _) in Effect::GROUPS.iter().flat_map(|(_, list)| *list) {
            let p = SyncProfile {
                mode: SyncMode::Effect(e),
                ..Default::default()
            };
            if !local_only(p.mode) || matches!(e, Effect::Device | Effect::Off) {
                continue;
            }
            let keys = |seconds| local_sample(&p, seconds).unwrap().keys;
            let first = keys(0.);
            assert_eq!(first, keys(0.));
            assert_eq!(first.len(), crate::keys::KEYS.len());
            assert!((1..8).any(|i| keys(i as f32 * 0.3) != first), "{e:?}");
        }
    }
}
