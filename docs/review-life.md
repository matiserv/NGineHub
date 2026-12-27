# LogiNGine overview and verification

## Hardware

For connection-specific settings on older mice, receiver validation, G-keys and ASTRO headsets, see the [Logitech coverage table](logitech-coverage.md). [ScreenNGine](screen-devices.md) lists the separate display interfaces.

The wired **Logitech G502 HERO** (`046D:C08B`) is supported and tested on Windows. A user confirmed detection and opened the mouse settings on physical hardware. This report covers the wired HERO only. Onboard writes and individual settings still need separate testing.

LogiNGine groups the [HID interfaces](../integrations/life/device/src/hidpp.rs) of a wired mouse by USB parent. For receivers it also keeps the HID++ slot in the [instance key](../integrations/life/core/src/gadget.rs). The [device list](../integrations/life/panel/src/detect.rs) compares cable and radio reports only after validating their connected parents. A unique matching pair can share one entry. Ambiguous matches keep separate entries. Simulated tests cover two G502 HERO mice, repeated unit IDs on LIGHTSPEED and Unifying slots, and a stale wired report after unplugging.

Verification includes identifiers, protocol descriptions, and simulated responses. This review did not exercise the wheel motor, mouse memory writes or games on physical hardware. Historical results for G29 are in [the original integration guide](../integrations/life/README.md).

| Family | What was checked | Limitations |
|---|---|---|
| G25, Driving Force GT, G27, G29 | Identifiers C299, C29A, C29B and C24F and shared range setting 40–900° in [hid-ids.h](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-ids.h) and [hid-lg4ff.c](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-lg4ff.c). | Full position and button reading is implemented for G29. |
| G923 PS | [Mode description](https://github.com/aderumier/logitech-trueforce-linux-driver/blob/master/docs/SYSFS_API.md) confirms C267 before and C266 after switching. | Switching via WinUSB requires testing this hardware version. G920 and G923 Xbox remain on a separate HID++ track. |
| LIGHTSPEED | Comparison with [Solaar](https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/base_usb.py) and [Linux kernel identifiers](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-ids.h) showed no C543 receiver. It was added for receiver device handling. | Nine known receiver identifiers do not guarantee functionality for every paired device. |
| Other receivers | Unifying C52B and C532, Bolt C548, nano family (e.g., C531 and C537 from G602) and C534 from [Solaar](https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/base_usb.py). Number of slots depends on the family. | Not tested on hardware. |
| G300, G600 | Report layout from [libratbag](https://github.com/libratbag/libratbag/tree/master/src) (MIT). | Not tested on hardware. |
| PRO X 2, PRO X 3, G522, G325 | Facts about the Centurion protocol from [HeadsetControl](https://github.com/Sapd/HeadsetControl/tree/master/lib/devices). | No EQ. Persistence is unknown. Not tested on hardware. |
| Mice, keyboards, headsets | Functions are detected in the device. [HID++ implementation](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-logitech-hidpp.c) confirms ping response checking and different meanings for battery status 4 in functions 1000 and 1004. | Protocol details and exclusions are in the [device protocol notes](../integrations/life/URZADZENIA.md). |

## Shared panel and onboard memory

The mouse, keyboard, headset, and speaker have the same settings panel as other brands. It communicates with the HID++ device via an engine, so it does not open a second handle. For G300 and G600 mice and Centurion headsets, the panel opens the device directly for one operation because the engine does not handle these models. Below the shared tabs are editors: lighting controlled by the app, assignments, macros, and mouse memory. The steering wheel retains its own page, and its status and active game profile are now visible on that page.

| Setting | Where it goes |
|---|---|
| DPI, polling rate, lighting, and mouse buttons with 8100 memory in formats 1–5 and 7 | to the active profile, with a backup on disk, readback verification and rollback on error |
| Same in G300 and G600 | to the active profile (one of three), with readback verification |
| Lighting effect via 8070 from version 2 or 8071, when zones report write support | to the device's EEPROM, if it does not have 8100 memory. Readback is available only in 8070 version 3 or later |
| 8040 brightness | in the device, if it reports a write bit |
| Sidetone, equalizer, sleep time, DPI, and polling rate without 8100 memory | the app reapplies them on each connection |
| Centurion | assume settings last until disconnection, as no source confirms persistence |

- A mouse with 8100 memory loads lighting from its active profile at startup and after a profile change. This overrides effects stored in EEPROM, so LogiNGine saves lighting only in the profile.
- Byte 12 in 8070 (1 = write) and in 8071 (3 = write) has different meanings, so every function has its own constant.
- Settings previously enforced by the app are shown as unsaved by the panel. After saving, they remain in the device, and the app stops monitoring them.
- 8071 and older 8070 do not report the saved effect, so only accepting the command is confirmation there.
- 8100 memory in format 7 needs a profile saved once in G HUB. Without it, and in format 6, the panel only shows the profiles. The layout, sources and safeguards are in the [device protocol notes](../integrations/life/URZADZENIA.md#memory-formats-6-and-7). Not tested on hardware.
- There is no support for 8101 memory (G515, G915 X), mice connected through a Powerplay pad, or Centurion equalizer.
- `core/src/catalog.rs` knows 49 mice, 36 keyboards and 25 headsets by USB ID, three more keyboards by wireless ID, and the G560 speakers. Support for models without a known protocol is limited to detection.

## Fixes

- **Shared RGB.** In local HID++ modes 0x8080 and 0x8081, the hardware receives colors calculated based on key positions, while preserving manual exceptions. On compatible revisions 0x8070 and 0x8071, the device determines the zone order. A fixed division and gradient are sent upon setting changes. Two colors and a gradient in breath and cycle effects use transient frames during LogiNGine operation. The mouse memory still stores only the manufacturer's effect parameters. Tests use simulated HID++ responses.

- **G502 HERO detection.** Windows can list the lighting interface (`LAMPARRAY`) alongside the physical USB device, HID interfaces and collections. The shared USB scan ignores those child interfaces. A regression test covers a simulated G502 HERO list, two identical mice on different ports and the lighting interface left alone after disconnection.
- **Mouse controls.** **Mouse settings** groups sensitivity, response and the onboard profile editor when available. **Buttons and wheel** keeps the mouse drawing and adds LogiNGine assignments below the device controls. Save onboard changes in their own section. Software assignments require LogiNGine to be running. **Lighting** and **Macros** retain their own tabs.
- **Other devices.** Selecting an HID++ device narrows the view to its type and identifier, including its receiver slot. The HID++ steering range is available in the device settings.
- **Classic Wheel.** Game profiles are available from the wheel panel. Buttons, G-Shift, and macros require button report handling. G25 and Driving Force GT do not show LED cards. The standalone view retains the full set of tabs.

- **Force Feedback.** In the 35% spring and damping test, the request was 7000/10000. Parameters now reach a maximum of 3500/10000. Coefficients are also limited because the controller may ignore saturation according to [DICONDITION in DirectInput](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ee416601%28v%3Dvs.85%29). The panel test requires reading the position. Lack of DirectInput compliance, several wheels, or owner disconnection interrupts the operation. This is the limit of the request sent by the software. Actual torque on the shaft or stopping distance was not measured.
- **Mouse Memory.** A read error or incorrect checksum does not indicate an empty sector. Copies of all modified sectors are made before writing. After an error, an attempt is made to revert previous writes. Disabling the last saved profile, mismatched button tables, incorrect profile numbers, and corrupted copies have been blocked. Disconnection or loss of power during writing can still prevent data recovery. Version 2 backups require a matching device identity and compatible sector layout. Older copies without those identifiers are retained but cannot be selected for automatic restoration. A restore keeps its own copy of the current state.
- **Configuration and State.** A separate `lifengine.json` file next to the app prevents collision with SteelNGine. In the same directory, old `ustawienia.json` can be read if it contains recognizable wheel settings. The panel and system tray distinguish actual percentage, approximate level, and battery voltage. Changing the profile order preserves the selection by game file name.
- **Background Operation.** The telemetry thread is suspended when not in game. The intermediary thread for every button source and copying the entire device list every preview frame have been removed. A client with preview disabled does not receive frames. The telemetry test uses private shared memory names to avoid changing the running game's data.

## Verification after changes

On Windows, run `cargo test -p lifengine-core -p lifengine-device -p logingine-engine -p lifengine-ets2 -p lifengine`. Tests include, among others, refusal of second write, change rollback, incomplete reports, wheel selection, battery levels, and IPC client independence. Physical confirmation requires checking every revision, disconnecting and reconnecting, and comparing reported states with the device.
