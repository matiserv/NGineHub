//! Passive enclosures for this integration.
use ngine_ui::artwork::Artwork;

pub const ALL: &[Artwork] = &[
    ngine_ui::artwork::desk::LAMPS.for_models(&["Philips Hue Entertainment"]),
    ngine_ui::artwork::desk::PANELS
        .for_models(&["Nanoleaf Light Panels, Canvas, Shapes, Elements, Lines"]),
    ngine_ui::artwork::desk::STRIPS.for_models(&["E1.31 (sACN)", "Govee LAN", "WLED"]),
];
