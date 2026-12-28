//! Passive enclosures for this integration.
use ngine_ui::artwork::Artwork;

pub const ALL: &[Artwork] = &[
    ngine_ui::artwork::keys::KEY_EIGHTY_FLAT_WIDE_SIGNAL.for_models(&["80HE", "80HE+"]),
    ngine_ui::artwork::keys::KEY_FULL_FLAT_RAIL.for_models(&[
        "Two",
        "Two (firmware 1.x)",
        "Two HE",
        "Two HE (ARM)",
        "Two Lekker Edition",
    ]),
    ngine_ui::artwork::keys::KEY_MINI_FLAT_STRAP.for_models(&[
        "60HE",
        "60HE (ARM)",
        "60HE v2",
        "60HE+",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_RAIL.for_models(&["One", "One (firmware 1.x)"]),
    ngine_ui::artwork::keys::KEY_THREE.for_models(&["UwU", "UwU RGB"]),
];
