#![cfg(windows)]
//! `checked.md` powstaje z list modeli w kodzie integracji. Po zmianie listy:
//!
//! ```powershell
//! $env:UPDATE_CHECKED = 1; cargo test -p nginehub --test checked
//! ```

use std::collections::BTreeMap;
use std::fmt::Write;

use ngine_ui::DeviceKind;
use ngine_ui::catalogue::{Listed, Support};

struct Brand {
    name: &'static str,
    models: Vec<Listed>,
    /// Sprzęt, którego nie da się wymienić z nazwy.
    note: &'static str,
}

fn brands() -> Vec<Brand> {
    let brand = |name, models| Brand {
        name,
        models,
        note: "",
    };
    vec![
        brand("SteelSeries", steelngine::catalogue()),
        brand("HyperX", hyperngine::catalogue()),
        brand("Logitech", lifengine::catalogue()),
        brand("Razer", razer::catalogue()),
        brand("Genesis", genesis::catalogue()),
        brand("Dark Project", dark::catalogue()),
        brand("Nubi", nubi::catalogue()),
        brand("Corsair", corsair::catalogue()),
        brand("Wooting", wooting::catalogue()),
        brand("QMK, VIA and Vial", via::catalogue()),
        brand("ROCCAT and Turtle Beach", roccat::catalogue()),
        brand("Endorfy and SPC Gear", endorfy::catalogue()),
        brand("Cooler Master", coolermaster::catalogue()),
        brand("MSI", msi::catalogue()),
        brand(
            "Lamzu, Pulsar, Endgame Gear, Glorious, VXE and Zaopin",
            aim::catalogue(),
        ),
        brand("Network lighting", network::catalogue()),
        Brand {
            note: "Also covers ASUS graphics cards, USB Aura motherboards, coolers, stands and \
                monitors supported by OpenRGB 1.1.",
            ..brand("ASUS", asus::catalogue())
        },
        Brand {
            note: "Also covers GIGABYTE and AORUS motherboards and graphics cards supported by \
                OpenRGB 1.1.",
            ..brand("GIGABYTE", gigabyte::catalogue())
        },
        Brand {
            note: "The driver reports temperature and power for these brands’ NVIDIA graphics cards. \
                Lighting requires a model supported by OpenRGB 1.1.",
            ..brand("Gainward and Palit", vec![])
        },
    ]
}

const INTRO: &str = "\
# Device support on Windows

Find your device under its brand to see how far testing has gone.

- **Tested on hardware** means someone ran NGineHub on a physical device. Some settings may still need testing.
- **Expected to work** means the integration follows a documented protocol and still needs a hardware test. Support may cover only lighting or battery readings.
- **Detection only** means the integration knows the name and has no model-specific controls.

Ratings group models by name. Check [connection and feature limits](docs/v0.4.2.md) for individual USB variants. Generic Windows audio controls, Dynamic Lighting and global macros alone do not raise a rating.

Own a device on this list? [Tell us what works](https://github.com/matiserv/NGineHub/issues/new/choose). See the [integration notes](docs/) for model-specific limits.
";

fn document() -> String {
    let brands = brands();
    let mut text = String::from(INTRO);
    text += "\n| Brand | Tested on hardware | Expected to work | Detection only |\n| --- | ---: | ---: | ---: |\n";
    for brand in &brands {
        if brand.models.is_empty() {
            continue;
        }
        let models = without_repeats(&brand.models);
        let count = |wanted| models.values().filter(|(_, s)| *s == wanted).count();
        writeln!(
            text,
            "| {} | {} | {} | {} |",
            brand.name,
            count(Support::Checked),
            count(Support::Expected),
            count(Support::Recognised)
        )
        .unwrap();
    }
    for brand in &brands {
        write!(text, "\n## {}\n", brand.name).unwrap();
        let models = without_repeats(&brand.models);
        for (support, title) in [
            (Support::Checked, "Tested on hardware"),
            (Support::Expected, "Expected to work"),
            (Support::Recognised, "Detection only"),
        ] {
            text += &section(title, brand.name, &models, support);
        }
        if brand.name == "MSI" {
            let ids = ngine_core::openrgb::msi_board_ids()
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(text, "- Mystic Light board IDs: {ids}").unwrap();
            text += "\nSearch for the MS- code on your board or its USB ID. Several boards can \
                share a controller. Board IDs are excluded from the model totals. See the exact model \
                checks for [native 761](docs/msi-761.md) and [OpenRGB](docs/review-msi.md).\n";
        }
        if !brand.note.is_empty() {
            write!(text, "\n{}\n", brand.note).unwrap();
        }
    }
    text
}

type Models<'a> = BTreeMap<&'a str, (DeviceKind, Support)>;

/// Ten sam model miewa kilka numerów USB, każdy z innym zakresem obsługi.
fn without_repeats(models: &[Listed]) -> Models<'_> {
    let mut unique = Models::new();
    for model in models {
        let kept = unique
            .entry(model.name.as_str())
            .or_insert((model.kind, model.support));
        kept.1 = kept.1.min(model.support);
    }
    unique
}

fn section(title: &str, brand: &str, models: &Models, support: Support) -> String {
    // Marka jest już w nagłówku.
    let short = |name: &str| {
        if name == "HyperX Słuchawki HyperX" {
            return "HyperX headset".into();
        }
        let rest = name.strip_prefix(brand).unwrap_or(name);
        rest.trim_start()
            .replace("Arctis 9 (nowsza)", "Arctis 9 (newer)")
    };
    let mut text = String::new();
    for kind in DeviceKind::ALL {
        let of_kind = models
            .iter()
            .filter(|(_, model)| **model == (kind, support));
        let names: Vec<_> = of_kind.map(|(name, _)| short(name)).collect();
        if !names.is_empty() {
            writeln!(text, "- {}: {}", plural(kind), names.join(", ")).unwrap();
        }
    }
    if text.is_empty() {
        text
    } else {
        format!("\n### {title}\n\n{text}")
    }
}

fn plural(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Keyboard => "Keyboards",
        DeviceKind::Mouse => "Mice",
        DeviceKind::Mousepad => "Mouse pads",
        DeviceKind::Headset => "Headsets",
        DeviceKind::Microphone => "Microphones",
        DeviceKind::Motherboard => "Motherboards",
        DeviceKind::Gpu => "Graphics cards",
        DeviceKind::Wheel => "Wheels",
        DeviceKind::Speakers => "Speakers",
        DeviceKind::Strip => "Light strips and accessories",
    }
}

#[test]
fn checked_md_matches_the_models_in_code() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../checked.md");
    let expected = document();
    if std::env::var_os("UPDATE_CHECKED").is_some() {
        std::fs::write(path, &expected).unwrap();
    }
    let actual = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        actual.replace("\r\n", "\n") == expected,
        "checked.md nie zgadza się z kodem. Uruchom test z UPDATE_CHECKED=1."
    );
}
