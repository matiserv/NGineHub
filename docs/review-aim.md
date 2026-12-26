# AimNGine on Windows

AimNGine communicates with Lamzu, Pulsar, and Endgame Gear mice without manufacturer software. Settings are written to the mouse's onboard memory. The full list with USB IDs is in the [catalog](../integrations/aim/src/catalog.rs), protocols are in [protocols/](../integrations/aim/src/protocols/) and the shared [compx.rs](../core/runtime/src/protocols/compx.rs).

**We have no hardware test results for these models.** Tests check the documented protocol bytes on simulated mice.

## Available settings

| Mice | Protocol | Settings |
| --- | --- | --- |
| Lamzu Atlantis (first), wired and receiver `25A7:FA7B`, `FA7C` | [Compx](protocols/compx.md) | DPI stages, polling rate up to 1000 Hz, lift-off distance, angle snapping, debounce, buttons, battery |
| Lamzu Atlantis OG V2, Mini and Nordic, Thorn, Maya, Paro `3554:F50F`, `F50D`, `F510` | Compx | as above plus sleep, polling rate up to 4000 Hz via 4K receiver |
| Pulsar X2, X2V2, X2H, X2A, Xlite, Xlite V3 `3554:F507`–`F509` | Compx | DPI levels, polling rate up to 4000 Hz, lift-off distance, angle snapping, debounce, sleep, buttons, battery |
| Pulsar CrazyLight, TenZ, Susanto-X, ZywOo The Chosen, Feinmann Noctua and others with 8K receiver `3710` | Compx | as above without buttons, polling rate up to 8000 Hz |
| Endgame Gear OP1we, XM2we `3367:1960`–`1962` | Compx | DPI levels, polling rate, lift-off distance, battery |
| Lamzu from 2024: Inca, Maya X, Maya M, Aurora, Tachi, Thorn V2, Atlantis Champion, Orcus and others `37B0`, `373E` | proprietary Lamzu | DPI levels, polling rate, lift-off distance, angle snapping, debounce, sleep, battery |
| Endgame Gear OP1 8K, XM2 8K and their v2, Purple Frost versions | proprietary Endgame | DPI levels and their count, polling rate up to 8000 Hz, lift-off distance, angle snapping, debounce, buttons |

These mice do not have lighting that the software can control.

## Battery only

| Mice | Reason |
| --- | --- |
| Pulsar X2 V3, X2A V3, Feinmann F01 and their receivers `3710:34xx`, `5402`–`5404` | only one source describes settings writes, and its author did not test them |
| Pulsar Pro, ZywOo The Chosen X | only the battery query is documented |
| Endgame Gear 4K receiver for OP1w and XM2w | only one source describes the settings layout |

## Detection only

| Mouse | Reason |
| --- | --- |
| Pulsar X2 first series `25A7` | the sources do not specify the mouse's identifier, and many brands use these USB IDs |
| Endgame Gear OP1w and XM2w 4K wired | only one source describes the settings layout |
| Endgame Gear EL1 | one source and a different encoding for lift-off distance |
| Endgame Gear XM1r, OP1, OP1 RGB | older electronics that no one has tested on hardware |

The KB65HE keyboard is not in the catalog because we could not find its USB ID or protocol description.

## Shared USB IDs

- Genesis, Dark Project, Redragon, and others also appear under `25A7:FA7B` and `FA7C`. AimNGine reports such a mouse only if the USB product name contains "Lamzu" or "Pulsar".
- `373E` also has mice from other brands, so the catalog only lists Lamzu numbers. We skip Lamzu update modes (`37B0:0002`, `0004`, `0008`, `000A`).
- A Compx mouse must also report a CID and MID pair from the catalog. The exceptions are OP1we and XM2we, as they have their own vendor ID.

## Memory and write safety

- Newer Lamzu models accept DPI stages only as a complete table. The app reads it before writing and changes the selected level in both axes simultaneously.
- Endgame Gear 8K keeps everything in a single report of 1041 bytes. The app reads it, changes only the selected bytes, and returns the rest unchanged.
- Older OP1 8K and XM2 8K do not combine 8000 Hz with Motion Sync. After selecting 8000 Hz, the app disables this function and reports it in the panel.
- The app has no pairing, setting restoration, or update commands. Tests enforce a command allowlist.

## What the panel does not show

- Motion Sync, Ripple Control, sensor angle, performance mode, and glass mouse pad mode. The shared device description does not yet have such settings, so they remain unchanged.
- DPI above 30,000 on Pulsars and 10 DPI steps on Endgame Gear v2 and CrazyLight. The slider uses a fixed step of 50 DPI across its range.
- Left button on Endgame Gear 8K, because the sources differ regarding it in the left-handed mode. Buttons 4 and 5 are side buttons, and sources disagree on their order.
- DPI count and active level on Pulsars. The mouse saves these fields, but they are not applied.

## Open questions

- Whether CrazyLight mice from series other than the tested one have the exact same memory layout. The manufacturer’s software lists their model IDs.
- In Endgame Gear 8K, some descriptions state that after reading the settings, they arrive under a different report number. The panel will then report a read error and write nothing.
- Pulsar V3 wired does not indicate if it is charging. The panel assumes it is.

## Sources

We used these projects to document the protocols. We wrote the implementation independently.

- [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol): Lamzu, Pulsar, and Endgame Gear, with captured traffic from real mice.
- [lamzu-cfg](https://github.com/LeadSun/lamzu-cfg): Older Lamzu models.
- [pulsar-mouse-linux](https://github.com/packerlschupfer/pulsar-mouse-linux): Pulsar Compx and XS-1.
- [Wireless-Device-Battery-Monitor](https://github.com/ferloom/Wireless-Device-Battery-Monitor): Pulsar and Endgame Gear batteries.
- [vole](https://github.com/johanneszab/vole), UnofficialEGGMouseConfig, and [mouse-web-driver](https://github.com/Maciek-Hetman/mouse-web-driver): Endgame Gear 8K and 4K. The author of the latter tested OP1 8K v2.

Run `cargo test --locked -p aim --lib`.
