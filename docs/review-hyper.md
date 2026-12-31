# HyperNGine — overview and verification

The catalog includes **65 variants and 57 names**. Several versions of the same model use different controllers or depend on firmware versions. The original project reported testing on a physical QuadCast 2. The following checks were performed without sending commands to the hardware.

## Resolved issues

- **Incorrect mute and battery status.** The parser padded truncated reports with zeros. A zero could incorrectly indicate an unmuted microphone or an empty battery. Decoders now require the presence of necessary fields. The tray control respects hardware mute and skips sleeping headsets.
- **Incorrect DPI.** The INI profile allowed 26,000 DPI even for mice limited to 12,000 or 16,000. In one protocol, the value 260 became 4 after byte conversion. Reading settings and creating packets checks the range, step, and polling rate. The code also rejects unsupported power-off times.
- **Background operation.** Switching to wired could leave the thread blocked on the receiver. The thread checks for closure even without reports. The LED thread does not start in factory mode. Repeated reports do not require redrawing. Integration does not change [global hidapi settings](https://docs.rs/hidapi/latest/hidapi/struct.HidApi.html#method.disable_device_discovery).
- **Disconnecting and re-detecting.** Releasing [HID listening](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_unregister_notification) occurs outside the callback. Device enumeration failure does not remove active connections. Matching requires full identifier fields. The firmware version is re-checked after a read error. Audio reacts to [Windows events](https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nn-mmdeviceapi-immnotificationclient), even without unplugging and reconnecting USB. Exhausting the short re-try period ends regular searching for missing microphones.
- **Settings.** The hub and standalone panel use the same `hyperngine.ini` file next to the executables. Writing occurs by replacing a temporary file. Ending or changing a connection forces saving pending changes. Startup launches `hyperngine.exe --tray`.

## What remains on the device

The panel uses a shared settings model. Writing to memory only occurs after clicking **Save**, and the live lighting preview never does. Values the device cannot provide are kept in `hyperngine.ini` (entries `kept.*`) and marked in the panel.

| Device | Onboard settings | Readback and acknowledgment | Source |
|---|---|---|---|
| Pulsefire Haste Wireless | five DPI levels with colors, polling rate, lift-off distance, battery threshold, lighting | everything except lighting | [haste-control](https://raw.githubusercontent.com/okms/haste-control/main/docs/PROTOCOL.md) |
| Pulsefire Dart 0951:16e1, 16e2 | DPI levels with colors, polling rate, battery threshold, lighting | none, panel shows last save | [dart protocol description](https://raw.githubusercontent.com/santeri3700/hyperx_pulsefire_dart_reverse_engineering/main/protocol/index.md) |
| Pulsefire Haste 2 Wireless (receiver 03f0:0f98) | DPI levels with colors, polling rate, sensor, static lighting | DPI and polling rate from read, rest via confirmation | [haste2-control](https://raw.githubusercontent.com/setLore/haste2-control/main/docs/PROTOCOL.md) |
| Pulsefire Saga Pro | DPI levels with colors, up to 4000 Hz, lighting | DPI and polling rate from read, rest via confirmation | [pulsefire-saga-pro-control](https://raw.githubusercontent.com/Alexandru-Botez/pulsefire-saga-pro-control/main/saga_pro/device/protocol.py) |
| DuoCast | lighting plus polar pattern, mute, filter and monitoring through a separate controller | lighting via confirmation, rest from read | [duocast-colors](https://raw.githubusercontent.com/edarias/duocast-colors/main/docs/PROTOCOL.md) |
| QuadCast S | lighting | none | [OpenRGB](https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/master/Controllers/HyperXMicrophoneController/HyperXMicrophoneController.cpp) |
| QuadCast 2 S | static lighting | confirmation | [OpenRGB](https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/master/Controllers/HyperXMicrophoneV2Controller/HyperXMicrophoneV2Controller.cpp) |
| Alloy FPS RGB | three profiles with static lighting | profile number from read | [keyglow](https://raw.githubusercontent.com/sebastiansperandio/keyglow/main/docs/PROTOCOL.md) |
| Alloy Origins | three profiles: lighting, brightness, game mode, Alt+Tab and Alt+F4 lock | everything except image | [ngenuity-for-linux](https://raw.githubusercontent.com/DanielFreitasDev/ngenuity-for-linux/main/docs/PROTOCOL.md) |
| Alloy MKW100 | effect, color, brightness, speed, direction | full read | [MKW100-Editor](https://raw.githubusercontent.com/TROALINISM/MKW100-Editor/main/docs/PROTOCOL.md) |
| Cloud Alpha 2 Wireless (dock) | sidetone, game/chat balance, tone and six key colors | audio from read, colors via confirmation | [omarchy-hyperx-alpha2-dock](https://raw.githubusercontent.com/takatakatakatak/omarchy-hyperx-alpha2-dock/main/PROTOCOL.md) |

Haste 2 Wireless and Saga Pro take the DPI table and the polling rate in one command. The app reads the current table first and changes only what the user changed, so a level switched on the mouse stays.

Other headsets, SoloCast and QuadCast 2 accept changes immediately, but no source indicates they will survive disconnection. The panel then displays that settings are valid until disconnection. Mice without described onboard memory receive one DPI level after every connection, as before.

**Alloy MKW100** erases and rewrites memory on each save. Interrupting a write may prevent typing until you reconnect the keyboard. The app first reads everything, changes only the selected effect, does not save anything without changes, and always completes the initiated transfer. If the keyboard refuses, it does not send data. The keyboard does not have live effects or Shared RGB.

## Additional models and settings

| USB ID | Model | Support | Source |
|---|---|---|---|
| 03f0:08be | Cloud Alpha 2 Wireless, dock | live ring lighting, battery, dock settings | as above |
| 03f0:02cc | Cloud III S Wireless, second receiver version | same as 03f0:06be | [cloud3s-web-control](https://raw.githubusercontent.com/Tomlacko/cloud3s-web-control/main/docs/PROTOCOL.md) |
| 03f0:03cc | Cloud III (2026), wired | sidetone only, no readback | [HeadsetControl](https://raw.githubusercontent.com/Sapd/HeadsetControl/master/lib/devices/hyperx_cloud_3.hpp) |
| 0951:170b, 0951:1713, 03f0:0a93, 03f0:0a8e | Cloud Stinger Core Wireless | battery estimated from the cell voltage, no level while charging | [BatteryTray](https://github.com/qu1ncky/BatteryTray) and [Battery Hub](https://github.com/battery-hub/battery-hub), both MIT |
| 0951:173f, 0951:1740 | Cloud Core Wireless | battery estimated from the cell voltage | Battery Hub |
| 0951:16eb, 03f0:0fcc, 03f0:0795 | further IDs of Cloud Flight S, Cloud III Wireless and Cloud II Core Wireless | as the ID already listed | BatteryTray for `16eb`, Battery Hub for all three |
| 0951:1749 | Cloud Flight Wireless | battery and microphone switch | [HyperHeadset](https://raw.githubusercontent.com/LennardKittner/HyperHeadset/main/src/devices/cloud_flight_wireless.rs) |
| 0951:16ed | Cloud Alpha S | sidetone with readback | [HeadsetControl](https://raw.githubusercontent.com/Sapd/HeadsetControl/master/lib/devices/hyperx_cloud_alpha_s.hpp) |
| 03f0:08c2 | Eve 1800 | ten live zones | [OpenRGB](https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/master/Controllers/HyperXKeyboardController/HyperXEve1800Controller/HyperXEve1800Controller.cpp) |
| 03f0:0cc2 | Origins 2 65 | 74 live LEDs | [OpenRGB](https://raw.githubusercontent.com/CalcProgrammer1/OpenRGB/master/Controllers/HyperXKeyboardController/HyperXOrigins2_65Controller/HyperXOrigins2_65Controller.cpp) |
| 03f0:0b8f | Alloy MKW100 | onboard lighting | as above |

Cloud III S now has a ten-band equalizer and voice messages, Cloud Alpha Wireless [voice messages](https://raw.githubusercontent.com/LennardKittner/HyperHeadset/main/src/devices/cloud_alpha_wireless.rs), and Cloud II Core Wireless [noise gate](https://raw.githubusercontent.com/LennardKittner/HyperHeadset/main/src/devices/cloud_ii_core_wireless.rs).

Sources 03cc and 1749 do not provide the HID collection number in Windows. We assume the same as in sibling versions. If it is different, the app will recognize the headset but will not send any command to it.

## Deliberate exclusions

- **Sidetone level** except for the Cloud Alpha 2 station. Sources do not provide a specific range of values.
- **Pulsefire Dart 03f0:068e and 088e, Cloud Alpha S 03f0:0c91, Haste 2 Wireless wired.** Sources do not include these versions, so they retain current capabilities.
- **Animations in QuadCast 2 S and Alloy FPS RGB.** Only saving a static light is confirmed.
- **Macros and key assignments.** These change the key map, which some devices cannot report.
- **03f0:05bf and 07bf** are Saga Pro update modes. They remain locked.
- The app never sends `A0`, `A1`, `DF AA 00`, `10 02` to the station or `66 1E`. The test device interrupts the test when writing to memory starts with any of these codes.

## Comparison with public sources

| Group | Comparison Range |
|---|---|
| Keyboards, mice, and mouse pads | 26 pairs of VID and PID match the cards in [Plug and Tux](https://plugandtux.com/hyperx/). These include Alloy Elite RGB, Elite 2, FPS RGB, Origins, Origins Core, 60, 65, Pulsefire Core, Dart, FPS Pro, Haste, Raid, Surge, Mat RGB, and FURY Ultra. [USB ID Repository](https://usb-ids.gowdy.us/read/UD/0951) also confirms Raid 0951:16e4. ID compatibility does not confirm HID collection numbers or LED mapping. |
| Mouse sensitivity | The manufacturer specifies a maximum of 12,000 DPI for [Haste 2 Core Wireless](https://supportcenter.hyperx.com/categories/pulsefire-haste-2-core-wireless/6a6b97612031073c379a8fe0) and [Fuse Wireless](https://hyperx.com/products/hyperx-pulsefire-fuse-wireless-gaming-mouse), and 26,000 DPI for [Haste 2 and Haste 2 Wireless](https://hyperx.com/blogs/press/hyperx-now-shipping-pulsefire-haste-2-wired-and-wireless-gaming-mice), [Haste 2 Pro](https://supportcenter.hyperx.com/th_TH/articles/pulsefire-haste-2-pro/hyperx-pulsefire-haste-2-pro-dpi-presets/68d690af1498c079f6b10596), and [Saga Pro](https://supportcenter.hyperx.com/categories/pulsefire-saga-pro/68d68c75330ea216dfab76ec?page=1). 2000 and 4000 Hz frequencies are only available in Saga Pro, as we only know the confirmed report format for it. |
| Microphone | [QuadCast 2 S](https://hyperx.com/products/hyperx-quadcast-2-s-usb-microphone) has four polar patterns matching the catalog. The manufacturer's documentation does not determine their numbering in the protocol. |
| Headsets | The wired [Cloud III](https://github.com/Sapd/HeadsetControl/issues/346) has ID 03f0:089d and a 20 86 monitoring report. For [Cloud III Wireless](https://github.com/ferloom/Wireless-Device-Battery-Monitor/issues/277), receivers 03f0:05b7 and 03f0:0c9d are described. The variant 03f0:0fcc remains outside the catalog. |

## Zone control

Local RGB effects use core palettes. **Pattern colors** retain settings from older profiles. **Two colors** divide the constant lighting into two parts, interleaving breath peaks and smoothly changing the wave and pulse color on the Desk. **Gradient** runs across the entire LED layout. A single LED with constant lighting can display an equal mix, so the panel skips the division into two colors. Single-color microphones retain only intensity control.

In both new palettes, the second color is shared with the second zone of the older profile. The brightness of each zone scales the result after determining the color. The animation background remains independent. The INI file saves the selection as `tint=dual` or `tint=gradient`. No entry restores the original palette.

The **Two Zones** mode uses existing [controller descriptions](../integrations/hyper/src/models.rs) and [LED maps](../integrations/hyper/src/layouts.rs). It works only live and does not save anything to onboard memory. Positions 0–127 belong to the first zone, 128–255 to the second. We divide microphones vertically into top and bottom, and keyboards horizontally into left and right sections. In other models, the zone is determined by the wave's direction on the device.

Tests check both red channels of QuadCast 2, the position of the start and end of each of the 12 columns of QuadCast 2 S, muting, DuoCast animation with the first zone disabled, return from Shared RGB, and loading settings from a file. This verifies calculations and packet content without writing to the physical hardware.

## What to check on devices

No memory write or added model was tested on hardware. First, we should write and read the mouse DPI and microphone lighting after reconnecting. We recommend testing the write in MKW100 with a second keyboard available.

After unit tests, we should check recording with hardware muting and muting in Windows, disconnecting the receiver during setting changes, switching the mouse between wired and radio, and resuming after sleep. We should test two identical units separately. Mice, keyboards, and mouse pads have separate profiles according to the USB ID. Microphones and headsets of the same model still use one profile because Windows identifies audio devices separately.
