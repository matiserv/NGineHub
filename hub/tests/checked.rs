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
        brand("QMK, VIA i Vial", via::catalogue()),
        brand("ROCCAT i Turtle Beach", roccat::catalogue()),
        brand("Endorfy i SPC Gear", endorfy::catalogue()),
        brand("Cooler Master", coolermaster::catalogue()),
        Brand {
            note: "Do tego płyty główne z Mystic Light na USB i karty graficzne MSI, których \
                podświetlenie zna OpenRGB 1.1.",
            ..brand("MSI", msi::catalogue())
        },
        brand("Lamzu, Pulsar i Endgame Gear", aim::catalogue()),
        brand("Światła w sieci", network::catalogue()),
        Brand {
            note: "Do tego karty graficzne, płyty główne z Aurą na USB, chłodzenia, stojaki i \
                monitory ASUS, których podświetlenie zna OpenRGB 1.1.",
            ..brand("ASUS", asus::catalogue())
        },
        Brand {
            note: "Do tego płyty główne i karty graficzne GIGABYTE oraz AORUS, których \
                podświetlenie zna OpenRGB 1.1.",
            ..brand("GIGABYTE", gigabyte::catalogue())
        },
        Brand {
            note: "Karty graficzne NVIDIA tych marek. Odczyty temperatury i mocy pochodzą ze \
                sterownika, a podświetlenie działa na kartach, które zna OpenRGB 1.1.",
            ..brand("Gainward i Palit", vec![])
        },
    ]
}

const INTRO: &str = "\
# Lista urządzeń

NGineHub działa na Windows. Tu sprawdzisz, czego możesz się spodziewać po swoim sprzęcie.

- **Sprawdzone**: ktoś uruchomił program na prawdziwym urządzeniu. Nie znaczy to, że sprawdził każde ustawienie.
- **Powinno działać**: obsługa powstała według opisu protokołu, ale nikt jej jeszcze nie sprawdził na sprzęcie. Zakres zależy od modelu. Czasem to samo podświetlenie albo sama bateria.
- **Tylko rozpoznawane**: program pokaże nazwę i nic nie wyśle do urządzenia.

Masz coś z tej listy? [Napisz, czy działa](https://github.com/matiserv/NGineHub/issues/new/choose). Szczegóły każdej marki są w [docs](docs/).

*English: \"Sprawdzone\" means tried on real hardware, \"Powinno działać\" means supported but not yet tried, and \"Tylko rozpoznawane\" means the app only shows the name.*
";

fn document() -> String {
    let brands = brands();
    let mut text = String::from(INTRO);
    text += "\n| Marka | Sprawdzone | Powinno działać | Tylko rozpoznawane |\n| --- | ---: | ---: | ---: |\n";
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
            (Support::Checked, "Sprawdzone"),
            (Support::Expected, "Powinno działać"),
            (Support::Recognised, "Tylko rozpoznawane"),
        ] {
            text += &section(title, brand.name, &models, support);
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
        DeviceKind::Keyboard => "Klawiatury",
        DeviceKind::Mouse => "Myszy",
        DeviceKind::Mousepad => "Podkładki",
        DeviceKind::Headset => "Słuchawki",
        DeviceKind::Microphone => "Mikrofony",
        DeviceKind::Motherboard => "Płyty główne",
        DeviceKind::Gpu => "Karty graficzne",
        DeviceKind::Wheel => "Kierownice",
        DeviceKind::Speakers => "Głośniki",
        DeviceKind::Strip => "Paski i akcesoria świetlne",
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
