# AimNGine on Windows

AimNGine communicates with Lamzu, Pulsar, Endgame Gear, Glorious, VXE, and Zaopin mice without manufacturer software. Settings are written to the mouse's onboard memory. The full list with USB IDs is in the [catalog](../integrations/aim/src/catalog.rs), protocols are in [protocols/](../integrations/aim/src/protocols/) and the shared [compx.rs](../core/runtime/src/protocols/compx.rs).

**We have no hardware test results for these models.** Tests check the documented protocol bytes on simulated mice.

## Available settings

| Mice | Protocol | Settings |
| --- | --- | --- |
| Lamzu Atlantis (first), wired and receiver `25A7:FA7B`, `FA7C` | [Compx](protocols/compx.md) | DPI stages, polling rate up to 1000 Hz, lift-off distance, angle snapping, debounce, buttons, battery |
| Lamzu Atlantis OG V2, Mini and Nordic, Thorn, Maya, Paro `3554:F50F`, `F50D`, `F510` | Compx | as above plus sleep, Motion Sync, Ripple Control, polling rate up to 4000 Hz via 4K receiver |
| Pulsar X2, X2V2, X2H, X2A, Xlite, Xlite V3 `3554:F507`–`F509` | Compx | DPI levels, polling rate up to 4000 Hz, lift-off distance, angle snapping, Motion Sync, Ripple Control, debounce, sleep, buttons, battery |
| Pulsar CrazyLight, TenZ, Susanto-X, ZywOo The Chosen, Feinmann Noctua and others with 8K receiver `3710` | Compx | as above without buttons, polling rate up to 8000 Hz |
| Pulsar Xlite, X2, X2H and X2A Wired `3710:1401`–`1404` | [Pulsar Sonix](protocols/pulsar-sonix.md) | DPI levels and their colors, polling rate, lift-off distance, angle snapping, Motion Sync, Ripple Control, debounce, profile switching, buttons on the X2A |
| Pulsar X2 V3, X2 V3 eS, X2A V3, Xlite V4, X3, X3 LHD `3710:34xx` and receivers `5402`, `5403` | Pulsar Sonix | as above plus sleep and battery, polling rate up to 8000 Hz via 8K receiver, buttons on the X3, lift-off distance on the Xlite V4 and X3 |
| Pulsar Feinmann F01 `3710:5404` | Pulsar Sonix | as above without buttons |
| VXE R1, R1 Pro, R1 Pro Max `3554` | Compx | DPI levels and their colors, polling rate, lift-off distance, angle snapping, Motion Sync, Ripple Control, debounce, sleep, buttons, battery |
| Zaopin Z1 Pro Max, Z2 `3554:F524`, `F526`, `F527` | Compx | as above without sleep |
| Glorious Model O, O-, D `258A:0036`, `0033` | [Glorious](protocols/glorious.md) | DPI levels, polling rate |
| Glorious Model O Eternal `3794:A000` | [Glorious, firmware 1009](coverage-extra.md) | DPI levels, polling rate |
| Pulsar X2 Wireless `25A7:FA7B/FA7C` | [Compx, Areson](coverage-extra.md) | DPI levels and colors, polling rate up to 1000 Hz, sensor switches, lift-off, debounce, five buttons, battery |
| Endgame Gear OP1we, XM2we `3367:1960`–`1962` | Compx | DPI levels, polling rate, lift-off distance, battery |
| Lamzu from 2024: Inca, Maya X, Maya M, Aurora, Tachi, Thorn V2, Atlantis Champion, Orcus and others `37B0`, `373E` | proprietary Lamzu | DPI levels, polling rate, lift-off distance, angle snapping, debounce, sleep, battery |
| OP1w / XM2w 4K including v2, cable `3367:1972/1968/1984/1982` | [4K](../integrations/aim/src/protocols/wireless.rs) | Read and edit CPI, stages, lift-off, sensor options, debounce, sleep and supported button mappings. Keep the existing radio rate. |
| OP1w / XM2w 4K including v2, receiver `3367:1970` | 4K radio | Query the paired VID/PID on each operation. Same controls plus polling rate and battery. Sleep, unknown models and changed pairings prevent writes. No local physical verification. The XM2w layout still needs confirmation. |
| Endgame Gear OP1 8K, XM2 8K and their v2, Purple Frost versions | proprietary Endgame | DPI levels and their count, polling rate up to 8000 Hz, lift-off distance, angle snapping, Motion Sync, debounce, buttons |

The panel does not control the lighting of these mice.

## Battery only

| Mice | Reason |
| --- | --- |
| Pulsar Pro, ZywOo The Chosen X | only the battery query is documented |
| Glorious Model O, O-, D and D- Wireless, O Pro, Series One Pro, O 2 Pro, D 2 Pro, Series 2 Pro | only the battery query is documented |

## Detection only

| Mouse | Reason |
| --- | --- |
| Endgame Gear EL1 | one source and a different encoding for lift-off distance |
| Endgame Gear XM1r, OP1, OP1 RGB | the 4K driver cannot confirm the settings layout on these USB variants |

The KB65HE keyboard is not in the catalog because we could not find its USB ID or protocol description.

## Shared USB IDs

- Genesis, Dark Project, Redragon, and others also appear under `25A7:FA7B` and `FA7C`. AimNGine reports such a mouse only if the USB product name contains "Lamzu" or "Pulsar".
- Mice from many brands report `3554:F50D` and `F50F`. The catalog assigns them to Lamzu, so a VXE or Zaopin mouse on these numbers is not recognized.
- `373E` also has mice from other brands, so the catalog only lists Lamzu numbers. We skip Lamzu update modes (`37B0:0002`, `0004`, `0008`, `000A`).
- A Compx mouse must also report a CID and MID pair from the catalog. The exceptions are OP1we and XM2we, as they have their own vendor ID.

## Memory and write safety

- Newer Lamzu models accept DPI stages only as a complete table. The app reads it before writing and changes the selected level in both axes simultaneously.
- Endgame Gear 8K keeps everything in a single report of 1041 bytes. The app reads it, changes only the selected bytes, and returns the rest unchanged. A shorter reply counts as a read error, because its missing end would come back to the mouse as zeros.
- Older OP1 8K and XM2 8K do not combine 8000 Hz with Motion Sync. Selecting 8000 Hz turns Motion Sync off, and turning Motion Sync on lowers the polling rate to 4000 Hz.
- Feinmann F01 Noctua reads DPI from a separate table, not from the one other CrazyLight mice use. The app writes the table that the sensor reads.
- Glorious mice accept settings only as a complete block. The app checks the firmware version first and reads the block again after writing.
- The app has no pairing, setting restoration, or update commands. Tests enforce a command allowlist.

## What the panel does not show

- Sensor angle, performance mode, and glass mouse pad mode. The shared device description does not yet have such settings, so they remain unchanged.
- Sleep on Zaopin mice, because they keep it at a different address and in a different unit.
- Lift-off distance on Pulsar X2 V3 and X2A V3, because no one has read this field.
- Lighting and buttons on wired Glorious mice.
- 10 DPI steps on Endgame Gear v2 and CrazyLight. The slider uses a fixed step of 50 DPI across its range.
- Left button on Endgame Gear 8K, because the sources differ regarding it in the left-handed mode. Buttons 4 and 5 are side buttons, and sources disagree on their order.
- DPI count and active level on Pulsars with Compx. The mouse saves these fields, but they are not applied.

## Open questions

- Whether CrazyLight mice from series other than the tested one have the exact same memory layout. The manufacturer’s software lists their model IDs.
- In Endgame Gear 8K, some descriptions state that after reading the settings, they arrive under a different report number. The panel will then report a read error and write nothing.
- Which USB numbers the ATK mice use. The projects we reviewed do not say which one the tested mouse reported, so ATK is not in the catalog.

## Not supported

The Attack Shark X11 enters its firmware update mode after report `10` in the collection that holds its settings, and one source says this also happens on a read. Windows does not list the reports of this collection, and the app never sends reports that a collection does not declare. Support would require removing this safeguard.

## Sources

We used these projects to document the protocols. We wrote the implementation independently.

- [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol): Lamzu, Pulsar, and Endgame Gear, with captured traffic from real mice.
- [lamzu-cfg](https://github.com/LeadSun/lamzu-cfg): Older Lamzu models.
- [pulsar-mouse-linux](https://github.com/packerlschupfer/pulsar-mouse-linux): Pulsar Compx, Sonix and XS-1.
- [PeriHub](https://github.com/hex-dump/perihub): Pulsar Sonix, CrazyLight, wired Glorious and Attack Shark X11, with reports from mouse owners.
- [hrtz](https://github.com/azaek/hrtz): VXE and Zaopin models tested by their owners. Facts only, because its license is AGPL-3.0.
- [Lumen](https://github.com/rahmidaniel/Lumen): battery of wireless Glorious mice.
- [Wireless-Device-Battery-Monitor](https://github.com/ferloom/Wireless-Device-Battery-Monitor): Pulsar and Endgame Gear batteries.
- [vole](https://github.com/johanneszab/vole), UnofficialEGGMouseConfig, and [mouse-web-driver](https://github.com/Maciek-Hetman/mouse-web-driver): Endgame Gear 8K and 4K. The author of the latter tested OP1 8K v2.

Run `cargo test --locked -p aim --lib`.
