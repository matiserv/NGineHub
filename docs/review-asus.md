# AsuNGine on Windows

AsuNGine reads and changes settings for ASUS, ROG, and TUF Gaming mice, keyboards, and headsets. It controls lighting for components and accessories via a private OpenRGB session.

Tests used simulated devices. We have no results from physical peripherals.

## Peripherals

See [the catalogue](../checked.md#asus) for names and USB-specific ratings. The settings below refer to the current mouse or keyboard profile. Audio settings normally last until the device loses power.

See the model names and USB IDs in the catalogs for [mice](../integrations/asus/src/catalog/mice.rs), [keyboards](../integrations/asus/src/catalog/keyboards.rs), and [headsets](../integrations/asus/src/catalog/headsets.rs). All communicate similarly, as described in [link.rs](../integrations/asus/src/protocols/link.rs).

### Mice

Depending on the model, you can set DPI levels and their colors, a separate vertical axis, number of levels, polling rate, lift-off distance, debounce, angle snapping, lighting, buttons, sleep, and battery warning. The panel also switches profiles.

### Keyboards

- Models described on the ASUS page provide the entire effect. The second color and background remain unchanged.
- Models known only from G-Helper provide only the effect number. The color, brightness, and speed have an indicator in the panel that the keyboard does not report them.
- You can only change keys in mechanical models from the ASUS page.
- Actuation point, Rapid Trigger, and dead zones are available for Falchion Ace 75 HE, Falcata, and TX75 Analog. For other magnetic keyboards, we do not know safe ranges.
- Polling rate is only available for Azoth Extreme, and screen brightness for the Azoth family with OLED screens.

### ROG Omni Receiver

The receiver `0B05:1ACE` handles both a mouse and a keyboard simultaneously, so the app displays two panels. The model name is taken from the list of paired devices upon the first read.

- If one device is paired, the second panel indicates nothing is paired with it. This cannot be known without communicating with the receiver.
- Two mice on one receiver cannot be distinguished by model, so the app does not change any.
- The 8K receiver `0B05:1AD0` uses the same list. The ASUS page supports it with the same code, but no captured traffic confirms this.
- OpenRGB 1.1 does not know the Omni receiver. Lighting can only be set in the device panel.

### Headsets

Delta II and Pelta are the first generation, and Delta II X, Pelta Core, Cetra, and Gjallar are the second. The same command sets a delay in one and clears settings in the other. The hub identifies the generation by exact USB ID without probing.

No source provides a persistent write command, so the panel assumes settings last only until power is disconnected.

## Saving settings

The app reads settings, sends differences, reads them again, and commits once after verifying the readback. If something changes in the meantime or a different model is behind the receiver, nothing is sent.

The list of possible commands is contained in [command.rs](../integrations/asus/src/protocols/command.rs). It does not include setting clearing, calibration, pairing, restart, or firmware updates. Tests check these for all values. The app does not open or display numbers marked as undefined by ASUS, including bootloaders.

## Where sources differ

| Issue | What we do |
| --- | --- |
| DPI converter in Gladius II, Strix Impact II, Strix Impact II Wireless, Chakram X, and TUF M4 Air | we do not show DPI |
| Polling rate in ROG Pugio | hidden because the write could affect angle snapping |
| "High" lift-off distance has number 1 or 2 | we send 1, and show 2 as "Other" |
| Lift-off distance after selecting a mouse pad | hidden because the write would cancel the match |
| Lift-off distance in 60 000 and 65 000 DPI mice | hidden because the same command starts a different calibration |
| Battery warning in G-Helper keyboards | hidden because ASUS uses a different command |
| Last keyboard profile number | use zero only for G-Helper models and verify by reading back |
| Spatha X side buttons | we do not show |

## Unsupported features

- 8000 Hz in mice. ASUS then disables Motion Sync, and the panel does not show it. The previously set value remains on the list.
- Motion Sync, sensor rotation, zone mode, mouse pad calibration, macros, and single-key color settings.
- Switch settings in Azoth II, Azoth 96 HE, Falchion Ace HFX, and newer Falchion Ace HE.
- Equalizer and noise suppression in the second generation of headsets. We do not know which preset profiles can be overwritten.
- Keyboard effect direction, OLED screen images, and individual mouse zone colors. Mouse lighting is set the same way in all zones.
- Bluetooth settings. The device does not show the required HID collection.

## Model-specific limits

The wired GX860 Buzzard (1816) uses two sensitivity slots and three profiles. DPI is encoded in units of 50 and changes in steps of 100 up to 8200. No lighting, debounce or lift-off command is offered on this route.

| Model | Limit |
| --- | --- |
| ROG Spatha and Strix Evolve | Different or conflicting native mouse protocol. |
| Gladius II Wireless over cable and Strix Impact II GUNDAM | Two different models have the number 189E. |
| Strix Scope, Scope TKL, Scope TKL PNK, Scope NX Wireless Deluxe, Claymore, TUF K5 and K7, Sagaris GK1100 | OpenRGB lighting only. |
| Kithara, Cetra II case | Detection only. No verified vendor controls for these USB variants. |

See the [v0.4.2 coverage table](coverage-extra.md) for MD200, Clavis, Delta S, Cetra RGB, SpeedNova and both Strix Go receivers. Their new functions have simulated tests only.

TUF K1 only has profiles because its five lighting zones use a different data layout. ROG Strix Claw is not in the peripheral catalog because it has a different vendor ID, `195D`.

## Components

Motherboards, graphics cards, coolers, Balteus mouse pads, Throne stands, and illuminated monitors are lit in the [OpenRGB private session](rgb.md). You save the effect to onboard memory if its driver supports it. The filter includes 297 of 305 ASUS detectors.

| Remains Disabled | Reason |
| --- | --- |
| Boards with lighting only on the SMBus | sensors and RAM are on the same bus, and the detector also works on boards from other brands |
| Laptop keyboards, TUF Laptop, Strix SCAR, ROG Ally | the built-in device cannot be disconnected when it stops responding |
| ROG Arion drive enclosure | lighting commands share the storage data path |

Monitors and coolers are visible only in AsuNGine lighting because the hub does not have a separate category for them.

## Sources

- [Gear Link](https://gearlink.asus.com/en), public ASUS configurator. Names, numbers, ranges, and commands for the latest models originate from it. We did not copy the code.
- [G-Helper](https://github.com/seerge/g-helper), GPL-3.0. Facts about older mice and keyboards, without copying the code.
- [OpenRGB 1.1](https://codeberg.org/OpenRGB/OpenRGB), GPL-2.0. Supported IDs and lighting data layouts, without copying the code.
- [libratbag](https://github.com/libratbag/libratbag) and [ratbag-python](https://github.com/kyokenn/ratbag-python), MIT. Mouse field layout.
- [squire-gear](https://github.com/phifogg/squire-gear), MIT, and [omni-control](https://github.com/wxtry/omni-control), MIT and Apache-2.0. Protocol captures from the Omni receiver, Azoth Extreme, and Keris II Origin.

Run `cargo test --locked -p asus --lib`.
