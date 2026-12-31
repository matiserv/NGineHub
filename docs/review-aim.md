# AimNGine on Windows

AimNGine uses native HID reports. Some mice store settings onboard, while others offer a temporary override or telemetry. The device panel distinguishes observed values from locally remembered writes. The full list with USB IDs is in the [catalog](../integrations/aim/src/catalog.rs), further brands and connection limits are in [AimNGine coverage](aim-coverage.md) (in Polish), protocols are in [protocols/](../integrations/aim/src/protocols/) and the shared [compx.rs](../core/runtime/src/protocols/compx.rs).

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
| VXE R1 SE+, selected ATK X1, F1 and A9 | CompX with model ID check | DPI including SE encoding and high-DPI scaling where documented, polling and model-specific switches |
| MCHOSE A5 Pro Max gen. 1, Hitscan Hyperlight X and N | XVI | DPI, polling and model-specific switches. A shared receiver also needs an identifiable paired model. |
| Incott, Rapoo VT2 variants, Ninjutso Sora V1, Darmoshark M5 V2 and selected Redragon wireless mice | model-specific | Battery, subject to report availability, model and receiver checks. Polling rate as listed [below](#polling-rate-on-mice-without-an-editor). |
| VXE R1, R1 Pro, R1 Pro Max `3554` | Compx | DPI levels and their colors, polling rate, lift-off distance, angle snapping, Motion Sync, Ripple Control, debounce, sleep, buttons, battery |
| Zaopin Z1 Pro (F524 and F526), Z1 Pro Max, Z2 `3554:F524`, `F526`, `F527` | Compx | as above without sleep |
| Glorious Model O, O-, D `258A:0036`, `0033` | [Glorious](protocols/glorious.md) | DPI levels, polling rate |
| Glorious Model O Eternal `3794:A000` | [Glorious, firmware 1009](coverage-extra.md) | DPI levels, polling rate |
| Pulsar X2 Wireless `25A7:FA7B/FA7C` | [Compx, Areson](coverage-extra.md) | DPI levels and colors, polling rate up to 1000 Hz, sensor switches, lift-off, debounce, five buttons, battery |
| Endgame Gear OP1we, XM2we `3367:1960`–`1962` | Compx | DPI levels, polling rate, lift-off distance, battery |
| Lamzu from 2024: Inca, Maya X, Maya M, Aurora, Tachi, Thorn V2, Atlantis Champion, Orcus and others `37B0`, `373E` | proprietary Lamzu | DPI levels, polling rate, lift-off distance, angle snapping, debounce, sleep, battery |
| OP1w / XM2w 4K including v2, cable `3367:1972/1968/1984/1982` | [4K](../integrations/aim/src/protocols/wireless.rs) | Read and edit CPI, stages, lift-off, sensor options, debounce, sleep and supported button mappings. Keep the existing radio rate. |
| OP1w / XM2w 4K including v2, receiver `3367:1970` | 4K radio | Query the paired VID/PID on each operation. Same controls plus polling rate and battery. Sleep, unknown models and changed pairings prevent writes. No local physical verification. The XM2w layout still needs confirmation. |
| Endgame Gear OP1 8K, XM2 8K and their v2, Purple Frost versions | proprietary Endgame | DPI levels and their count, polling rate up to 8000 Hz, lift-off distance, angle snapping, Motion Sync, debounce, buttons |
| Endgame Gear EL1 (`3367:1988`) | K26 | Independent X/Y, 1 to 40,000 CPI, five lift-off levels (0.7–1.7 mm), sensor angle, smoothing and CPI downshift. The K26 8K v2 models also expose 10 CPI steps. |
| Endgame Gear XM1r, OP1 RGB, OP1 (`3367:1903/1905/1906`) | [OT](../integrations/aim/src/protocols/ot.rs) | Read the active bank, edit X/Y CPI, polling, lift-off and sensor flags. No RGB editing, bank switch or button writes. Requires the FFA1:A5 collection. |
| Pulsar Pro and ZywOo The Chosen X (`3710:5405/7401`) | [Pulsar Pro](../integrations/aim/src/protocols/pro.rs) | Battery, profiles, X/Y DPI, active stage, polling, lift-off, sensor options, wheel acceleration, debounce, sleep and LED controls where reported. Receiver commit is separate from cable writes. |
| Glorious Model I (`22D4:1503`) | [Model I](../integrations/aim/src/protocols/model_i.rs) | Active bank and selection, DPI X/Y, stage count, active stage and colors, polling, debounce, lift-off, lighting. Report A1 must be 64 bytes and A0 1041 bytes, including the ID. |
| Glorious O/O−/D/D− Wireless, O Pro, Series One Pro, Series 2 Pro, O 2 Pro and D 2 Pro | [Classic](../integrations/aim/src/protocols/radio.rs) | Battery read. Write-only DPI table (four stages), active stage, polling up to 1000 Hz, lift-off and debounce. RGB effects for O/O−/D/D− Wireless. |
| Glorious O 2 Pro and D 2 Pro 4K/8K | CORE2 | Battery and firmware query. Write-only profile 1–3, DPI table and indicator colors, polling (8K cable, 4K receiver), simple debounce and Motion Sync. No lift-off writes. |
| Zaopin Z1 Pro (CID 7, MID 1) | Compx | DPI, polling, battery and sensor controls on `3554:F524/F526`. `F527` excludes the Z1 Pro. |
| Scyrox V8, V6, V8S, Attack Shark RS3 Ultra and Hator Quasar 3 Ultra | Compx | Validate the paired model before sensor, DPI, debounce, polling or sleep changes. RS3 Ultra and V8S use a second DPI scale above 42,000. Button mapping unavailable. |
| LunaFury LUNA33/TYPE33, CRDRAKO KO-ONE, Attack Shark R5 Ultra/R6/R8, Vancer Akitsu Medium 3950/3395 and Unius Black Lotus | [XVI](../integrations/aim/src/protocols/lamzu.rs) | Cable and receiver. DPI table and active stage, polling, battery, sensor options and sleep where reported. LunaFury exposes three banks. Its table write requires all 26 bytes, including dormant slots. |
| GearHub V5 (AJAZZ AJ159 Apex and AJ179 Pro, Lingbao M5 Pro, Attack Shark R2, R3 and X3 Pro), RY6601 (Xinmeng M3) | [GearHub](../integrations/aim/src/protocols/gearhub.rs) | Identify each mouse using command 8F. Separate wire formats for cable, receiver and Bluetooth. Active stage, X/Y DPI, indicator colors, polling, debounce, angle snapping, ripple, link-specific sleep, V5 lift-off. Wireless battery only. Stored polling does not measure BLE throughput. Bluetooth requires the OS to expose both HID collections and the product ID. |
| 8BitDo Retro R8 | [Receiver](../integrations/aim/src/protocols/retro.rs) | Polling rates from the device, active stage, X/Y DPI and lift-off. The adapter has no known battery command. |
| HECATE G3M Pro | [Cable and receiver](../integrations/aim/src/protocols/hecate.rs) | Battery, enabled DPI stages and colors, polling, active stage, debounce, lift-off, angle snapping and ripple. Only sensor 13205. Verify the entire profile after a write. |
| A4Tech Bloody R36 Ultra | [Receiver](../integrations/aim/src/protocols/bloody.rs) | Temporary active stage, 1 or 2 kHz polling, linked CPI on the 44-count grid. Edit CPI separately from switching stages. No memory updates, lighting or battery query. |
| Redragon M612, M724, M901, M908 and M808 | [Holtek](../integrations/aim/src/protocols/holtek.rs) | Select one of five profiles, polling, stage selection and a subset of documented, linked DPI presets. Lift-off for M724 and M901. Unsupported DPI codes are hidden. |

## Read-only telemetry and detection

- Delux M800 Pro reports battery and active stage via command 20. Require an XCTECH product name plus the M802 sensor signature. Empty configuration requests could write values, so these requests are excluded.
- Delux M600 Pro and Attack Shark X11 use the receiver's unsolicited battery reports. Distinguish the mouse by the model byte in input report 3. Windows may block this collection. The M600 Pro cable is detection only.
- Redragon M690 Pro reports battery on the receiver when linked and charge status by cable. The settings block is written back whole when the polling rate changes, so the other settings stay as they were.

## Polling rate on mice without an editor

For these mice AimNGine has only the battery and the polling rate. A rate can be changed only on connections where someone confirmed the write on a real mouse. No such mouse was available to us.

| Mouse | Polling rate |
| --- | --- |
| VAXEE E1 Wireless | read and change |
| Rapoo VT2 | read and change, for the active profile |
| Incott G23 V2 Pro | read and change |
| Ninjutso Sora V1 | read and change over the cable. The receiver accepts a change but does not report the value |
| Redragon M719RGB Pro, M690 Pro | read and change |
| Keychron M6 `D060` and its receiver `D029` | read and change |
| Delux M800 Pro | change only, the mouse does not report the value |
| Rapoo VT2 Max, Redragon M991 and M913, Darmoshark M5 V2, WLMouse Beast X, Keychron M5 8K and M6 8K | read only |

The formats come from the [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol/tree/main/docs) test notes, AGPL-3.0. We used the facts and wrote the code independently. Attack Shark X11, Delux M600 Pro and the older Keychron 1K mice stay without a polling rate.

## Battery-only devices

AimNGine reads the battery of these devices and offers no settings for them. The formats come from [BatteryTray](https://github.com/qu1ncky/BatteryTray) and [Battery Hub](https://github.com/battery-hub/battery-hub), both under the MIT license. We used the protocol facts, wrote the code independently, and tested it on replies published by those projects. **No one has run NGineHub on any of these devices**, so all of them are listed as expected.

AimNGine sends only battery requests here. A device that needs a session or a pairing query before it reports its level is recognized without a reading.

### Headsets

| Family | Devices | Request and reply |
| --- | --- | --- |
| Airoha RACE, `FF13:0001` | Audeze Maxwell, Maxwell 2 and 2 ANC, AKG N9 Hybrid, Skullcandy PLYR and Crusher PLYR 720, Alienware Pro Wireless Headset | Output report 06, then input report 07. The parser is shared with Endorfy VIRO in `core/runtime/src/protocols/race.rs`. No charging state. |
| C-Media | MCHOSE X9, V9 Turbo and V9 Pro, FIFINE HT6, ATK N9 V2, AULA A700, VGN OMNISOUND | `55 65 01`. V9 Pro also reports state 0, whose meaning differs between sources, so charging stays unknown then. OMNISOUND sends no state. |
| MCHOSE `55 AA` | R9, V9 Pro 2 | Level and charging. |
| JBL Quantum | 350, 360, 520, 520X, 610, 650, 650X, 800, 810, 850, 910, 910P, 950, 950X | Input report 86, or a stored feature report on older receivers. Values 0–6 can mean either percent or bars, so they are not shown. |
| Jabra GNP | Link 370, 380 and 390, Evolve 75, Evolve2 65 Flex, Evolve3 75, Engage 75 | The address depends on whether the headset is behind an adapter, a base or on USB. |
| Others | Alienware AW920H, EPOS H3PRO Hybrid, Fractal Design Scape, MOONDROP GM01 Pro, Sony INZONE H5, H9 II and Buds, Lenovo Wireless VoIP Headset | One format each. |

### Keyboards

| Device | Request and reply |
| --- | --- |
| CHERRY MX 3.0S Wireless, PIXIU 75, MX 2.0S Wireless and WL Pro | Report 04 on `FF1C:0092`, command 1A. A sleeping keyboard stays silent. |
| ATK A87 Ultra | Report 09 on `FF60:0061`, command 87. The 8K receiver splits it into parts and expects a receipt for each. An older cable uses `02 96 24`. |
| Alienware Pro Wireless Keyboard | Feature report `0E A1`, answered by an input report. |

### Mice

| Family | Devices | Notes |
| --- | --- | --- |
| MCHOSE | L7, M7, A7, K7, A7 V2 and A5 V2 on inverted reports 11 and 12, A7 V3, A5 V3 and K7 V2 on report 4D | The older format names the mouse behind a shared receiver. The newer one does not do so reliably. |
| VAXEE | XE, XE-S, XE-S-L, XE V2, AX, ZYGEN NP-01 and NP-01S with their versions, x Ninjutso Sora | The same two battery commands as E1. Settings are not opened. |
| ATK BitMouse | VXE R1 NK and ATK NearLink receiver, ATK ZERO | Report 08, commands 07 and 0F. |
| 32-byte information report | AJAZZ AJ179 V2, AULA SC580 | Other brands use the AJ179 receiver, so its name appears only after the mouse confirms it. SC580 reports 100 while charging, so the level is hidden then. |
| Telink | Machenike L7, Darmoshark M3 and M3S on a cable | The USB ID in the reply must match. |
| Others | Darmoshark N5 and M3S Pro receiver, Ninjutso Sora V2 and Ten, Sprime PM1, ZOWIE EC-CW | ZOWIE gets only `A5 03`. Other `A5` commands restart the receiver. |

### Recognized without a reading

| Device | Reason |
| --- | --- |
| Poly BT600 and BT700 | The adapter answers only after a session is opened. |
| Darmoshark M3 and M3S receivers | The receiver first needs a query about paired mice. |

### Left out

| Device | Reason |
| --- | --- |
| ATK V75X and VGN keyboards on `320F:5088`, ATK Z87, AJAZZ AK992, MCHOSE K87 V3 | Owners report that regular requests keep the keyboard awake. |
| AULA mice on the AULA-8K receiver, keyboards on the shared `3554:FA09` receiver | The request wakes the device. |
| DAREU A980 Pro | Needs a query about the paired slot first. |
| HyperX Cloud Stinger 3 Wireless | The sources give the report and usage page, but not the collection that HyperNGine needs. |
| RK MG6 Pro, JBL Quantum 360X, Jabra Evolve 65 and Engage 65, Skullcandy `5320`, EPOS BTD 800, AULA A9, IQUNIX ITX Pro, HATOR, HECATE and Edifier headsets | The sources disagree on the bytes or mark the device as not confirmed on hardware. |
| Niceboy MW400 | Only an uncalibrated voltage. |
| Game controllers | They have [their own integration](review-pads.md). |

### Where the facts come from

BatteryTray and Battery Hub credit owners and earlier projects, among them [HeadsetControl](https://github.com/Sapd/HeadsetControl), [Wireless-Device-Battery-Monitor](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor), [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol) and [HyperHeadset](https://github.com/LennardKittner/HyperHeadset). Their code is not included here either.

## Shared USB IDs

- Genesis, Dark Project, Redragon, and others also appear under `25A7:FA7B` and `FA7C`. AimNGine reports such a mouse only if the USB product name contains "Lamzu" or "Pulsar".
- Mice from many brands report `3554:F50D` and `F50F`. The catalog assigns them to Lamzu, so a VXE or Zaopin mouse on these numbers is not recognized.
- On the shared XVI vendor ID the new models also require a matching USB product name. We skip Lamzu update modes (`37B0:0002`, `0004`, `0008`, `000A`).
- A Compx mouse must also report a CID and MID pair from the catalog. The exceptions are OP1we and XM2we, as they have their own vendor ID.

## Memory and write safety

- The XVI driver rechecks the physical profile and preserves unequal axis values. Aurora receivers 0001 and 0003 need a known paired mouse from the pairing query before a write. The ambiguous Maya M / Thorn V2 receiver 002E remains read-only.
- Endgame Gear 8K keeps everything in a single report of 1041 bytes. The app reads it, changes only the selected bytes, and returns the rest unchanged. A shorter reply counts as a read error, because its missing end would come back to the mouse as zeros.
- Older OP1 8K and XM2 8K do not combine 8000 Hz with Motion Sync. Selecting 8000 Hz turns Motion Sync off, and turning Motion Sync on lowers the polling rate to 4000 Hz.
- Feinmann F01 Noctua reads DPI from a separate table, not from the one other CrazyLight mice use. The app writes the table that the sensor reads.
- The wired SinoWealth driver verifies the firmware and rereads the full settings block. Classic and CORE2 require an unnumbered 64-byte HID payload. The panel starts with assumed values for profile 1 and remembers sent commands for that connection. A DPI edit replaces the stage table. Neither family confirms the stored values.
- The app has no pairing, setting restoration, or update commands. Tests enforce a command allowlist.

## What the panel does not show

- Sleep on Zaopin mice, because they keep it at a different address and in a different unit.
- Lift-off distance on Pulsar X2 V3 and X2A V3, because no one has read this field.
- Button mapping on Glorious mice and lighting on the wired SinoWealth families.
- Fine-grained 10 DPI controls on CrazyLight.
- Left button on Endgame Gear 8K, because the sources differ regarding it in the left-handed mode. Buttons 4 and 5 are side buttons, and sources disagree on their order.
- DPI count and active level on Pulsars with Compx. The mouse saves these fields, but they are not applied.

## Open questions

- Whether CrazyLight mice from series other than the tested one have the exact same memory layout. The manufacturer’s software lists their model IDs.
- In Endgame Gear 8K, some descriptions state that after reading the settings, they arrive under a different report number. The panel will then report a read error and write nothing.
- Whether newer ATK revisions retain the documented identifier and DPI encoding. Unrecognized combinations are excluded from writes.

## Excluded commands

The Attack Shark X11 enters its firmware update mode after report `10` in the collection that holds its settings, and one source says this also happens on a read. AimNGine only listens for battery reports. It never opens the configuration collection for this model.

## Sources

We used these projects to document protocol behavior. The Rust drivers, model definitions and tests are independent implementations. The hardware results reported by their authors are external evidence only. No NGineHub hardware validation has been performed for these additions.

- [OT firmware family notes](https://github.com/Janlhin/Endgame_Gear_Web_Configurator/blob/main/re/FAMILY4_NOTES.md) and [OT wire format](https://github.com/OpenMouse-Project/mouse-protocol/blob/main/docs/endgame-gear-ot.md).
- [Model I reports](https://github.com/OpenMouse-Project/mouse-protocol/blob/main/docs/glorious-model-i.md), [CORE2 observations](https://github.com/OpenMouse-Project/mouse-protocol/blob/main/docs/glorious-o2-pro-4k8k.md) and [Classic hardware tools](https://github.com/korkje/mxw).
- [OpenMouse protocol documentation](https://github.com/OpenMouse-Project/mouse-protocol/tree/main/docs) includes device-specific notes on GearHub, XVI, CompX, HECATE, A4Tech, Redragon, Delux and 8BitDo.

- [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol): Lamzu, Pulsar, and Endgame Gear, with captured traffic from real mice.
- [lamzu-cfg](https://github.com/LeadSun/lamzu-cfg): Older Lamzu models.
- [pulsar-mouse-linux](https://github.com/packerlschupfer/pulsar-mouse-linux): Pulsar Compx, Sonix and XS-1.
- [PeriHub](https://github.com/hex-dump/perihub): Pulsar Sonix, CrazyLight, wired Glorious and Attack Shark X11, with reports from mouse owners.
- [hrtz](https://github.com/azaek/hrtz): VXE and Zaopin models tested by their owners. Facts only, because its license is AGPL-3.0.
- [Lumen](https://github.com/rahmidaniel/Lumen): battery of wireless Glorious mice.
- [Wireless-Device-Battery-Monitor](https://github.com/ferloom/Wireless-Device-Battery-Monitor): Pulsar and Endgame Gear batteries.
- [vole](https://github.com/johanneszab/vole), UnofficialEGGMouseConfig, and [mouse-web-driver](https://github.com/Maciek-Hetman/mouse-web-driver): Endgame Gear 8K and 4K. The author of the latter tested OP1 8K v2.

Run `cargo test --locked -p aim --lib`.
