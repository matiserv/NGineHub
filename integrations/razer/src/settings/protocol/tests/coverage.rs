use super::super::{Model, analog, live, probes, profiles::Bank, registers};
use crate::{catalog, settings::audio};
use std::collections::BTreeMap;

fn capabilities(m: Model) -> Vec<String> {
    let mut list = Vec::new();
    if m.current_dpi.is_some() {
        list.push(format!("DPI ≤{}", m.max_dpi));
    }
    if m.stages.is_some() {
        list.push("stages".into());
    }
    if let Some(p) = m.polling {
        list.push(format!(
            "{} Hz{}",
            p.rates().iter().max().unwrap(),
            if p.is_stored() { " stored" } else { "" }
        ));
    }
    if m.bank == Bank::ActiveProfile {
        list.push("profiles".into());
    }
    if m.buttons.is_some() {
        list.push("buttons".into());
    }
    if m.has_wheel_controls {
        list.push("wheel".into());
    }
    if m.game_mode.is_some() {
        list.push("game mode".into());
    }
    if analog::supported(m.pid) {
        list.push("per-key actuation + rapid trigger (RAM)".into());
    }
    if let Some(layout) = super::super::matrix::Layout::for_pid(m.pid) {
        list.push(format!(
            "RGB {}×{} (manual, write only)",
            layout.height, layout.width
        ));
    }
    match m.pid {
        0x00b8 => list.push("lift-off".into()),
        0x00c1 => list.push("lift-off + landing (firmware dependent)".into()),
        _ => {}
    }
    if m.battery.is_some() {
        list.push("battery".into());
    }
    if m.low_battery.is_some() {
        list.push("threshold".into());
    }
    if m.sleep.is_some() {
        list.push("sleep".into());
    }
    if let Some(light) = m.lighting {
        list.push(
            if light.reports_effect() {
                "effects + readback"
            } else {
                "effects"
            }
            .into(),
        );
    }
    list.extend(
        registers::fields(m.pid, 1)
            .into_iter()
            .map(|f| format!("{:?}", f.setting)),
    );
    list
}

#[test]
fn catalogue_coverage_matches_the_driver_tables() {
    let mut counts = BTreeMap::<String, [usize; 6]>::new();
    let mut rows = String::new();
    for model in catalog::MODELS {
        let pid = model.pid;
        let settings = Model::from_pid(pid);
        let mut audio = audio::features(pid);
        assert_eq!(audio::supports(pid), !audio.is_empty(), "{pid:04X}");
        // The coverage document includes Windows-only paths on all hosts.
        if pid == 0x052c && !cfg!(windows) {
            audio = audio::kraken::features();
        }
        assert!(audio.is_empty() || settings.is_none(), "{pid:04X}");
        let mut functions = settings.map(capabilities).unwrap_or_default();
        assert_eq!(settings.is_some(), !functions.is_empty(), "{pid:04X}");
        functions.extend(audio.clone());
        if pid == super::super::turret::PID {
            functions.push("keyboard + mouse battery and brightness (read only)".into());
        }
        if probes::supports(pid) {
            functions.push("P1 read probe (conditional)".into());
        }
        if let Some(capability) = super::super::historic::description(pid) {
            assert!(functions.is_empty());
            functions.push(capability.into());
        }
        if pid == 0x053e {
            functions.push("ChatMix input (Windows)".into());
        }
        if crate::switchblade::supports(pid) {
            functions.push("11 LCD (WinUSB)".into());
        }
        let live = live::supports(pid);
        let rgb = match (model.shared_rgb, live, pid) {
            (true, false, _) => "OpenRGB",
            (false, true, 0x0f2c) => "3 ARGB",
            (false, true, 0x0574) => "6 LED",
            (false, true, pid) if super::super::live::matrix(pid).is_some() => {
                "matrix (conditional)"
            }
            (false, true, _) => "one colour",
            (false, false, _) => "—",
            _ => panic!("duplicate RGB driver for {pid:04X}"),
        };
        let kind = format!("{:?}", model.kind);
        let detection = !live && !model.shared_rgb && functions.is_empty();
        for group in [kind.clone(), "All".to_string()] {
            let target = counts.entry(group).or_default();
            for (counter, add) in target.iter_mut().zip([
                true,
                model.shared_rgb,
                live,
                settings.is_some() || pid == super::super::turret::PID,
                !audio.is_empty(),
                detection,
            ]) {
                *counter += usize::from(add);
            }
        }
        let features = if functions.is_empty() {
            if detection {
                "USB only".into()
            } else {
                "—".into()
            }
        } else {
            functions.join(", ")
        };
        let variant = model.name.replace('|', "/");
        rows.push_str(&format!(
            "| {pid:04X} | {variant} | {kind} | {rgb} | {features} |\n"
        ));
    }
    let doc = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/razer-coverage.md"
    ));
    let doc = doc.replace("\r\n", "\n");
    assert!(
        doc.trim_end().ends_with(rows.trim_end()),
        "Update docs/razer-coverage.md"
    );
    assert_eq!(counts["All"], [498, 195, 45, 281, 82, 52]);
}
