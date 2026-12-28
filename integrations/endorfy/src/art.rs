//! Passive enclosures for this integration.
use ngine_ui::artwork::Artwork;

pub const ALL: &[Artwork] = &[
    ngine_ui::artwork::audio::AUDIO_GIMBAL_DISC
        .for_models(&["Endorfy VIRO Infra", "Endorfy VIRO Wireless"]),
    ngine_ui::artwork::keys::KEY_COMPACT_LOW_SIDES.for_models(&[
        "Endorfy Thock V2 Compact",
        "Endorfy Thock V2 Compact Wireless",
    ]),
    ngine_ui::artwork::keys::KEY_DENSE_FLAT_RAIL.for_models(&["Endorfy Celeris 1800"]),
    ngine_ui::artwork::keys::KEY_FULL_WIDE.for_models(&[
        "Endorfy Omnis",
        "SPC Gear GK650K",
        "SPC Gear GK650K Omnis",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_WIDE_SCREW
        .for_models(&["Endorfy Thock V2", "Endorfy Thock V2 Wireless"]),
    ngine_ui::artwork::keys::KEY_KNOB75_WIDE_KNOB
        .for_models(&["Endorfy Thock V2 75%", "Endorfy Thock V2 75% Wireless"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_RAIL.for_models(&[
        "Endorfy TKL",
        "Endorfy Thock TKL",
        "Endorfy Thock V2 TKL Wireless",
        "SPC Gear GK630K",
    ]),
    ngine_ui::artwork::mice::HONEYCOMB
        .for_models(&["Endorfy LIX Plus Wireless", "SPC Gear LIX Plus Wireless"]),
    ngine_ui::artwork::mice::RECEIVER.for_models(&["Endorfy Wireless"]),
    ngine_ui::artwork::mice::TRIANGLE_VENTS.for_models(&[
        "Endorfy LIV",
        "Endorfy LIV Plus Wireless",
        "Endorfy LIV Wireless",
    ]),
];
