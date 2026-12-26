# CoolNgine on Windows

CoolNgine recognizes Cooler Master hardware by USB ID and illuminates it through a [private OpenRGB session](rgb.md). CoolNgine issues no direct device commands.

**These models still need hardware testing.** Support is based on the OpenRGB 1.1 source, and testing does not require connected devices.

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

## Strip length

Headers on controllers `1011` and `1000` initially report zero LEDs. The hub transfers lengths from the user's OpenRGB settings if the model, USB port, and connector name match. This only happens in a private session and only for empty connectors. The Small ARGB controller without a saved length has no LEDs, so it will not appear in the lighting. In that case, only the 12 V header works on controller `1011`.

A1 controllers provide their own length, so the hub does not change it. The hub never changes lengths when connected to your own OpenRGB server.

## Detection only

| Model | Reason |
| --- | --- |
| MK850, SK620 Black and White | OpenRGB 1.1 has a detector for them, but it creates no controller |
| CK351, CK570 V2, CK720, CK721, CK721 Line, MK721, MK770, SK631, SK651 | OpenRGB only knows the USB ID |
| MM531 | the detector is disabled in OpenRGB |

## Unsupported features

- DPI, polling rates, batteries, and button assignments. The MM712 protocol description in OpenRGB covers lighting, profile change, and write, but for other mice, we did not find any description.
- The AMD Wraith Prism cooler. It has a Cooler Master vendor ID, but it is a separate device, and its detector remains disabled.
- Headsets and water coolers. We do not have confirmed USB IDs for them.

## Open questions

- Whether the 12 V connector on controller `1011` remembers the color. OpenRGB controls it in "Direct" mode using a standard effect command, not marking this mode as writing. The other four connectors receive colors via a separate command.

## Sources

We used these projects to document device behavior. We wrote the implementation independently.

- [OpenRGB 1.1](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/CoolerMasterController), GPL-2.0. USB IDs, modes, connector names, and MM712 protocol description.
- `CMKeyboardDevices.h` from the same directory provides the origin of keyboard numbers: [libcmmk](https://github.com/chmod222/libcmmk), [ck550-macos](https://github.com/vookimedlo/ck550-macos) and [SignalRGB plugins](https://gitlab.com/signalrgb/signal-plugins).

Run `cargo test --locked -p coolermaster --lib`.
