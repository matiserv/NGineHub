# CoolNGine on Windows

CoolNGine uses [native USB lighting](keyboard-coverage.md) for MK850, SK620 Black and White, CK720 and wired CK721. The other supported devices use a [private OpenRGB session](rgb.md).

**These models still need hardware testing.** Tests use simulated transfers and check the OpenRGB 1.1 detector restrictions.

## Lighting support

| Hardware | Live colors | Built-in effects |
| --- | --- | :--- |
| MasterKeys Pro L, Pro L White and Pro S, CK530, CK530 V2, CK550, CK550 V2, CK552, MK730, MK750, SK622, SK630, SK650, SK652, SK653 Keyboards | yes | yes |
| MM530, MM711, MM712, MM720, MM730 Mice | yes | yes |
| MP750 Medium, Large and XL mouse pads | no | yes |
| ARGB LED Controller `1011` and Small ARGB `1000` | yes, depending on firmware | yes |
| RGB LED Controller `004F` | no | yes |
| ARGB Gen 2 A1, A1 V2 and A1 Mini | yes | yes |
| AMD Radeon RX 6000 and RX 6900 Cards with Cooler Master Controller | yes | yes |
| GM27-FQS and GM34-CWQ Monitors, GD160 Desk | no | yes |

- Live colors require "Direct" mode, meaning frame transmission without writing. Mouse pads, RGB controllers, and older ARGB controller firmware do not have this. A standard effect command might write to memory, so we do not use it for animations.
- Monitors and desks save every change themselves, so they only have effects.
- Modes that hand control back to the motherboard do not appear in the effects list.
- Monitors, desks, and controllers are listed among lighting accessories because the hub does not have separate categories for them.
- The app does not control pumps and fans. It only changes the light connected to the controller.

## Mouse settings

| Mouse | Polling rate | Battery |
| --- | --- | --- |
| MM710 `012F` | 125–1000 Hz, stored in the mouse | wired |
| MM711 `0101` | 125–1000 Hz, may return to the old value after unplugging | wired |
| MM712, cable `0169` and receiver `01B7` | 125–1000 Hz, may return to the old value after unplugging | yes |
| MM731, cable `0167` and receiver `01B7` | not available | yes |

- The polling rate is on the same card as the OpenRGB effects, and each change goes only to the protocol it belongs to.
- MM712 and MM731 share one receiver. The mouse names itself in every status report, and the app checks this before a write. The settings layout of the MM731 is unconfirmed, so nothing is written to it.
- The commands that store settings permanently save the whole current state, including a frame of an animation. The app uses them only on the MM710, which has no lights and where the save was confirmed.
- None of these mice was available for testing. The bytes come from captures made by others.

## Strip length

Headers on controllers `1011` and `1000` initially report zero LEDs. On Windows, the hub transfers lengths from the user's OpenRGB settings if the model, USB port, and connector name match. This only happens in a private session and only for empty connectors. Set unconfigured outputs in [Settings → RGB zones and outputs](rgb.md#digital-led-lengths).

A1, A1 V2 and A1 Mini report their geometry in Gen2 mode. On identified Gen1 headers the adjustable range is 6–60 LEDs. Use the [active range](argb-outputs.md) to shorten an effect on an automatically measured port.

## Detection only

| Model | Reason |
| --- | --- |
| CK351, CK570 V2, CK721 Line, MK721, MK770, SK631, SK651 | OpenRGB only knows the USB ID |
| MM531 | the detector is disabled in OpenRGB |

## Unsupported features

- DPI and button assignments, and the polling rate of other mice.
- The AMD Wraith Prism cooler. It has a Cooler Master vendor ID, but it is a separate device, and its detector remains disabled.
- Headsets and water coolers. We do not have confirmed USB IDs for them.

## Open questions

- Whether the 12 V connector on controller `1011` remembers the color. OpenRGB controls it in "Direct" mode using a standard effect command, not marking this mode as writing. The other four connectors receive colors via a separate command.

## Sources

We used these projects to document device behavior. We wrote the implementation independently.

- [OpenRGB 1.1](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/CoolerMasterController), GPL-2.0. USB IDs, modes, connector names, and MM712 protocol description.
- [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol), AGPL-3.0, facts only. Captures of the MM710 and MM711 polling rate.
- [coolermaster-usb-protocol](https://github.com/syntactic-spice/coolermaster-usb-protocol/blob/main/docs/PROTOCOL.md). Blocks and status of the MM712.
- [BatteryTray](https://github.com/qu1ncky/BatteryTray/blob/main/src/providers/devices/mice_brands.rs), MIT. The byte that tells an MM712 from an MM731.
- `CMKeyboardDevices.h` from the same directory provides the origin of keyboard numbers: [libcmmk](https://github.com/chmod222/libcmmk), [ck550-macos](https://github.com/vookimedlo/ck550-macos) and [SignalRGB plugins](https://gitlab.com/signalrgb/signal-plugins).

Run `cargo test --locked -p coolermaster --lib`.
