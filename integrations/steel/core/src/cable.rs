//! Wirtualne kable: co wejdzie do udawanego wyjścia, wychodzi udawanym
//! mikrofonem.

use crate::Device;
use crate::config::Config;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cable {
    /// Udawane wyjście, na którym się gra.
    pub entrance: Device,
    /// Udawany mikrofon, z którego się słucha.
    pub exit: Option<Device>,
}

/// Do czego służy kabel. Jeden kabel niesie jedną rzecz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Free,
    Game,
    Chat,
    Mic,
}

/// Udawane urządzenia, które niczego ze sobą nie łączą albo mają własny mikser.
const NOT_CABLES: [&str; 4] = ["virtual desktop", "steam streaming", "voicemeeter", "16ch"];
/// Słowa, którymi różnią się nazwy obu końców tego samego kabla.
const ENDS: [&str; 8] = [
    "speakers",
    "speaker",
    "microphone",
    "mic",
    "input",
    "output",
    "głośniki",
    "mikrofon",
];

/// Nazwa sterownika: to, co Windows podaje w ostatnim nawiasie.
fn driver(name: &str) -> String {
    let inside = name.split_once('(').map_or(name, |(_, rest)| rest);
    let inside = inside.trim_end().trim_end_matches(')').to_lowercase();
    let words = inside
        .split_whitespace()
        .filter(|word| !ENDS.contains(word));
    words.collect::<Vec<_>>().join(" ")
}

fn is_cable(device: &Device) -> bool {
    let name = device.name.to_lowercase();
    device.is_virtual && !NOT_CABLES.iter().any(|other| name.contains(other))
}

pub fn find(outputs: &[Device], inputs: &[Device]) -> Vec<Cable> {
    let entrances = outputs.iter().filter(|d| is_cable(d));
    entrances
        .map(|entrance| {
            let own = driver(&entrance.name);
            let exit = inputs
                .iter()
                .find(|d| is_cable(d) && driver(&d.name) == own);
            Cable {
                entrance: entrance.clone(),
                exit: exit.cloned(),
            }
        })
        .collect()
}

pub fn use_of(config: &Config, entrance: &str) -> Use {
    let is = |id: &Option<String>| id.as_deref() == Some(entrance);
    if is(&config.channels.game.device) {
        Use::Game
    } else if is(&config.channels.chat.device) {
        Use::Chat
    } else if is(&config.mic.output) {
        Use::Mic
    } else {
        Use::Free
    }
}

/// Zmienia rolę kabla. Poprzedni kabel w tej roli staje się wolny.
pub fn assign(config: &mut Config, entrance: &str, role: Use) {
    let places = [
        (&mut config.channels.game.device, Use::Game),
        (&mut config.channels.chat.device, Use::Chat),
        (&mut config.mic.output, Use::Mic),
    ];
    for (place, own) in places {
        if own == role {
            *place = Some(entrance.into());
        } else if place.as_deref() == Some(entrance) {
            *place = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str) -> Device {
        Device {
            id: name.into(),
            name: name.into(),
            is_virtual: !name.contains("Arctis"),
            driver_effects: false,
        }
    }

    #[test]
    fn both_ends_find_each_other() {
        let outputs = [
            "Słuchawki (2 — Arctis Nova Pro Wireless)",
            "CABLE In 16ch (VB-Audio Virtual Cable)",
            "CABLE Input (VB-Audio Virtual Cable)",
            "CABLE-A Input (VB-Audio Cable A)",
            "CABLE-B Input (VB-Audio Cable B)",
            "Virtual Speakers (Virtual Speakers for AudioRelay)",
            "Speakers (Virtual Desktop Audio)",
        ]
        .map(device);
        let inputs = [
            "Mikrofon (2 — Arctis Nova Pro Wireless)",
            "Mikrofon (Virtual Desktop Audio)",
            "Virtual Mic (Virtual Mic for AudioRelay)",
            "CABLE-B Output (VB-Audio Cable B)",
            "CABLE Output (VB-Audio Virtual Cable)",
        ]
        .map(device);
        let found: Vec<_> = find(&outputs, &inputs)
            .into_iter()
            .map(|c| (c.entrance.name, c.exit.map(|d| d.name)))
            .collect();
        let pair = |a: &str, b: Option<&str>| (a.to_string(), b.map(String::from));
        assert_eq!(
            found,
            [
                pair(
                    "CABLE Input (VB-Audio Virtual Cable)",
                    Some("CABLE Output (VB-Audio Virtual Cable)")
                ),
                pair("CABLE-A Input (VB-Audio Cable A)", None),
                pair(
                    "CABLE-B Input (VB-Audio Cable B)",
                    Some("CABLE-B Output (VB-Audio Cable B)")
                ),
                pair(
                    "Virtual Speakers (Virtual Speakers for AudioRelay)",
                    Some("Virtual Mic (Virtual Mic for AudioRelay)")
                ),
            ]
        );
    }

    #[test]
    fn one_cable_has_one_use() {
        let mut config = Config::default();
        assert_eq!(use_of(&config, "a"), Use::Free);
        assign(&mut config, "a", Use::Mic);
        assign(&mut config, "b", Use::Chat);
        assert_eq!(use_of(&config, "a"), Use::Mic);
        // Kabel zmienia rolę, a ten, który ją miał, zostaje wolny.
        assign(&mut config, "a", Use::Chat);
        assert_eq!(config.mic.output, None);
        assert_eq!(use_of(&config, "a"), Use::Chat);
        assert_eq!(use_of(&config, "b"), Use::Free);
        assign(&mut config, "a", Use::Free);
        assert_eq!(config.channels, Config::default().channels);
    }
}
