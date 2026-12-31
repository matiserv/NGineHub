//! Original NGineHub schematics from the shared set. Only the layout of the
//! sticks and touch surfaces is shown, never a brand's own drawing.

use ngine_ui::artwork::{Artwork, pads};

pub const ALL: &[Artwork] = &[
    pads::TWIN_BAR.for_models(&[
        "Sony DualShock 4",
        "Sony DualShock 4 (2016)",
        "Sony DualShock 4 USB Wireless Adapter",
    ]),
    pads::TWIN_TOUCH.for_models(&["Sony DualSense", "Sony DualSense Edge"]),
    pads::HALF_LEFT.for_models(&["Nintendo Joy-Con (L)"]),
    pads::HALF_RIGHT.for_models(&["Nintendo Joy-Con (R)"]),
    pads::OFFSET_FOUR.for_models(&["Nintendo Switch Pro Controller"]),
    pads::ROUND_TOUCH.for_models(&["Steam Controller (2015)"]),
    pads::QUAD_TOUCH.for_models(&["Steam Controller"]),
    pads::OFFSET_PANEL.for_models(&["Flydigi Apex 5", "Flydigi Apex 6"]),
    pads::OFFSET.for_models(&[
        "8BitDo Ultimate 2 Wireless",
        "8BitDo Ultimate 3C+",
        "ASUS ROG Raikiri II",
        "BEITONG KP40D",
        "BIGBIG WON Rainbow 2 Pro, Black Shark",
        "Flydigi Vader 5 Pro",
        "GameSir Cyclone 2",
        "GameSir G7 Pro 8K PC",
        "GameSir Nova 2, Nova 2 Lite",
        "GameSir Nova Vision",
        "GameSir Super Nova, Tarantula Pro",
        "LeadJoy Saber Plus",
        "NVIDIA SHIELD Controller",
        "Xbox 360 Controller",
        "Xbox 360 Wireless Receiver",
        "Xbox Adaptive Controller",
        "Xbox Elite Controller",
        "Xbox Elite Series 2",
        "Xbox One Controller",
        "Xbox One S Controller",
        "Xbox Wireless Adapter",
        "Xbox Wireless Controller",
    ]),
];
