//! Passive enclosures for this integration.
use ngine_ui::artwork::Artwork;

pub const ALL: &[Artwork] = &[
    ngine_ui::artwork::desk::AIR_COOLER.for_models(&["AORUS ATC800"]),
    ngine_ui::artwork::desk::BOARD_SOCKET.for_models(&["B550 AORUS ELITE V2"]),
    ngine_ui::artwork::desk::DUAL_FAN.for_models(&["GeForce RTX 3060 Ti"]),
    ngine_ui::artwork::desk::GLASS_PC.for_models(&["AORUS C300 GLASS"]),
    ngine_ui::artwork::desk::LIQUID_COOLER_LONG.for_models(&["AORUS WATERFORCE X II 360"]),
    ngine_ui::artwork::keys::KEY_COMPACT75_LAPTOP_LOW_FLAT
        .for_models(&["AORUS 15BKF", "AORUS 15BKF Backlight"]),
    ngine_ui::artwork::keys::KEY_FULL_LAPTOP_LOW_FLAT
        .for_models(&["AORUS 17X", "AORUS 17X Backlight"]),
    ngine_ui::artwork::keys::KEY_FULL_WIDE_SCREW.for_models(&["AORUS K9 Optical"]),
    ngine_ui::artwork::mice::OVAL_GRIP.for_models(&["AORUS M2"]),
];
