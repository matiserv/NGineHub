//! Duży rysunek urządzenia z miejscami do kliknięcia. Wspólny dla wszystkich
//! marek, więc położenie przycisków i stref opisujemy tylko tutaj.

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, Bounds, Context, IntoElement, MouseMoveEvent, ParentElement, PathBuilder, Pixels,
    Point, SharedString, Styled, Window, canvas, div, fill, point, prelude::*, px, relative, rgb,
    size,
};
use ngine_core::{
    config::Rgb,
    device::{LightZone, MouseButton, Setting},
    keys::{KEYS, Key},
    layout::Element,
    lights::{Board, Spot},
    t,
};

use crate::{
    artwork::{self, Artwork, Preview},
    device_art,
    spatial::Spatial,
    widgets::*,
};

/// Wysokość sceny bez podpisów, które mogą ją powiększyć.
const HEIGHT: f32 = 350.;
const LABEL_WIDTH: f32 = 158.;
const LABEL_HEIGHT: f32 = 42.;
const LABEL_STEP: f32 = 50.;
/// Najmniejsze pole, w które da się wygodnie trafić.
const CHIP: f32 = 26.;
/// Kapturek bez światła.
pub(crate) const UNLIT: Rgb = Rgb(70, 74, 82);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    /// Numer albo kolor wprost na rysunku, bez podpisu z boku.
    Inside,
}

/// Położenie na rysunku od 0.0 do 1.0, `y` w dół. Boczny panel i przyciski bez
/// znanego miejsca wychodzą poza ten zakres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub side: Side,
}

impl Place {
    /// Podpis z lewej strony rysunku i linia do tego miejsca.
    pub const fn left(x: f32, y: f32) -> Self {
        left(x, y)
    }

    pub const fn right(x: f32, y: f32) -> Self {
        right(x, y)
    }

    /// Mały kafelek wprost na rysunku.
    pub const fn inside(x: f32, y: f32) -> Self {
        inside(x, y)
    }
}

const fn left(x: f32, y: f32) -> Place {
    let side = Side::Left;
    Place { x, y, side }
}

const fn right(x: f32, y: f32) -> Place {
    let side = Side::Right;
    Place { x, y, side }
}

const fn inside(x: f32, y: f32) -> Place {
    let side = Side::Inside;
    Place { x, y, side }
}

/// `count` ponumerowanych miejsc w rzędzie pod rysunkiem.
fn below(index: usize, count: usize) -> Place {
    let step = (1.6 / count.max(1) as f32).min(0.19);
    let x = 0.5 + (index as f32 - (count as f32 - 1.) / 2.) * step;
    inside(x, 1.1)
}

/// Gdzie leży przycisk. `extras`: numery przycisków, których mysz nie nazywa.
pub(crate) fn button_place(button: MouseButton, extras: &[u8]) -> Place {
    match button {
        MouseButton::Left => left(0.25, 0.2),
        MouseButton::Right => right(0.75, 0.2),
        MouseButton::WheelUp => right(0.5, 0.17),
        MouseButton::Middle => left(0.5, 0.245),
        MouseButton::WheelDown => right(0.5, 0.32),
        MouseButton::TiltLeft => left(0.39, 0.245),
        MouseButton::TiltRight => right(0.61, 0.245),
        MouseButton::Dpi => right(0.5, 0.45),
        MouseButton::Sniper => left(0.085, 0.27),
        MouseButton::Forward => left(0.085, 0.393),
        MouseButton::Back => left(0.085, 0.53),
        MouseButton::Light => below(0, 1),
        MouseButton::Mute => left(0.12, 0.17),
        MouseButton::Side { panel, number } => plate(panel, number),
        MouseButton::Extra(number) => {
            let index = extras.iter().position(|other| *other == number);
            below(index.unwrap_or(0), extras.len())
        }
    }
}

/// Przyciski na bocznej płytce, numerowane od góry kolumnami od przodu myszy.
fn plate(panel: u8, number: u8) -> Place {
    let index = usize::from(number.max(1) - 1);
    let (x, y) = match panel {
        2 => (-0.37, [0.39, 0.61][index.min(1)]),
        6 => (
            [-0.495, -0.245][index % 2],
            [0.353, 0.5, 0.647][(index / 2).min(2)],
        ),
        7 => {
            let turn = (index as f32 / 7. - 0.25) * std::f32::consts::TAU;
            (-0.37 + 0.2 * turn.cos(), 0.5 + 0.12 * turn.sin())
        }
        9 => (
            [-0.537, -0.37, -0.203][index % 3],
            [0.353, 0.5, 0.647][(index / 3).min(2)],
        ),
        _ => (
            [-0.537, -0.37, -0.203][index % 3],
            0.335 + 0.11 * (index / 3).min(3) as f32,
        ),
    };
    inside(x, y)
}

/// Gdzie świeci strefa. `index` i `count` liczą strefy bez nazwy.
pub(crate) fn zone_place(element: Element, zone: LightZone, count: usize) -> Place {
    if let LightZone::Extra(number) = zone {
        let index = usize::from(number.max(1) - 1);
        if element != Element::Mouse {
            return below(index, count);
        }
        let turn = std::f32::consts::PI * (index as f32 + 0.5) / count.max(1) as f32;
        return inside(0.5 - 0.46 * turn.cos(), 0.62 + 0.34 * turn.sin());
    }
    match (element, zone) {
        (Element::Mouse, LightZone::Logo) => right(0.5, 0.72),
        (Element::Mouse, LightZone::Wheel) => right(0.5, 0.245),
        (Element::Mouse, LightZone::Top) => left(0.5, 0.08),
        (Element::Mouse, LightZone::Middle) => left(0.5, 0.58),
        (Element::Mouse, LightZone::Bottom) => left(0.5, 0.95),
        (Element::Mouse, LightZone::Left) => left(0.1, 0.65),
        (Element::Mouse, LightZone::Right) => right(0.9, 0.65),
        (Element::Microphone, LightZone::Logo) => right(0.5, 0.8),
        (Element::Microphone, LightZone::Top) => left(0.5, 0.15),
        (Element::Microphone, LightZone::Middle) => right(0.5, 0.225),
        (Element::Microphone, LightZone::Bottom) => left(0.5, 0.35),
        (Element::Headset, LightZone::Left) => left(0.09, 0.64),
        (Element::Headset, LightZone::Right) => right(0.91, 0.64),
        (Element::Gamepad, LightZone::Top) => right(0.5, 0.19),
        (_, LightZone::Logo) => right(0.5, 0.5),
        (_, LightZone::Top) => right(0.5, 0.075),
        (_, LightZone::Middle | LightZone::Wheel) => left(0.5, 0.5),
        (_, LightZone::Bottom) => left(0.5, 0.925),
        (_, LightZone::Left) => left(0.06, 0.5),
        (_, LightZone::Right) => right(0.94, 0.5),
        (_, LightZone::Extra(_)) => unreachable!("strefy bez nazwy obsłużono wyżej"),
    }
}

/// Część słuchawek lub mikrofonu, przy której szuka się ustawień dźwięku.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Headband,
    LeftCup,
    RightCup,
    Microphone,
    Mute,
    Gain,
    Pattern,
}

impl Part {
    #[cfg(windows)]
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "headband" => Self::Headband,
            "left_cup" => Self::LeftCup,
            "right_cup" => Self::RightCup,
            "microphone" => Self::Microphone,
            "mute" => Self::Mute,
            "gain" => Self::Gain,
            "pattern" => Self::Pattern,
            _ => return None,
        })
    }

    pub fn of(element: Element, setting: Setting) -> Option<Self> {
        Some(match (element, setting) {
            (Element::Microphone, Setting::MicrophoneMute) => Self::Mute,
            (Element::Microphone, Setting::MicrophoneVolume) => Self::Gain,
            (Element::Microphone, Setting::PolarPattern | Setting::HighPassFilter) => Self::Pattern,
            (
                Element::Headset | Element::Microphone,
                Setting::MicrophoneMute
                | Setting::MicrophoneVolume
                | Setting::MicrophoneNoiseReduction
                | Setting::MicrophoneGate
                | Setting::MicrophoneLevelling
                | Setting::MicrophoneLight,
            ) => Self::Microphone,
            (Element::Headset, Setting::WearDetection | Setting::VoicePrompts) => Self::Headband,
            (
                Element::Headset,
                Setting::Volume | Setting::HighGain | Setting::Sidetone | Setting::GameChatBalance,
            ) => Self::LeftCup,
            (
                Element::Headset,
                Setting::NoiseCancelling
                | Setting::NoiseCancellingLevel
                | Setting::AmbientVolume
                | Setting::BluetoothAtStart
                | Setting::BluetoothCalls,
            ) => Self::RightCup,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Headband => t!("device.part.headband"),
            Self::LeftCup => t!("device.part.left_cup"),
            Self::RightCup => t!("device.part.right_cup"),
            Self::Microphone => t!("device.part.microphone"),
            Self::Mute => t!("device.part.mute"),
            Self::Gain => t!("device.part.gain"),
            Self::Pattern => t!("device.part.pattern"),
        }
    }

    pub fn place(self, element: Element) -> Place {
        match self {
            Self::Headband => right(0.5, 0.04),
            Self::LeftCup => left(0.15, 0.65),
            Self::RightCup => right(0.85, 0.65),
            Self::Microphone if element == Element::Microphone => right(0.5, 0.225),
            Self::Microphone => right(0.48, 0.94),
            Self::Mute => left(0.5, 0.03),
            Self::Gain => left(0.5, 0.533),
            Self::Pattern => right(0.5, 0.64),
        }
    }
}

pub(crate) struct Hotspot<T> {
    pub enabled: bool,
    pub target: T,
    pub place: Place,
    pub label: SharedString,
    /// Obecne ustawienie. Puste, gdy jest ich więcej niż jedno.
    pub value: SharedString,
    pub colour: Option<Rgb>,
}

/// Jeden podgląd może być widoczny w kilku miejscach (rysunek, przyciski
/// stref, edytor skrótów). Wystarczy, że choć jedno z nich jest na ekranie.
#[derive(Clone, Default)]
pub(crate) struct Visibility(Rc<Cell<bool>>);

impl Visibility {
    pub fn reset(&self) {
        self.0.set(false);
    }

    pub fn visible(&self) -> bool {
        self.0.get()
    }

    fn check(&self, bounds: Bounds<Pixels>, clip: Bounds<Pixels>) -> bool {
        let visible = clip.intersects(&bounds);
        if visible {
            self.0.set(true);
        }
        visible
    }

    pub fn marker(&self) -> impl IntoElement + use<> {
        let visibility = self.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                visibility.check(bounds, window.content_mask().bounds);
            },
        )
        .absolute()
        .size_full()
    }
}

/// Rysunek i światła, które na nim widać.
pub(crate) struct Scene {
    pub visibility: Visibility,
    pub element: Element,
    pub artwork: Option<&'static Artwork>,
    /// Avoid tinting the entire silhouette when only specific LEDs are lit.
    pub lights_only: bool,
    pub gpu_strip: Option<Rgb>,
    /// Kolor elementów rysunku, gdy urządzenie nie ma opisanych diod.
    pub accent: Rgb,
    pub lights: Vec<((f32, f32), Rgb)>,
    /// Miejsce na scenę zmierzone w poprzedniej klatce.
    pub width: f32,
}

/// Rozkłada podpisy w kolumnie blisko ich celów, ale bez nakładania.
fn spread(targets: &[f32], height: f32) -> Vec<f32> {
    let mut order: Vec<_> = (0..targets.len()).collect();
    order.sort_by(|a, b| targets[*a].total_cmp(&targets[*b]));
    let half = LABEL_HEIGHT / 2.;
    let mut places = vec![0.; targets.len()];
    let mut free = half;
    for &n in &order {
        places[n] = targets[n].max(free);
        free = places[n] + LABEL_STEP;
    }
    let mut limit = height - half;
    for &n in order.iter().rev() {
        places[n] = places[n].min(limit);
        limit = places[n] - LABEL_STEP;
    }
    places
}

struct Leader {
    from: (f32, f32),
    to: (f32, f32),
    selected: bool,
}

fn draw_leaders(leaders: &[Leader], bounds: Bounds<Pixels>, window: &mut Window) {
    let at = |(x, y): (f32, f32)| point(bounds.origin.x + px(x), bounds.origin.y + px(y));
    for leader in leaders {
        let colour = rgb(if leader.selected { ACCENT } else { TEXT_FAINT });
        // Najpierw poziomo od podpisu, potem skosem, więc linie się nie zlewają.
        let bend = if leader.from.0 < leader.to.0 {
            18.
        } else {
            -18.
        };
        let mut path = PathBuilder::stroke(px(if leader.selected { 1.6 } else { 1. }));
        path.move_to(at(leader.from));
        path.line_to(at((leader.from.0 + bend, leader.from.1)));
        path.line_to(at(leader.to));
        if let Ok(path) = path.build() {
            window.paint_path(path, colour);
        }
        disc(at(leader.to), 5.5, rgb(BACKGROUND), window);
        disc(at(leader.to), 3.8, colour, window);
    }
}

fn disc(center: Point<Pixels>, radius: f32, colour: gpui::Rgba, window: &mut Window) {
    let radius = px(radius);
    let origin = point(center.x - radius, center.y - radius);
    let area = Bounds::new(origin, size(radius * 2., radius * 2.));
    window.paint_quad(fill(area, colour).corner_radii(radius));
}

/// Rysunek z podpisami po obu stronach. Linia prowadzi od podpisu do miejsca.
pub(crate) fn scene<P: 'static, T: Copy + PartialEq + 'static>(
    id: &str,
    scene: Scene,
    spots: Vec<Hotspot<T>>,
    selected: Option<T>,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, T, &mut Context<P>) + 'static,
) -> AnyElement {
    let on = |side: Side| spots.iter().filter(move |spot| spot.place.side == side);
    let labels = on(Side::Left).count().max(on(Side::Right).count());
    let is_low = spots.iter().any(|spot| spot.place.y > 1.);
    let has_plate = spots.iter().any(|spot| spot.place.x < -0.1);
    let has_labels = labels > 0;
    let height = HEIGHT.max(labels as f32 * LABEL_STEP + 8.);
    // Obok rysunku zostaje miejsce na podpisy, boczną płytkę i kilka linii.
    let sides = if has_labels {
        2. * (LABEL_WIDTH + 24.)
    } else {
        24.
    };
    let (across, down) = scene.artwork.map_or_else(
        || {
            let (w, h) = scene.element.size();
            (w * 10., h * 10.)
        },
        Artwork::size,
    );
    let plate = if has_plate { 0.66 } else { 0. };
    let room = (scene.width - sides).max(120.);
    let tall = height - if is_low { 62. } else { 16. };
    let scale = (room / (across * (1. + plate))).min(tall / down).min(7.2);
    let (w, h) = (across * scale, down * scale);
    let (x, y) = ((scene.width - w * (1. - plate)) / 2., (tall - h) / 2. + 8.);
    let on_scene = move |place: &Place| (x + place.x * w, y + place.y * h);

    let chip_size = chip_size(
        spots
            .iter()
            .filter(|spot| spot.place.side == Side::Inside)
            .map(|spot| on_scene(&spot.place))
            .collect(),
    );

    let accent = if scene.lights_only {
        UNLIT
    } else if scene.lights.is_empty() {
        scene.accent
    } else {
        mean(scene.lights.iter().map(|(_, colour)| *colour))
    };
    let accent = Rgb(30, 34, 40).mix(accent, 0.85);
    let dot = (90. / (scene.lights.len().max(1) as f32).sqrt()).clamp(5., 15.);
    let lights = scene.lights;
    let picture = match scene.artwork {
        Some(artwork) => artwork.draw(&Preview {
            width: w,
            height: h,
            accent,
            lights: &lights,
        }),
        None => device_art::device(scene.element, w, h, hex(accent)),
    };
    let lights = if scene.artwork.is_some_and(Artwork::shows_lights) {
        Vec::new()
    } else {
        lights
    };
    let glow = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if !scene.visibility.check(bounds, window.content_mask().bounds) {
                return;
            }
            for ((u, v), colour) in &lights {
                let center = point(
                    bounds.origin.x + px(x + u * w),
                    bounds.origin.y + px(y + v * h),
                );
                for (radius, alpha) in [(dot * 1.7, 0.16), (dot, 0.34), (dot * 0.5, 1.)] {
                    disc(center, radius, faded(hex(*colour), alpha), window);
                }
            }
        },
    )
    .absolute()
    .size_full();

    let mut leaders = Vec::new();
    let mut boxes = Vec::new();
    let pick = Rc::new(pick);
    for side in [Side::Left, Side::Right] {
        let here: Vec<_> = spots
            .iter()
            .enumerate()
            .filter(|(_, spot)| spot.place.side == side)
            .collect();
        let targets: Vec<_> = here
            .iter()
            .map(|(_, spot)| on_scene(&spot.place).1)
            .collect();
        for ((n, spot), middle) in here.into_iter().zip(spread(&targets, height)) {
            let is_selected = selected == Some(spot.target);
            let start = if side == Side::Left {
                0.
            } else {
                scene.width - LABEL_WIDTH
            };
            let edge = if side == Side::Left {
                LABEL_WIDTH
            } else {
                start
            };
            leaders.push(Leader {
                from: (edge, middle),
                to: on_scene(&spot.place),
                selected: is_selected,
            });
            // Ten sam cel pod podpisem i na końcu linii. Klawiatura przechodzi
            // tylko po podpisach, dzięki czemu nie dubluje każdego złącza.
            if spot.enabled {
                let strip = scene.gpu_strip.is_some() && (spot.place.y - 0.845).abs() < 0.001;
                let left = if strip {
                    x + w * 0.41 - 6.
                } else {
                    on_scene(&spot.place).0 - 13.
                };
                let (_, y) = on_scene(&spot.place);
                let (target, hit) = (spot.target, pick.clone());
                boxes.push(
                    div()
                        .id(format!("{id}-point-{n}"))
                        .absolute()
                        .w(px(if strip { w * 0.24 + 12. } else { 26. }))
                        .h(px(26.))
                        .rounded_full()
                        .left(px(left))
                        .top(px(y - 13.))
                        .cursor_pointer()
                        .hover(|v| v.border_1().border_color(rgb(TEXT)))
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            hit(panel, target, cx);
                            cx.notify();
                        })),
                );
            }
            let (target, pick) = (spot.target, pick.clone());
            boxes.push(
                caption(format!("{id}-{n}"), spot, is_selected, cx)
                    .absolute()
                    .left(px(start))
                    .top(px(middle - LABEL_HEIGHT / 2.))
                    .when(spot.enabled, |v| {
                        v.on_click(cx.listener(move |panel, _, _, cx| {
                            pick(panel, target, cx);
                            cx.notify();
                        }))
                    }),
            );
        }
    }
    for (n, spot) in spots.iter().enumerate() {
        if spot.place.side != Side::Inside {
            continue;
        }
        let (center_x, center_y) = on_scene(&spot.place);
        let (target, pick) = (spot.target, pick.clone());
        boxes.push(
            chip(format!("{id}-{n}"), spot, selected == Some(spot.target), cx)
                .absolute()
                .size(px(chip_size))
                .left(px(center_x - chip_size / 2.))
                .top(px(center_y - chip_size / 2.))
                .when(spot.enabled, |chip| {
                    chip.on_click(cx.listener(move |panel, _, _, cx| {
                        pick(panel, target, cx);
                        cx.notify();
                    }))
                }),
        );
    }
    let side_plate = has_plate.then(|| {
        div()
            .absolute()
            .left(px(x - 0.62 * w))
            .top(px(y + 0.26 * h))
            .w(px(0.5 * w))
            .h(px(0.48 * h))
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(TRACK))
            .bg(rgb(RAISED))
    });
    let lines = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| draw_leaders(&leaders, bounds, window),
    )
    .absolute()
    .size_full();
    let strip = scene.gpu_strip.map(|colour| {
        div()
            .absolute()
            .left(px(x + w * 0.41))
            .top(px(y + h * 0.845 - 3.))
            .w(px(w * 0.24))
            .h(px(6.))
            .rounded_full()
            .bg(rgb(hex(colour)))
    });
    div()
        .relative()
        .w_full()
        .h(px(height))
        .child(div().absolute().left(px(x)).top(px(y)).child(picture))
        .child(glow)
        .children(strip)
        .child(lines)
        .children(side_plate)
        .children(boxes)
        .into_any_element()
}

/// Gęste diody, np. pasek na karcie graficznej, dostają mniejsze kafelki,
/// żeby każdą dało się trafić.
fn chip_size(places: Vec<(f32, f32)>) -> f32 {
    let mut nearest = CHIP + 2.;
    for (n, a) in places.iter().enumerate() {
        for b in &places[n + 1..] {
            nearest = nearest.min((a.0 - b.0).abs().max((a.1 - b.1).abs()));
        }
    }
    (nearest - 2.).max(8.)
}

fn caption<P: 'static, T>(
    id: String,
    spot: &Hotspot<T>,
    selected: bool,
    cx: &mut Context<P>,
) -> gpui::Stateful<gpui::Div> {
    let has_value = !spot.value.is_empty();
    choice_style(row().enabled_id(id, spot.enabled, cx), selected)
        .when(!spot.enabled, |v| v.cursor_default().opacity(0.75))
        .w(px(LABEL_WIDTH))
        .h(px(LABEL_HEIGHT))
        .gap_2()
        .px_2()
        .when(!selected, |v| v.bg(rgb(BACKGROUND)))
        .children(spot.colour.map(|colour| {
            div()
                .flex_none()
                .size(px(16.))
                .rounded_full()
                .border_1()
                .border_color(rgb(TRACK))
                .bg(rgb(hex(colour)))
        }))
        .child(
            column()
                .min_w_0()
                .child(
                    div()
                        .text_xs()
                        .truncate()
                        .when(has_value, |name| name.text_color(rgb(TEXT_DIM)))
                        .child(spot.label.clone()),
                )
                .children(has_value.then(|| div().text_xs().truncate().child(spot.value.clone()))),
        )
}

fn chip<P: 'static, T>(
    id: String,
    spot: &Hotspot<T>,
    selected: bool,
    cx: &mut Context<P>,
) -> gpui::Stateful<gpui::Div> {
    let tip: SharedString = if spot.value.is_empty() {
        spot.label.clone()
    } else {
        format!("{}: {}", spot.label, spot.value).into()
    };
    // Numer z końca nazwy, np. „Przycisk 7”, żeby rysunek zgadzał się z opisem.
    let number: String = spot
        .label
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    row()
        .spatial_id(id, cx)
        .size(px(CHIP))
        .justify_center()
        .rounded(px(7.))
        .border_1()
        .border_color(rgb(if selected { ACCENT } else { TEXT_FAINT }))
        .bg(spot
            .colour
            .map_or(rgb(BACKGROUND), |colour| rgb(hex(colour))))
        .when(selected, |chip| chip.border_2())
        .text_xs()
        .cursor_pointer()
        .hover(|style| style.border_color(rgb(TEXT)))
        .tooltip(move |_, cx| tooltip(tip.clone(), cx))
        .when(spot.colour.is_none(), |chip| chip.child(number))
}

fn mean(colours: impl ExactSizeIterator<Item = Rgb>) -> Rgb {
    let count = colours.len().max(1) as u32;
    let sum = colours.fold([0u32; 3], |[r, g, b], colour| {
        [
            r + u32::from(colour.0),
            g + u32::from(colour.1),
            b + u32::from(colour.2),
        ]
    });
    let [r, g, b] = sum.map(|part| (part / count) as u8);
    Rgb(r, g, b)
}

/// Wygląd jednego klawisza na rysunku.
#[derive(Clone, Copy)]
pub(crate) struct Cap {
    pub light: Rgb,
    pub enabled: bool,
    pub selected: bool,
    /// Mała kropka: własny kolor albo zmiana czekająca na zapis.
    pub marked: bool,
}

/// Co robi kliknięcie w klawisz.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Press {
    Nothing,
    Pick,
    /// Przytrzymany przycisk myszy działa na kolejne klawisze.
    Drag,
}

/// Klawisz w miejscu, które ma na tej klawiaturze.
#[derive(Clone, Copy)]
pub(crate) struct Placed {
    pub key: &'static Key,
    board: Board,
    left: f32,
    width: f32,
    row: f32,
}

impl Placed {
    fn at(board: Board, key: &'static Key, middle: f32, row: f32) -> Self {
        Self {
            key,
            board,
            left: middle - key.width / 2.,
            width: key.width,
            row,
        }
    }
}

/// Fizyczne klawisze spoza bazowego rysunku Apex. Pojawiają się tylko wtedy,
/// gdy sterownik wskaże ich położenie w mapie diod.
const fn extra(hid: u8, vk: u16, name: &'static str) -> Key {
    Key {
        hid,
        vk,
        name,
        x: 0.,
        row: 0,
        width: 1.,
    }
}

static EXTRA_KEYS: [Key; 6] = [
    extra(0x46, 0x2c, "PrtSc"),
    extra(0x47, 0x91, "ScrLk"),
    extra(0x48, 0x13, "Pause"),
    extra(0x65, 0x5d, "Menu"),
    extra(0x32, 0xdc, "#"),
    extra(0x64, 0xe2, "\\"),
];

/// Oba edytory wyświetlają tę samą, zadeklarowaną przez integrację geometrię.
/// Liczba klawiszy, szerokość obudowy i rozmiar strefy RGB nie określają układu.
pub(crate) fn board_layout(shape: Option<&ngine_core::lights::Shape>) -> Vec<Placed> {
    use ngine_core::lights::Shape;
    match shape {
        Some(Shape::Keys { full }) => {
            let board = if *full {
                Board::FULL
            } else {
                Board::TENKEYLESS
            };
            KEYS.iter()
                .filter(|key| *full || !key.is_numpad())
                .map(|key| Placed::at(board, key, key.x, f32::from(key.row)))
                .collect()
        }
        Some(Shape::Board { size, spots })
            if size.columns.is_finite()
                && size.columns > 0.
                && size.first_row <= 5
                && spots.iter().all(|spot| {
                    spot.key.is_none()
                        || ((0.0..=1.0).contains(&spot.x) && (0.0..=1.0).contains(&spot.y))
                }) =>
        {
            mapped(*size, spots)
        }
        _ => Vec::new(),
    }
}

/// Mała klawiatura ma strzałki i nawigację w innym miejscu niż zwykła, a obok
/// nich węższe klawisze. Położenie znamy z diod.
pub(crate) fn mapped(board: Board, spots: &[Spot]) -> Vec<Placed> {
    let mut keys: Vec<Placed> = Vec::new();
    for spot in spots {
        let key = spot
            .key
            .and_then(|hid| KEYS.iter().chain(&EXTRA_KEYS).find(|key| key.hid == hid));
        if let Some(key) = key
            && keys.iter().all(|other| other.key.hid != key.hid)
        {
            let (x, row) = board.grid((spot.x, spot.y));
            keys.push(Placed::at(board, key, x, row.round()));
        }
    }
    // Przy wspólnej lewej krawędzi węższy klawisz idzie pierwszy, a szerszy się
    // odsuwa, np. Enter za dodatkowym klawiszem układu ISO.
    keys.sort_by(|a, b| {
        (a.row.total_cmp(&b.row))
            .then(a.left.total_cmp(&b.left))
            .then(a.width.total_cmp(&b.width))
    });
    for n in 1..keys.len() {
        let (before, after) = keys.split_at_mut(n);
        let (a, b) = (&mut before[n - 1], &mut after[0]);
        let overlap = a.left + a.width - b.left;
        if a.row == b.row && overlap > 0. {
            // Szerszy klawisz ustępuje, bo to on ma na małych klawiaturach
            // inną szerokość.
            if a.width >= b.width {
                a.width = (a.width - overlap).max(0.5);
            } else {
                b.left += overlap;
                b.width = (b.width - overlap).max(0.5);
            }
        }
    }
    keys
}

/// Pozycje pochodzą z aktywnej mapy. Rysunek wyznacza wyłącznie rozmiar
/// miejsca na tę mapę, także gdy sterownik rozpoznaje tylko część klawiszy.
struct KeyGrid {
    left: f32,
    columns: f32,
    first_row: f32,
    rows: f32,
    width: f32,
    height: f32,
}

impl KeyGrid {
    fn fit(keys: &[Placed], available: f32, shell: Option<(f32, u8)>) -> Self {
        let board = keys.first().map_or(Board::FULL, |placed| placed.board);
        // Zachowaj puste miejsca na brzegach. Nietypowo szeroki klawisz
        // wyśrodkowany na ostatniej diodzie też musi zmieścić się w obudowie.
        let left = keys.iter().map(|k| k.left).fold(0., f32::min);
        let right = keys
            .iter()
            .map(|k| k.left + k.width)
            .fold(board.columns, f32::max);
        let columns = right - left;
        let rows = 6 - board.first_row;
        let (across, down) = shell.unwrap_or((columns, rows));
        let unit = ((available - 4.) / across).clamp(20., 52.);
        Self {
            left,
            columns,
            first_row: f32::from(board.first_row),
            rows: f32::from(rows),
            width: across * unit,
            height: f32::from(rows.min(down)) * unit,
        }
    }

    fn unit(&self) -> f32 {
        (self.width / self.columns).min(self.height / self.rows)
    }

    fn rect(&self, key: &Placed) -> (f32, f32, f32, f32) {
        (
            (key.left - self.left) / self.columns,
            (key.row - self.first_row) / self.rows,
            key.width / self.columns,
            1. / self.rows,
        )
    }
}

/// Neutral case for any keyboard without a dedicated shell. Use the same
/// measured layout as the clickable keys, including compact keyboards.
fn framed(
    available: f32,
    keys: &[Placed],
    board: impl FnOnce(KeyGrid) -> AnyElement,
) -> AnyElement {
    let inner = (available - 30.).max(1.);
    let grid = KeyGrid::fit(keys, inner, None);
    let unit = grid.unit();
    let rim = (unit * 0.32).clamp(6., 13.);
    let width = grid.width + 2. * rim + 2.;
    let rail = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(rim * 1.35))
        .child(
            div()
                .rounded_full()
                .w(px(1.7 * unit))
                .h(px(3.))
                .bg(rgb(0x51555c)),
        )
        .child(
            row().gap_1().children(
                [0x9ca6b1, 0x434954, 0x434954]
                    .map(|colour| div().size(px(4.)).rounded_full().bg(rgb(colour))),
            ),
        );
    div()
        .flex_none()
        .mx_auto()
        .w(px(width))
        .p(px(rim))
        .rounded_lg()
        .border_1()
        .border_color(rgb(0x4d525a))
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(rgb(0x303338), 0.),
            gpui::linear_color_stop(rgb(0x0b0c0e), 1.),
        ))
        .child(rail)
        .child(board(grid))
        .child(
            div()
                .mt(px(rim * 0.6))
                .rounded_full()
                .h(px(2.))
                .bg(rgb(0x33373e)),
        )
        .into_any_element()
}

/// Klawisze na obrazie obudowy. Obraz dopasowuje się do klawiszy, bo to one
/// mają najmniejszy i największy rozmiar.
fn cased(
    artwork: &Artwork,
    block: artwork::Keys,
    scene: &Scene,
    keys: &[Placed],
    board: impl FnOnce(KeyGrid) -> AnyElement,
) -> AnyElement {
    let inner = scene.width * block.width;
    let grid = KeyGrid::fit(keys, inner, Some((block.columns, artwork.key_rows())));
    let width = grid.width / block.width;
    let height = width * artwork.size().1 / artwork.size().0;
    let picture = artwork.draw(&Preview {
        width,
        height,
        accent: scene.accent,
        lights: &scene.lights,
    });
    div()
        .relative()
        .flex_none()
        .mx_auto()
        .w(px(width))
        .h(px(height))
        .child(picture)
        .child(
            div()
                .absolute()
                .left(px(block.x * width))
                .top(px(block.y * height))
                .child(board(grid)),
        )
        .into_any_element()
}

impl Cap {
    pub fn render(
        self,
        element: gpui::Stateful<gpui::Div>,
        label: impl IntoElement,
        clickable: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let Self {
            light,
            selected,
            marked,
            enabled,
        } = self;
        // Kapturek jest czarny, a świeci spod niego i przez literę.
        let letter = hex(light.mix(Rgb(255, 255, 255), 0.53));
        let edge = if selected {
            TEXT
        } else {
            hex(Rgb(40, 43, 50).mix(light, 0.7))
        };
        element
            .relative()
            .justify_center()
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .when(selected, |this| this.border_2())
            .border_color(rgb(edge))
            .whitespace_nowrap()
            .bg(rgb(hex(Rgb(18, 19, 22).mix(light, 0.32))))
            .text_color(rgb(letter))
            .when(!enabled, |this| this.opacity(0.38))
            .when(enabled && clickable, |this| {
                this.cursor_pointer()
                    .hover(|style| style.border_color(rgb(TEXT)))
            })
            .child(label)
            .when(marked, |this| {
                this.child(
                    div()
                        .absolute()
                        .bottom(px(1.))
                        .size(px(6.))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(BACKGROUND))
                        .bg(rgb(GOOD)),
                )
            })
    }
}

/// Layout and light values come from the already active device page. Both
/// editors render the same shell and keys, only their hit actions differ.
pub(crate) struct Keyboard {
    pub keys: Vec<Placed>,
    pub colours: [Rgb; 256],
}

impl Keyboard {
    pub fn render<P: WidgetHost>(
        &self,
        scene: &Scene,
        id: &str,
        cap: impl Fn(&Key) -> Cap,
        press: Press,
        cx: &mut Context<P>,
        pick: impl Fn(&mut P, &'static Key, bool, &mut Context<P>) + 'static,
    ) -> AnyElement {
        if self.keys.is_empty() {
            return div().into_any_element();
        }
        let board = |grid| {
            keyboard(id, grid, &self.keys, cap, press, cx, pick)
                .child(scene.visibility.marker())
                .into_any_element()
        };
        match scene.artwork.and_then(|art| Some((art, art.key_block()?))) {
            Some((art, block)) => cased(art, block, scene, &self.keys, board),
            None => framed(scene.width, &self.keys, board),
        }
    }
}

fn keyboard<P: WidgetHost>(
    id: &str,
    grid: KeyGrid,
    keys: &[Placed],
    cap: impl Fn(&Key) -> Cap,
    press: Press,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, &'static Key, bool, &mut Context<P>) + 'static,
) -> gpui::Div {
    let unit = grid.unit();
    let gap = (unit * 0.09).clamp(2., 5.);
    let pick = Rc::new(pick);
    let caps: Vec<_> = keys
        .iter()
        .map(|placed| {
            let key = placed.key;
            let cap = cap(key);
            let press = if cap.enabled { press } else { Press::Nothing };
            let element = row().enabled_id(
                (SharedString::from(id.to_owned()), usize::from(key.hid)),
                press == Press::Pick,
                cx,
            );
            let (left, top, width, height) = grid.rect(placed);
            let font = (unit * 0.29).clamp(8., 12.);
            let name = match key.name {
                "SteelSeries" => "Fn",
                name => name.strip_prefix("Num ").unwrap_or(name),
            };
            let label = ngine_core::i18n::label(name);
            // Położenie na rysunku wskazuje stronę. Na wąskim klawiszu
            // zmieści się „Ctrl”, a pełna nazwa pozostaje w podpowiedzi.
            let compact = name.strip_suffix(" P").filter(|_| {
                label.chars().count() as f32 * font * 0.6 > width * grid.width - gap - 4.
            });
            let (down, moved) = (pick.clone(), pick.clone());
            let keycap = cap
                .render(element, compact.unwrap_or(label), press != Press::Nothing)
                .when(compact.is_some(), |this| {
                    this.tooltip(move |_, cx| tooltip(label.into(), cx))
                })
                .size_full()
                .text_size(px(font))
                .when(press == Press::Pick, |this| {
                    this.on_click(cx.listener(move |panel, _, _, cx| {
                        down(panel, key, true, cx);
                        cx.notify();
                    }))
                })
                .when(press == Press::Drag, |this| {
                    let down = moved.clone();
                    this.on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |panel, _, _, cx| {
                            down(panel, key, true, cx);
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(
                        move |panel, event: &MouseMoveEvent, _, cx| {
                            let held = event.pressed_button == Some(gpui::MouseButton::Left);
                            if held && panel.menu.is_none() && panel.dragging.is_none() {
                                moved(panel, key, false, cx);
                                cx.notify();
                            }
                        },
                    ))
                });
            div()
                .absolute()
                .left(relative(left))
                .top(relative(top))
                .w(relative(width))
                .h(relative(height))
                .pr(px(gap))
                .pb(px(gap))
                .child(keycap)
        })
        .collect();
    div()
        .relative()
        .flex_none()
        .mx_auto()
        .w(px(grid.width))
        .h(px(grid.height))
        .children(caps)
}

/// Punkt wykresu: położenie 0.0–1.0, `y` w górę.
pub(crate) struct Dot {
    pub x: f32,
    pub y: f32,
    pub colour: Rgb,
    pub selected: bool,
}

/// Linia przez punkty z zaznaczonym poziomem odniesienia.
pub(crate) fn curve(dots: Vec<Dot>, level: Option<f32>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| {
                let inner = bounds.size - size(px(2. * INSET), px(2. * INSET));
                point(
                    bounds.origin.x + px(INSET) + inner.width * x,
                    bounds.origin.y + px(INSET) + inner.height * (1. - y),
                )
            };
            let mut line = |points: &[Point<Pixels>], width: f32, colour: gpui::Rgba| {
                let mut path = PathBuilder::stroke(px(width));
                let Some((first, rest)) = points.split_first() else {
                    return;
                };
                path.move_to(*first);
                for point in rest {
                    path.line_to(*point);
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, colour);
                }
            };
            for part in 0..=4 {
                let y = part as f32 / 4.;
                line(&[at(0., y), at(1., y)], 1., rgb(LINE));
            }
            if let Some(level) = level {
                line(&[at(0., level), at(1., level)], 1.4, rgb(TEXT_FAINT));
            }
            let points: Vec<_> = dots.iter().map(|dot| at(dot.x, dot.y)).collect();
            if points.len() > 1 {
                line(&points, 2.2, rgb(ACCENT));
            }
            for (dot, place) in dots.iter().zip(points) {
                if dot.selected {
                    disc(place, 13., faded(ACCENT, 0.25), window);
                }
                disc(place, 8.5, rgb(TEXT), window);
                disc(place, 6.8, rgb(hex(dot.colour)), window);
            }
        },
    )
    .absolute()
    .size_full()
}

/// Margines wykresu, żeby skrajny punkt dało się złapać.
pub(crate) const INSET: f32 = 22.;

/// Przekrój przełącznika klawisza. Wszystkie wartości to część pełnego skoku.
pub(crate) struct Travel {
    pub actuation: f32,
    pub secondary: Option<f32>,
    pub sample: Option<f32>,
    pub top: f32,
    pub bottom: f32,
    pub press: Option<f32>,
    pub release: Option<f32>,
}

pub(crate) fn travel(key: Travel) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let inner = bounds.size.height - px(2. * INSET);
            let y = |part: f32| bounds.origin.y + px(INSET) + inner * part.clamp(0., 1.);
            let middle = bounds.origin.x + bounds.size.width / 2.;
            let mut block = |x: f32, wide: f32, from: Pixels, to: Pixels, colour: gpui::Rgba| {
                let area = Bounds::new(point(middle + px(x), from), size(px(wide), to - from));
                window.paint_quad(fill(area, colour).corner_radii(px(6.)));
            };
            block(-70., 140., y(0.), y(1.), rgb(RAISED));
            block(-70., 140., y(0.), y(key.top), faded(WARNING, 0.4));
            block(-70., 140., y(1. - key.bottom), y(1.), faded(WARNING, 0.4));
            block(-13., 26., y(0.), y(key.actuation), faded(ACCENT, 0.35));
            // Trzonek schodzi z kapturkiem dokładnie do punktu zadziałania.
            let cap = y(key.actuation);
            block(-52., 104., cap - px(16.), cap - px(2.), rgb(STEEL));
            block(-84., 168., cap - px(1.5), cap + px(1.5), rgb(ACCENT));
            if let Some(second) = key.secondary {
                block(
                    -84.,
                    168.,
                    y(second) - px(1.),
                    y(second) + px(1.),
                    rgb(GOOD),
                );
            }
            if let Some(sample) = key.sample {
                block(
                    -64.,
                    128.,
                    y(sample) - px(2.),
                    y(sample) + px(2.),
                    rgb(TEXT),
                );
            }
            // RT distances are relative to the last reversal, not fixed depths.
            // Anchor them near the cap, preserving the span even at either end.
            if let Some(span) = key.press {
                let from = key.actuation.min(1. - span);
                block(92., 8., y(from), y(from + span), rgb(ACCENT));
            }
            if let Some(span) = key.release {
                let to = key.actuation.max(span);
                block(106., 8., y(to - span), y(to), rgb(CHAT));
            }
        },
    )
    .absolute()
    .size_full()
}

const STEEL: u32 = 0x5b6675;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_tracks_partial_scrolling_and_multiple_rgb_surfaces() {
        let area = |y| Bounds::new(point(px(0.), px(y)), size(px(500.), px(100.)));
        let viewport = area(0.);
        let picture = Visibility::default();
        let zones = picture.clone();
        assert!(!picture.check(area(-110.), viewport));
        assert!(!picture.visible());
        assert!(zones.check(area(-98.), viewport));
        assert!(!picture.check(area(120.), viewport));
        assert!(picture.visible());
        picture.reset();
        assert!(!zones.visible());
    }

    fn overlaps(places: &[Place], distance: f32) -> bool {
        // Rysunek myszy ma proporcje 3:5.
        let far = |a: &Place, b: &Place| ((a.x - b.x) * 0.6).hypot(a.y - b.y) >= distance;
        places
            .iter()
            .enumerate()
            .any(|(n, a)| places[n + 1..].iter().any(|b| !far(a, b)))
    }

    #[test]
    fn side_buttons_of_every_plate_have_their_own_place() {
        for panel in [2, 6, 7, 9, 12] {
            let places: Vec<_> = (1..=panel)
                .map(|number| button_place(MouseButton::Side { panel, number }, &[]))
                .collect();
            // Kafelek ma 26 z ponad 330 pikseli wysokości rysunku.
            assert!(!overlaps(&places, 0.079), "{panel}");
            assert!(places.iter().all(|place| place.x > -0.62 && place.x < 0.));
        }
    }

    #[test]
    fn unnamed_buttons_and_zones_do_not_cover_each_other() {
        let numbers: Vec<u8> = (4..12).collect();
        let buttons: Vec<_> = numbers
            .iter()
            .map(|number| button_place(MouseButton::Extra(*number), &numbers))
            .collect();
        assert!(!overlaps(&buttons, 0.079));
        for count in 1..=8u8 {
            let zones: Vec<_> = (1..=count)
                .map(|n| zone_place(Element::Mouse, LightZone::Extra(n), count.into()))
                .collect();
            assert!(!overlaps(&zones, 0.079), "{count}");
        }
    }

    #[test]
    fn mapped_can_draw_auxiliary_keys_without_changing_the_default_layout() {
        let spots: Vec<_> = EXTRA_KEYS
            .iter()
            .enumerate()
            .map(|(n, key)| Spot::new(n as f32 / 10. + 0.1, 0.).under(key.hid))
            .collect();
        let placed = mapped(Board::TENKEYLESS, &spots);
        assert_eq!(placed.len(), 6);
        assert!(
            placed
                .iter()
                .all(|p| !KEYS.iter().any(|key| key.hid == p.key.hid))
        );
    }

    #[test]
    fn a_small_keyboard_is_drawn_from_its_leds_without_overlaps() {
        let hid = |name: &str| KEYS.iter().find(|key| key.name == name).unwrap().hid;
        let board = Board {
            columns: 16.,
            first_row: 1,
        };
        // Prawy Shift i strzałka w górę z układu 65%.
        let spot = |name, x: f32, row: f32| Spot::new(x / 16., (row - 1.) / 4.).under(hid(name));
        let spots = [
            spot("Esc", 0.5, 1.),
            spot("Shift P", 13.1, 4.),
            spot("↑", 14.5, 4.),
            Spot::new(0.5, 1.),
        ];
        let keys = mapped(board, &spots);
        let names: Vec<_> = keys.iter().map(|key| key.key.name).collect();
        assert_eq!(names, ["Esc", "Shift P", "↑"]);
        assert_eq!(keys[0].row, 1.);
        assert!(keys[1].left + keys[1].width <= keys[2].left + 0.001);
        assert_eq!(keys[2].width, 1.);
    }

    #[test]
    fn five_row_cases_start_at_the_number_row_and_keep_sparse_hit_targets() {
        use artwork::KeyLayout::{Compact, Knob65, Mini};
        for (layout, columns) in [(Mini, 15.), (Compact, 16.), (Knob65, 16.5)] {
            let art = Artwork::new(
                crate::DeviceKind::Keyboard,
                &["compact"],
                (800., 280.),
                artwork::Picture::Svg(""),
            )
            .layout(layout);
            let board = Board {
                columns,
                first_row: 1,
            };
            let spots = [
                Spot::new(0.5 / columns, 0.).under(41),
                Spot::new(0.5, 0.5),
                Spot::new(6.875 / columns, 1.).under(44),
            ];
            let keys = mapped(board, &spots);
            assert_eq!(keys.len(), 2);
            for case in [None, Some((columns, art.key_rows()))] {
                let grid = KeyGrid::fit(&keys, columns * 40. + 4., case);
                assert_eq!((grid.width, grid.height), (columns * 40., 200.));
                assert_eq!(grid.rect(&keys[0]).1, 0.);
                let (x, y, w, h) = grid.rect(&keys[1]);
                assert!((y + h - 1.).abs() < 0.001);
                assert!(((x + w / 2.) * columns - 6.875).abs() < 0.001);
            }
        }
    }

    #[test]
    fn the_board_map_fits_a_different_case_without_adding_or_moving_the_numpad() {
        // A left-hand numpad and two keys from the main block, with the
        // firmware and drawing using different widths.
        let board = Board {
            columns: 20.,
            first_row: 0,
        };
        let keys = mapped(
            board,
            &[
                Spot::new(0.5 / 20., 0.2).under(83),
                Spot::new(5. / 20., 0.).under(41),
                Spot::new(19.5 / 20., 1.).under(79),
            ],
        );
        let grid = KeyGrid::fit(&keys, 784., Some((19.5, 6)));
        assert_eq!((grid.width, grid.height), (780., 240.));
        let center = |hid| {
            let target = keys.iter().find(|p| p.key.hid == hid).unwrap();
            let (x, _, w, _) = grid.rect(target);
            x + w / 2.
        };
        assert_eq!(keys.len(), 3);
        assert!(center(83) < center(41));
        assert!((center(79) - 19.5 / 20.).abs() < 0.001);
    }

    #[test]
    fn all_active_keys_fit_even_if_the_driver_reports_a_larger_board() {
        use ngine_core::lights::Shape;
        for full in [false, true] {
            let keys = board_layout(Some(&Shape::Keys { full }));
            let columns = if full { 22.5 } else { 18.25 };
            for shell in [(columns, 6), (16.5, 6), (15., 5)] {
                let grid = KeyGrid::fit(&keys, shell.0 * 40. + 4., Some(shell));
                assert_eq!(grid.width, shell.0 * 40.);
                assert_eq!(grid.height, f32::from(shell.1) * 40.);
                for key in &keys {
                    let (x, y, w, h) = grid.rect(key);
                    assert!(x >= 0. && y >= 0. && x + w <= 1.001 && y + h <= 1.001);
                    if shell.0 == columns {
                        assert!(((x + w / 2.) * columns - key.key.x).abs() < 0.001);
                        assert!((y * 6. - f32::from(key.key.row)).abs() < 0.001);
                    }
                }
            }
        }
    }

    #[test]
    fn labels_stay_on_the_scene_in_the_order_of_their_targets() {
        let targets = [300., 20., 22., 340., 345., 24.];
        let places = spread(&targets, HEIGHT);
        let mut order: Vec<_> = (0..targets.len()).collect();
        order.sort_by(|a, b| targets[*a].total_cmp(&targets[*b]));
        for pair in order.windows(2) {
            assert!(
                places[pair[1]] - places[pair[0]] >= LABEL_HEIGHT,
                "{places:?}"
            );
        }
        assert!(
            places
                .iter()
                .all(|y| *y >= LABEL_HEIGHT / 2. - 0.01 && *y <= HEIGHT - LABEL_HEIGHT / 2. + 0.01)
        );
    }
}
