use super::*;
use crate::config::{Axis, Palette, Tint};
use crate::desk::{Impulse, Route};
use crate::layout::Layout;

fn profile(program: &Program) -> SyncProfile {
    SyncProfile {
        enabled: true,
        mode: SyncMode::Script(program.script()),
        knobs: program.defaults(),
        brightness: 1.,
        ..Default::default()
    }
}

fn frame(program: &Program, profile: SyncProfile, millis: u64) -> SyncFrame {
    let press = Impulse {
        origin: center(20, 12),
        age: 0.3,
    };
    SyncFrame::from_impulses(profile, Layout::default(), vec![press], millis)
        .with_script(Some(program))
}

fn colors(frame: &SyncFrame) -> Vec<Rgb> {
    (0..WIDTH * HEIGHT)
        .map(|i| frame.at(center(i % WIDTH, i / WIDTH)))
        .collect()
}

/// Kolor całej mapy dla skryptu bez zależności od położenia.
fn flat(source: &str) -> Rgb {
    let program = Program::parse(source).unwrap_or_else(|e| panic!("{e}\n{source}"));
    let colors = colors(&frame(&program, profile(&program), 1000));
    assert!(colors.iter().all(|c| *c == colors[0]), "{source}");
    colors[0]
}

fn line(source: &str) -> usize {
    Program::parse(source).expect_err(source).line
}

#[test]
fn a_picture_still_in_use_is_never_painted_over() {
    let program = Program::parse("color = rgb(time, 0, 0)").unwrap();
    let mut p = profile(&program);
    p.speed = 0.4;
    let first = frame(&program, p, 200);
    let before = colors(&first);
    let second = frame(&program, p, 800);
    assert_eq!(colors(&first), before);
    assert_ne!(colors(&second), before);
    // Zwolniony obraz służy ponownie i nie zostawia śladów poprzedniego.
    drop((first, second));
    assert_eq!(colors(&frame(&program, p, 200)), before);
}

#[test]
fn a_script_sees_the_newest_presses_first() {
    let ages = [
        0.9, 0.1, 0.5, 0.1, 2., 0.3, 0.7, 0.2, 1., 0.4, 0.6, 0.8, 1.1, 0.,
    ];
    let events: Vec<_> = (0..)
        .zip(ages)
        .map(|(n, age)| Impulse {
            origin: center(n, 0),
            age,
        })
        .collect();
    let mut sorted: Vec<_> = events.iter().collect();
    sorted.sort_by(|a, b| a.age.total_cmp(&b.age));
    let (presses, count) = newest(&events);
    assert_eq!(count, PRESSES);
    for (press, event) in presses.iter().zip(sorted) {
        assert_eq!(press[2], event.age);
        assert_eq!(press[0], event.origin.x / layout::WIDTH);
    }
    assert_eq!(newest(&events[..2]).1, 2);
}

#[test]
fn every_example_compiles_and_paints_a_moving_picture() {
    for (name, source) in EXAMPLES {
        let program = Program::parse(source).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(program.name().is_some() && program.load() < 0.7, "{name}");
        let first = colors(&frame(&program, profile(&program), 4000));
        let distinct: std::collections::HashSet<_> =
            first.iter().map(|c| (c.0, c.1, c.2)).collect();
        assert!(distinct.len() > 20, "{name}: {}", distinct.len());
        assert!(first.iter().any(|c| c.0.max(c.1).max(c.2) > 150), "{name}");
        assert_ne!(
            first,
            colors(&frame(&program, profile(&program), 4600)),
            "{name}"
        );
    }
}

#[test]
fn the_same_moment_gives_the_same_picture_in_every_process() {
    for (name, source) in EXAMPLES {
        // Osobno skompilowane egzemplarze zastępują dwa procesy.
        let [a, b] = [(); 2].map(|()| Program::parse(source).unwrap());
        assert_eq!(a.script(), b.script());
        for millis in [0, 33, 3_599_990, 5_000_000_013] {
            let p = profile(&a);
            assert_eq!(
                colors(&frame(&a, p, millis)),
                colors(&frame(&b, p, millis)),
                "{name}"
            );
        }
    }
}

#[test]
fn heavy_scripts_are_refused_before_they_run() {
    // Milion obiegów, pusta treść i zagnieżdżenie kończą się błędem od razu.
    assert_eq!(line("color = black\nrepeat i 1000000 {\n}"), 2);
    let nested: String = (0..12).map(|i| format!("repeat i{i} 32 {{\n")).collect();
    line(&(nested + "a = y\n" + &"}\n".repeat(12)));
    line("v = y\nrepeat a 32 {\nrepeat b 32 {\nv = noise(v, a, b)\n}\n}\ncolor = rgb(v, v, v)");
    line(
        "v = y\nrepeat a 32 {\neach press {\nv = v + noise(press.x, y, a)\n}\n}\ncolor = rgb(v, v, v)",
    );
    line(&format!(
        "color = rgb({}y{}, 0, 0)",
        "(".repeat(5000),
        ")".repeat(5000)
    ));
    line(&format!("color = rgb({}y, 0, 0)", "-".repeat(5000)));
    line(&format!("color = rgb(y{}, 0, 0)", " + y".repeat(3500)));
    line(&format!(
        "color = rgb({}, 0, 0)",
        vec!["1.5"; 4000].join(",")
    ));
    line(&"/".repeat(MAX_SOURCE + 1));
}

#[test]
fn nonsense_arithmetic_never_leaves_the_visible_range() {
    assert_eq!(flat("color = rgb(1 / 0, -1 / 0, 0 / 0)"), Rgb(255, 0, 0));
    assert_eq!(
        flat("color = rgb(sqrt(-1), pow(-2, 0.5), 5 % 0)"),
        Rgb(0, 0, 0)
    );
    assert_eq!(
        flat("a = 1000000\nrepeat i 32 {\na = a * a\n}\ncolor = rgb(a, a - a, -a)"),
        Rgb(255, 0, 0)
    );
    assert_eq!(
        flat("a = exp(900) * exp(900)\ncolor = rgb(sin(a) * 0, a - a * 2, a)"),
        Rgb(0, 0, 255)
    );
    let wild = Program::parse(
        "a = noise(x / 0, y * 1000000 * 1000000, -1 / 0) + random(x * 1000000 * 1000000)\n\
         b = angle(0, 0) + pow(0, -1) + (y % 0.000001) + smoothstep(y, y, x)\n\
         color = hsv(a / 0, b * 1000000, a + b) + palette(-1 / 0)",
    )
    .unwrap();
    colors(&frame(&wild, profile(&wild), u64::MAX));
}

#[test]
fn formulas_follow_the_usual_order_of_operations() {
    assert_eq!(
        flat("color = rgb((1 + 2 * 3) / 7, 1 - 0.5 - 0.5, -1 + 2)"),
        Rgb(255, 0, 255)
    );
    assert_eq!(
        flat("color = rgb(1 < 2 and 2 < 1, not 1 > 2, 1 == 1 or 0)"),
        Rgb(0, 255, 255)
    );
    assert_eq!(flat("color = if(2 >= 2, #0080ff, white)"), Rgb(0, 128, 255));
    assert_eq!(
        flat("color = mix(black, white,\n  clamp(4))\n"),
        Rgb(255, 255, 255)
    );
    assert_eq!(
        flat("a = 1 -\n 0.5 * 2\ncolor = rgb(a, step(1, 1), 7 % 4 / 3)"),
        Rgb(0, 255, 255)
    );
    assert_eq!(flat("\u{feff}color = hsv(1 / 3, 1, 1)\r\n"), Rgb(0, 255, 0));
    assert_eq!(
        flat("a = 0\nrepeat i 4 {\na = a + i\n}\ncolor = white * (a / 6)"),
        Rgb(255, 255, 255)
    );
}

#[test]
fn errors_point_at_the_line_to_fix() {
    for (source, expected) in [
        ("", 1),
        ("a = 1\n\ncolor = rgb(1, 2)", 3),
        ("a = 1\nb = c\ncolor = white", 2),
        ("a = foo(1)\ncolor = white", 1),
        ("a = 1 +\n\n* 2\ncolor = white", 3),
        ("color = white\ntime = 3", 2),
        ("color = white + \"tekst\"", 1),
        ("color = white\nslider a \"A\" = 9 from 1 to 5", 2),
        ("color = white\na = press.x", 2),
        ("color = white\neach press {\na = 1", 3),
        ("color = 1", 1),
        ("a = sin(white)", 1),
        ("a = #12", 1),
        ("a = \"bez końca", 1),
        ("a = 1.2.3", 1),
        ("a = 1 $ 2", 1),
        ("color = hsv(x, 1\nb = 2", 1),
        ("a = 1 2", 1),
        ("a = 0\neach press {\na = white\n}", 3),
        ("name \"żółć\"\n🙂", 2),
    ] {
        assert_eq!(line(source), expected, "{source}");
    }
}

#[test]
fn presses_accumulate_and_copies_keep_their_value() {
    let source = "sum = 0\nlast = 0\neach press {\nlast = sum\nsum = sum + press.age\n}\n\
                  color = rgb(sum, last, 0)";
    let program = Program::parse(source).unwrap();
    let p = profile(&program);
    let press = |age| Impulse {
        origin: center(1, 1),
        age,
    };
    let sample = |ages: &[f32]| {
        SyncFrame::from_impulses(
            p,
            Layout::default(),
            ages.iter().copied().map(press).collect(),
            0,
        )
        .with_script(Some(&program))
        .at(center(30, 9))
    };
    assert_eq!(sample(&[]), Rgb(0, 0, 0));
    assert_eq!(sample(&[0.4, 0.2]), Rgb(153, 51, 0));
    // Nadmiar naciśnięć nie wydłuża obliczeń, liczą się najnowsze.
    assert_eq!(sample(&[0.01; 100]), Rgb(31, 28, 0));
}

#[test]
fn profile_controls_reach_the_script() {
    let program = Program::parse(
        "slider level \"Poziom|Level\" = 3 from 2 to 6\ntoggle on1 \"T\" = on\n\
         color = rgb(level / 6 * on1, along, direction)",
    )
    .unwrap();
    let mut p = profile(&program);
    assert_eq!(p.knobs, [0.25, 1., 0., 0.]);
    p.axis = Axis::Across;
    let at = center(16, 5);
    assert_eq!(frame(&program, p, 0).at(at), Rgb(128, 66, 255));
    p.reverse = true;
    p.knobs = [1., 1., 0., 0.];
    assert_eq!(frame(&program, p, 0).at(at), Rgb(255, 189, 0));

    let program = Program::parse("color = mix(palette(0), color2, 0)").unwrap();
    let mut p = profile(&program);
    assert_eq!(frame(&program, p, 0).at(at), p.color);
    p.palette = Palette::Rainbow;
    assert_eq!(frame(&program, p, 0).at(at), Rgb(255, 0, 0));
    p.tint = Tint::Gradient;
    p.color = Rgb(0, 0, 200);
    p.accent = p.color;
    assert_eq!(frame(&program, p, 0).at(at), p.color);
}

#[test]
fn alpha_reveals_the_background_and_a_missing_script_falls_back_to_a_solid_color() {
    let program = Program::parse("color = white\nalpha = x < 0.5").unwrap();
    let mut p = profile(&program);
    p.background = Rgb(0, 0, 90);
    p.brightness = 0.5;
    let shown = frame(&program, p, 0);
    assert_eq!(shown.at(center(3, 3)), Rgb(128, 128, 128));
    assert_eq!(shown.at(center(60, 3)), Rgb(0, 0, 45));
    let empty = SyncFrame::new(p, Layout::default(), vec![], 0).with_script(None);
    assert_eq!(empty.at(center(3, 3)), p.color.scale(0.5));
    p.route = Route {
        enabled: true,
        ..p.route
    };
    assert_eq!(
        frame(&program, p, 0).at(Point { x: 1., y: 1. }),
        Rgb(0, 0, 45)
    );
}

#[test]
fn one_process_reads_the_script_once_and_retries_after_a_failure() {
    let source = "color = hsv(time, 1, 1)";
    let program = Program::parse(source).unwrap();
    let p = profile(&program);
    let blank = |now| SyncFrame::new(p, Layout::default(), vec![], now);
    let script = program.script();
    let mut shared = Shared::default();
    let at = center(1, 1);
    let missing = |_| Err(io::ErrorKind::NotFound.into());
    assert_eq!(shared.frame(blank(0), script, 0, missing).at(at), p.color);
    assert_eq!(
        shared.frame(blank(33), script, 33, |_| panic!()).at(at),
        p.color
    );
    let lit = shared.frame(blank(1000), script, 1000, |_| Ok(source.into()));
    assert_ne!(lit.at(at), p.color);
    let same = shared.frame(blank(1000), script, 1000, |_| panic!());
    assert_eq!(same.at(at), lit.at(at));
    let later = shared.frame(blank(1500), script, 1500, |_| panic!());
    assert_ne!(later.at(at), lit.at(at));
}

#[test]
fn applying_a_script_copies_it_and_cleans_up_the_previous_one() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let files = || {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with("rgb-"))
            .collect();
        names.sort();
        names
    };
    let [first, second] = ["color = white", "color = color1 * wave(time)"];
    let mut p = profile(&Program::parse(first).unwrap());
    assert!(p.apply_in(dir, None, None).is_err());
    assert!(p.apply_in(dir, None, Some(second)).is_err());
    assert!(files().is_empty());
    p.apply_in(dir, None, Some(first)).unwrap();
    let old = files();
    let program = Program::parse(second).unwrap();
    p.mode = SyncMode::Script(program.script());
    p.knobs = [0.1, 0.25, 1., 0.];
    p.apply_in(dir, None, Some(second)).unwrap();
    assert_eq!(files().len(), 1);
    assert_ne!(files(), old);

    let saved = SyncProfile::read(&dir.join("desk.json")).unwrap();
    assert_eq!(saved, p);
    assert!(saved.mode.animated() && !saved.mode.reactive() && !saved.mode.audio());
    assert_eq!(program.script().load_from(dir).unwrap(), second);
    // Podmieniona treść nie pasuje do skrótu z profilu.
    std::fs::write(program.script().path(dir), first).unwrap();
    assert!(program.script().load_from(dir).is_err());

    p.enabled = false;
    p.apply_in(dir, None, None).unwrap();
    assert_eq!(files().len(), 1);
    p.enabled = true;
    p.mode = SyncMode::Wave;
    p.apply_in(dir, None, None).unwrap();
    assert!(files().is_empty());

    // Zapamiętany wygląd odtwarza kopię z listy zainstalowanych efektów.
    program.script().restore(dir);
    assert!(files().is_empty());
    std::fs::create_dir(dir.join("effects")).unwrap();
    std::fs::write(dir.join("effects/other.txt"), first).unwrap();
    std::fs::write(dir.join("effects/mine.txt"), second).unwrap();
    program.script().restore(dir);
    assert_eq!(program.script().load_from(dir).unwrap(), second);
}

#[test]
fn profiles_from_before_scripts_still_load_and_damaged_ones_do_not() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("desk.json");
    let read = |json: &str| {
        std::fs::write(&path, json).unwrap();
        SyncProfile::read(&path)
    };
    let old = read(r#"{"enabled":true,"mode":{"ambient":"silk"},"image_id":7}"#).unwrap();
    assert_eq!((old.image_id, old.knobs), (7, [0.; MAX_KNOBS]));
    assert!(read(r#"{"knobs":[0,0,0,2]}"#).is_err());
    assert!(
        read(r#"{"mode":{"script":{"id":0,"time":true,"presses":false,"audio":false}}}"#).is_err()
    );
    let largest = SyncProfile {
        mode: SyncMode::Script(Script {
            id: u64::MAX,
            time: true,
            presses: true,
            audio: true,
        }),
        knobs: [0.123_456_79; MAX_KNOBS],
        ..Default::default()
    };
    assert_eq!(
        read(&serde_json::to_string_pretty(&largest).unwrap()).unwrap(),
        largest
    );
}

#[test]
fn every_script_in_the_documentation_compiles() {
    let guide = include_str!("../../../../../sdk/rgb-effect/README.md");
    let scripts: Vec<_> = guide
        .split("```text\n")
        .skip(1)
        .map(|part| part.split("```").next().unwrap())
        .collect();
    assert_eq!(scripts.len(), 4);
    for script in scripts {
        Program::parse(script).unwrap_or_else(|e| panic!("{e}\n{script}"));
    }
}

#[test]
fn a_dense_picture_keeps_the_pattern_and_adds_detail() {
    let program = Program::parse("color = white * x").unwrap();
    let frame = || SyncFrame::from_impulses(profile(&program), Default::default(), Vec::new(), 0);
    // Jeden obraz to dokładnie te same kolory, które dostają diody.
    let plain = program.picture(frame(), WIDTH);
    let shown = frame().with_script(Some(&program));
    for (x, y) in [(0, 0), (31, 20), (63, 35)] {
        assert_eq!(plain.at(center(x, y)), shown.at(center(x, y)));
    }
    // Gęstszy obraz ma osobne kolory wewnątrz jednego punktu.
    let dense = program.picture(frame(), WIDTH * 3);
    let row: Vec<_> = (0..WIDTH * 3)
        .map(|i| {
            dense.at(Point {
                x: (i as f32 + 0.5) * layout::WIDTH / (WIDTH * 3) as f32,
                y: layout::HEIGHT / 2.,
            })
        })
        .collect();
    assert!(row.is_sorted_by_key(|color| color.0));
    let mut levels: Vec<_> = row.iter().map(|color| color.0).collect();
    levels.dedup();
    assert!(levels.len() > WIDTH * 2, "{}", levels.len());
}
