# Additional USB coverage in v0.4.2

This audit follows the Windows entries formerly listed under detection only for AimNGine, AsuNGine, GeneNGine and EndoNGine. Endgame Gear is covered separately. A device name can cover several incompatible USB variants. The rows below describe only the variants named in that row. **All new implementations were tested against simulated input only.** Detection is based on the operating system inventory and never sends a discovery write. Windows endpoint volume and microphone controls are independent of these vendor protocols.

## Native functions

| Model and USB connection | Available controls | Limits and ownership |
| --- | --- | --- |
| Glorious Model O Eternal, cable `3794:A000` | Read DPI levels and polling rate, edit enabled levels and rate | Firmware `1009`, PMW3360 sensor code `06`, up to 12,000 DPI. Recheck the device block before saving and verify the result. Separate X/Y settings prevent single-axis edits. |
| Pulsar X2 Wireless, cable `25A7:FA7B` | DPI and stage colors, polling rate, debounce, lift-off, sensor switches, five buttons, battery when reported | Requires Pulsar product name and CID/MID `06:04`. Up to 26,000 DPI, 1,000 Hz. Active profile only. The charging indicator can override the light. |
| Pulsar X2 Wireless, receiver `25A7:FA7C` | Same active-profile controls and battery | Same identity checks. Output 08 and input 09 carry checksummed 17-byte frames. No sleep command or program-mode toggle. |
| Genesis Thor 230, cable `331A:5020` | 87 independent ANSI keys, shared RGB | First choose Static in Genesis software, then exit OemDrv. Only the volatile 382-byte feature 08 on MI 01, FF00:01. Up to about 9 Hz. The controller keeps its last frame, so release sends black. Changing hardware mode automatically would overwrite saved settings. |
| Endorfy VIRO Wireless, receiver `3738:0072` | Battery percentage | Only the FF13:01 collection with 62-byte output 06 and input 07. The RACE query has no charging flag. No writes to headset settings. |
| ASUS Mouse MD200, 2.4 GHz `0B05:1A24` | Two 100–4,200 DPI levels in 50 DPI steps, 125/250 Hz, debounce, profile selection, battery | MI 02 only. Polling rate and debounce follow four slots even though two levels are configurable. No button or LED writes. |
| ROG Cetra RGB, cable `0B05:1965` | Solid, breathing, cycle and lights off | FF53, 32-byte writes. Off uses black. This model has no lighting readback. The panel starts with assumed values. |
| ROG Clavis, cable `0B05:195B` | Solid, breathing, strobe, cycle and lights off | Read mode and color. The driver sends a black frame before the requested color. Static black means off. DSP and microphone registers are untouched. |
| ROG Cetra True Wireless SpeedNova, receiver `0B05:1AD3` | Four light effects and off, left/right/case battery and charging when reported | The tray uses the lower earbud charge. No inference from other Cetra models. |
| ROG Delta S, cable `0B05:1943` | Two groups of eight LEDs, shared RGB | Direct mode with RBG ordering and explicit release. Up to 20 Hz. Close Armoury Crate, G-Helper and external RGB sessions. No flash commit or DSP programming. |
| ROG Strix Go 2.4, receiver `0B05:18D6` | Voltage, estimated battery, charging, sleep timeout | MI 03, feature FF. Reject stale or disconnected reports. Sleep values are 2, 3, 5, 10, 15 or 30 minutes. Save verifies seconds returned by the receiver. |
| ROG Strix Go 2.4 Electro Punk, receiver `0B05:194F` | Voltage, estimated battery and charging | Additional variant. Read only. |

Tests cover identity rejection, stale reports, split RACE frames, unknown configuration bytes, button-preserving DPI changes, sensor and firmware checks, RGB channel positions and readback. The mapping of USB collections on physical units, actual light placement, battery accuracy and persistence across power cycles still need verification.

## Detection only and model limits

| USB variant | Remaining gap |
| --- | --- |
| ASUS ROG GX860 Buzzard `0B05:1816`, cable | No verified mapping to the supported mouse command sets in 0.4.2. Supported since 0.4.3, see [AsuNGine](review-asus.md). |
| ROG Cetra True Wireless II OLED Case `0B05:1D17`, cable | The headset uses a different PID, `1D18`. No verified image upload or release sequence for the case. |
| ROG Kithara `0B05:1D6E`, USB audio | Vendor-specific controls unconfirmed. |
| Genesis Thor 210 RGB `30FA:2350`, cable | Shared ID. Persistence and required packet fields are unknown. |
| Thor 230 Lite `331A:501F`, cable | The volatile Thor 230 output is verified only for `5020`. |
| Thor 300 `258A:001F`, cable | Shared ID. The Thor 300 RGB implementation applies to the named `0090` variant. |
| Thor 303 `331A:500D/5019`, Thor 303 TKL `331A:5018`, cable | No transfer of the `500E` TKL settings protocol to unverified revisions. |
| Thor 404 `331A:5035`, Thor 660 `331A:5006`, cable | No confirmed protocol for these layouts. |
| Krypton 510 `331A:5009`, Xenon 220 G2 `331A:501A`, Zircon 660 Pro `331A:5031`, cable | No model-specific protocol. Zircon 660 Pro receiver `502E` has a battery reader. |
| Genesis Neon 764 Black `331A:5025`, White `5026`, Neon XV `5048`, Toron 706 `0BDA:87C7`, HX88 `28F8:0001` | USB audio only. HX88 needs a matching product name. |
| Genesis Radium 250 `331A:503A`, 350D `5027`, 600 G2 `35DE:000C` | USB microphone. Vendor commands unknown. |
| Endorfy Thock TKL `3299:0041/0070`, Omnis `0026/002D`, SPC Gear GK650K Omnis `4E9C`, GK630K `4E5A`, cable | Different IDs from the known EVision models. |
| SPC Gear GK550 Omnis `0C45:8508`, cable | EVision collection on a Sonix ID. Commands unconfirmed on this model. |
| SPC Gear SM950 `3299:4E55` | USB microphone. Vendor commands unknown. |
| Endorfy Thock V2 `3738:00CB`, cable | Different controller from the supported Thock V2 variants. |
| Endorfy LIV `3738:00B3/00B4`, cable | Documented full-state writes replace button assignments. No reliable readback to preserve them. |
| Endorfy VIRO Wireless `3738:00EE/00F0`, VIRO Infra `00A9`, receiver | No confirmed RACE collection and command pairing on these revisions. |

## Protocol references

The follow-up review of the detection-only USB variants above found no additional reversible settings protocol. In particular, the [VIRO 0072 headset observation](https://gist.github.com/zakius/babaf1a7a5b31c42770b5ee16dbb4e59) reports a Play/Pause event on a short press. Holding the headset button mutes in firmware without a host event. NGineHub leaves that media button untouched. A Windows microphone mute control cannot confirm this independent firmware state. There is no verified basis to copy the battery query to 00EE, 00F0 or Infra 00A9. Likewise, the Cetra OLED case has no verified frame format or firmware release command, and the SpeedNova receiver path remains restricted to 1AD3.

See [hardware protocol references](licenses.md#hardware-protocol-references) for licenses. MouseFlash, pulsar-mouse-linux, battery-hub and Endorfy-LIV-Onyx-White-Linux report MIT. The RACE reader assembles bounded replies independently and retries an unchanged reading before accepting a complete repeated message. Strix Go uses a low voltage estimate of 10% below the quarter-charge band and a 20 mV dead band. Conflicting charging indicators leave charging unknown.

- [Thor 230 measurements](https://github.com/tparzonka/thor230-rgb/blob/main/docs/NOTES.md) and [key numbering](https://github.com/tparzonka/thor230-rgb/blob/main/openrgb/Controllers/SinowealthController/GenesisThor230Controller/GenesisThor230Controller.h) distinguish live frames from changes to flash.
- [MouseFlash device list](https://github.com/Mason363/MouseFlash), [sensor format](https://github.com/Mason363/MouseFlash/blob/main/docs/PROTOCOL.md) and [Eternal report](https://github.com/libratbag/libratbag/issues/1796) describe the Glorious variant.
- [Pulsar Areson testing](https://github.com/packerlschupfer/pulsar-mouse-linux/pull/10) and the [Nordic device table](https://github.com/packerlschupfer/pulsar-mouse-linux/blob/main/src/pulsar_mouse/drivers/nordic.py) document the X2 USB modes. CID/MID comes from the model table and still needs verification on the first series. A mismatch prevents access to memory.
- [ASUS headset reports](https://github.com/seerge/g-helper/tree/main/app/Peripherals/Headset/Models), the [MD200 description](https://github.com/seerge/g-helper/blob/main/app/Peripherals/Mouse/Models/MD200.cs) and [mouse command format](https://github.com/seerge/g-helper/blob/main/app/Peripherals/Mouse/AsusMouse.cs) specify model differences.
- [Strix Go measurements](https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/main/src/drivers/rog_strix_go.rs), [VIRO RACE query](https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/main/src/drivers/endorfy.rs), [BatteryHub](https://github.com/battery-hub/battery-hub) and [LIV wired](https://github.com/DanFormerly/Endorfy-LIV-Onyx-White-Linux) document battery and write limitations.
