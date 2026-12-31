# EndoNGine on Windows

EndoNGine communicates with Endorfy keyboards and mice, formerly SPC Gear, without manufacturer software. Settings are written to the device's onboard memory. The full list with USB IDs is in the [catalog](../integrations/endorfy/src/catalog.rs), the keyboard protocol is in [evision.rs](../integrations/endorfy/src/evision.rs), and the mouse protocol is in [compx.rs](../core/runtime/src/protocols/compx.rs).

**We have no hardware test results for these models.** Tests check the documented protocol bytes on simulated devices.

## Available settings

| Devices | Settings | Live colors |
| --- | --- | --- |
| Omnis `3299:0012`, GK650K `3299:4E93` | lighting | yes |
| GK630K `3299:4E5B` | lighting | no |
| TKL Keyboard `3299:0054` | lighting, polling rate, Windows key lock | no |
| Thock V2 75% wired `3738:00CA` | as above | yes |
| Thock V2 wireless: 75%, TKL, full, Compact, Celeris 1800 | as above and battery, wired and via receiver | no |
| LIV Plus Wireless `3299:00A7` | DPI stages, polling rate up to 1000 Hz, debounce, battery | no |

## Battery only

VIRO Wireless `3738:0072` uses the Airoha RACE battery report on FF13:01. Only this known collection and report shape are accepted. See [the variant table](coverage-extra.md) for decoding and test limits. A stable complete reading can repeat after two requests. Missing and malformed reports never become default percentages. [Protocol reference licenses](licenses.md#hardware-protocol-references) cover battery-hub (MIT) and Wireless Device Battery Monitor (GPL-3.0 family).

LIV Plus Wireless `3299:00A6` and `3738:00AE`, LIV Wireless `3738:00B0`–`00B2`, and LIX Plus Wireless `3299:006A`, `006C`, `006E`, `0074`, `5406`. These are Compx electronics, but no one has tested the memory layout of these mice. The numbers `006E` and `0074` are described only as Endorfy mice, so the panel names them as such.

## EVision keyboards

The command is a report `04` of 64 bytes on interface 1, page `FF1C`, function `92`: `04 sum(2) command length address(2) 00 data(56)`. The sum includes bytes starting from the fourth. The keyboard repeats the command and address in the response, and a nonzero eighth byte indicates rejection.

| Command | Meaning |
| --- | --- |
| `01`, `02` | memory open and close |
| `05`, `06` | settings read and write |
| `12`, `13` | start and stop live colors, without writing to memory |
| `1A` | battery: percentage and charging status |

Address `0` holds the profile number. Three profiles start at `1` with a stride of `40`. The app only changes the current one.

| Profile Byte | Content |
| --- | --- |
| `00`–`04` | effect, brightness 0–4, speed from 0 (fastest), direction, custom colors |
| `05`–`07` | color |
| `14` | Windows key lock |
| `15` | polling rate: in Thock V2 `0`–`3` is 125–1000 Hz, and in `3299:0054` is the reverse |

No one has confirmed the meaning of bytes `14` and `15` in other keyboards, so the panel does not display them. Unknown bytes return unchanged.

The app does not have commands for restoring settings, saving macros, saving per-key colors, or updating. Tests enforce this restriction.

## Live colors

The frame occupies eight `12` reports and only reaches volatile memory. After a moment of silence, the keyboard automatically returns to the saved effect, so the app repeats the last frame every 200 ms. It also returns to it after command `13` or if the app stops unexpectedly.

We know the LED indices for Omnis and GK650K, and for Thock V2 75% wired. The GK630K plug-in uses a different command that saves the setting to memory, so we disable live colors on that model.

OpenRGB supports Omnis, and its variant also supports GK650K. Do not include these same keyboards when NGineHub controls them.

## Detection only

| Model | Reason |
| --- | --- |
| Omnis `3299:0026`, `002D`, Thock TKL `0041`, `0070`, GK650K Omnis `4E9C`, GK630K `4E5A` | USB ID is known, but the protocol is unconfirmed |
| SPC Gear GK550 Omnis `0C45:8508` | same `FF1C` collection and report `04` as the EVision keyboards, but nobody has confirmed the commands on this chipset |
| SPC Gear SM950 `3299:4E55` | USB microphone, the only known control collection carries media keys |
| Thock V2 `3738:00CB` | a report identifies a different chipset, SONiX |
| LIV wired `3738:00B3`, `00B4` | settings cannot be read, and every write overwrites buttons |
| VIRO Wireless `3738:00EE`, `00F0` | neither receiver has a confirmed RACE collection and command pairing |
| VIRO Infra `3738:00A9` | manufacturer program commands are unknown |

## Open questions

- Whether the GK550 Omnis accepts the settings read `05` like the Omnis `3299:0012`. The ID comes from [OpenRGB Issue 2408](https://gitlab.com/CalcProgrammer1/OpenRGB/-/issues/2408) and the collection from a user report.
- Wired USB IDs for LIX, GEM, GEM Plus, LYRA, and keyboards GK530, GK540, and EK. We do not guess them, so the app will not recognize these models.
- Whether GK630K has the exact same setting layout as Omnis. The only source we have writes just the effect type.
- Which model uses `3299:0054`. The driver author only provides the TKL layout.
- Thock 75% Wireless keyboard reported as `05AC:024F`. This is an Apple number used by many cheap keyboards, so we do not use it.
- Whether changing the polling rate temporarily disconnects the keyboard. If so, the panel might show an error, although the write succeeded.
- The "Hill" effect takes one of four colors from a separate byte. The panel does not change it.

## Sources

We used these projects to document the protocols. We wrote the implementation independently.

- [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), EVision V2 driver, and new device issues.
- [OpenRGB-SPC-Gear-GK650K](https://github.com/KRtekTM/OpenRGB-SPC-Gear-GK650K): GK650K in Omnis layout.
- [ENDORFY-macOS](https://github.com/qMvhmoud/ENDORFY-macOS): Thock V2, read tested on keyboard.
- [endorfy-driver](https://github.com/hypeedev/endorfy-driver): `3299:0054`.
- [EndorfyV2SignalRGB](https://github.com/VakoZiom/EndorfyV2SignalRGB): Thock V2 75% LED numbers.
- [signalrgb-spc-gear](https://github.com/cocoKoniQ/signalrgb-spc-gear): GK630K.
- [openmouse-liv-plus-wireless-support](https://github.com/mikilimj/openmouse-liv-plus-wireless-support): LIV Plus Wireless, tested on mouse.
- [Endorfy-LIV-Onyx-White-Linux](https://github.com/DanFormerly/Endorfy-LIV-Onyx-White-Linux): LIV wired.
- [battery-hub](https://github.com/battery-hub/battery-hub) and [Wireless-Device-Battery-Monitor](https://github.com/ferloom/Wireless-Device-Battery-Monitor): battery and USB IDs.

Run `cargo test --locked -p endorfy --lib`.
