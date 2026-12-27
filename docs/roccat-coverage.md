# Additional ROCCAT device support

These USB products use vendor ID `1E7D`. The [existing coverage](review-roccat.md) continues to apply to earlier models. **All new paths were tested with simulated HID ports only.** The source authors' hardware observations are identified below.

| Model | Product ID | Native controls | End of live lighting |
|---|---|---|---|
| [Kone XP Air](https://github.com/cakebomb999/konexp/blob/main/docs/PROTOCOL-XP-AIR.md) on cable | `2CB2` | Read and update current profile, DPI, polling, snapping, brightness, battery and five RGB zones | Request device mode |
| [Kone XP Air receiver](https://gitlab.com/signalrgb/signal-plugins/-/blob/master/Plugins/Roccat/Roccat_Kone_XP_Air.js) | `2CB6` | Read current profile and battery, five RGB zones | Request device mode |
| [Kone XP Air dock](https://gitlab.com/signalrgb/signal-plugins/-/blob/master/Plugins/Roccat/Roccat_Kone_XP_Air_Dock.js) | `2CB8` | Four RGB zones, separate USB instance | Black frame |
| [Burst Pro Air on cable](https://gitlab.com/signalrgb/signal-plugins/-/blob/master/Plugins/Roccat/Roccat_Burst_Pro_Air_Mouse_Wired.js) and [receiver](https://gitlab.com/signalrgb/signal-plugins/-/blob/master/Plugins/Roccat/Roccat_Burst_Pro_Air_Mouse_Wireless.js) | `2CAB`, `2CA6` | Four RGB zones | Request device mode, restoration unverified |
| [Kone Pure Ultra](https://github.com/eruption-project/eruption/blob/master/eruption/src/hwdevices/roccat_kone_pure_ultra.rs) | `2DD2` | One RGB zone, control interface 2 | Request device mode |
| [Savu](https://github.com/ngg/roccat-tools/blob/master/savu/libroccatsavu/savu.h) | `2D5A` | Five onboard profiles, current DPI from 400, 800, 1600 or 4000, polling rate and stored color/effect | No live frames |
| [Ryos MK, MK Glow, MK Pro](https://github.com/ngg/roccat-tools/tree/master/ryosmk/libroccatryosmk) | `3138`, `31CE`, `3232` | Current profile 1–5, monochrome keys on Pro | Return Pro to keyboard mode |
| [Ryos TKL, TKL Pro](https://github.com/ngg/roccat-tools/tree/master/ryostkl) | `3106`, `316A` | Current profile 1–5, monochrome keys on Pro | Return Pro to keyboard mode |
| [Elo 7.1 USB](https://github.com/Sapd/HeadsetControl/blob/master/lib/devices/roccat_elo_7_1_usb.hpp) | `3A34` | One RGB zone | Black frame |
| [Elo 7.1 Air](https://github.com/Sapd/HeadsetControl/blob/master/lib/devices/roccat_elo_7_1_air.hpp) | `3A37` | One RGB zone, battery and idle timeout up to 60 minutes | Black frame |
| [Syn Pro Air](https://gitlab.com/signalrgb/signal-plugins/-/blob/master/Plugins/Roccat/Roccat_Syn_Pro_Air_Headset.js) | `3A3B` | Two RGB zones and battery | Black frame |
| [Torch](https://gitlab.com/signalrgb/signal-plugins/-/blob/master/Plugins/Roccat/Roccat_Torch_Microphone.js) | `3A56` | One RGB zone | Black frame |

## Profile and battery handling

The konexp author confirmed Kone XP Air reads over both transports and writes of profile block `46` over cable. The driver validates the selected profile, addresses the correct target, checks the sum of all preceding bytes and transmits changes in four chunks with separate acknowledgements. Readback follows the write. The receiver displays the profile as read-only details. A cable connection alone does not establish charging status. No system reset, firmware, pairing, key or macro records are written. Five live lighting zones are separate from the seven records of the stored profile. The driver omits undocumented system commands in other projects' initialization sequences, which could affect firmware compatibility.

The [Linux Savu driver](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-roccat-savu.c) and [roccat-tools](https://github.com/ngg/roccat-tools/blob/master/savu/libroccatsavu/savu_general.c) describe profile selection, record length and checksum. Only the 16-byte general profile and profile selector can be changed. Key mappings, macros and sensor registers remain untouched.

Ryos reads report `05` before selecting a profile, waits for completion on `04` and verifies the new selection. The two Pro models switch SDK mode through `13`. Their 20-byte `18` frame contains a 120-bit on/off matrix and a checksum. The threshold is 32 on the brightest RGB component. The TKL layout skips the number pad. Macro and thumb keys lack standard key assignments here. Physical matrix order, collection selection and restoration remain unverified on hardware.

The [review](review-roccat.md) lists the remaining detection-only IDs. The second Elo Air ID `3A39` lacks the report confirmation available for `3A37`. No verified live command for Savu or hardware-effect restoration for Elo, Syn Pro Air, Torch or the XP Air dock was found. Their existing release behavior remains unchanged. The XP Air receiver still blocks profile writes.

The [Elo Air protocol](https://gitlab.com/signalrgb/signal-plugins/-/blob/master/Plugins/Roccat/Roccat_Elo_7.1_Air_Headset.js) can yield invalid battery levels immediately after reconnect. The driver accepts codes 0–4 for Elo and 1–5 for Syn. Both scales have 25% steps. It retries invalid samples at most eight times and treats disconnection separately from a real zero. The idle timeout is stored in the running panel after sending. It has no confirmed readback. Audio volume and microphone controls belong to the separate Windows audio panel. No dedicated Game/Chat balance report was verified.

## Test coverage

Run `cargo test --locked --offline -p roccat --lib`. The suite covers profile preservation, invalid records, unsupported writes, connection checks, battery retries, framing and release. A black frame leaves LEDs off and does not restore an earlier effect. The physical zone positions, receiver reconnect behavior, release commands and device-specific firmware responses still require hardware testing. The cited projects supplied protocol information only.
