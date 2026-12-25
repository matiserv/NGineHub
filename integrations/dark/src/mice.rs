//! Myszy Dark Project i sposób ich rozpoznawania.
//! Numery pochodzą z konfiguracji programów producenta. Mają je też myszy
//! innych marek, dlatego model potwierdza dopiero odpowiedź samej myszy.

use ngine_core::protocols::compx::{Model, Transport};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Cable,
    Receiver,
}

pub struct Mouse {
    pub vid: u16,
    pub pid: u16,
    pub name: &'static str,
    pub link: Link,
    /// Możliwe modele. Puste, gdy znamy mysz, ale nie potrafimy bezpiecznie
    /// zmienić jej ustawień.
    pub models: &'static [Model],
}

impl Mouse {
    pub fn find(vid: u16, pid: u16) -> Option<&'static Self> {
        MICE.iter()
            .find(|mouse| (mouse.vid, mouse.pid) == (vid, pid))
    }
}

/// Rodzina Novus i Nexus przedstawia się wspólnym numerem producenta.
const NOVUS: Model = Model {
    name: "Novus",
    cid: 0x3f,
    mids: &[3, 4, 5],
    transport: Transport::Output,
    // Czujnik 3395. Powyżej tej wartości czujnik 3950 używa innego zapisu.
    highest_dpi: 26_000,
    dpi_stages: 4,
    highest_rate: 1000,
    // Program producenta nie podaje znaczenia efektów, a kolejności
    // przycisków w pamięci nikt nie potwierdził.
    main_lighting: false,
    buttons: &[],
};
/// Tańsza odmiana z czujnikiem 3315.
const NOVUS_3315: Model = Model {
    name: "Novus Onionite",
    mids: &[6, 7, 8, 9],
    highest_dpi: 10_000,
    ..NOVUS
};
const NEXUS: Model = Model {
    name: "Nexus",
    mids: &[1],
    dpi_stages: 6,
    ..NOVUS
};
const NEXUS_ULTRA: Model = Model {
    name: "Nexus Ultra",
    mids: &[2],
    ..NEXUS
};
const ME4: Model = Model {
    name: "ME4 Wireless",
    cid: 0x38,
    mids: &[1],
    transport: Transport::Feature,
    dpi_stages: 7,
    ..NOVUS
};

const fn mouse(
    (vid, pid): (u16, u16),
    name: &'static str,
    link: Link,
    models: &'static [Model],
) -> Mouse {
    Mouse {
        vid,
        pid,
        name,
        link,
        models,
    }
}

const NOVUS_FAMILY: &[Model] = &[NOVUS, NOVUS_3315];

pub static MICE: &[Mouse] = &[
    mouse((0x3554, 0xfb09), "Novus", Link::Cable, NOVUS_FAMILY),
    mouse((0x3554, 0xfb06), "Novus", Link::Cable, NOVUS_FAMILY),
    mouse(
        (0x3554, 0xf511),
        "Novus Onionite",
        Link::Cable,
        NOVUS_FAMILY,
    ),
    mouse((0x3554, 0xfb08), "Novus", Link::Receiver, NOVUS_FAMILY),
    mouse((0x3554, 0xfb0a), "Novus", Link::Receiver, NOVUS_FAMILY),
    mouse(
        (0x3554, 0xf5d5),
        "Novus Onionite",
        Link::Receiver,
        NOVUS_FAMILY,
    ),
    // Odbiornik 8 kHz jest wspólny dla dwóch rodzin.
    mouse(
        (0x3554, 0xfb07),
        "Novus / Nexus Ultra",
        Link::Receiver,
        &[NOVUS, NOVUS_3315, NEXUS_ULTRA],
    ),
    mouse((0x3554, 0xf53d), "Nexus", Link::Cable, &[NEXUS]),
    mouse((0x3554, 0xf53e), "Nexus", Link::Receiver, &[NEXUS]),
    mouse((0x3554, 0xfb05), "Nexus Ultra", Link::Cable, &[NEXUS_ULTRA]),
    mouse((0x25a7, 0xfa7b), "ME4 Wireless", Link::Cable, &[ME4]),
    mouse((0x25a7, 0xfa7c), "ME4 Wireless", Link::Receiver, &[ME4]),
    // Zapis podmienia cały blok razem z przyciskami, a układu odczytu nikt
    // jeszcze nie potwierdził na prawdziwej myszy.
    mouse((0x2ea8, 0x2203), "ME4 One Wired", Link::Cable, &[]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_usb_number_leads_to_one_entry_with_one_transport() {
        let mut seen = HashSet::new();
        for mouse in MICE {
            assert!(seen.insert((mouse.vid, mouse.pid)), "{}", mouse.name);
            let transports = mouse.models.iter().map(|model| model.transport);
            assert!(
                transports
                    .clone()
                    .zip(transports.skip(1))
                    .all(|(a, b)| a == b),
                "{}",
                mouse.name
            );
        }
    }

    #[test]
    fn models_behind_one_receiver_introduce_themselves_differently() {
        for mouse in MICE {
            let mut seen = HashSet::new();
            for model in mouse.models {
                for mid in model.mids {
                    assert!(seen.insert((model.cid, *mid)), "{}", mouse.name);
                }
            }
        }
    }
}
