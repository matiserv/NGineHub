# WootNGine on Windows

WootNGine controls per-key lighting, switches profiles and edits magnetic switch settings on supported ARM firmware.

**These models still need hardware testing.** Tests check the documented protocol bytes on a simulated keyboard.

## Available settings

| Models | USB IDs `31E3` | Live colors | Profiles |
| --- | --- | --- | --- |
| One, Two | `1100`, `1200` | yes | yes |
| Two Lekker Edition, Two HE, Two HE (ARM) | `1210`, `1220`, `1230` | yes | yes |
| 60HE, 60HE (ARM), 60HE+, 60HE v2 | `1300`, `1310`, `1320`, `1340` | yes | yes |
| 80HE, 80HE+ | `1400`, `1410` | yes | yes |
| UwU RGB | `1510` | yes, three keys and 14 strip LEDs | yes |
| UwU | `1500` | no RGB LEDs | yes |

The game controller mode changes the last digit of the number to 1 or 2. The app treats these numbers as the same keyboard. A final F indicates firmware update mode, and the app does not touch such a device.

On the numbered ARM interface (`FF55`), firmware 2.2 or newer in the 2.x series can expose actuation, Rapid Trigger defaults, debounce and per-switch actuation. Per-switch Rapid Trigger groups require firmware 2.10 or later and the separate query `0x3D`. The app does not infer a key's settings from an empty legacy `0x36` reply. A user-initiated Apply can write flash. Active-slot checks, readback and preservation of unknown fields protect existing settings. See [keyboard controls](keyboard-controls.md) for the ten-second travel preview and the separate Windows Xbox output.

## DKS and SOCD

The editor requires a numbered ARM keyboard in the Two HE ARM, 60HE ARM, 60HE+, 60HE v2, 80HE or 80HE+ family, a readable onboard profile and a complete advanced-key table. Open **Response** and choose one switch. Linked profiles are excluded. The editor changes the main layer and retains other layers.

| First supported firmware in the 2.x series | Additional controls |
| --- | --- |
| 2.5.0 | DKS assignments and timing |
| 2.9.0 | Secondary DKS depth and 2-in-1 when the per-key threshold is available |
| 2.9.1 | SOCD pairs, priority and the bottom-out option |
| 2.13.0 | 14-bit travel encoding for new values |

Depths use the nominal 4 mm Hall switch scale. A different or shortened switch may have a different physical travel. The app does not read custom switch calibration. Firmware up to 2.12 uses 8-bit values and a 0.1 mm step. The 14-bit editor uses 0.05 mm steps. The per-key threshold reader supports sparse entries and complete 6 × 21 matrices. Unknown formats disable threshold editing. Changing an assignment retains its untouched raw threshold, even if the displayed value was rounded.

* **DKS** lets you select four keyboard outputs and their timing during press, bottom, lift and release. Each output offers 34 timing patterns including Off. Extra choices use the timeline symbols in travel order. A dot (●) taps the key, ↓ holds it, ↑ releases it and · leaves it idle. With per-key actuation available the first threshold is that key's actuation point. The second must be deeper. **2-in-1** creates a held action and adds a second output at the deeper threshold. Keyboard IDs map to Wootility binding IDs, which differ from HID usages. Unrecognised outputs and unsupported action patterns are preserved.
* **SOCD** lets you choose the second key, send both, cancel both, prioritise either key or use the last input. A separate switch allows both inputs when both keys bottom out. Edit the pair on the first key. A second pair or DKS cannot use either key at the same time. To remove an entry, select **None** as its function. The save summary includes the old and new partners.
* **Save to device** stages the complete table on the active profile and asks the device to persist it. The table can contain up to 40 entries including other layers and unsupported functions. Keep the keyboard connected and do not switch banks during a save. The hub checks the active profile between reports and compares the subsequent read with the intended table. A failed transfer can leave partial changes in working memory. Read again before retrying.

Run `cargo run --locked -p nginehub --example preview -- --device --wooting` on Windows for a memory-only example with an A/D pair and a W + Shift DKS sequence. No HID reports are sent by this sample. The protocol tests simulate both depth formats, firmware gates, multi-page transfers, collisions, ignored saves, linked profiles and bank changes. On each real model, verify both press and release directions, hold timing, profile changes, unplug/reconnect persistence and retention of unrelated assignments.

## Firmware 1.x

One `03EB:FF01` and Two `03EB:FF02` support live per-key color on usage page `1337`.
The app sends four or five 128-byte reports plus a zero HID report number. Each report carries 96 PWM bytes and a little-endian CRC-16/XMODEM. The app restores the built-in effect on release. Four slots support selection with readback, and the digital actuation point is readable on a 0–255 scale. See [protocol sources and verification](keyboard-coverage.md).

## Protocol

The HID usage page determines the protocol. Windows provides report lengths.

| | Usage page `1337` | Usage page `FF55` |
| --- | --- | --- |
| Command, Feature report | `00 D0 DA`, number, profile, `00 00 00` | `01 D1 DA`, number, profile, `00 00 00` |
| Response, Input report | `D0 DA`, number, state, length, data | `01 D1 DA`, number, state, length (2 bytes), data |
| Colors, Output report | `D0 DA 0B` and 126 colors, one 256 B report or four 64 B reports | report 5: `D1 DA 0B` and 126 colors |

The color has 16 bits: five red, six green, and five blue, least significant byte first. The grid has 6 rows and 21 columns. State `66` means rejection.

Ordinary Feature commands read data or change working memory. A test guards that list. On supported ARM firmware, **Apply** can also send profile messages `11`, `15`, `17` and `1D` (hex), which can write flash. Advanced keys have a separate path. Feature `34` reads consecutive parts by index, Output `18` stages up to ten entries per part with the start offset and total, and Feature `35` saves to the checked onboard slot. An empty table uses a zero-length payload.

| Number | Meaning |
| --- | --- |
| 9 | number of profiles on usage page `1337` |
| 11 | active profile |
| 23, 38 | enable profile and load it to RAM |
| 29 | load profile colors |
| 32 | return to native keyboard colors |
| 33 | start working with colors |
| 1, 39 | firmware version and keyboard information |
| 49, 51, 52, 61 | read actuation, global settings, advanced key entries and Rapid Trigger groups on ARM firmware |
| 5, 7, 12 | active profile, profile colors and digital actuation on firmware 1.x |
| 55 | profile name. On usage page `FF55`, an empty slot marks the end of the profile list |

## Live colors

- `33` goes before the first frame, and `32` after releasing the lights. The keyboard then returns to the profile effect.
- The LED is where its key is on the drawing. Additional ISO keys light like left Shift and Enter, and all LEDs under the spacebar share one color.
- PrtSc, Pause, and mode keys do not have space on the shared drawing, so they are separate zones.
- The position of the right side of the 80HE is approximate. Sources only provide grid fields.
- The 80HE strip lights independently. The manufacturer does not provide access to it.

## Wootility

When Wootility runs, the app sends nothing and asks to close it. It does not close it itself. Both programs read responses from the same collection, so they could take each other's. If Wootility starts during an animation, the app releases the lights. Browser versions cannot be detected.

## Open questions

- Whether the keyboard will return to its own colors when the app is forcibly interrupted. Disconnecting will help.
- Where the profile number is located on usage page `1337`. Both programs send it in the fifth byte, but the wootswitch description provides the eighth. The app uses the fifth and verifies the active profile afterwards.
- Whether older One and Two provide analog profiles in command 9. If the number does not match the active profile, the panel does not show a switch.

## Sources

We used these projects to document the protocol. We wrote the implementation independently.

- [wooting-rgb-sdk](https://github.com/WootingKb/wooting-rgb-sdk), MPL-2.0 license: USB IDs, grid, colors, commands 19 and 30–33.
- [wooting-analog-sdk](https://github.com/WootingKb/wooting-analog-sdk): game controller modes.
- [Command list](https://gist.github.com/BigBrainAFK/0ba454a1efb43f7cb6301cda8838f432).
- [wootswitch](https://github.com/clemenscodes/wootswitch), document hid-protocol.md: usage page `FF55` and profiles.
- [Wootility Web](https://wootility.io/), public web build `index-BEvmyUcE.js`. Binding identifiers, travel format, profile namespace, table limits and staging order. [Wooting's DKS guide](https://help.wooting.io/article/99-how-to-use-dks) explains the four stages.
- [OpenMouse Wooting protocol notes](https://github.com/OpenMouse-Project/keyboard-protocol/blob/main/docs/wooting-support.md#advanced-keys). Field numbers, operation types and the observed ARM packet layout. The implementation and simulated device are independent Rust code.
- [Wooting-Profile-Switcher](https://github.com/ShayBox/Wooting-Profile-Switcher) and [woot](https://github.com/Atte/woot): profile switching.
- [OpenRGB](https://github.com/CalcProgrammer1/OpenRGB), WootingKeyboardController: 60HE, 80HE, and UwU grid fields.
- [Changes in Wootility 5.0.0-beta.7](https://wooting.io/wootility/changelogs/5.0.0-beta.7): 80HE strip and working alongside other programs.

Run `cargo test --locked -p wooting --lib`.
