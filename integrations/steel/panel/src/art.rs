//! Original NGineHub schematics. Positions are fractions of the unscaled illustration.
use ngine_core::device::{LightZone, MouseButton};
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, KeyLayout, Keys, Part, Picture, Place},
};

pub const ALL: &[Artwork] = &[
    Artwork::new(
        DeviceKind::Keyboard,
        &["Apex 7 TKL"],
        (1885., 720.),
        Picture::Svg(include_str!("../art/apex-7-tkl.svg")),
    )
    .keys(Keys {
        x: 30. / 1885.,
        y: 62. / 720.,
        width: 1825. / 1885.,
        columns: 18.25,
    }),
    // Dodatkowych przycisków nie zaznaczamy: opis protokołu podaje ich numery,
    // ale nie miejsca na obudowie.
    Artwork::new(
        DeviceKind::Mouse,
        &["Rival 5", "Rival 5 Destiny Edition"],
        (516., 1010.),
        Picture::Svg(include_str!("../art/rival-5.svg")),
    )
    .buttons(&[
        (MouseButton::Left, Place::left(0.25, 0.2)),
        (MouseButton::Right, Place::right(0.75, 0.2)),
        (MouseButton::WheelUp, Place::right(0.5, 0.203)),
        (MouseButton::Middle, Place::left(0.5, 0.246)),
        (MouseButton::WheelDown, Place::right(0.5, 0.292)),
        (MouseButton::Dpi, Place::right(0.5, 0.442)),
        (MouseButton::Forward, Place::left(0.09, 0.436)),
        (MouseButton::Back, Place::left(0.095, 0.564)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.5, 0.246)),
        (LightZone::Logo, Place::right(0.5, 0.903)),
        (LightZone::Extra(2), Place::left(0.151, 0.436)),
        (LightZone::Extra(3), Place::right(0.845, 0.436)),
        (LightZone::Extra(4), Place::left(0.163, 0.535)),
        (LightZone::Extra(5), Place::right(0.833, 0.535)),
        (LightZone::Extra(6), Place::left(0.153, 0.634)),
        (LightZone::Extra(7), Place::right(0.843, 0.634)),
        (LightZone::Extra(8), Place::left(0.074, 0.723)),
        (LightZone::Extra(9), Place::right(0.922, 0.723)),
    ]),
    // Mikrofon wsunięty w lewą muszlę, po prawej stronie rysunku.
    Artwork::new(
        DeviceKind::Headset,
        &["Arctis Nova Pro Wireless"],
        (640., 690.),
        Picture::Svg(include_str!("../art/arctis-nova-pro-wireless.svg")),
    )
    .parts(&[
        (Part::Headband, Place::right(0.57031, 0.04493)),
        (Part::LeftCup, Place::right(0.77969, 0.74783)),
        (Part::RightCup, Place::left(0.22031, 0.74783)),
        (Part::Microphone, Place::right(0.60469, 0.86232)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["Rival 310"],
        (360., 640.),
        Picture::Svg(include_str!("../art/rival-0.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.29444, 0.175)),
        (MouseButton::Right, Place::right(0.66667, 0.175)),
        (MouseButton::WheelUp, Place::left(0.47778, 0.15313)),
        (MouseButton::Middle, Place::left(0.47778, 0.20469)),
        (MouseButton::WheelDown, Place::left(0.47778, 0.25625)),
        (MouseButton::Dpi, Place::left(0.47778, 0.42344)),
        (MouseButton::Forward, Place::left(0.09167, 0.36094)),
        (MouseButton::Back, Place::left(0.08333, 0.49219)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::left(0.47778, 0.20469)),
        (LightZone::Logo, Place::left(0.48333, 0.83437)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["Rival 600"],
        (360., 640.),
        Picture::Svg(include_str!("../art/rival6.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.3, 0.22031)),
        (MouseButton::Right, Place::right(0.67222, 0.22031)),
        (MouseButton::WheelUp, Place::left(0.48333, 0.19844)),
        (MouseButton::Middle, Place::left(0.48333, 0.25)),
        (MouseButton::WheelDown, Place::left(0.48333, 0.30156)),
        (MouseButton::Dpi, Place::left(0.48333, 0.425)),
        (MouseButton::Forward, Place::left(0.09444, 0.36875)),
        (MouseButton::Back, Place::left(0.08611, 0.48906)),
        (MouseButton::Extra(6), Place::left(0.08889, 0.27187)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::left(0.48333, 0.25)),
        (LightZone::Logo, Place::left(0.48333, 0.86406)),
        (LightZone::Extra(2), Place::left(0.325, 0.47031)),
        (LightZone::Extra(3), Place::right(0.64444, 0.47031)),
        (LightZone::Extra(4), Place::left(0.29444, 0.57188)),
        (LightZone::Extra(5), Place::right(0.67222, 0.57188)),
        (LightZone::Extra(6), Place::left(0.18333, 0.65)),
        (LightZone::Extra(7), Place::right(0.79722, 0.65)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["Rival"],
        (360., 640.),
        Picture::Svg(include_str!("../art/rival-2.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.28333, 0.20469)),
        (MouseButton::Right, Place::right(0.65556, 0.20469)),
        (MouseButton::WheelUp, Place::left(0.46667, 0.18281)),
        (MouseButton::Middle, Place::left(0.46667, 0.23438)),
        (MouseButton::WheelDown, Place::left(0.46667, 0.28594)),
        (MouseButton::Dpi, Place::left(0.46667, 0.42344)),
        (MouseButton::Forward, Place::left(0.1, 0.39844)),
        (MouseButton::Back, Place::left(0.09167, 0.52187)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::left(0.46667, 0.23438)),
        (LightZone::Logo, Place::left(0.48333, 0.87969)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["Sensei 310"],
        (360., 640.),
        Picture::Svg(include_str!("../art/sensei-3.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.31667, 0.16094)),
        (MouseButton::Right, Place::right(0.68889, 0.16094)),
        (MouseButton::WheelUp, Place::right(0.5, 0.13906)),
        (MouseButton::Middle, Place::right(0.5, 0.19062)),
        (MouseButton::WheelDown, Place::right(0.5, 0.24219)),
        (MouseButton::Dpi, Place::right(0.5, 0.38906)),
        (MouseButton::Forward, Place::left(0.10278, 0.38906)),
        (MouseButton::Extra(7), Place::right(0.89722, 0.38906)),
        (MouseButton::Back, Place::left(0.09444, 0.51406)),
        (MouseButton::Extra(6), Place::right(0.90556, 0.51406)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.5, 0.19062)),
        (LightZone::Logo, Place::right(0.5, 0.85156)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["Sensei [RAW]"],
        (360., 640.),
        Picture::Svg(include_str!("../art/sensei-4.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.31667, 0.18281)),
        (MouseButton::Right, Place::right(0.68889, 0.18281)),
        (MouseButton::WheelUp, Place::right(0.5, 0.16094)),
        (MouseButton::Middle, Place::right(0.5, 0.2125)),
        (MouseButton::WheelDown, Place::right(0.5, 0.26406)),
        (MouseButton::Dpi, Place::right(0.5, 0.40625)),
        (MouseButton::Forward, Place::left(0.10556, 0.36719)),
        (MouseButton::Extra(7), Place::right(0.89444, 0.36719)),
        (MouseButton::Back, Place::left(0.09722, 0.49219)),
        (MouseButton::Extra(6), Place::right(0.90278, 0.49219)),
    ])
    .zones(&[(LightZone::Extra(1), Place::right(0.5, 0.86562))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["Sensei TEN"],
        (360., 640.),
        Picture::Svg(include_str!("../art/sensei-ten.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.31667, 0.16562)),
        (MouseButton::Right, Place::right(0.68889, 0.16562)),
        (MouseButton::WheelUp, Place::right(0.5, 0.14375)),
        (MouseButton::Middle, Place::right(0.5, 0.19531)),
        (MouseButton::WheelDown, Place::right(0.5, 0.24688)),
        (MouseButton::Dpi, Place::right(0.5, 0.37812)),
        (MouseButton::Forward, Place::left(0.10278, 0.36562)),
        (MouseButton::Extra(7), Place::right(0.89722, 0.36562)),
        (MouseButton::Back, Place::left(0.09444, 0.4875)),
        (MouseButton::Extra(6), Place::right(0.90556, 0.4875)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.5, 0.19531)),
        (LightZone::Logo, Place::right(0.5, 0.87813)),
    ]),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Apex 3 TKL"],
        (902., 350.),
        Picture::Svg(include_str!("../art/apex-3.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01441,
        y: 0.03714,
        width: 0.97118,
        columns: 18.25,
    })
    .layout(KeyLayout::MediaTkl),
    ngine_ui::artwork::audio::AUDIO_BUTTON_EARBUDS
        .for_models(&["Arctis GameBuds", "Arctis GameBuds X"]),
    ngine_ui::artwork::audio::AUDIO_DUAL_WIRE.for_models(&[
        "Diablo III",
        "Siberia 350",
        "Siberia v2 Frost Blue",
        "Siberia v3 Prism",
    ]),
    ngine_ui::artwork::audio::AUDIO_GIMBAL_DISC.for_models(&["Dell Performance AE2", "The Sims 4"]),
    ngine_ui::artwork::audio::AUDIO_ROUND_MESH.for_models(&["Siberia 150", "Siberia [RAW] Prism"]),
    ngine_ui::artwork::audio::AUDIO_SLING_OVAL.for_models(&[
        "Arctis 7",
        "Arctis 7 (2019)",
        "Arctis 7+",
        "Arctis 7+ Destiny 2",
        "Arctis 7P",
        "Arctis 7P+",
        "Arctis 7X",
        "Arctis 7X+",
        "Arctis 9",
        "SteelSeries Arctis 9 (nowsza)",
        "Arctis Pro Wireless",
    ]),
    ngine_ui::artwork::audio::AUDIO_SLING_OVAL_LIT.for_models(&[
        "Arctis 5",
        "Arctis 5 (2018)",
        "Arctis 5 Dota 2",
        "Arctis 5 PUBG",
        "Arctis Pro",
        "Arctis Pro + GameDAC",
    ]),
    ngine_ui::artwork::audio::AUDIO_SUSPENDED_ALLOY.for_models(&[
        "Arctis Nova Elite",
        "Arctis Nova Elite SNG",
        "Arctis Nova Pro",
        "Arctis Nova Pro Omni",
        "Arctis Nova Pro Wireless X",
        "Arctis Nova Pro Wireless X White",
        "Arctis Nova Pro Xbox",
    ]),
    ngine_ui::artwork::audio::AUDIO_SUSPENDED_CAPSULE.for_models(&["Alias"]),
    ngine_ui::artwork::audio::AUDIO_SUSPENDED_DISC.for_models(&[
        "Arctis Nova 3P Wireless",
        "Arctis Nova 3X Wireless",
        "Arctis Nova 4",
        "Arctis Nova 4X",
        "Arctis Nova 5",
        "Arctis Nova 5X",
        "Arctis Nova 5X White",
        "Arctis Nova 7",
        "Arctis Nova 7 Diablo IV",
        "Arctis Nova 7 Gen 2",
        "Arctis Nova 7 WoW",
        "Arctis Nova 7P",
        "Arctis Nova 7P Gen 2",
        "Arctis Nova 7X",
        "Arctis Nova 7X Gen 2",
        "Arctis Nova 7X White",
    ]),
    ngine_ui::artwork::audio::AUDIO_SUSPENDED_DISC_LIT.for_models(&["Arctis Nova 3"]),
    ngine_ui::artwork::audio::AUDIO_SUSPENDED_STUDIO.for_models(&["Alias Pro"]),
    ngine_ui::artwork::audio::AUDIO_SWIVEL_OVAL.for_models(&[
        "Arctis 1 Wireless",
        "Arctis 1 Wireless Cyberpunk 2077",
        "Arctis 1 Wireless Xbox",
        "Arctis 1 Wireless Xbox Cyberpunk 2077",
    ]),
    ngine_ui::artwork::audio::AUDIO_TWO_WAY_PAIR.for_models(&["Arena 7"]),
    ngine_ui::artwork::audio::AUDIO_TWO_WAY_SURROUND.for_models(&["Arena 9"]),
    ngine_ui::artwork::desk::PAD_3XL.for_models(&["QcK Prism Cloth 3XL"]),
    ngine_ui::artwork::desk::PAD_4XL.for_models(&["QcK Prism Cloth 4XL"]),
    ngine_ui::artwork::desk::PAD_5XL.for_models(&["QcK Prism Cloth 5XL"]),
    ngine_ui::artwork::desk::PAD_CLOTH.for_models(&["QcK Prism Cloth Dota 2", "QcK Prism Cloth M"]),
    ngine_ui::artwork::desk::PAD_RIGID.for_models(&["QcK Prism"]),
    ngine_ui::artwork::desk::PAD_XL.for_models(&[
        "QcK Prism Cloth XL",
        "QcK Prism Cloth XL Destiny",
        "QcK Prism Cloth XL Destiny 2 Lightfall",
        "QcK Prism Cloth XL Neo Noir",
        "QcK Prism Cloth XL Neon Rider",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_FLAT_RAIL.for_models(&[
        "Apex 100",
        "Apex 150",
        "Apex M400",
        "Apex M500",
        "Apex M500 Evil Geniuses",
        "Apex M650",
        "Apex M750",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_FLAT_RAIL_OLED.for_models(&[
        "Apex 5",
        "Apex 5 (2024)",
        "Apex 7",
        "Apex 7 (2024)",
        "Apex Pro",
        "Apex Pro Gen 3",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_INLINE_ROLL_CHIN.for_models(&["Apex 3"]),
    ngine_ui::artwork::keys::KEY_FULL_WIDE_MEDIA_BANK.for_models(&[
        "Apex (2014)",
        "Apex 300",
        "Apex 350",
        "Apex M800",
        "Apex M800 Dota 2",
        "Apex M800 Dota 2 2015",
        "Apex [RAW]",
        "Guild Wars 2",
        "OMEN Keyboard",
    ]),
    ngine_ui::artwork::keys::KEY_MEDIATKL_FLAT_RAIL_OLED.for_models(&[
        "Apex Pro TKL",
        "Apex Pro TKL 2023",
        "Apex Pro TKL Gen 3",
        "Apex Pro TKL Wireless 2023",
        "Apex Pro TKL Wireless Gen 3",
    ]),
    ngine_ui::artwork::keys::KEY_MEDIATKL_INLINE_ROLL_FLAT.for_models(&["Apex 9 TKL"]),
    ngine_ui::artwork::keys::KEY_MINI_WIDE.for_models(&[
        "Apex 9 Mini",
        "Apex Pro Mini",
        "Apex Pro Mini Gen 3",
        "Apex Pro Mini Wireless",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_FLAT_LOW
        .for_models(&["Apex M750 TKL", "Apex M750 TKL PUBG"]),
    ngine_ui::artwork::mice::CLASSIC_SLIM
        .for_models(&["The Sims 4"])
        .zones(&[]),
    // Detection retains the connection suffix that the catalogue omits.
    ngine_ui::artwork::mice::DIAMOND_GRIP
        .for_models(&[
            "Aerox 5",
            "Aerox 5 Wireless",
            "Aerox 5 Wireless (na kablu)",
            "Aerox 5 Wireless (bezprzewodowo)",
            "Aerox 5 Wireless Destiny 2 Edition",
            "Aerox 5 Wireless Destiny 2 Edition (na kablu)",
            "Aerox 5 Wireless Destiny 2 Edition (bezprzewodowo)",
            "Aerox 5 Wireless Diablo IV Edition",
            "Aerox 5 Wireless Diablo IV Edition (na kablu)",
            "Aerox 5 Wireless Diablo IV Edition (bezprzewodowo)",
        ])
        .zones(ngine_ui::artwork::mice::BODY_SECTIONS),
    ngine_ui::artwork::mice::DIAMOND_KEYPAD
        .for_models(&[
            "Aerox 9 Wireless",
            "Aerox 9 Wireless (na kablu)",
            "Aerox 9 Wireless (bezprzewodowo)",
            "Aerox 9 Wireless WOW Edition",
            "Aerox 9 Wireless WOW Edition (na kablu)",
            "Aerox 9 Wireless WOW Edition (bezprzewodowo)",
        ])
        .zones(ngine_ui::artwork::mice::BODY_SECTIONS),
    ngine_ui::artwork::mice::DIAMOND_SHELL
        .for_models(&[
            "Aerox 3",
            "Aerox 3 Wireless",
            "Aerox 3 Wireless (na kablu)",
            "Aerox 3 Wireless (bezprzewodowo)",
            "Aerox 3 Wireless CS2 Dragon Lore Edition",
            "Aerox 3 Wireless CS2 Dragon Lore Edition (na kablu)",
            "Aerox 3 Wireless CS2 Dragon Lore Edition (bezprzewodowo)",
        ])
        .zones(ngine_ui::artwork::mice::BODY_SECTIONS),
    ngine_ui::artwork::mice::DIAMOND_SHELL
        .for_models(&["Aerox 3 Wireless Gen 2"])
        .zones(&[]),
    ngine_ui::artwork::mice::LONG_GRIP.for_models(&[
        "Rival 300",
        "Rival 300 Acer Predator Edition",
        "Rival 300 CS:GO Fade Edition",
        "Rival 300 CS:GO Fade Edition (stm32)",
        "Rival 300 CS:GO Hyper Beast Edition",
        "Rival 300 Evil Geniuses Edition",
        "Rival 300 Fallout 4 Edition",
        "Rival 300 HP OMEN Edition",
        "Rival Dota 2 Edition",
    ]),
    ngine_ui::artwork::mice::LONG_GRIP
        .for_models(&["Rival 300S"])
        .zones(&[(LightZone::Extra(1), Place::left(0.49062, 0.87969))]),
    ngine_ui::artwork::mice::LOW_SWITCH
        .for_models(&["Rival 3", "Rival 3 (firmware v0.37.0.0)"])
        .zones(&[
            (LightZone::Top, Place::right(0.5, 0.2)),
            (LightZone::Middle, Place::left(0.5, 0.5)),
            (LightZone::Bottom, Place::right(0.5, 0.925)),
            (LightZone::Logo, Place::left(0.50625, 0.81563)),
        ]),
    ngine_ui::artwork::mice::LOW_SWITCH
        .for_models(&["Rival 3 Gen 2"])
        .zones(&[
            (LightZone::Top, Place::right(0.5, 0.1)),
            (LightZone::Middle, Place::left(0.5, 0.5)),
            (LightZone::Bottom, Place::right(0.5, 0.87)),
        ]),
    ngine_ui::artwork::mice::LOW_SWITCH
        .for_models(&[
            "Rival 3 Wireless",
            "Rival 3 Wireless (bezprzewodowo)",
            "Rival 3 Wireless Gen 2",
            "Rival 3 Wireless Gen 2 (bezprzewodowo)",
        ])
        .zones(&[]),
    ngine_ui::artwork::mice::OVAL_GRIP
        .for_models(&[
            "Rival 100",
            "Rival 100 (Dell China)",
            "Rival 100 Dota 2 Edition (Lenovo)",
            "Rival 100 Dota 2 Edition (retail)",
            "Rival 105",
            "Rival 106",
            "Rival 110",
        ])
        .zones(&[(LightZone::Extra(1), Place::right(0.50625, 0.81563))]),
    ngine_ui::artwork::mice::OVAL_GRIP
        .for_models(&[
            "Rival 100 PC Bang",
            "Rival 50 MSI",
            "Rival 95",
            "Rival 95 MSI Edition",
            "Rival 95 PC Bang",
        ])
        .zones(&[]),
    ngine_ui::artwork::mice::REAR_SWITCH
        .for_models(&["Rival 310 CS:GO Howl Edition", "Rival 310 PUBG Edition"]),
    ngine_ui::artwork::mice::RIGHT_BANK
        .for_models(&["Rival 500"])
        .zones(&[
            (LightZone::Wheel, Place::left(0.4875, 0.2)),
            (LightZone::Logo, Place::right(0.50625, 0.81563)),
        ]),
    ngine_ui::artwork::mice::RIGHT_SCREEN
        .for_models(&["Rival 700", "Rival 710"])
        .zones(&[
            (LightZone::Wheel, Place::left(0.4875, 0.2)),
            (LightZone::Logo, Place::right(0.50625, 0.81563)),
        ]),
    ngine_ui::artwork::mice::RIGHT_TAPER
        .for_models(&[
            "Prime",
            "Prime CS:GO Neo Noir Edition",
            "Prime Mini",
            "Prime Mini Wireless",
            "Prime Mini Wireless (na kablu)",
            "Prime Mini Wireless (bezprzewodowo)",
            "Prime Rainbow 6 Siege Black Ice Edition",
            "Prime Wireless",
            "Prime Wireless (na kablu)",
            "Prime Wireless (bezprzewodowo)",
            "Prime+",
        ])
        .zones(&[(LightZone::Extra(1), Place::right(0.5, 0.20156))]),
    ngine_ui::artwork::mice::ROUND_SWITCH.for_models(&["Kana v2"]),
    ngine_ui::artwork::mice::ROUND_SWITCH
        .for_models(&["Kinzu v2"])
        .zones(&[]),
    ngine_ui::artwork::mice::SPLIT_RAILS.for_models(&["Rival 600 Dota 2 Edition"]),
    ngine_ui::artwork::mice::SPLIT_RAILS
        .for_models(&[
            "Rival 650 Wireless",
            "Rival 650 Wireless (na kablu)",
            "Rival 650 Wireless (bezprzewodowo)",
        ])
        .zones(&[]),
    ngine_ui::artwork::mice::TWIN_SWITCH.for_models(&["Sensei TEN CS:GO Neon Rider Edition"]),
    ngine_ui::artwork::mice::TWIN_SWITCH
        .for_models(&[
            "Sensei Wireless",
            "Sensei [RAW] Optical RGB",
            "Sensei [RAW] Optical v2",
        ])
        .zones(&[]),
    ngine_ui::artwork::mice::TWIN_SWITCH
        .for_models(&[
            "Sensei [RAW] CoD Black Ops II Edition",
            "Sensei [RAW] Diablo III Edition",
            "Sensei [RAW] Guild Wars 2 Edition",
            "Sensei [RAW] Heroes of the Storm Edition",
            "Sensei [RAW] World of Tanks Edition",
        ])
        .zones(&[(LightZone::Extra(1), Place::right(0.5, 0.86562))]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_ui::artwork::find;
    use steelngine_core::{catalog, mice};

    #[test]
    fn detected_mouse_and_catalogue_name_select_the_same_drawing() {
        let all = ALL;
        for profile in mice::profiles() {
            for (pid, name) in &profile.models {
                let detected = find(all, DeviceKind::Mouse, name)
                    .unwrap_or_else(|| panic!("no drawing for {pid:04x} {name}"));
                let listed = find(all, DeviceKind::Mouse, catalog::without_link(name)).unwrap();
                assert!(std::ptr::eq(detected, listed), "{name}");
            }
        }
    }
}
