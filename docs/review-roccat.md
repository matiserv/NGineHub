# RocNGine on Windows

RocNGine communicates with ROCCAT and Turtle Beach devices without Swarm and Swarm II. Most models use HID feature reports, where the first byte is the command number. Kone Pro Air, Kain 200, and Stealth 600 have separate protocols.

See [additional ROCCAT coverage](roccat-coverage.md) for Kone XP Air and its dock, Burst Pro Air, Kone Pure Ultra, Savu, Elo, Syn Pro Air and Torch. The [0.4.3 changes](v0.4.3.md) include Kiro and Syn Max Air.

**These models still need hardware testing.** Tests check the documented protocol bytes on simulated devices. For Kova, Tyon, Kone EMP, Kain 120, and Kone AIMO Remastered, tests use profiles recorded from actual mice.

## Available settings

Kiro (2C38) edits the stored CPI stages, polling rate and supported button and lighting fields in its existing profile. Syn Max Air (3A3F) reports battery level and charging on a validated reply. The receiver does not expose dock configuration here.

| Devices | Settings | Live colors |
| --- | --- | --- |
| Kone AIMO, Kone AIMO Remastered | profile, DPI levels, polling rate, angle snapping, button reaction time, brightness | 11 zones |
| Kone XP | profile, DPI levels, polling rate, angle snapping, brightness, LED shutoff | 20 zones |
| Kone Pro | profile, DPI levels, polling rate, button reaction time, brightness | left and right side |
| Kain 120, Burst Pro | profile, DPI levels, polling rate, brightness | scroll wheel and logo |
| Kain 100, Burst Core | profile, polling rate, brightness | scroll wheel |
| Kone EMP | profile, DPI levels, polling rate | left and right side |
| Kova, Kova AIMO, Nyth, Tyon | profile, DPI levels, polling rate | one color for the entire mouse |
| Kone Pro Air | DPI levels, polling rate, angle snapping, button reaction time, LED shutoff, battery | no |
| Kain 200 | battery only | no |
| Vulcan 100, 120, TKL, Pro, TKL Pro, II, II Mini, II Max, Pyro, Turtle Beach Vulcan II, II TKL, and II TKL Pro | none | each key separately |
| Ryos MK FX | none | each key, but only 7 levels per color |
| Ryos MK, MK Glow, TKL | select one of five current profiles | none |
| Ryos MK Pro, TKL Pro | select one of five current profiles | on/off per key, see [wire format and limitations](roccat-coverage.md) |
| Magma, Magma Mini | none | 5 zones |
| Horde AIMO | none | 6 zones |
| Sense AIMO, Sense AIMO XXL | none | left and right side |
| Turtle Beach Stealth 600 Gen 3 | microphone monitoring and sensitivity, notification volume, sleep, battery | not applicable |

The full list with USB IDs is in the [catalog](../integrations/roccat/src/catalog.rs), and protocols are in [protocols/](../integrations/roccat/src/protocols/).

DPI level lists cannot be shortened if the mouse has, for example, only the second and fourth levels enabled. The panel then shows only the values. Vertical sensitivity can only be seen if it differs from the horizontal one.

## Onboard memory

- Mice save settings in a selected profile in their onboard memory. The app reads the entire profile, modifies the bytes of selected settings, calculates a checksum, and verifies the result upon writing. Buttons, macros, and saved effects remain unchanged.
- Button reaction time in Kone Pro is common for all profiles.
- An incorrect checksum, different profile number, or out-of-range value interrupts the read. The app does not write anything without a correct read.
- Kone Pro Air does not have a checksum, so the app checks the range of each field, and unknown bytes are returned unchanged.
- The app lacks update, boot mode, reset, pairing, calibration, macro, or button saving commands. Tests check the list of reports used for colors and for Kone Pro Air. In Stealth 600, only four settings can be saved.

## Live colors

Live colors use a separate command. On completion, error or closing, the driver requests hardware control where the protocol supports it. The new headset, microphone and dock drivers end with a black frame. The device panel describes the behavior for each model.

- Kova, Nyth, and Tyon accept one color for all LEDs via Talk FX.
- Keys outside the shared layout, such as the key next to the left Shift, Print Screen, menu, and multimedia, take the color of adjacent keys.
- Vulcan II Max has a second LED under some keys. This LED takes the color of its key, and the wrist rest takes the color of the bottom row.
- Starting with firmware 1.16, Vulcan Pro and newer models encode the frame length differently, so the app first reads the version. If this fails, colors are not sent.
- Sense AIMO always reverts to the first profile because the active one cannot be read.

## Swarm and OpenRGB

Close Swarm or Swarm II before changing settings. Both programs first select a profile and then read it, so they may interfere with each other. The app does not detect this but rejects the profile with a different number.

NGineHub's private OpenRGB package excludes ROCCAT and Turtle Beach detectors. Direct lighting also yields to a detected external OpenRGB session. The [ownership rules](rgb-ownership.md) describe the checks, timing and release behavior.

## Detection only

| Model | Reason |
| --- | --- |
| Kone Air, Pure Air, Pure SEL, Kone Pure SE and SEL, Owl-Eye | no confirmed protocol description |
| Leadr | the description was created without checking on the mouse |
| Vulcan 80, Vulcan II Mini Air, Horde | no live color description |
| Turtle Beach KP7 | we do not know how to release LED control |
| Elo 7.1 Air `3A39`, Syn Pro Air `3A3D`, Khan AIMO | no confirmed setting description for these IDs |

For Turtle Beach Kone II, Burst II Air, Stealth 700, Stealth Pro, and Atlas headsets, we did not find either USB IDs or a protocol description, so they are not on the list. We also do not yet support older Kone, Pyra, and Lua mice, or Isku, Suora, Sova, and Skeltr keyboards.

## Open questions

- Whether the HID page numbers match. For Kain 100 and 120, Nyth, Kone EMP, and Ryos MK FX, sources do not provide them, so the app selects a collection by report ID. Incorrect selection results in no response, not a write.
- How sensitivity is encoded for Kain 100 and Burst Core. The panel does not show DPI levels in them.
- How to set the button reaction time in Kone XP. Sources provide different information, so the panel does not show it.
- The positions of the U and P keys on Vulcan II Max. OpenRGB and SignalRGB swap them, and the app uses the OpenRGB order.
- Whether the Stealth 600 for consoles works the same way. We support the PC version, known from one project that was tested on hardware.

## Sources

We used these projects to document the protocols. We wrote the implementation independently.

- [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), Roccat and TurtleBeach drivers.
- [SignalRGB Plugins](https://gitlab.com/signalrgb/signal-plugins), LED order and setting layout for newer mice.
- [Eruption](https://github.com/eruption-project/eruption), USB IDs, Kain 200 and Kone Pro Air.
- [rockcat-swarm](https://github.com/crt0512/rockcat-swarm), recordings and mouse setting layout, Talk FX, Ryos MK FX and Horde AIMO.
- [rossat-swarm](https://github.com/TheElevatedOne/rossat-swarm), Kone AIMO Remastered.
- [roccat-tools](https://github.com/ngg/roccat-tools), Kova, Nyth, Tyon, Kone EMP and Ryos.
- [roccat-konepro-linux](https://github.com/Tobbesson/roccat-konepro-linux), Kone Pro.
- [rka-control](https://github.com/Squ1dd13/rka-control), Kone AIMO.
- [tb-stealth600](https://github.com/Jcbeleno/tb-stealth600), Stealth 600 Gen 3.
- [HeadsetControl](https://github.com/Sapd/HeadsetControl), Elo 7.1 headsets.

Run `cargo test --locked -p roccat --lib`.
