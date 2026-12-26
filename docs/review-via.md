# QmkNgine on Windows

QmkNgine supports QMK firmware keyboards that communicate via Vial or VIA. There is no model list. The keyboard reports its capabilities itself.

**These models still need hardware testing.** We check the documented protocol bytes on simulated keyboards. The protocol is described at [qmk.md](protocols/qmk.md).

## Available settings

| | Vial | VIA |
| --- | --- | --- |
| Effect, brightness, color | yes | yes, in RGB matrix and case lighting |
| Speed | yes | matrix only |
| Single-color lighting | effect and brightness | effect and brightness |
| Live colors | individual color per LED, if firmware has VialRGB | one color for the entire keyboard |
| Keys | first layer and Fn layer | no |

Settings are stored in the keyboard's onboard memory. Live colors only go to the RAM, and when the app releases control, the previous effect returns.

## Detection

- The keyboard must have the HID collection `FF60`, `61`. The app checks this in Windows descriptions without opening devices.
- Other devices also have such a collection. When the page is opened, the keyboard receives only read requests, and the device disappears from the list if it does not answer correctly.
- Keyboards already managed by NubiNgine, DarkNgine, or GeneNgine remain with them. The detector also skips USB vendor IDs that already have dedicated integrations.
- A marker in the serial number lets Vial devices join Shared RGB immediately. VIA keyboards join after opening their device page for the first time, when the hub can check for LEDs.

## Keys

- The panel shows the first layer and the layer reached by the first Fn key. A key can be set as a regular key, multimedia, mouse button, or a layer from 1 to 3. Other actions, such as macros, are treated as "Other" and only change when something else is selected.
- Main block keys take their names from their positions, and the rest by action. A key without a known action, such as Fn, is named after the nearest available key. After restarting the app, such a key outside the main block may have a different name.
- Before writing, the app checks if the key has been changed by Vial in the meantime.
- Dials and macros remain in the Vial application.
- Changing keys also works on a locked Vial keyboard. The app never unlocks it, and bootloader codes, restart, and setting clearing cannot be selected.

## Why VIA remapping is unavailable

The Vial keyboard contains the layout description, while VIA does not even provide the number of rows and columns. Descriptions are located in a separate repository at [the-via/keyboards](https://github.com/the-via/keyboards). The hub neither bundles nor downloads them. The descriptions use GPL-3.0 while NGineHub uses MPL-2.0. Maintaining over two thousand layouts would also require regular updates. You can change keys for such a keyboard in the VIA application.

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
