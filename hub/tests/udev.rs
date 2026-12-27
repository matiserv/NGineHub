//! Run with UPDATE_UDEV=1 to regenerate the rules after a catalogue change.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use ngine_ui::catalogue::{Qualifier, UsbModel};

const FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../packaging/linux/70-nginehub.rules"
);

fn rules() -> String {
    let mut text = String::from(
        "# Generated from the NGineHub USB catalogues by hub/tests/udev.rs.\n\
         # Optional access for the active local seat. See docs/linux.md before installing.\n\
         ACTION==\"remove\", GOTO=\"nginehub_end\"\n\
         SUBSYSTEM!=\"hidraw\", GOTO=\"nginehub_end\"\n\
         KERNEL!=\"hidraw*\", GOTO=\"nginehub_end\"\n",
    );
    // Gainward uses PCI. QMK/VIA accepts user-defined IDs, so it needs an
    // individual rule. Never substitute a wildcard for an unknown USB ID.
    let mut append = |brand: &str, models: Vec<UsbModel>| {
        let mut grouped = BTreeMap::<_, BTreeSet<_>>::new();
        assert!(!models.is_empty(), "{brand}");
        for m in models {
            assert_ne!(m.vid, 0);
            assert_ne!(m.pid, 0);
            grouped
                .entry((m.vid, m.qualifier))
                .or_default()
                .insert(m.pid);
        }
        writeln!(text, "\n# {brand}").unwrap();
        for ((vid, qualifier), ids) in grouped {
            let extra = match qualifier {
                Qualifier::IdsOnly => String::new(),
                Qualifier::Product(s) => format!(r#", ATTRS{{product}}=="{}""#, literal(s)),
                Qualifier::ProductContains(s) => {
                    format!(r#", ATTRS{{product}}==i"*{}*""#, literal(s))
                }
                Qualifier::SerialContains(s) => format!(r#", ATTRS{{serial}}=="*{}*""#, literal(s)),
            };
            let ids: Vec<_> = ids.iter().map(|id| format!("{id:04x}")).collect();
            for chunk in ids.chunks(16) {
                writeln!(text, r#"ATTRS{{idVendor}}=="{vid:04x}", ATTRS{{idProduct}}=="{}"{extra}, TAG+="uaccess""#, chunk.join("|")).unwrap();
            }
        }
    };
    append("ASUS / ROG / TUF", asus::usb_models().collect());
    append("Cooler Master", coolermaster::usb_models().collect());
    append("Dark Project", dark::usb_models().collect());
    append("Endorfy / SPC Gear", endorfy::usb_models().collect());
    append("Genesis", genesis::usb_models().collect());
    append("GIGABYTE / AORUS", gigabyte::usb_models().collect());
    append("AimNGine (multi-brand mice)", aim::usb_models().collect());
    append("MSI", msi::usb_models().collect());
    append("Nubi / AJAZZ", nubi::usb_models().collect());
    append("QmkNGine (known USB IDs only)", via::usb_models().collect());
    append("Razer", razer::usb_models().collect());
    text.push_str("\nLABEL=\"nginehub_end\"\n");
    text
}

fn literal(s: &str) -> &str {
    assert!(
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || " ._+()-:/".contains(c)),
        "Unexpected pattern in the USB catalogue: {s:?}"
    );
    s
}

#[test]
fn permissions_match_current_catalogues() {
    let expected = rules();
    if std::env::var_os("UPDATE_UDEV").as_deref() == Some("1".as_ref()) {
        std::fs::write(FILE, &expected).unwrap();
    }
    assert!(
        std::fs::read_to_string(FILE)
            .unwrap_or_default()
            .replace("\r\n", "\n")
            == expected,
        "Regenerate 70-nginehub.rules with UPDATE_UDEV=1 cargo test -p nginehub --test udev"
    );
}

#[test]
fn shared_ids_keep_their_device_guards() {
    let rules = rules();
    let grants = rules
        .lines()
        .filter(|line| line.contains("TAG+="))
        .collect::<Vec<_>>();
    assert!(
        grants
            .iter()
            .any(|line| line.contains("NK68 Pro Black ANSI"))
    );
    assert!(grants.iter().any(|line| line.contains("KD98")));
    for line in grants {
        assert!(line.starts_with("ATTRS{idVendor}==") && line.contains("ATTRS{idProduct}=="));
        if line.contains("\"05ac\"") || line.contains("fa7b") || line.contains("fa7c") {
            assert!(line.contains("ATTRS{product}=="), "{line}");
        }
    }
}

#[test]
fn permissions_follow_hid_transport_instead_of_the_build_host() {
    let ids = razer::usb_models()
        .map(|model| model.pid)
        .collect::<BTreeSet<_>>();
    assert!(ids.contains(&0x0017));
    for id in [0x052c, 0x0005, 0x0007, 0x000c, 0x0016, 0x0029, 0x0101] {
        assert!(!ids.contains(&id), "{id:04X} has no Linux hidraw route");
    }
}
