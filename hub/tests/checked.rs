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
        brand("Nubi and AJAZZ", nubi::catalogue()),
        brand("Corsair", corsair::catalogue()),
        brand("Wooting", wooting::catalogue()),
        brand("QMK, VIA, Vial and other keyboards", via::catalogue()),
        brand("ROCCAT and Turtle Beach", roccat::catalogue()),
        brand("Endorfy and SPC Gear", endorfy::catalogue()),
        brand("Cooler Master", coolermaster::catalogue()),
        brand("MSI", msi::catalogue()),
        brand("AimNGine (multi-brand)", aim::catalogue()),
        brand("Game controllers", padngine::catalogue()),
        Brand {
            note: "Enable [rgbNgine](docs/rgb.md#rgbngine) to discover additional lighting \
                controllers through OpenRGB. Dedicated integrations take priority. Dynamically \
                detected devices are excluded from the model totals and USB appendix.",
            ..brand("rgbNgine (OpenRGB)", (rgbngine::INTEGRATION.catalogue)())
        },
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

The table counts distinct catalogue names under each brand and shows the strongest rating per name. A kit, a receiver and separate editions can each have an entry. Each bullet is one name, even when it contains commas. The USB appendix lists only variants with explicit IDs and rates them separately. An ID can be shared or require a firmware, interface or product check. See [connection and feature limits](docs/v0.4.3.md) for individual USB variants and [v0.4.4 illustrations and USB tests](docs/v0.4.4.md) for evidence and limitations. Generic Windows audio controls, Dynamic Lighting and global macros alone do not raise a rating.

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
    let mut variants = BTreeMap::new();
    for brand in &brands {
        for model in &brand.models {
            if let Some((vid, pid)) = model.usb {
                let key = (brand.name, &model.name, vid, pid);
                variants
                    .entry(key)
                    .or_insert_with(std::collections::BTreeSet::new)
                    .insert(model.support);
            }
        }
    }
    writeln!(text,"\n## USB variants\n\n{} distinct brand, name and VID/PID combinations. These overlap the model counts above. Integrations with dynamic routes or no exported USB IDs are omitted. Multiple ratings for one ID denote different variants.\n",variants.len()).unwrap();
    text += "| Integration | Name | VID:PID | Rating |\n| --- | --- | --- | --- |\n";
    for ((brand, name, vid, pid), states) in variants {
        let labels = states
            .into_iter()
            .map(|state| match state {
                Support::Checked => "Tested",
                Support::Expected => "Expected",
                Support::Recognised => "Detection only",
            })
            .collect::<Vec<_>>()
            .join(" / ");
        writeln!(
            text,
            "| {brand} | {} | {vid:04X}:{pid:04X} | {labels} |",
            name.replace('|', "\\|")
        )
        .unwrap();
    }
    text
}

type Models<'a> = BTreeMap<&'a str, (DeviceKind, Support)>;

#[test]
fn all_catalogue_models_have_an_illustration_for_their_actual_kind() {
    let mut checked = std::collections::BTreeSet::new();
    for brand in brands() {
        let drawings = match brand.name {
            "SteelSeries" => steelngine::INTEGRATION.artwork,
            "HyperX" => hyperngine::INTEGRATION.artwork,
            "Logitech" => lifengine::INTEGRATION.artwork,
            "Razer" => razer::INTEGRATION.artwork,
            "Genesis" => genesis::INTEGRATION.artwork,
            "Dark Project" => dark::INTEGRATION.artwork,
            "Nubi and AJAZZ" => nubi::INTEGRATION.artwork,
            "Corsair" => corsair::INTEGRATION.artwork,
            "Wooting" => wooting::INTEGRATION.artwork,
            "QMK, VIA, Vial and other keyboards" => via::INTEGRATION.artwork,
            "ROCCAT and Turtle Beach" => roccat::INTEGRATION.artwork,
            "Endorfy and SPC Gear" => endorfy::INTEGRATION.artwork,
            "Cooler Master" => coolermaster::INTEGRATION.artwork,
            "MSI" => msi::INTEGRATION.artwork,
            "AimNGine (multi-brand)" => aim::INTEGRATION.artwork,
            "Game controllers" => padngine::INTEGRATION.artwork,
            "Network lighting" => network::INTEGRATION.artwork,
            "ASUS" => asus::INTEGRATION.artwork,
            "GIGABYTE" => gigabyte::INTEGRATION.artwork,
            _ if brand.models.is_empty() => continue,
            name => panic!("missing artwork registry for {name}"),
        };
        for model in brand.models {
            let name = model.name.as_str();
            let art = ngine_ui::artwork::find(drawings, model.kind, name);
            assert!(art.is_some(), "{} {:?}: {name}", brand.name, model.kind);
            checked.insert((brand.name, model.kind, model.name));
        }
    }
    // A name can denote several devices, e.g. G PRO includes a headset,
    // keyboard and mouse. All of them need separate kind-aware lookups.
    assert!(checked.len() >= 1696);
}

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
        rest.trim_start().to_owned()
    };
    let mut text = String::new();
    for kind in DeviceKind::ALL {
        let of_kind = models
            .iter()
            .filter(|(_, model)| **model == (kind, support));
        let names: Vec<_> = of_kind.map(|(name, _)| short(name)).collect();
        if !names.is_empty() {
            writeln!(text, "**{}**\n", plural(kind)).unwrap();
            for name in names {
                assert!(!name.trim().is_empty() && !name.contains('\n'));
                writeln!(text, "- {name}").unwrap();
            }
            text.push('\n');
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
        DeviceKind::Ram => "Memory modules",
        DeviceKind::Fan => "Fans",
        DeviceKind::Monitor => "Monitors",
        DeviceKind::Case => "PC cases",
        DeviceKind::Gamepad => "Controllers",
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

#[test]
fn one_bullet_per_catalogue_name_matches_every_table_count() {
    let doc = document();
    for brand in brands() {
        let section = doc
            .split_once(&format!("\n## {}\n", brand.name))
            .unwrap()
            .1
            .split("\n## ")
            .next()
            .unwrap();
        let models = without_repeats(&brand.models);
        for (rating, heading) in [
            (Support::Expected, "Expected to work"),
            (Support::Checked, "Tested on hardware"),
            (Support::Recognised, "Detection only"),
        ] {
            let lines = section
                .split_once(&format!("### {heading}\n"))
                .map_or("", |(_, rest)| rest.split("\n### ").next().unwrap());
            let actual = lines
                .lines()
                .filter(|l| l.starts_with("- ") && !l.starts_with("- Mystic Light board IDs:"))
                .count();
            assert_eq!(
                actual,
                models.values().filter(|(_, r)| *r == rating).count(),
                "{} {heading}",
                brand.name
            );
        }
    }
}
