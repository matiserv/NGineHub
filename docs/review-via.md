# QmkNGine on Windows

QmkNGine supports QMK firmware keyboards that communicate via Vial or VIA. They report their capabilities themselves. It also supports selected keyboards with stock firmware, including Keychron HE, AULA, MCHOSE, MADLIONS, Attack Shark, Redragon and Glorious GMMK. See [keyboard controls](keyboard-controls.md) for the models and their limits.

**Most of these models still need hardware testing.** On a real Keychron Q6 Ultra 8K we tested recognition, the receiver and changing the polling rate. For the rest we check the documented protocol bytes on simulated keyboards. The protocol is described at [qmk.md](protocols/qmk.md).

## Vial and VIA settings

| | Vial | VIA |
| --- | --- | --- |
| Effect, brightness, color | yes | yes, in RGB matrix and case lighting |
| Speed | yes | matrix only |
| Single-color lighting | effect and brightness | effect and brightness |
| Live colors | individual color per LED, if firmware has VialRGB | one color for the entire keyboard |
| Keys | first layer and Fn layer | all layers on Anvil Native, Keychron K3 Max and Keychron HE, and on other boards with a [local VIA definition](#keys-over-via) |

Keychron keyboards with stock firmware also show the polling rate, up to 8000 Hz. Newer ones keep separate values for the cable and the 2.4 GHz receiver. A change was tested on a Q6 Ultra 8K over its receiver, for both values. The commands match [Keychron's firmware](https://github.com/Keychron/qmk_firmware/blob/2025q3/keyboards/keychron/common/usb_report_rate.c) and Keychron Launcher.

Settings are stored in the keyboard's onboard memory. Live colors only go to the RAM, and when the app releases control, the previous effect returns.

## Detection

- Vial and VIA keyboards need the HID collection `FF60`, `61`. Keyboards with stock firmware are matched by their own USB IDs and collections. The app checks this in Windows descriptions without opening devices.
- Other devices also have such a collection. When the page is opened, the keyboard receives only read requests, and the device disappears from the list if it does not answer correctly.
- Keyboards already managed by NubiNGine, DarkNGine, or GeneNGine remain with them. The detector also skips USB vendor IDs that already have dedicated integrations.
- A Keychron Ultra-Link 8K `3434:D028` or Link `3434:D030` receiver reports only its own name and stays silent while the keyboard is on the cable. The hub remembers the pair the first time one keyboard and one receiver are connected together. From then on there is one card: the keyboard on the cable, or the same model marked `(2.4 GHz)`. Its place on the desk and its look move with it. When the device page opens, one request checks the pair. The Ultra-Link 8K names the keyboard it is paired with, even when that keyboard is off or on the cable. If one keyboard is working through it, the page and its drawing use that model without connecting a cable first. A receiver without this command is asked for its version instead. If it answers while the keyboard is on the cable, another keyboard uses the receiver, so both get their own cards.
- Live colors over a receiver run at up to 30 frames per second by default. Over VIA the hue and the brightness are separate commands, each up to 30 ms on the radio link, so only the one that changed is sent. One lost reply repeats the frame. Three in a row mean that the keyboard is asleep. Every keyboard has its own queue, so a silent receiver does not slow down a keyboard on the cable.
- A marker in the serial number lets Vial devices join Shared RGB immediately. VIA keyboards join after opening their device page for the first time, when the hub can check for LEDs. The hub remembers the result, also after a restart. A Keychron keyboard checked on the cable stays in Shared RGB when it switches to its receiver, and the other way round.

## Keys over Vial

- The panel shows the first layer and the layer reached by the first Fn key. A key can be set as a regular key, multimedia, mouse button, or a layer from 1 to 3. Other actions, such as macros, are treated as "Other" and only change when something else is selected.
- Main block keys take their names from their positions, and the rest by action. A key without a known action, such as Fn, is named after the nearest available key. After restarting the app, such a key outside the main block may have a different name.
- Before writing, the app checks if the key has been changed by Vial in the meantime.
- Dials and macros of Vial keyboards remain in the Vial application.
- Changing keys also works on a locked Vial keyboard. The app never unlocks it, and bootloader codes, restart, and setting clearing cannot be selected.

## Keys over VIA

A Vial keyboard contains the layout description, while VIA does not even report the number of rows and columns. NGineHub knows the matrix of the models listed above. For any other board, put its VIA JSON definition in the data directory as `via/vid-pid.json`. The [keyboard controls](keyboard-controls.md#qmkngine) page describes the file and its limits. Encoders can be assigned when the definition marks them.

Definitions are published at [the-via/keyboards](https://github.com/the-via/keyboards). The hub neither bundles nor downloads them, because they use GPL-3.0 while NGineHub uses MPL-2.0.

## Battery of Keychron keyboards

The app does not show it over the cable or the 2.4 GHz receiver, because the stock firmware does not report it there. Over Bluetooth Windows knows the level, and the hub shows it after you turn on **Bluetooth LE battery** in the settings.

- The [official command list](https://github.com/Keychron/qmk_firmware/blob/2025q3/keyboards/keychron/common/keychron_raw_hid.h) has no battery command. Two proposals to add one, [477](https://github.com/Keychron/qmk_firmware/pull/477) and [504](https://github.com/Keychron/qmk_firmware/pull/504), were not merged as of December 2026. Programs that read it need a modified firmware.
- Some descriptions give `A7 31` for the Q6 Ultra 8K. We tried it on firmware `v1.0.4-ZK`, over the cable and the receiver. The keyboard returns zeros for this request, and also for requests that only a mouse supports, such as DPI. The command does work on the Nape Pro trackball.

## Open questions

- Which effects the VIA firmware supports. The panel shows their numbers, and if the keyboard does not have the effect, the previous one returns, and the panel reports that the changes were not confirmed.
- If the keyboard has both a matrix and case lighting, the panel shows only the first one.
- How the firmware with its own modified protocol will behave. Unknown VIA or Vial versions are unsupported.

## Keyboard layout data

The layout description is packed in XZ. It is unpacked by [lzma-rust2](https://crates.io/crates/lzma-rust2), a pure Rust library under the Apache-2.0 license. The app limits the archive to 32 KiB, 1 MiB after unpacking, a 64x64 matrix, and 512 keys. A corrupted description only affects key changes. Lighting continues to work.

## Sources

We used these projects to document the protocol. We wrote the implementation independently.

- [QMK](https://github.com/qmk/qmk_firmware), `quantum/via.c` and key codes.
- [vial-qmk](https://github.com/vial-kb/vial-qmk), `quantum/vial.c`, `via.c` and `vialrgb.c`.
- [vial-gui](https://github.com/vial-kb/vial-gui): layout description, variants, and key codes in both versions.
- [VIA Application](https://github.com/the-via/app): protocol versions, lighting channels, and effect menus.

Run `cargo test --locked -p via --lib`.
