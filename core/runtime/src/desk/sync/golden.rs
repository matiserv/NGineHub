//! Zapamiętane kolory pilnują, żeby przyspieszenie silnika nie zmieniło
//! wyglądu. Ustawienia, miejsca i chwile są przypadkowe, ale zawsze te same.
//! Dopuszczamy różnicę 1 na kanał, bo sinus zależy od biblioteki systemowej.
use super::*;
use crate::{
    config::Lighting,
    desk::{catalogue, media, script::Program},
    effects,
    keys::{KEYS, Key},
    layout::HEIGHT,
    lights::{Board, Look, Renderer, Shape, Spot},
    live::Frame,
    moment::{Input, Moment},
    noise::rnd,
};
use std::collections::BTreeMap;

const GOLDEN: &str = include_str!("golden.txt");

/// Kolejne liczby 0–1 z jednego ziarna.
struct Dice(u32, u32);

impl Dice {
    fn part(&mut self) -> f32 {
        self.1 += 1;
        rnd(self.0, self.1)
    }

    fn pick<T: Copy>(&mut self, list: &[T]) -> T {
        list[(self.part() * list.len() as f32) as usize]
    }

    /// Co druga wartość jest zwyczajna, bo dla niej są osobne, krótsze ścieżki.
    fn or(&mut self, usual: f32) -> f32 {
        let part = self.part();
        if self.part() < 0.5 { usual } else { part }
    }

    fn color(&mut self) -> Rgb {
        let mut channel = || (self.part() * 255.) as u8;
        Rgb(channel(), channel(), channel())
    }

    fn background(&mut self) -> Rgb {
        let color = self.color();
        if self.part() < 0.5 {
            Rgb::default()
        } else {
            color
        }
    }

    fn point(&mut self) -> Point {
        Point {
            x: self.part() * crate::layout::WIDTH,
            y: self.part() * crate::layout::HEIGHT,
        }
    }

    fn profile(&mut self, mode: SyncMode) -> SyncProfile {
        SyncProfile {
            enabled: true,
            mode,
            knobs: std::array::from_fn(|_| self.part()),
            color: self.color(),
            accent: self.color(),
            background: self.background(),
            backdrop: self.pick(&Backdrop::ALL).0,
            background_accent: self.color(),
            background_brightness: self.or(1.),
            background_speed: self.part(),
            palette: self.pick(&Palette::ALL).0,
            tint: self.pick(&TINTS),
            axis: self.pick(&AXES),
            reverse: self.part() < 0.5,
            size: self.or(0.5),
            route: Route {
                enabled: self.part() < 0.3,
                start: self.point(),
                end: self.point(),
                width: self.part(),
            },
            intensity: self.or(1.),
            brightness: 0.3 + 0.7 * self.part(),
            speed: self.part(),
            ..Default::default()
        }
    }

    fn impulses(&mut self, count: usize) -> Vec<Impulse> {
        (0..count)
            .map(|_| Impulse {
                origin: self.point(),
                age: self.part() * 1.5,
            })
            .collect()
    }

    fn lighting(&mut self, effect: Effect) -> Lighting {
        Lighting {
            effect,
            studio: None,
            tint: self.pick(&TINTS),
            color: self.color(),
            accent: self.color(),
            background: self.background(),
            brightness: 0.3 + 0.7 * self.part(),
            speed: self.part(),
            reverse: self.part() < 0.5,
            palette: self.pick(&Palette::ALL).0,
            axis: self.pick(&AXES),
            size: self.or(0.5),
        }
    }
}

const TINTS: [Tint; 4] = [Tint::Original, Tint::Original, Tint::Dual, Tint::Gradient];
const AXES: [Axis; 4] = [Axis::Across, Axis::Up, Axis::Diagonal, Axis::Center];

type Colors = Vec<(String, Vec<Rgb>)>;

fn effects() -> impl Iterator<Item = Effect> {
    let groups = Effect::GROUPS.iter().flat_map(|(_, group)| *group);
    groups.map(|(effect, _)| *effect)
}

fn image(dice: &mut Dice) -> media::ImageFrame {
    let bytes = (0..media::PIXELS).map(|_| (dice.part() * 255.) as u8);
    media::ImageFrame::from_rgba(bytes.collect()).unwrap()
}

/// Wzory wspólnej mapy, każdy w kilku przypadkowych ustawieniach.
fn shared() -> Colors {
    let mut modes: Vec<_> = effects().filter_map(SyncMode::from_effect).collect();
    modes.extend([
        SyncMode::Wave,
        SyncMode::Audio,
        SyncMode::Game,
        SyncMode::Image,
    ]);
    let ambient = Ambient::GROUPS.into_iter().flatten();
    modes.extend(ambient.map(|(pattern, _)| SyncMode::Ambient(*pattern)));
    modes.extend(Impact::ALL.map(|(impact, _)| SyncMode::Impact(impact)));
    let programs: Vec<_> = script::EXAMPLES
        .iter()
        .map(|(_, source)| Program::parse(source).unwrap())
        .collect();
    let scripts = programs.iter().map(|p| SyncMode::Script(p.script()));
    modes.extend(scripts);

    (0..)
        .zip(modes)
        .map(|(seed, mode)| {
            let mut dice = Dice(seed, 0);
            let mut colors = Vec::new();
            for _ in 0..8 {
                let profile = dice.profile(mode);
                let events = dice.impulses(6);
                let time = (dice.part() * 4e6) as u64;
                let mut frame = SyncFrame::from_impulses(profile, Layout::default(), events, time)
                    .with_game_level(Some(dice.part()));
                frame.audio = dice.or(0.);
                if mode == SyncMode::Image {
                    frame = frame.with_image(Some(image(&mut dice)));
                }
                if let SyncMode::Script(script) = mode {
                    let program = programs.iter().find(|p| p.script() == script);
                    frame = frame.with_script(program);
                }
                colors.extend((0..4).map(|_| frame.at(dice.point())));
            }
            let name = match mode {
                SyncMode::Script(_) => format!("Script{seed}"),
                _ => format!("{mode:?}"),
            };
            (name, colors)
        })
        .collect()
}

/// Wygląd pojedynczych urządzeń: klawisze, diody pod klawiaturą i strefy.
fn local() -> Colors {
    let none = BTreeMap::new();
    let mut moment = Moment::default();
    for frame in 0..90 {
        let input = Input {
            down: |key: &Key| frame % 9 < 4 && KEYS[frame / 9 * 13 % KEYS.len()].hid == key.hid,
            click: frame % 40 > 35,
            spectrum: (0..32)
                .map(|n| (rnd(n, frame as u32) * 255.) as u8)
                .collect(),
            cooling: 0.4,
        };
        moment.step(0.03, input);
    }
    let spots: Vec<_> = (0..6).map(|n| Spot::new(rnd(n, 1), rnd(n, 2))).collect();
    effects()
        .filter(|effect| *effect != Effect::Device)
        .zip(1000..)
        .map(|(effect, seed)| {
            let mut dice = Dice(seed, 0);
            let mut colors = Vec::new();
            for turn in 0..4 {
                moment.time = dice.part() * 3600.;
                let light = dice.lighting(effect);
                let keys = effects::keys(&light, &none, &moment, turn % 2 == 0).unwrap();
                colors.extend(keys.iter().step_by(13).map(|(_, color)| *color));
                colors.extend(effects::points(&light, &moment, Board::FULL, &spots).unwrap());
                let zones = effects::zones(&light, &moment, &[0.05, 0.35, 0.8]);
                colors.extend(zones.unwrap());
            }
            (format!("own {effect:?}"), colors)
        })
        .collect()
}

fn current() -> Colors {
    let mut all = shared();
    all.extend(local());
    all
}

fn hex(colors: &[Rgb]) -> String {
    let one = |Rgb(r, g, b): &Rgb| format!("{r:02x}{g:02x}{b:02x}");
    colors.iter().map(one).collect()
}

fn parse(hex: &str) -> Vec<Rgb> {
    let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).unwrap();
    (0..hex.len())
        .step_by(6)
        .map(|at| Rgb(channel(at), channel(at + 2), channel(at + 4)))
        .collect()
}

#[test]
fn every_effect_keeps_its_colors() {
    let current = current();
    assert_eq!(GOLDEN.lines().count(), current.len());
    for (line, (name, colors)) in GOLDEN.lines().zip(current) {
        let (known, golden) = line.rsplit_once(' ').unwrap();
        assert_eq!(known, name);
        let golden = parse(golden);
        assert_eq!(golden.len(), colors.len(), "{name}");
        for (n, (old, new)) in golden.iter().zip(&colors).enumerate() {
            let same = |a: u8, b: u8| a.abs_diff(b) <= 1;
            assert!(
                same(old.0, new.0) && same(old.1, new.1) && same(old.2, new.2),
                "{name} {n}: {old:?} {new:?}"
            );
        }
    }
}

#[test]
fn gallery_device_preview_and_group_output_agree_with_identical_inputs() {
    // Rozciągamy jedno urządzenie na całą mapę miniatury. Umieszczamy je
    // w grupie z własnym tempem, nad innym efektem na głównym profilu.
    let part = Element::Mousepad;
    let mut surface = Layout::default();
    surface.set_size(part, WIDTH, HEIGHT);
    let shape = Shape::zones(
        (0..9).flat_map(|y| (0..17).map(move |x| Spot::new(x as f32 / 16., y as f32 / 8.))),
    );
    let mut renderer = Renderer::default();
    renderer.moment.layout = surface.clone();
    let mut preview = Frame::default();
    let mut waves = Vec::new();
    for mode in [
        SyncMode::Wave,
        SyncMode::Effect(Effect::Wave),
        SyncMode::Audio,
        SyncMode::Desk,
        SyncMode::Effect(Effect::Reactive),
        SyncMode::Effect(Effect::Cross),
    ] {
        let profile = SyncProfile {
            mode,
            speed: 0.62,
            brightness: 0.83,
            background: Rgb(6, 8, 21),
            ..Default::default()
        };
        let mut look = Look::default();
        look.lighting.set_profile(profile);
        assert_eq!(look.lighting.profile(), profile);
        let mut layout = surface.clone();
        layout.assign_effect(part.into(), 7, profile);
        let base = SyncProfile {
            mode: SyncMode::Solid,
            speed: 0.1,
            ..Default::default()
        };
        let mut frames = Vec::new();
        for millis in [0, 125, 326, 740, 1320, 2770] {
            let seconds = millis as f32 / 1000.;
            let gallery = catalogue::gallery_frame(profile, seconds);
            let inputs = catalogue::gallery_impulses(mode, seconds);
            let shared = SyncFrame::from_impulses(base, layout.clone(), inputs.clone(), millis);
            let mut output = Vec::new();
            shared.sample_spots_into(part, None, shape.spots(), &mut output);

            // Stałe dane zamiast Renderer::step, który odczytuje sprzęt.
            renderer.moment.time = seconds;
            renderer.moment.desk = Some(inputs);
            assert!(renderer.paint_into_for(part, None, &shape, &look, &mut preview));
            let tile: Vec<_> = shape
                .spots()
                .iter()
                .map(|s| gallery.at(surface.point(part, s.x, s.y)))
                .collect();
            assert_eq!(preview.zones, tile, "device {mode:?} at {millis} ms");
            assert_eq!(output, tile, "group {mode:?} at {millis} ms");
            frames.push(tile);
        }
        assert!(frames.windows(2).any(|p| p[0] != p[1]), "{mode:?}");
        if matches!(mode, SyncMode::Wave | SyncMode::Effect(Effect::Wave)) {
            waves.push(frames);
        }
    }
    assert_ne!(waves[0], waves[1]);
}

/// Tylko po zamierzonej zmianie wyglądu albo dodaniu efektu:
/// `cargo test -p ngine-core --lib golden -- --ignored`
#[test]
#[ignore = "zastępuje zapamiętane kolory"]
fn remember_current_colors() {
    let lines: String = current()
        .iter()
        .map(|(name, colors)| format!("{name} {}\n", hex(colors)))
        .collect();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/desk/sync/golden.txt");
    std::fs::write(path, lines).unwrap();
}
