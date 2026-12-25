//! Wszystkie znane modele razem.

use crate::{gadgets, headsets, keyboards, lamps, mice, nova};

/// Modele, na których sprawdziliśmy program. Resztę znamy z dokumentacji.
const VERIFIED: [u16; 3] = [nova::WIRELESS, mice::RIVAL_5, keyboards::APEX_7_TKL];

pub fn is_verified(pid: u16) -> bool {
    VERIFIED.contains(&pid)
}

pub fn name(pid: u16) -> Option<&'static str> {
    nova::name(pid)
        .or_else(|| headsets::find(pid).map(|m| m.name))
        .or_else(|| mice::name(pid))
        .or_else(|| keyboards::find(pid).map(|m| m.name))
        .or_else(|| lamps::find(pid).map(|m| m.name))
        .or_else(|| gadgets::find(pid).map(|m| m.name))
}

/// Mysz na kablu i przez radio to ten sam model.
pub fn without_link(name: &str) -> &str {
    let end = name.find(" (na").or_else(|| name.find(" (bez"));
    &name[..end.unwrap_or(name.len())]
}

/// Rodzaj urządzenia i nazwy modeli, bez powtórzeń.
pub fn groups() -> [(&'static str, Vec<&'static str>); 5] {
    let mice = mice::profiles().iter().flat_map(|p| &p.models);
    let ears = lamps::MODELS
        .iter()
        .filter(|m| m.is_headset())
        .map(|m| m.name);
    let others = |mouse: bool| {
        let models = gadgets::MODELS.iter();
        models
            .filter(move |m| (m.kind == gadgets::Kind::Mouse) == mouse)
            .map(|m| m.name)
    };
    let pads = lamps::MODELS
        .iter()
        .filter(|m| !m.is_headset())
        .map(|m| m.name);
    let mut groups = [
        (
            ngine_core::t!("steel.panel.headphones"),
            nova::MODELS
                .iter()
                .map(|station| station.name)
                .chain(headsets::MODELS.iter().map(|m| m.name))
                .chain(ears)
                .collect::<Vec<_>>(),
        ),
        (
            ngine_core::t!("steel.catalog.mice"),
            mice.map(|(_, name)| without_link(name))
                .chain(others(true))
                .collect(),
        ),
        (
            ngine_core::t!("steel.catalog.keyboards"),
            keyboards::MODELS.iter().map(|m| m.name).collect(),
        ),
        (ngine_core::t!("steel.catalog.pads"), pads.collect()),
        (
            ngine_core::t!("steel.catalog.others"),
            others(false).collect(),
        ),
    ];
    for (_, names) in &mut groups {
        names.sort_unstable();
        names.dedup();
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_is_named_once() {
        let groups = groups();
        assert!(groups.iter().all(|(_, names)| names.len() >= 4));
        assert!(groups[1].1.contains(&"Aerox 3 Wireless"));
        for (_, names) in &groups {
            assert!(names.windows(2).all(|pair| pair[0] != pair[1]));
        }
        assert!(VERIFIED.iter().all(|pid| name(*pid).is_some()));
    }

    /// Lista w README pochodzi stąd: `cargo test -p steelngine-core lista -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn lista() {
        for (kind, names) in groups() {
            println!("- **{kind} ({}):** {}.", names.len(), names.join(", "));
        }
    }
}
