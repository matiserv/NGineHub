# Device support on Windows

Find your device under its brand to see how far testing has gone.

- **Tested on hardware** means someone ran NGineHub on a physical device. Some settings may still need testing.
- **Expected to work** means the integration follows a documented protocol and still needs a hardware test. Support may cover only lighting or battery readings.
- **Detection only** means the integration knows the name and has no model-specific controls.

Ratings group models by name. Check [connection and feature limits](docs/v0.4.2.md) for individual USB variants. Generic Windows audio controls, Dynamic Lighting and global macros alone do not raise a rating.

Own a device on this list? [Tell us what works](https://github.com/matiserv/NGineHub/issues/new/choose). See the [integration notes](docs/) for model-specific limits.

| Brand | Tested on hardware | Expected to work | Detection only |
| --- | ---: | ---: | ---: |
| SteelSeries | 3 | 175 | 0 |
| HyperX | 1 | 56 | 0 |
| Logitech | 2 | 98 | 5 |
| Razer | 0 | 399 | 77 |
| Genesis | 0 | 12 | 16 |
| Dark Project | 0 | 40 | 4 |
| Nubi | 0 | 13 | 0 |
| Corsair | 0 | 133 | 0 |
| Wooting | 0 | 15 | 0 |
| QMK, VIA and Vial | 0 | 2 | 0 |
| ROCCAT and Turtle Beach | 0 | 48 | 14 |
| Endorfy and SPC Gear | 0 | 17 | 5 |
| Cooler Master | 0 | 39 | 10 |
| MSI | 0 | 160 | 0 |
| Lamzu, Pulsar, Endgame Gear, Glorious, VXE and Zaopin | 0 | 77 | 4 |
| Network lighting | 0 | 5 | 0 |
| ASUS | 0 | 124 | 3 |
| GIGABYTE | 2 | 9 | 0 |

## SteelSeries

### Tested on hardware

- Keyboards: Apex 7 TKL
- Mice: Rival 5
- Headsets: Arctis Nova Pro Wireless

### Expected to work

- Keyboards: Apex (2014), Apex 100, Apex 150, Apex 3, Apex 3 TKL, Apex 300, Apex 350, Apex 5, Apex 5 (2024), Apex 7, Apex 7 (2024), Apex 9 Mini, Apex 9 TKL, Apex M400, Apex M500, Apex M500 Evil Geniuses, Apex M650, Apex M750, Apex M750 TKL, Apex M750 TKL PUBG, Apex M800, Apex M800 Dota 2, Apex M800 Dota 2 2015, Apex Pro, Apex Pro Gen 3, Apex Pro Mini, Apex Pro Mini Gen 3, Apex Pro Mini Wireless, Apex Pro TKL, Apex Pro TKL 2023, Apex Pro TKL Gen 3, Apex Pro TKL Wireless 2023, Apex Pro TKL Wireless Gen 3, Apex [RAW], Guild Wars 2, OMEN Keyboard
- Mice: Aerox 3, Aerox 3 Wireless, Aerox 3 Wireless CS2 Dragon Lore Edition, Aerox 3 Wireless Gen 2, Aerox 5, Aerox 5 Wireless, Aerox 5 Wireless Destiny 2 Edition, Aerox 5 Wireless Diablo IV Edition, Aerox 9 Wireless, Aerox 9 Wireless WOW Edition, Kana v2, Kinzu v2, Prime, Prime CS:GO Neo Noir Edition, Prime Mini, Prime Mini Wireless, Prime Rainbow 6 Siege Black Ice Edition, Prime Wireless, Prime+, Rival, Rival 100, Rival 100 (Dell China), Rival 100 Dota 2 Edition (Lenovo), Rival 100 Dota 2 Edition (retail), Rival 100 PC Bang, Rival 105, Rival 106, Rival 110, Rival 3, Rival 3 (firmware v0.37.0.0), Rival 3 Gen 2, Rival 3 Wireless, Rival 3 Wireless Gen 2, Rival 300, Rival 300 Acer Predator Edition, Rival 300 CS:GO Fade Edition, Rival 300 CS:GO Fade Edition (stm32), Rival 300 CS:GO Hyper Beast Edition, Rival 300 Evil Geniuses Edition, Rival 300 Fallout 4 Edition, Rival 300 HP OMEN Edition, Rival 300S, Rival 310, Rival 310 CS:GO Howl Edition, Rival 310 PUBG Edition, Rival 5 Destiny Edition, Rival 50 MSI, Rival 500, Rival 600, Rival 600 Dota 2 Edition, Rival 650 Wireless, Rival 700, Rival 710, Rival 95, Rival 95 MSI Edition, Rival 95 PC Bang, Rival Dota 2 Edition, Sensei 310, Sensei TEN, Sensei TEN CS:GO Neon Rider Edition, Sensei Wireless, Sensei [RAW], Sensei [RAW] CoD Black Ops II Edition, Sensei [RAW] Diablo III Edition, Sensei [RAW] Guild Wars 2 Edition, Sensei [RAW] Heroes of the Storm Edition, Sensei [RAW] Optical RGB, Sensei [RAW] Optical v2, Sensei [RAW] World of Tanks Edition
- Mouse pads: QcK Prism, QcK Prism Cloth 3XL, QcK Prism Cloth 4XL, QcK Prism Cloth 5XL, QcK Prism Cloth Dota 2, QcK Prism Cloth M, QcK Prism Cloth XL, QcK Prism Cloth XL Destiny, QcK Prism Cloth XL Destiny 2 Lightfall, QcK Prism Cloth XL Neo Noir, QcK Prism Cloth XL Neon Rider
- Headsets: Arctis 1 Wireless, Arctis 1 Wireless Cyberpunk 2077, Arctis 1 Wireless Xbox, Arctis 1 Wireless Xbox Cyberpunk 2077, Arctis 5, Arctis 5 (2018), Arctis 5 Dota 2, Arctis 5 PUBG, Arctis 7, Arctis 7 (2019), Arctis 7+, Arctis 7+ Destiny 2, Arctis 7P, Arctis 7P+, Arctis 7X, Arctis 7X+, Arctis 9, Arctis 9 (newer), Arctis GameBuds, Arctis GameBuds X, Arctis Nova 3, Arctis Nova 3P Wireless, Arctis Nova 3X Wireless, Arctis Nova 4, Arctis Nova 4X, Arctis Nova 5, Arctis Nova 5X, Arctis Nova 5X White, Arctis Nova 7, Arctis Nova 7 Diablo IV, Arctis Nova 7 Gen 2, Arctis Nova 7 WoW, Arctis Nova 7P, Arctis Nova 7P Gen 2, Arctis Nova 7X, Arctis Nova 7X Gen 2, Arctis Nova 7X White, Arctis Nova Elite, Arctis Nova Elite SNG, Arctis Nova Pro, Arctis Nova Pro Omni, Arctis Nova Pro Wireless X, Arctis Nova Pro Wireless X White, Arctis Nova Pro Xbox, Arctis Pro, Arctis Pro + GameDAC, Arctis Pro Wireless, Dell Performance AE2, Diablo III, Siberia 150, Siberia 350, Siberia [RAW] Prism, Siberia v2 Frost Blue, Siberia v3 Prism, The Sims 4
- Microphones: Alias, Alias Pro
- Speakers: Arena 7, Arena 9

## HyperX

### Tested on hardware

- Microphones: QuadCast 2

### Expected to work

- Keyboards: Alloy Elite 2, Alloy Elite RGB, Alloy FPS RGB, Alloy MKW100, Alloy Origins, Alloy Origins 60, Alloy Origins 65, Alloy Origins Core, Alloy Rise, Alloy Rise 75, Alloy Rise 75 Wireless, Eve 1800, Origins 2 65
- Mice: Pulsefire Core, Pulsefire Dart, Pulsefire FPS Pro, Pulsefire Fuse Wireless, Pulsefire Haste, Pulsefire Haste 2, Pulsefire Haste 2 Core Wireless, Pulsefire Haste 2 Mini Wireless, Pulsefire Haste 2 Pro, Pulsefire Haste 2 S Wireless, Pulsefire Haste 2 Wireless, Pulsefire Haste Wireless, Pulsefire Raid, Pulsefire Saga, Pulsefire Saga Pro, Pulsefire Surge
- Mouse pads: FURY Ultra, Pulsefire Mat RGB
- Headsets: Cloud Alpha 2 Wireless, Cloud Alpha S, Cloud Alpha Wireless, Cloud Flight 2, Cloud Flight S, Cloud Flight Wireless, Cloud II Core Wireless, Cloud II Wireless, Cloud II Wireless DTS, Cloud III, Cloud III (2026), Cloud III S Wireless, Cloud III Wireless, Cloud MIX Buds, Cloud Mix 2, Cloud Mix Buds 2, Cloud Stinger 2 Wireless, Cloud Stinger Core 7.1, Cloud Stinger Core Wireless, Cloud Stinger S, HyperX headset
- Microphones: DuoCast, QuadCast 2 S, QuadCast S, SoloCast

## Logitech

### Tested on hardware

- Mice: G502 HERO
- Wheels: G29

### Expected to work

- Keyboards: G105, G11, G110, G13, G15, G15 v2, G19, G213 Prodigy, G410, G413, G510, G512 SE, G512/G513, G515 LIGHTSPEED TKL, G515 Rapid TKL, G515 TKL, G610, G710+, G810, G815, G910 Orion Spark, G910 Orion Spectrum, G915, G915 TKL, G915 X, G915 X LIGHTSPEED
- Mice: G PRO, G PRO HERO, G Pro Wireless, G102/G203 LIGHTSYNC, G203, G300, G302, G303, G303 Shroud Edition, G304 X LIGHTSPEED, G305 X SUPERLIGHT, G400, G400s, G402, G403 HERO, G403 Prodigy, G403 Wireless, G5, G500, G500s, G502, G502 LIGHTSPEED, G502 Proteus Spectrum, G502 X, G502 X LIGHTSPEED, G502 X PLUS, G600, G700, G700s, G703, G703 HERO, G705, G9, G900, G903, G903 HERO, G9x, G9x MW3 Edition, M500s, MX518, PRO 2 LIGHTSPEED, PRO X 2 DEX, PRO X 2 SUPERSTRIKE, PRO X SUPERLIGHT, PRO X SUPERLIGHT 2, PRO X SUPERLIGHT 2c
- Headsets: ASTRO A20 X LIGHTSPEED, ASTRO A20 X USB, ASTRO A50 Gen 5, G PRO X, G PRO X 2, G PRO X 2 LIGHTSPEED, G PRO X 3 LIGHTSPEED, G PRO X Wireless, G325 LIGHTSPEED, G431, G432, G433, G522 LIGHTSPEED, G533, G535, G633, G635, G733, G930, G933, G935
- Wheels: Driving Force GT, G25, G27, G923
- Speakers: G560

### Detection only

- Mice: G100s, G3
- Headsets: G330, G35, G430

## Razer

### Expected to work

- Keyboards: Anansi, BlackWidow 2019, BlackWidow Chroma, BlackWidow Chroma Tournament Edition, BlackWidow Chroma V2, BlackWidow Elite, BlackWidow Essential, BlackWidow Lite, BlackWidow Overwatch, BlackWidow Stealth, BlackWidow Stealth Edition, BlackWidow Tournament Edition 2014, BlackWidow Ultimate 2012, BlackWidow Ultimate 2013, BlackWidow Ultimate 2016, BlackWidow V3, BlackWidow V3 Mini (Wired), BlackWidow V3 Mini (Wireless), BlackWidow V3 Pro (Wired), BlackWidow V3 Pro (Wireless), BlackWidow V3 TKL, BlackWidow V4, BlackWidow V4 75% (Wired), BlackWidow V4 75% Xbox 25th Anniversary, BlackWidow V4 Low Profile HyperSpeed (Wired), BlackWidow V4 Low Profile HyperSpeed (Wireless), BlackWidow V4 Low Profile TKL (Wired), BlackWidow V4 Low Profile TKL (Wireless), BlackWidow V4 Mini Hyperspeed, BlackWidow V4 Pro, BlackWidow V4 Pro 75% (Wired), BlackWidow V4 Pro 75% (Wireless), BlackWidow V4 TKL (Wired), BlackWidow V4 TKL (Wireless), BlackWidow V4 X, BlackWidow X Chroma, BlackWidow X Chroma Tournament Edition, BlackWidow X TKL, BlackWidow X Ultimate, Blade (2016), Blade (Late 2016), Blade 14 (2021), Blade 14 (2022), Blade 14 (2023), Blade 14 (2024), Blade 14 (2025), Blade 15 (2018 Advanced), Blade 15 (2018 Base), Blade 15 (2018 Mercury), Blade 15 (2019 Advanced), Blade 15 (2019 Base), Blade 15 (2019 Mercury), Blade 15 (2019 Studio), Blade 15 (2020 Advanced), Blade 15 (2020 Base), Blade 15 (2021 Advanced), Blade 15 (2021 Base), Blade 15 (2022), Blade 15 (2023), Blade 15 (Late 2020), Blade 15 (Late 2021 Advanced), Blade 16 (2023), Blade 16 (2024), Blade 16 (2025), Blade 16 (2026), Blade 17 (2022), Blade 17 Pro (Early 2021), Blade 18 (2023), Blade 18 (2024), Blade 18 (2025), Blade 18 (2026), Blade Advanced (Late 2019), Blade Pro (2014), Blade Pro (2016), Blade Pro (2017 FullHD), Blade Pro (2017), Blade Pro (2019), Blade Pro (Late 2019), Blade Pro 17 (2020), Blade Pro 17 (2021), Blade Stealth (2016), Blade Stealth (2017), Blade Stealth (2019), Blade Stealth (2020), Blade Stealth (Late 2016), Blade Stealth (Late 2017), Blade Stealth (Late 2019), Blade Stealth (Late 2020), Book 13 (2020), Cynosa Chroma, Cynosa Chroma Pro, Cynosa Chroma V2, Cynosa Lite, Cynosa Pro, DeathStalker (Essential), DeathStalker Chroma, DeathStalker Expert, DeathStalker Ultimate, DeathStalker V2, DeathStalker V2 Pro (Wired), DeathStalker V2 Pro (Wireless), DeathStalker V2 Pro TKL (Wired), DeathStalker V2 Pro TKL (Wireless), Huntsman, Huntsman Elite, Huntsman Essential, Huntsman Mini, Huntsman Mini (JP), Huntsman Mini Analog, Huntsman Signature Edition, Huntsman Tournament Edition, Huntsman V2, Huntsman V2 Analog, Huntsman V2 TKL, Huntsman V3 HE Magnetic Mini, Huntsman V3 HE Magnetic TKL 8KHz, Huntsman V3 Pro, Huntsman V3 Pro 8KHz, Huntsman V3 Pro Low-Profile TKL 8KHz, Huntsman V3 Pro Mini, Huntsman V3 Pro Mini 8KHz, Huntsman V3 Pro TKL 8KHz, Huntsman V3 Pro TKL White, Huntsman V3 TKL 8KHz, Huntsman V3 X TKL, Joro, Joro (Wireless), Nostromo, Orbweaver, Orbweaver Chroma, Ornata, Ornata Chroma, Ornata Chroma V2, Ornata V3, Ornata V3 Rev2, Ornata V3 TKL, Ornata V3 X, Ornata V3 X Rev2, Pokémon Pikachu Keyboard, Pro Type, Pro Type Ergo (Wired), Pro Type Ergo (Wireless), Pro Type Ultra (Wired), Pro Type Ultra (Wireless), Reclusa Mini 65% (Wired), Reclusa Mini 65% (Wireless), Reclusa X Mini 65%, Tartarus, Tartarus Chroma, Tartarus Pro, Tartarus V2, Tartarus V2 Pro, Turret Keyboard (Gears of War 5), Turret Keyboard (Wired)
- Mice: Abyssus 1800, Abyssus 2000, Abyssus 2014, Abyssus Elite D.Va Edition, Abyssus Essential, Abyssus Lite, Abyssus V2, Atheris, Basilisk, Basilisk Essential, Basilisk Mobile, Basilisk Ultimate (Wired), Basilisk Ultimate (Wireless), Basilisk V2, Basilisk V3, Basilisk V3 35K, Basilisk V3 Pro (Wired), Basilisk V3 Pro (Wireless), Basilisk V3 Pro 35K (Wired), Basilisk V3 Pro 35K (Wireless), Basilisk V3 Pro 35K Phantom Green (Wired), Basilisk V3 Pro 35K Phantom Green (Wireless), Basilisk V3 Pro 35K Xbox 25th Anniversary (Wired), Basilisk V3 Pro 35K Xbox 25th Anniversary (Wireless), Basilisk V3 X HyperSpeed, Basilisk V4 HyperSpeed (Wired), Basilisk V4 HyperSpeed (Wireless), Basilisk V4 Pro (Wired), Basilisk V4 Pro (Wireless), Basilisk X HyperSpeed, Boomslang 20th Anniversary Edition, Cobra, Cobra HyperSpeed (Wired), Cobra HyperSpeed (Wireless), Cobra Pro (Wired), Cobra Pro (Wireless), DeathAdder 1800, DeathAdder 2000, DeathAdder 2013, DeathAdder 3500, DeathAdder Chroma, DeathAdder Elite, DeathAdder Essential, DeathAdder Essential V2, DeathAdder Essential White Edition, DeathAdder V2, DeathAdder V2 Lite, DeathAdder V2 Mini, DeathAdder V2 Pro (Wired), DeathAdder V2 Pro (Wireless), DeathAdder V2 X HyperSpeed, DeathAdder V3, DeathAdder V3 HyperSpeed, DeathAdder V3 Pro, DeathAdder V4 HyperSpeed, DeathAdder V4 Pro, DeathAdder V4 Pro Carbon Fiber Edition (Wired), DeathAdder V4 Pro Carbon Fiber Edition (Wireless), Diamondback, HyperPolling Wireless Dongle, Imperator 2012, Jugan, Lancehead 2017 (Wired), Lancehead 2017 (Wireless), Lancehead 2019 (Wired), Lancehead 2019 (Wireless), Lancehead Tournament Edition, Mamba 2012 (Wired), Mamba 2012 (Wireless), Mamba 2015 (Wired), Mamba 2015 (Wireless), Mamba 2018 (Wired), Mamba 2018 (Wireless), Mamba Elite, Mamba Hyperflux (Wired), Mamba Tournament Edition, Naga, Naga 2012, Naga 2014, Naga Chroma, Naga Classic, Naga Epic, Naga Epic Chroma, Naga Epic Chroma (Dock), Naga Hex, Naga Hex (Red), Naga Hex V2, Naga Left Handed, Naga Pro (Wired), Naga Pro (Wireless), Naga Pro V2 (Wired), Naga Pro V2 (Wireless), Naga Pro V3 (Wired), Naga Pro V3 (Wireless), Naga Trinity, Naga V2 HyperSpeed, Naga X, Orochi, Orochi 2013, Orochi V2, Orochi V2 (2026), Orochi V2 (Bluetooth), Ouroboros, Pro Click, Pro Click Mini, Pro Click V2, Pro Click V2 Vertical Edition, Taipan, Turret Mouse (Gears of War 5), Turret Mouse for Xbox One, Viper, Viper 8kHz, Viper Mini, Viper Mini Signature Edition, Viper Ultimate (Wired), Viper Ultimate (Wireless), Viper V2 Pro, Viper V3 HyperSpeed, Viper V3 Pro, Viper V3 Pro SE (Wired), Viper V3 Pro SE (Wireless), Viper V4 HyperSpeed, Viper V4 Pro (Wired), Viper V4 Pro (Wireless)
- Mouse pads: Firefly, Firefly Hyperflux, Firefly V2, Firefly V2 Pro, Goliathus, Goliathus Chroma 3XL, Goliathus Extended, HyperFlux V2 Hard Edition, Strider Chroma
- Headsets: Barracuda, Barracuda (Wired), Barracuda Pro, Barracuda Pro (Wired), Barracuda Pro (Wireless), Barracuda V2 Pro (Wired), Barracuda V2 Pro (Wireless), Barracuda V2 X (Wired), Barracuda V2 X (Wireless), Barracuda X 2.4 (Macronix), Barracuda X 2022 (YS-Tech 2.4), Barracuda X Chroma, BlackShark V2 HyperSpeed (Wired), BlackShark V2 HyperSpeed (Wireless), BlackShark V2 Pro (Wireless), BlackShark V2 Pro 2.4, BlackShark V3 (Wired), BlackShark V3 (Wireless), BlackShark V3 Pro (Wired), BlackShark V3 Pro (Wireless), BlackShark V3 Pro for PlayStation (Wired), BlackShark V3 Pro for PlayStation (Wireless), BlackShark V3 Pro for Xbox (Wired), BlackShark V3 Pro for Xbox (Wireless), BlackShark V3 X (Wired), BlackShark V3 X (Wireless), BlackShark V3 X HyperSpeed for PlayStation (Wired), BlackShark V3 X HyperSpeed for PlayStation (Wireless), BlackShark V3 X HyperSpeed for Xbox (Wired), BlackShark V3 X HyperSpeed for Xbox (Wireless), BlackShark V3 for PlayStation, BlackShark V3 for Xbox (Wired), BlackShark V3 for Xbox (Wireless), Hammerhead V3 Chroma, Hammerhead V3 HyperSpeed, Hammerhead V3 X HyperSpeed, Hammerhead V3 X HyperSpeed Kuromi Edition, Hammerhead V3 X HyperSpeed for PlayStation, Hammerhead V3 X HyperSpeed for Xbox, Kraken 7.1, Kraken 7.1 Chroma, Kraken 7.1 V2, Kraken Kitty Black Edition V2, Kraken Kitty Edition, Kraken Kitty V2 Pro, Kraken Kitty V3, Kraken Kitty V3 BT, Kraken Kitty V3 Pro (Wired), Kraken Kitty V3 Pro (Wireless), Kraken Tournament Edition, Kraken Ultimate, Kraken V3, Kraken V3 HyperSense, Kraken V3 X, Kraken V4 (Wired), Kraken V4 (Wireless), Kraken V4 Pro (Wired), Kraken V4 Pro (Wireless), Kraken V4 X, Kraken V4 X Sensa HD Haptics, Kraken X USB, Nari (Wireless), Nari Essential (Wired), Nari Essential (Wireless), Nari Ultimate (Wireless), Tiamat 7.1 V2
- Microphones: Seiren Emote, Seiren V2 Pro, Seiren V2 X, Seiren V3 Chroma, Seiren V3 Chroma 32-Bit, Seiren V3 Mini, Seiren V3 Pro
- Speakers: Clio, Clio X, Leviathan V2, Leviathan V2 Pro, Leviathan V2 X, Mako, Mako X, Nommo Chroma, Nommo Pro, Nommo V2, Nommo V2 Pro, Nommo V2 X
- Light strips and accessories: Base Station Chroma, Base Station V2 Chroma, Base Station V3 Chroma, Charging Pad Chroma, Chroma Addressable RGB Controller, Chroma HDK, Chroma Mug Holder, Chroma PC Case Lighting Kit, Chroma Wireless ARGB Controller, Core, Core X, Hanbo Chroma, Handheld Dock Chroma, Laptop Cooling Pad, Laptop Stand Chroma, Laptop Stand Chroma V2, Lian Li O11 Dynamic, Monitor Stand Chroma, Mouse Bungee V3 Chroma, Mouse Dock Chroma, Mouse Dock Pro, Mouse Dock V2 Pro, Raptor 27, Raptor 27 (165 Hz), Thunderbolt 5 Dock Chroma, Tomahawk ATX, Tomahawk Gaming Desktop

### Detection only

- Keyboards: Arctosa, BlackWidow X, BlackWidow X Tournament Edition, BlackWidow X Ultimate SE, Blade 14 (2013), Cyclosa, Cynosa, Cynosa Pro (2014), DeathStalker Essential, DeathStalker Essential 2014, Edge Keyboard Dock, Lycosa, Marauder, ProType, Reclusa, Star Wars: The Old Republic Gaming Keyboard, TRON Gaming Keyboard, Tarantula, Turret Keyboard (Wireless)
- Mice: Abyssus 3500, Boomslang Collector's Edition, Copperhead, DeathAdder, DeathAdder 3.5G, DeathAdder 3.5G Black, DeathAdder Pro, DeathAdder TP, Diamondback (1600 DPI), Diamondback 3G, Diamondback Optical Mouse, Habu, Imperator (5600 DPI), Krait, Krait 2013, Lachesis (4000 DPI), Lachesis (5600 DPI), Mamba, Orochi 2011, Ouroboros (Wireless), Salmosa, Spectre, Star Wars: The Old Republic Gaming Mouse, TRON Gaming Mouse, Taipan 3500
- Headsets: Banshee, Barracuda X, BlackShark V2 Pro (Wired), Electra V2 USB, Hammerhead HyperSpeed 2.4, Hammerhead Pro HyperSpeed 2.4, Hammerhead USB-C ANC, Hammerhead V3, Kaira Pro 2.4, Kraken 7.1 Special Edition, Kraken ANC V2, Kraken USB, Kraken USB Crossfire, Kraken V3 Pro, Kraken V3 Pro (Wired), ManO'War (Wireless), ManO'War 7.1, Megalodon, Nari (Wired), Nari Ultimate (Wired), Star Wars: The Old Republic Gaming Headset, USB Audio, USB Audio Enhancer, USB Sound Card
- Microphones: Seiren, Seiren Elite, Seiren Emote (USB Audio), Seiren Mini, Seiren Pro, Seiren X
- Speakers: Audio Mixer
- Light strips and accessories: Core X V2, Thunderbolt 5 Dock

## Genesis

### Expected to work

- Keyboards: Thor 230, Thor 300 RGB, Thor 303 TKL, Thor 404 TKL
- Mice: Xenon 200, Xenon 770, Zircon 500, Zircon 500 G2, Zircon 660, Zircon 660 Pro, Zircon 880 Pro 8K, Zircon XIII

### Detection only

- Keyboards: Thor 210 RGB, Thor 230 Lite, Thor 300, Thor 303, Thor 404, Thor 660
- Mice: Krypton 510, Xenon 220 G2
- Headsets: HX88, Neon 764 Black, Neon 764 White, Neon XV, Toron 706
- Microphones: Radium 250, Radium 350D, Radium 600 G2

## Dark Project

### Expected to work

- Keyboards: ALU104, ALU104 (2.4 GHz), ALU104 Fuji V2 ISO, ALU104 Fuji V2 Wireless ISO, ALU104 ISO (2.4 GHz), ALU104 V2, ALU104 Wireless, ALU68A Relic, ALU68A Relic ISO, ALU68A Zenith, ALU68A Zenith (2.4 GHz), ALU68A Zenith ISO, ALU68A Zenith ISO (2.4 GHz), ALU68A Zenith Wireless, ALU68A Zenith Wireless ISO, ALU85A, ALU85A (2.4 GHz), ALU87 HE, ALU87 HE ISO, ALU87A, ALU87A Onionite V2 (2.4 GHz), ALU87A Onionite V2 Wireless, ALU87A Onionite Wireless, ALU87A Onionite Wireless (2.4 GHz), DP One 87, DP One 87 ISO, KD3B, KD68B / KD83A / KD87A / KD104A, KD83A BFG Edition, KD87A BFG Edition, KD98A, KD98A Sunset, Terra Nostra V2, Terra Nova / Nostra, Terra Praesentis
- Mice: ME4 Wireless, Nexus, Nexus Ultra, Novus, Novus Onionite

### Detection only

- Keyboards: ALU87B Gamma, Terra Nostra, Terra Nova
- Mice: ME4 One Wired

## Nubi

### Expected to work

- Keyboards: NK68 CNC, NK68 HE, NK68 HE ISO, NK68 Pro, NK68 Pro (2.4 GHz), NK68 Pro ISO, NK68 Pro ISO (2.4 GHz), NK84, NK84 HE, NK84 HE ISO, NK84 ISO, NK87, NK87 HE

## Corsair

### Expected to work

- Keyboards: CLIPPER PRO MINI 60, K100 AIR Wireless, K100 RGB, K55 CORE RGB, K55 CORE RGB TKL, K55 RGB, K55 RGB PRO, K55 RGB PRO XT, K57 RGB Wireless, K60 PRO TKL RGB, K60 RGB PRO, K60 RGB PRO Low Profile, K60 RGB PRO SE, K63, K63 Wireless, K65 LUX RGB, K65 PLUS Wireless, K65 PRO MINI, K65 RGB, K65 RGB MINI, K65 RGB RAPIDFIRE, K68, K68 RGB, K70 CORE RGB, K70 CORE RGB TKL, K70 CORE RGB TKL Wireless, K70 LUX, K70 LUX RGB, K70 MAX, K70 PRO MINI Wireless, K70 PRO TKL, K70 RAPIDFIRE, K70 RGB, K70 RGB MK.2, K70 RGB MK.2 Low Profile, K70 RGB MK.2 SE, K70 RGB PRO, K70 RGB PRO Optical, K70 RGB RAPIDFIRE, K70 RGB TKL, K70 RGB TKL CHAMPION SERIES, K95 RGB, K95 RGB PLATINUM, K95 RGB PLATINUM SE, K95 RGB PLATINUM XT, MAKR 75, STRAFE, STRAFE RGB, STRAFE RGB MK.2, VANGUARD 96, VANGUARD 96 Wireless, VANGUARD 99 AIR, VANGUARD PRO 96
- Mice: DARK CORE RGB PRO, DARK CORE RGB PRO SE, DARK CORE RGB SE, DARKSTAR Wireless, GLAIVE RGB, GLAIVE RGB PRO, HARPOON RGB, HARPOON RGB PRO, HARPOON RGB Wireless, HARPOON V2 Wireless, IRONCLAW RGB, IRONCLAW RGB Wireless, IRONCLAW SE Wireless, KATAR, KATAR PRO, KATAR PRO V2 / ELITE Wireless, KATAR PRO Wireless, KATAR PRO XT, M55, M55 RGB PRO, M65 PRO RGB, M65 RGB, M65 RGB ELITE, M65 RGB ULTRA, M65 RGB ULTRA Wireless, M75, M75 AIR, M75 Wireless, NIGHTSABRE Wireless, NIGHTSWORD RGB, NIGHTSWORD V2 Wireless, SABRE PRO CHAMPION SERIES, SABRE RGB, SABRE RGB PRO, SABRE RGB PRO Wireless, SABRE V2 PRO Wireless, SABRE V2 PRO Wireless CF, SABRE V2 PRO Wireless CF Receiver, SABRE V2 PRO Wireless MG, SABRE V2 PRO Wireless MG Receiver, SABRE V2 PRO Wireless Receiver, SABRE V3 PRO Wireless, SCIMITAR ELITE RGB, SCIMITAR ELITE Wireless, SCIMITAR ELITE Wireless SE, SCIMITAR PRO RGB, SCIMITAR RGB, SCIMITAR RGB ELITE, SLIPSTREAM, SLIPSTREAM V2, SLIPSTREAM V2 (SABRE V3 PRO)
- Mouse pads: MM700 RGB, MM700 RGB 3XL, MM800 RGB POLARIS
- Headsets: HS55 Wireless, HS70 PRO Wireless, HS70 Wireless, HS80 MAX Wireless, HS80 RGB USB, HS80 RGB Wireless, VIRTUOSO MAX Wireless, VIRTUOSO RGB Wireless, VIRTUOSO RGB Wireless SE, VIRTUOSO RGB Wireless XT, VOID, VOID ELITE RGB Wireless, VOID PRO RGB USB, VOID PRO RGB Wireless, VOID Wireless V2
- Light strips and accessories: Commander PRO, LS100, LT100, Lighting Node CORE, Lighting Node PRO, Obsidian 1000D, SPEC OMEGA RGB, ST100 RGB, iCUE LINK LCD, iCUE LINK System Hub, iCUE LINK XD5 LCD

## Wooting

### Expected to work

- Keyboards: 60HE, 60HE (ARM), 60HE v2, 60HE+, 80HE, 80HE+, One, One (firmware 1.x), Two, Two (firmware 1.x), Two HE, Two HE (ARM), Two Lekker Edition, UwU, UwU RGB

## QMK, VIA and Vial

### Expected to work

- Keyboards: VIA, Vial

## ROCCAT and Turtle Beach

### Expected to work

- Keyboards: ROCCAT Horde AIMO, ROCCAT Magma, ROCCAT Magma Mini, ROCCAT Pyro, ROCCAT Ryos MK, ROCCAT Ryos MK FX, ROCCAT Ryos MK Glow, ROCCAT Ryos MK Pro, ROCCAT Ryos TKL, ROCCAT Ryos TKL Pro, ROCCAT Vulcan 100 AIMO, ROCCAT Vulcan 120 AIMO, ROCCAT Vulcan II, ROCCAT Vulcan II Max, ROCCAT Vulcan II Mini, ROCCAT Vulcan Pro, ROCCAT Vulcan TKL, ROCCAT Vulcan TKL Pro, Turtle Beach Vulcan II, Turtle Beach Vulcan II TKL, Turtle Beach Vulcan II TKL Pro
- Mice: ROCCAT Burst Core, ROCCAT Burst Pro, ROCCAT Burst Pro Air, ROCCAT Kain 100 AIMO, ROCCAT Kain 120 AIMO, ROCCAT Kain 200 AIMO, ROCCAT Kone AIMO, ROCCAT Kone AIMO Remastered, ROCCAT Kone EMP, ROCCAT Kone Pro, ROCCAT Kone Pro Air, ROCCAT Kone Pure Ultra, ROCCAT Kone XP, ROCCAT Kone XP Air, ROCCAT Kova, ROCCAT Kova AIMO, ROCCAT Nyth, ROCCAT Savu, ROCCAT Tyon
- Mouse pads: ROCCAT Kone XP Air Dock, ROCCAT Sense AIMO, ROCCAT Sense AIMO XXL
- Headsets: ROCCAT Elo 7.1 Air, ROCCAT Elo 7.1 USB, ROCCAT Syn Pro Air, Turtle Beach Stealth 600 Gen 3
- Microphones: ROCCAT Torch

### Detection only

- Keyboards: ROCCAT Horde, ROCCAT Vulcan 80, ROCCAT Vulcan II Mini Air, Turtle Beach Command Series KP7
- Mice: ROCCAT Kiro, ROCCAT Kone Air, ROCCAT Kone Pure Owl-Eye, ROCCAT Kone Pure SE, ROCCAT Kone Pure SEL, ROCCAT Leadr, ROCCAT Pure Air, ROCCAT Pure SEL
- Headsets: ROCCAT Khan AIMO, ROCCAT Syn Max Air

## Endorfy and SPC Gear

### Expected to work

- Keyboards: Endorfy Celeris 1800, Endorfy Omnis, Endorfy TKL, Endorfy Thock V2 75%, Endorfy Thock V2 75% Wireless, Endorfy Thock V2 Compact, Endorfy Thock V2 Compact Wireless, Endorfy Thock V2 TKL Wireless, Endorfy Thock V2 Wireless, SPC Gear GK630K, SPC Gear GK650K
- Mice: Endorfy LIV Plus Wireless, Endorfy LIV Wireless, Endorfy LIX Plus Wireless, Endorfy Wireless, SPC Gear LIX Plus Wireless
- Headsets: Endorfy VIRO Wireless

### Detection only

- Keyboards: Endorfy Thock TKL, Endorfy Thock V2, SPC Gear GK650K Omnis
- Mice: Endorfy LIV
- Headsets: Endorfy VIRO Infra

## Cooler Master

### Expected to work

- Keyboards: CK530, CK530 V2, CK550 / CK552, CK550 V2, CK720, CK721, MK730, MK750, MK850, MasterKeys Pro L, MasterKeys Pro L White, MasterKeys Pro S, SK620 Black, SK620 White, SK622 Black, SK622 White, SK630, SK650, SK652, SK653
- Mice: MM530, MM711, MM712, MM720, MM730
- Mouse pads: MP750 Large, MP750 Medium, MP750 XL
- Graphics cards: AMD Radeon RX 6000, AMD Radeon RX 6900
- Light strips and accessories: ARGB Gen 2 A1, ARGB Gen 2 A1 Mini, ARGB Gen 2 A1 V2, ARGB LED Controller, GD160 ARGB, GM27-FQS ARGB, GM34-CWQ ARGB, RGB LED Controller, Small ARGB LED Controller

### Detection only

- Keyboards: CK351, CK570 V2, CK721 Line, MK721, MK770, SK631 Black, SK631 White, SK651 Black, SK651 White
- Mice: MM531

## MSI

### Expected to work

- Keyboards: Vigor GK30
- Motherboards: B840M GAMING WIFI6E (MS-7E76), B850 GAMING PLUS WIFI (MS-7E56), B850 GAMING PLUS WIFI PZ (MS-7E75), B850 GAMING PLUS WIFI6E (MS-7E80), B850M GAMING PLUS WIFI (MS-7E66), B850M GAMING PLUS WIFI6E (MS-7E81), B850M GAMING WIFI (MS-7E82), B850MPOWER (MS-7E83), MAG B850 TOMAHAWK MAX WIFI (MS-7E62), MAG B850 TOMAHAWK WIFI (MS-7E53), MAG B850M MORTAR WIFI (MS-7E61), MAG X870 TOMAHAWK WIFI (MS-7E51), MAG X870E GAMING MAX WIFI (MS-7E86), MAG X870E TOMAHAWK MAX WIFI PZ (MS-7E84), MAG X870E TOMAHAWK WIFI (MS-7E59), MAG Z890 TOMAHAWK WIFI (MS-7E32), MEG Z890 UNIFY-X (MS-7E20), MPG B850 EDGE TI WIFI (MS-7E62), MPG B850I EDGE TI WIFI (MS-7E79), MPG X870E CARBON WIFI (MS-7E49), MPG X870E EDGE TI WIFI (MS-7E59), MPG X870I EDGE TI EVO WIFI (MS-7E50), PRO B850-P WIFI (MS-7E56), PRO B850-S WIFI6E (MS-7E80), PRO B850M-A WIFI (MS-7E66), PRO B850M-A WIFI PZ (MS-7E78), PRO B850M-P WIFI (MS-7E71), PRO B850M-VC WIFI6E (MS-7E71), PRO X870-P WIFI (MS-7E47), PRO X870E-P WIFI (MS-7E70), PRO X870E-S EVO WIFI (MS-7E86), PRO Z890-P WIFI (MS-7E34), X870 GAMING PLUS WIFI (MS-7E47), X870E GAMING PLUS WIFI (MS-7E70), Z890 GAMING PLUS WIFI (MS-7E34)
- Graphics cards: GeForce GTX 1070 Gaming X, GeForce GTX 1660 Gaming X, GeForce GTX 1660 SUPER Gaming, GeForce GTX 1660 SUPER Gaming X, GeForce GTX 1660 Ti Gaming, GeForce GTX 1660 Ti Gaming X, GeForce RTX 2060 Gaming Z, GeForce RTX 2060 SUPER ARMOR OC, GeForce RTX 2060 SUPER Gaming X, GeForce RTX 2070 ARMOR, GeForce RTX 2070 ARMOR OC, GeForce RTX 2070 Gaming, GeForce RTX 2070 Gaming Z, GeForce RTX 2070 SUPER ARMOR OC, GeForce RTX 2070 SUPER Gaming, GeForce RTX 2070 SUPER Gaming Trio, GeForce RTX 2070 SUPER Gaming X, GeForce RTX 2070 SUPER Gaming X Trio, GeForce RTX 2070 SUPER Gaming Z Trio, GeForce RTX 2080 Duke OC, GeForce RTX 2080 Gaming Trio, GeForce RTX 2080 Gaming X Trio, GeForce RTX 2080 SUPER Gaming X Trio, GeForce RTX 2080 Sea Hawk EK X, GeForce RTX 2080 Ti Gaming X Trio, GeForce RTX 2080 Ti Gaming Z Trio, GeForce RTX 2080 Ti Sea Hawk EK X, GeForce RTX 3050 Gaming X, GeForce RTX 3060 Gaming X, GeForce RTX 3060 Gaming X (GA104), GeForce RTX 3060 Gaming X LHR, GeForce RTX 3060 Gaming X Trio, GeForce RTX 3060 Gaming X Trio LHR, GeForce RTX 3060 Gaming Z Trio, GeForce RTX 3060 Ti Gaming X, GeForce RTX 3060 Ti Gaming X LHR, GeForce RTX 3060 Ti Gaming X Trio, GeForce RTX 3060 Ti Gaming X Trio LHR, GeForce RTX 3060 Ti SUPER 3X OC, GeForce RTX 3070 Gaming Trio, GeForce RTX 3070 Gaming Trio Plus, GeForce RTX 3070 Gaming X Trio, GeForce RTX 3070 Suprim, GeForce RTX 3070 Suprim LHR, GeForce RTX 3070 Suprim X, GeForce RTX 3070 Suprim X GODZILLA LHR, GeForce RTX 3070 Suprim X LHR, GeForce RTX 3070 Ti Gaming X Trio, GeForce RTX 3070 Ti Suprim X, GeForce RTX 3080 12GB Gaming Z Trio LHR, GeForce RTX 3080 12GB Suprim X LHR, GeForce RTX 3080 Gaming X Trio, GeForce RTX 3080 Gaming Z Trio, GeForce RTX 3080 Gaming Z Trio LHR, GeForce RTX 3080 Suprim X, GeForce RTX 3080 Suprim X LHR, GeForce RTX 3080 Ti Gaming X Trio, GeForce RTX 3080 Ti Suprim X, GeForce RTX 3090 Gaming X Trio, GeForce RTX 3090 Suprim, GeForce RTX 3090 Suprim X, GeForce RTX 3090 Ti Gaming X Trio, GeForce RTX 3090 Ti Suprim X, GeForce RTX 4060 Gaming X, GeForce RTX 4060 Gaming X NV Edition, GeForce RTX 4060 Ti 16GB Gaming X, GeForce RTX 4060 Ti 16GB Gaming X Slim White, GeForce RTX 4060 Ti Gaming X, GeForce RTX 4070 Gaming X Slim, GeForce RTX 4070 Gaming X Slim White, GeForce RTX 4070 Gaming X Trio, GeForce RTX 4070 SUPER Gaming X Slim, GeForce RTX 4070 SUPER Gaming X Slim MLG, GeForce RTX 4070 SUPER Gaming X Slim White, GeForce RTX 4070 Ti Gaming X Slim White, GeForce RTX 4070 Ti Gaming X Trio, GeForce RTX 4070 Ti Gaming X Trio White, GeForce RTX 4070 Ti SUPER Gaming Slim, GeForce RTX 4070 Ti SUPER Gaming White X Slim, GeForce RTX 4070 Ti SUPER Gaming X Slim, GeForce RTX 4070 Ti SUPER Gaming X Trio White, GeForce RTX 4070 Ti Suprim X Trio, GeForce RTX 4080 Gaming X Slim White, GeForce RTX 4080 Gaming X Trio, GeForce RTX 4080 Gaming X Trio White, GeForce RTX 4080 SUPER Gaming X Slim, GeForce RTX 4080 SUPER Gaming X Slim White, GeForce RTX 4080 SUPER Gaming X Trio, GeForce RTX 4080 SUPER Suprim X, GeForce RTX 4080 Suprim X, GeForce RTX 4090 Gaming X Slim, GeForce RTX 4090 Gaming X Trio, GeForce RTX 4090 Suprim Liquid X, GeForce RTX 4090 Suprim X, GeForce RTX 4090 Suprim X Classic, GeForce RTX 5060 8G Gaming Trio OC, GeForce RTX 5060 Ti 16G Gaming Trio OC, GeForce RTX 5060 Ti Gaming OC, GeForce RTX 5070 Gaming Trio, GeForce RTX 5070 Ti Gaming Trio OC Plus, GeForce RTX 5070 Ti VANGUARD SOC, GeForce RTX 5080 Gaming Trio OC, GeForce RTX 5080 SUPRIM LIQUID SOC, GeForce RTX 5080 SUPRIM SOC, GeForce RTX 5080 VANGUARD OC SOC, GeForce RTX 5090 Gaming Trio OC, GeForce RTX 5090 SUPRIM LIQUID SOC, GeForce RTX 5090 SUPRIM SOC, GeForce RTX 5090 VANGUARD SOC, Radeon RX 5600 XT Gaming X, Radeon RX 6600 XT Gaming X, Radeon RX 6650 XT Gaming X, Radeon RX 6700 XT Gaming X, Radeon RX 6750 XT Gaming X Trio, Radeon RX 6800 Gaming X Trio, Radeon RX 6800 Gaming Z Trio v1, Radeon RX 6800 XT Gaming X Trio, Radeon RX 6800 XT Gaming Z Trio, Radeon RX 6900 XT Gaming X Trio, Radeon RX 6900 XT Gaming Z Trio, Radeon RX 6950 XT Gaming X Trio, Radeon RX 7900 XT Gaming Trio Classic, Radeon RX 7900 XTX Gaming X Trio
- Light strips and accessories: Gaming Monitor
- Mystic Light board IDs: MS-1720 (1462:1720), MS-7B12 (1462:7B12), MS-7B16 (1462:7B16), MS-7B17 (1462:7B17), MS-7B18 (1462:7B18), MS-7B50 (1462:7B50), MS-7B85 (1462:7B85), MS-7B92 (1462:7B92), MS-7B93 (1462:7B93), MS-7C02 (1462:7C02), MS-7C34 (1462:7C34), MS-7C35 (1462:7C35), MS-7C36 (1462:7C36), MS-7C37 (1462:7C37), MS-7C56 (1462:7C56), MS-7C59 (1462:7C59), MS-7C60 (1462:7C60), MS-7C67 (1462:7C67), MS-7C71 (1462:7C71), MS-7C73 (1462:7C73), MS-7C75 (1462:7C75), MS-7C76 (1462:7C76), MS-7C77 (1462:7C77), MS-7C79 (1462:7C79), MS-7C80 (1462:7C80), MS-7C81 (1462:7C81), MS-7C82 (1462:7C82), MS-7C83 (1462:7C83), MS-7C84 (1462:7C84), MS-7C86 (1462:7C86), MS-7C87 (1462:7C87), MS-7C90 (1462:7C90), MS-7C91 (1462:7C91), MS-7C92 (1462:7C92), MS-7C94 (1462:7C94), MS-7C95 (1462:7C95), MS-7C98 (1462:7C98), MS-7D03 (1462:7D03), MS-7D04 (1462:7D04), MS-7D06 (1462:7D06), MS-7D07 (1462:7D07), MS-7D08 (1462:7D08), MS-7D09 (1462:7D09), MS-7D13 (1462:7D13), MS-7D14 (1462:7D14), MS-7D15 (1462:7D15), MS-7D17 (1462:7D17), MS-7D18 (1462:7D18), MS-7D19 (1462:7D19), MS-7D20 (1462:7D20), MS-7D25 (1462:7D25), MS-7D27 (1462:7D27), MS-7D28 (1462:7D28), MS-7D29 (1462:7D29), MS-7D30 (1462:7D30), MS-7D31 (1462:7D31), MS-7D32 (1462:7D32), MS-7D33 (1462:7D33), MS-7D36 (1462:7D36), MS-7D37 (1462:7D37), MS-7D38 (1462:7D38), MS-7D40 (1462:7D40), MS-7D41 (1462:7D41), MS-7D42 (1462:7D42), MS-7D43 (1462:7D43), MS-7D46 (1462:7D46), MS-7D50 (1462:7D50), MS-7D51 (1462:7D51), MS-7D52 (1462:7D52), MS-7D53 (1462:7D53), MS-7D54 (1462:7D54), MS-7D59 (1462:7D59), MS-7D67 (1462:7D67), MS-7D69 (1462:7D69), MS-7D70 (1462:7D70), MS-7D73 (1462:7D73), MS-7D74 (1462:7D74), MS-7D75 (1462:7D75), MS-7D76 (1462:7D76), MS-7D77 (1462:7D77), MS-7D78 (1462:7D78), MS-7D86 (1462:7D86), MS-7D88 (1462:7D88), MS-7D89 (1462:7D89), MS-7D90 (1462:7D90), MS-7D91 (1462:7D91), MS-7D93 (1462:7D93), MS-7D96 (1462:7D96), MS-7D97 (1462:7D97), MS-7D98 (1462:7D98), MS-7D99 (1462:7D99), MS-7E01 (1462:7E01), MS-7E03 (1462:7E03), MS-7E06 (1462:7E06), MS-7E07 (1462:7E07), MS-7E09 (1462:7E09), MS-7E10 (1462:7E10), MS-7E20 (1462:7E20), MS-7E30 (1462:7E30), MS-7E32 (1462:7E32), MS-7E34 (1462:7E34), MS-7E59 (1462:7E59), MS-7E66 (1462:7E66), MS-7E70 (1462:7E70), MS-7E76 (1462:7E76), MS-7E80 (1462:7E80), MS-7E81 (1462:7E81), MS-7E86 (1462:7E86), MS-B926 (1462:B926), MS-7E12 (0DB0:0076), MS-7E16 (0DB0:0076), MS-7E24 (0DB0:0076), MS-7E26 (0DB0:0076), MS-7E27 (0DB0:0076), MS-7E28 (0DB0:0076), MS-7E30 (0DB0:0076)

Search for the MS- code on your board or its USB ID. Several boards can share a controller. Board IDs are excluded from the model totals. See the exact model checks for [native 761](docs/msi-761.md) and [OpenRGB](docs/review-msi.md).

## Lamzu, Pulsar, Endgame Gear, Glorious, VXE and Zaopin

### Expected to work

- Mice: Endgame Gear OP1 8K, Endgame Gear OP1 8K Purple Frost, Endgame Gear OP1 8K v2, Endgame Gear OP1w 4K, Endgame Gear OP1w 4K v2, Endgame Gear OP1w 4K, XM2w 4K, Endgame Gear OP1we, Endgame Gear XM2 8K, Endgame Gear XM2 8K v2, Endgame Gear XM2w 4K, Endgame Gear XM2w 4K v2, Endgame Gear XM2we, Glorious Model D, Glorious Model D 2 Pro, Glorious Model D 2 Pro 4K/8K, Glorious Model D Wireless, Glorious Model D- Wireless, Glorious Model O 2 Pro, Glorious Model O 2 Pro 4K/8K, Glorious Model O Eternal, Glorious Model O Pro, Glorious Model O Wireless, Glorious Model O, O-, Glorious Model O- Wireless, Glorious Series 2 Pro, Glorious Series One Pro, Lamzu Atlantis, Lamzu Atlantis Mini, Lamzu Atlantis OG Champion, Lamzu Atlantis, Maya, Thorn, Paro, Lamzu Aurora 1K, Lamzu Aurora 8K, Lamzu Inca 8K, Lamzu Inca V2, Lamzu LX11, Lamzu Maya, Lamzu Maya M, Lamzu Maya M, Thorn V2, Lamzu Maya X, Lamzu Maya X V2, Lamzu Mini, Lamzu Orcus, Lamzu Orcus V2, Lamzu Paro Aurora, Lamzu Tachi, Lamzu Tachi Lite, Lamzu Thorn, Lamzu Thorn V2, Pulsar 8K, Pulsar Feinmann F01, Pulsar Feinmann F01 Noctua, Pulsar LED 8K, Pulsar Link 2, Pulsar Link 8K, Pulsar Pro, Pulsar TenZ, Pulsar V3 1K, Pulsar V3 8K, Pulsar X2 CrazyLight, Pulsar X2 CrazyLight Mini, Pulsar X2 V3, Pulsar X2 V3 eS, Pulsar X2 Wired, Pulsar X2 Wireless, Pulsar X2, X2V2, X2H, X2A, Xlite, Pulsar X2A V3, Pulsar X2A Wired, Pulsar X2H Wired, Pulsar X2N CrazyLight, Pulsar X3, Pulsar X3 LHD, Pulsar X3 LHD CrazyLight, Pulsar Xlite V4, Pulsar Xlite Wired, Pulsar ZywOo The Chosen X, VXE R1, R1 Pro, R1 Pro Max, Zaopin Z1 Pro Max, Z2

### Detection only

- Mice: Endgame Gear EL1, Endgame Gear OP1, Endgame Gear OP1 RGB, Endgame Gear XM1r

## Network lighting

### Expected to work

- Light strips and accessories: E1.31 (sACN), Govee LAN, Nanoleaf Light Panels, Canvas, Shapes, Elements, Lines, Philips Hue Entertainment, WLED

## ASUS

### Expected to work

- Keyboards: TX75 Analog Gaming Keyboard, TX75 Core Gaming Keyboard, TX98, ProArt Keyboard KD300, ROG Azoth, ROG Azoth 96 HE, ROG Azoth Extreme, ROG Azoth Extreme Edition 20, ROG Azoth Extreme Special Edition, ROG Azoth II, ROG Azoth X, ROG Claymore, ROG Claymore II, ROG Falcata, ROG Falchion, ROG Falchion Ace, ROG Falchion Ace 75 HE, ROG Falchion Ace HE Wireless, ROG Falchion Ace HFX, ROG Falchion Ace HFX ZywOo Edition, ROG Falchion Ace TKL HE Wireless, ROG Falchion RX Low Profile, ROG Strix Flare, ROG Strix Flare Call of Duty Edition, ROG Strix Flare II, ROG Strix Flare II Animate, ROG Strix Flare PNK LTD, ROG Strix Morph 96 Wireless, ROG Strix Morph 96 Wireless PBZ, ROG Strix Morph 96 X Wireless, ROG Strix Scope, ROG Strix Scope II, ROG Strix Scope II 96 RX Wireless, ROG Strix Scope II 96 Wireless, ROG Strix Scope II RX, ROG Strix Scope NX Wireless Deluxe, ROG Strix Scope RX, ROG Strix Scope RX EVA Edition, ROG Strix Scope RX EVA-02 Edition, ROG Strix Scope RX TKL Wireless Deluxe, ROG Strix Scope TKL, ROG Strix Scope TKL PNK LTD, Sagaris GK1100, TUF Gaming K1, TUF Gaming K3, TUF Gaming K3 Gen II, TUF Gaming K3 Gen II Miku Edition, TUF Gaming K4 Magnetic, TUF Gaming K4 Mechanical / Deluxe, TUF Gaming K5, TUF Gaming K7
- Mice: Mouse MD200, ProArt Mouse MD301, ROG Chakram, ROG Chakram Core, ROG Chakram II, ROG Chakram X, ROG Gladius II, ROG Gladius II Core, ROG Gladius II Origin, ROG Gladius II Origin COD, ROG Gladius II Origin PNK LTD, ROG Gladius II Wireless, ROG Gladius II Wireless / Strix Impact II GUNDAM, ROG Gladius III, ROG Gladius III Core, ROG Gladius III Wireless, ROG Gladius III Wireless AimPoint, ROG Gladius III Wireless AimPoint EVA-02 Edition, ROG Gladius IV Ace, ROG Gladius IV Ace Max, ROG Harpe Ace Aim Lab Edition, ROG Harpe Ace Extreme, ROG Harpe Ace Mini, ROG Harpe II Ace, ROG Harpe II Ace Mini, ROG Harpe II Ace Mini Demon1 Edition, ROG Harpe II Ace PBZ, ROG Harpe II Extreme Edition 20, ROG Harpe Mini Core, ROG Keris, ROG Keris II Ace, ROG Keris II Origin, ROG Keris II Origin KJP, ROG Keris Wireless, ROG Keris Wireless AimPoint, ROG Keris Wireless EVA Edition, ROG Pugio, ROG Pugio II, ROG Spatha, ROG Spatha X, ROG Spatha X 65K, ROG Strix Carry, ROG Strix Evolve, ROG Strix Impact, ROG Strix Impact II, ROG Strix Impact II Electro Punk, ROG Strix Impact II Moonlight White, ROG Strix Impact II Wireless, ROG Strix Impact III, ROG Strix Impact III Wireless, TUF Gaming M3, TUF Gaming M3 Gen II, TUF Gaming M4 Air, TUF Gaming M4 Wireless, TUF Gaming M5, TUF Gaming Mini Miku Edition, TX Gaming Mouse, TX Gaming Mouse Mini
- Headsets: ROG Cetra Open Wireless, ROG Cetra RGB, ROG Cetra True Wireless II OLED, ROG Cetra True Wireless SpeedNova, ROG Clavis, ROG Delta II, ROG Delta II KJP, ROG Delta II PBZ, ROG Delta II X, ROG Delta S, ROG Pelta, ROG Pelta Core, ROG Strix Go 2.4, ROG Strix Go 2.4 Electro Punk
- Speakers: ROG Gjallar

### Detection only

- Mice: ROG GX860 Buzzard
- Headsets: ROG Cetra True Wireless II OLED Case, ROG Kithara

Also covers ASUS graphics cards, USB Aura motherboards, coolers, stands and monitors supported by OpenRGB 1.1.

## GIGABYTE

### Tested on hardware

- Motherboards: B550 AORUS ELITE V2
- Graphics cards: GeForce RTX 3060 Ti

### Expected to work

- Keyboards: AORUS 15BKF, AORUS 15BKF Backlight, AORUS 17X, AORUS 17X Backlight, AORUS K9 Optical
- Mice: AORUS M2
- Light strips and accessories: AORUS ATC800, AORUS C300 GLASS, AORUS WATERFORCE X II 360

Also covers GIGABYTE and AORUS motherboards and graphics cards supported by OpenRGB 1.1.

## Gainward and Palit

The driver reports temperature and power for these brands’ NVIDIA graphics cards. Lighting requires a model supported by OpenRGB 1.1.
