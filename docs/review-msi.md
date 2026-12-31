# MystNGine on Windows

MystNGine controls [selected Mystic Light 761 boards](msi-761.md) directly. Other supported models use a [private OpenRGB session](rgb.md).

**The OpenRGB lighting models still need hardware testing.** Their scope is based on OpenRGB 1.1 code, and tests check the detector list and recognition without connected devices. On a real VERSA PRO WIRELESS mouse the app reads all settings. Changing DPI levels, the active level, prediction and SpeedShift was confirmed by reading the values back. Changing buttons and profiles from the app still needs testing.

## Finding a device

Search the [MSI catalogue](../checked.md#msi) for a graphics card name, a motherboard model or its MS- code. The list includes 123 graphics card entries, 35 named motherboards, the Vigor GK30 and one entry shared by monitors. Each entry still needs hardware testing.

The additional list pairs board codes with USB identifiers. It covers 109 dedicated product IDs and seven board codes that use `0DB0:0076`. Several boards may share a code. For boards sharing a USB identifier, the model check described below still applies. These identifiers do not increase the model count.

## Lighting support

| Hardware | Live colors | Built-in effects |
| --- | --- | --- |
| Motherboards with Mystic Light controller on USB, 109 model numbers | yes | yes, write on click |
| New boards with shared USB ID `0DB0:0076`, only known models | yes | depends on the board, the newest models accept only live colors |
| MSI GeForce and Radeon graphics cards, 123 detectors | yes | yes, write on click |
| Vigor GK30 keyboard `0DB0:0B30` | no | yes |
| Monitors with Mystic Light `1462:3FA4` | yes | yes |

- Vigor GK30 writes every change to its onboard memory. Repeated writes would wear it out, so only built-in effects are available.
- Some older boards accept one color for the entire connector, not per LED.
- We recognize the card by the manufacturer `1462` in the PCI identifier. A card unknown to OpenRGB is listed only by name.
- Monitors are among lighting accessories because the hub does not have a category for them.
- The app does not affect pumps and fans. The "Fan control" mode is not included in the effects list.

On Windows the hub imports strip lengths for the `JRAINBOW`, `JCORSAIR`, `JAF`, and `JARGB` headers from your OpenRGB settings. For supported variable-length outputs, use [Settings → RGB zones and outputs](rgb.md#digital-led-lengths) to enter or change the length in a hub-managed session.

## Mice and keyboards

| Device | Available |
| --- | --- |
| VERSA PRO WIRELESS `0DB0:1FC6` | battery, three profiles, five DPI levels, polling rate up to 1000 Hz, lift-off distance, prediction, Motion Sync, SpeedShift, LED sleep, 13 buttons including the left click and the silver mute button, live colours in three zones and built-in effects |
| MOUSE DOCK PRO `0DB0:1188` | live colour and built-in effects |
| STRIKE PRO WIRELESS `0DB0:1620` | battery |
| VERSA 300 ELITE WIRELESS `0DB0:9E22` | battery |
| CLUTCH GM31 LIGHTWEIGHT WIRELESS, receiver `0DB0:0D3C` and cable `0D3B` | battery |

The [protocol description](protocols/msi-versa.md) lists the commands, their sources and the differences between the three MSI protocols. The battery of the last three devices follows other people's captures and still needs testing. Their settings are unknown.

Close MSI Center before you change the mouse settings. Both programs write to the same memory. Mystic Light runs in the background all the time, so the app does not wait for it to close. If the colours of the mouse or the dock flicker, stop Mystic Light from controlling them.

## Motherboard safety

Older versions of OpenRGB could permanently damage the lighting controller on MSI boards. The authors state in the code that they fixed the bug, but they left untested models disabled. We adhere to this division and add our own limitations.

- On the 761 allowlist, the direct driver takes exclusive ownership and the private server skips both shared detectors. Its four outputs start at zero addresses.
- Motherboard detection runs only if Windows reports MSI as the board manufacturer. An MSI graphics card alone cannot activate it.
- The number `0DB0:0076` covers many different boards. OpenRGB sends an empty report `0x51` to them before checking the name. Direct mode requires an exact name in the approved 761 list. Dedicated older model codes use the filtered OpenRGB path. Unknown variants with the shared ID stay in detection mode.
- Live colors leave flash memory untouched. Flash writes require an explicit click.

One known risk remains. If an older board from the list does not respond to a setting read, for example if MSI Center occupies it, OpenRGB will send it the same empty report. We have not found documentation on what the controller does then. The safest approach is to close MSI Center before using the lights.

The MPG X570 GAMING PRO CARBON WIFI board (`7B93`) has an enabled detector in OpenRGB, although one issue reports that its controller disappeared from USB after the "Double Meteor" effect. The issue does not state the cause.

## Disabled detectors

| OpenRGB 1.1 Detector | Reason |
| --- | --- |
| Boards `3EA4`, `4459`, `7B10`, `7B94`, `7B96`, `7C42`, `7C70`, `7C85`, `7C88`, `7C89`, `7C96`, `7C99`, `905D` | OpenRGB does not enable them due to damage risk |
| MSI-RGB | writes to the Super I/O chip on every MSI board before checking the model, and this chip also controls fans |
| MSI Optix controller | sees the same monitor as the second detector, so one screen would have two controllers |
| Laptops: MSI Laptop, GE68HX, 3-Zone, `1562`, `1563`, `1564`, `1565` | the built-in keyboard cannot be disconnected when it stops responding |

We also omit the MSI-RGB driver from any connection to a user-run OpenRGB instance.

## Detection only

- MSI boards without a USB controller from the list, including those with the Super I/O chip.
- Cards unknown to OpenRGB 1.1.

## Unsupported features

Other Clutch mice, Immerse headsets, and other Vigor keyboards are not detected by the app. OpenRGB 1.1 does not have detectors for them, and we have not found public documentation for DPI, polling rate, or battery. We do not guess USB IDs.

## Sources

We used these projects to document device behavior. We wrote the implementation independently.

- [OpenRGB 1.1](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers), GPL-2.0. The directories MSIMotherboardController, MSIGPUController, MSIMonitorController, MSIOptixController, MSIVigorController, and MSIRGBController. The warning about damage and the list of disabled boards are in `MSIMotherboardControllerDetect.cpp`.
- [OpenRGB Issue 389](https://gitlab.com/CalcProgrammer1/OpenRGB/-/issues/389), board `7B93`.
- [Description of msi_mystic_light driver in Linux kernel](https://docs.kernel.org/next/hwmon/msi_mystic_light.html). Independently confirms numbers `1462:7C94`, `1462:7D75`, `1462:7D76` and that `0DB0:0076` must be distinguished by board name.

Run `cargo test --locked -p msi --lib` and `cargo test --locked -p ngine-core --lib openrgb`.
