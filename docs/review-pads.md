# PadNGine on Windows and Linux

PadNGine shows the battery of game controllers, tests buttons and sticks, and changes what the maker lets a program change. The list with USB IDs is in the [catalog](../integrations/pads/src/catalog.rs), protocols are in [protocols/](../integrations/pads/src/protocols/) and the shared model is in [gamepad.rs](../core/runtime/src/gamepad.rs).

**We have no hardware test results for these models.** Tests check the documented protocol bytes on simulated controllers.

## What each controller offers

| Controllers | Connection | Battery | Test and vibration | Settings | Stick calibration |
| --- | --- | --- | --- | --- | --- |
| DualShock 4 (both versions), Sony USB adapter | USB, Bluetooth | 10% steps, charging | sticks, triggers, buttons, 2 motors | light bar | on USB, saved after confirmation. Not through the adapter. |
| DualSense | USB, Bluetooth | 10% steps, charging | as above | light bar, player lights, mute light, vibration and trigger effect strength, an effect for each trigger | on USB, saved after confirmation |
| DualSense Edge | USB, Bluetooth | 10% steps, charging | as above | as above | on USB, until the controller is turned off |
| Xbox One, One S, Series, Elite, Elite 2 | cable, Xbox adapter, Bluetooth | exact percentage on Bluetooth Low Energy, otherwise four levels | sticks, triggers, buttons, 4 motors | none | in Microsoft's Xbox Accessories app only |
| Xbox 360, wireless receiver | cable, receiver | four levels | sticks, triggers, buttons, 2 motors | none | none |
| Xbox Adaptive Controller | cable, Bluetooth | as Xbox One | sticks, triggers, buttons | none | none |
| Switch Pro Controller | USB, Bluetooth | 5 levels, charging | sticks, buttons, vibration | player lights | saved after confirmation, factory reset |
| Joy-Con (L), (R) | Bluetooth | 5 levels, charging | stick, buttons, vibration | player lights | as above |
| Steam Controller (2015) | receiver | percentage | stick, triggers, buttons | none | none |
| Steam Controller (2026) | cable, puck | percentage, charging | sticks, triggers, buttons | none | none |
| [Other brands](#other-brands) | mostly their own receiver | see below | through Windows | [seven models](#settings-of-other-brands) | none |

The Xbox controllers need Windows, because Windows reads them for every program. On Linux they are listed without settings. All other controllers use the same code on both systems, apart from the test and vibration of other brands.

The [Linux access rules](linux.md#hid-permissions) match USB IDs. A controller on Bluetooth has no such parent device, so it may need its own rule. The `steam-devices` package of many distributions contains one for Sony and Nintendo controllers.

## When a Bluetooth controller sends short reports

DualShock 4 and DualSense start with short reports on Bluetooth. These have no battery level. NGineHub first listens to what the controller sends:

1. Full reports are already arriving, for example because a game or Steam asked for them. NGineHub reads the battery and sends nothing.
2. Only short reports arrive and a full-screen game or app is running. NGineHub leaves the controller alone and tries again later.
3. Only short reports arrive and nothing runs in full screen. NGineHub reads the motion sensor calibration, which makes the controller switch to full reports. Nothing is written.

The full mode lasts until the controller is turned off. An old game that only knows short reports can then stop responding to the controller. Turning the controller off and on again brings the short mode back.

Switch controllers answer a battery question without changing the mode. The button test on Bluetooth switches the mode and restores the previous one when you close the tab.

## Stick calibration

The **Calibration** tab shows the steps and a live view of both sticks. For a controller without calibration it says why. Calibration writes to the controller only after a click on **Save to controller**. Until then you can test the new values and cancel.

**DualShock 4 and DualSense** use the service commands known from [dualshock-tools](https://github.com/dualshock-tools/dualshock-tools.github.io). Permanent memory stays locked while you calibrate. Saving unlocks it, stores the values and locks it again. NGineHub reads the lock back after every change and reports an error if it does not match. It refuses to start when:

- the controller is connected by Bluetooth or through the Sony adapter,
- the battery is below 25%,
- it does not answer like an original controller. Copies can freeze on service commands,
- the DualSense firmware is from 2020 or 2021. dualshock-tools treats it as outdated and refuses it too. Update it in Sony's app first.

Before the first save on a DualSense, NGineHub stores the old values in `pads.json` in its data directory. **Restore first calibration** writes them back. DualShock 4 cannot report its values, so this button is not available for it.

The stick modules of **DualSense Edge** have their own write protection, so the new values disappear when the controller is turned off.

**Switch controllers** have a separate place for your own calibration next to the factory one. NGineHub writes only the 11 bytes for each stick at `8010` and `801B`, reads them back, and restores the earlier bytes if they differ. **Restore factory calibration** clears the same bytes, as the console does. Other addresses are rejected in code, because a wrong write can disable the controller. Controllers that identify themselves as another type, and those with a low battery and no cable, are refused.

Calibration cannot fix a worn stick. It moves the centre and the range that the controller reports.

## What NGineHub never sends

- Firmware updates, serial numbers, Bluetooth addresses and pairing data.
- DualSense trigger modes meant for service. They can lock a trigger until the reset button is pressed.
- Feature reports `70` to `75` and shipment mode of Switch controllers.
- Commands to Steam Controllers. Steam uses the same channel, so NGineHub only listens.
- The HOME light of Switch controllers. Some licensed controllers turn off when they receive this command.

## Which Xbox controller is which

Windows numbers controllers from 0 to 3 without naming them. NGineHub matches the model number that Windows reports for each place. When two controllers of the same model are connected, the test and vibration stay off, so that the wrong one never reacts. The Xbox button is not visible to programs through this interface.

## Other brands

NGineHub asks each controller for its battery and, on the models [listed below](#settings-of-other-brands), for its settings. On Windows, the test and vibration use the same interface as Xbox controllers, except for NVIDIA SHIELD.

| Controller | USB ID | Battery | Where the reply comes from |
| --- | --- | --- | --- |
| 8BitDo Ultimate 2 Wireless | `2DC8:310B`, `6013` | percentage, charging | two independent projects |
| 8BitDo Ultimate 3C+ | `2DC8:2069` | percentage | two owners |
| Flydigi Vader 5 Pro | `37D7:2401` | 20% steps, no level while charging | an owner's log |
| Flydigi Apex 5 | `37D7:2501` | 20% steps, no level while charging | captured reply |
| Flydigi Apex 6 | `37D7:2502` | 10% steps, no level while charging | protocol notes of one project |
| GameSir Cyclone 2 | `3537:101D`, `1053`, `102A`, `100B` | percentage, charging | two independent projects. The controller reports it only when a program asks. |
| GameSir G7 Pro 8K PC | `3537:10C7`, `10C8` and five other pairs, see the [catalog](../integrations/pads/src/catalog.rs) | percentage, charging | read on hardware by one project |
| GameSir Nova 2, Nova 2 Lite | `3537:1098`, `100F` | percentage, no level while charging | captured reply |
| GameSir Nova Vision | `3537:10BD`, `1141` | percentage, charging | captured on the receiver, the cable follows the maker's app |
| GameSir Super Nova, Tarantula Pro | `3537:103E` | percentage | protocol notes of one project |
| BEITONG KP40D | `20BC:515C` | percentage, charging | captured reply |
| ASUS ROG Raikiri II | `0B05:1C92`, `1C91` | percentage, charging | compared with the maker's app on the receiver. The cable is not confirmed. |
| BIGBIG WON Rainbow 2 Pro, Black Shark | `413D:2104` | percentage, charging | read on hardware |
| LeadJoy Saber Plus | `4131:3519` | percentage, charging | read on hardware |
| NVIDIA SHIELD Controller | `0955:7214` | percentage, charging, on USB | Linux driver |

### Settings of other brands

These settings are stored in the controller and also work without NGineHub. Authors or contributors of the projects listed under [Sources](#sources) configured each of these models on real hardware. Not every single control has its own recorded test, and we have not repeated them ourselves.

| Controller | Profiles | Buttons | Sticks and triggers | Vibration | Lighting | Other |
| --- | --- | --- | --- | --- | --- | --- |
| 8BitDo Ultimate 2 Wireless | 3, each can be turned on or off. The button on the controller switches them. | all 22, with the four extra ones | dead zone, end of range, inverted axes, swapped sticks, triggers, or stick and D-pad | 2 motors | off, static, dynamic, wheel, colors, speed | |
| Flydigi Apex 5 | 4 | 23, including M1-M4, LM and RM | dead zone, end of range, curve and shape of each stick, resolution, automatic centering | 2 motors | off, static, breathing, spectrum, rainbow, color, brightness, speed | sleep |
| Flydigi Vader 5 Pro, firmware 7.1 | 4 | as Apex 5, with C and Z | as Apex 5 | 4 motors | as Apex 5 | sleep |
| GameSir Cyclone 2 | 4 | 19, including L4 and R4 | dead zone, end of range, curve, shape and inverted axes of each stick, quick release of each trigger | 2 motors | off, static, rainbow, flow, pulse, color, brightness, speed | polling rate, sleep, D-pad without diagonals |
| GameSir G7 Pro 8K PC | 4 | 17, including L4, R4, L5 and R5 | dead zone, end of range and shape of each stick, resolution, quick release of each trigger | 2 motors | off, static, spectrum, rainbow, a color for each quarter of the ring, brightness | polling rate up to 8000 Hz, sleep |
| GameSir Nova 2 Lite | none | 19, including L4 and R4 | as Cyclone 2, without inverted axes | 2 motors in 25% steps | none | D-pad without diagonals, swapped left stick and D-pad |
| GameSir Super Nova, on its receiver | none | 19, including L4 and R4 | dead zone | 2 motors in 25% steps | none | |

**How a change is saved.** NGineHub writes only after you click **Save**:

1. It reads everything again. If another program or a button on the controller has changed something, it stops and asks you to read the settings again.
2. It changes only the fields you edited. Everything else goes back as it was read.
3. It reads the controller once more and compares. If anything differs, it writes the previous values back and reports an error.

**When only the battery is shown.** The controller may have different firmware or another memory layout. NGineHub checks the model number that the controller reports, the layout version and the range of each value. If any of them is unknown, it sends nothing except the questions.

**What stays as it was.** Macros, turbo, motion sensor settings and shortcuts for keyboard keys cannot be edited here. A button with a macro is not on the list. A shortcut appears as **Other** until you choose something else.

**Things to know about each brand:**

- **8BitDo.** When the active profile is turned off, the controller uses its built-in one. NGineHub then shows only the profile switches. Turn one on, save, and select it with the profile button.
- **Flydigi.** Asking for another profile switches the controller to it and drops unsaved edits, so NGineHub reads only the active one. A factory animation of the lights cannot be drawn again after you choose another effect.
- **GameSir Cyclone 2.** The lights are shared by all profiles. The controller has room for several animations. NGineHub changes the one that is playing.
- **GameSir G7 Pro 8K PC.** The controller leaves USB for about two seconds after a new polling rate, and after switching to a profile with another rate. NGineHub waits for it. The ring stores only hue and saturation, so dark colors appear in full brightness.
- **GameSir Super Nova.** The dead zone moves the points of the curve, as in the maker's app. It is limited to 20 percentage points before the end of the range, because a narrower range would flatten the curve permanently.

## Left out

| Controllers | Reason |
| --- | --- |
| Settings of Flydigi Apex 6 and Vader 5 Pro with firmware 7.2 | They use a newer protocol, known from a single project. Only the battery is shown. |
| Settings of GameSir Nova Vision and Tarantula Pro | Nobody has confirmed a write. Super Nova and Tarantula Pro share a receiver, so NGineHub checks which one answers. |
| GameSir G7 Pro (without 8K), G7 SE, Kaleid | Their settings need a different USB driver than the one games use. |
| GameSir Tarantula Pro 8K | A wired controller without a battery. Its settings are not supported yet. |
| Switching the active 8BitDo profile from the computer | No known command. |
| GameSir T3XS, Cyclone 3, Nova 3 S, MOJHON Gale 2 | Known only from the maker's app. No reply recorded from a real controller. |
| Other BEITONG receivers | The sources disagree on the format for each ID. |
| 8BitDo Ultimate 2C | The receiver does not report the battery. |
| 8BitDo controllers in D-input mode | The battery arrives only after switching the controller to another report mode. |
| Third-party Xbox One and Series controllers | Windows shows them in games, but their IDs are not in the catalogue. |
| DualSense Edge profiles | The sources leave some fields and the default profile unexplained. |

## Sources

Checked on December 31, 2026. GPL sources and sources without a license were used for facts only. NGineHub contains no code from any of them. Effect frames and curve presets are numbers that the maker's apps write to the controller.

| Source | License | Used for |
| --- | --- | --- |
| [dualshock-tools](https://github.com/dualshock-tools/dualshock-tools.github.io), copyright 2024 the_al | MIT | stick calibration of Sony controllers |
| [SDL](https://github.com/libsdl-org/SDL) | zlib | reports of Sony, Nintendo, Steam and Xbox controllers |
| [dualsense-tester](https://github.com/daidr/dualsense-tester), copyright 2023 daidr | MIT | DualSense reports |
| [Trigger effect notes](https://gist.github.com/Nielk1/6d54cc2c00d2201ccb8c2720ad7538db) by Nielk1 | MIT | DualSense trigger effects |
| [jc_toolkit](https://github.com/CTCaer/jc_toolkit) | MIT | calibration of Switch controllers |
| [BatteryTray](https://github.com/qu1ncky/BatteryTray), copyright 2026 qu1ncky | MIT | battery of Steam controllers and other brands, recorded replies |
| [Battery Hub](https://github.com/battery-hub/battery-hub), copyright 2026 Battery Hub contributors | MIT | battery of 8BitDo Ultimate 3C+, Nova Vision, Raikiri II, Rainbow 2 Pro and LeadJoy |
| [8bitdo-ultimate2-linux](https://github.com/MiguelSanzBr/8bitdo-ultimate2-linux), copyright 2026 Miguel Sanz | MIT | settings of 8BitDo Ultimate 2 Wireless |
| [gamesir-cyclone2-linux](https://github.com/MiguelSanzBr/gamesir-cyclone2-linux), copyright 2026 Miguel Sanz | MIT | settings and battery of GameSir Cyclone 2 |
| [Deadband](https://github.com/broroeror/deadband), copyright 2026 broroeror | MIT | settings of GameSir Cyclone 2, G7 Pro 8K PC, Nova 2 Lite and Super Nova |
| [openflydigi](https://github.com/mkaliaha/openflydigi) | documentation CC0-1.0, code MIT | settings of Flydigi Apex 5 |
| [OpenVader](https://github.com/FilipVajgand/openvader), copyright 2026 OpenVader contributors | MIT | settings of Flydigi Vader 5 Pro |
| [Linux drivers](https://github.com/torvalds/linux/tree/master/drivers/hid) | GPL-2.0-or-later | facts about reports and calibration |
| [dualsensectl](https://github.com/nowrep/dualsensectl) | GPL-2.0-or-later | facts about lights |
| [sc-controller](https://github.com/C0rn3j/sc-controller) | GPL-2.0-only | facts about Steam Controller reports |
| [Switch reverse engineering notes](https://github.com/dekuNukem/Nintendo_Switch_Reverse_Engineering) | none stated | facts about Switch commands and memory |
| [XInput](https://learn.microsoft.com/en-us/windows/win32/api/xinput/), [Windows.Gaming.Input](https://learn.microsoft.com/en-us/uwp/api/windows.gaming.input) | Microsoft documentation | Xbox controllers on Windows |
