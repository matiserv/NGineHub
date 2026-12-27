# RazeNGine on Windows

In NGineHub, select hardware in **Detected devices** or run the standalone panel `razengine.exe`. The list uses a shared USB scan. Device recognition does not require running OpenRGB or Synapse. For wireless hardware, the system may detect only the receiver even after the device is powered off.

Before enabling lighting, close Synapse. We use a [private OpenRGB 1.1 session](rgb.md) for control. The client rejects controllers without LEDs and checks the color control mode for individual LEDs. To add hardware to a shared effect, display it on the 2D map and save the layout. With two identical mice, set the position of each instance separately.

The [hardware settings panel](razer-settings.md) supports 236 identifiers. The device's onboard memory stores sensitivity, DPI levels, effect, and lighting brightness, [button assignments](razer-settings.md#additional-mouse-buttons), scroll wheel settings, sleep, and battery threshold. Standard polling rates up to 1000 Hz may revert to previous values after disconnection because the sources do not confirm persistence. [Basilisk V3 Pro](razer-settings.md#basilisk-v3-pro-mouse-memory) also allows switching saved profiles. Shared RGB effects only work when the app is running. We do not update the firmware.

[Profiles, buttons, and macros](razer-profiles.md) are available for all 163 mouse identifiers and 176 keyboard identifiers from the catalog. The editor uses inputs recognized by Windows and works without running OpenRGB. Select **Add action** when you want to distinguish between two instances of the same model.

## Detection scope

The [USB catalog](../integrations/razer/src/catalog.rs) includes 491 Razer product identifiers (`VID 1532`). Wired versions and wireless receivers count separately. The numbers in the table describe the catalog scope. Each device still needs hardware testing.

| Hub Category | Detected PIDs | With OpenRGB 1.1 Detector | With Device Settings |
| --- | ---: | ---: | ---: |
| Keyboards, keypads, and laptop keyboards | 176 | 91 | 81 |
| Mice and their receivers | 163 | 60 | 129 |
| Mouse pads | 9 | 8 | 7 |
| Headsets | 89 | 16 | 1 |
| Microphones | 12 | 1 | 0 |
| Speakers and soundbars | 13 | 4 | 2 |
| LED strips, stations, stands, and enclosures | 29 | 15 | 16 |
| Total | 491 | 195 | 236 |

Docking stations, stands, bases, chargers, enclosures and Raptor monitors do not have their own category in the hub. We display them together with LED strips.

Product IDs were checked in the [OpenRazer listing](https://openrazer.github.io/#devices) and [OpenRGB 1.1 identifier table](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerDevices.h). `usb` entries provide only identification. `rgb` entries also have a [registered OpenRGB detector](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerControllerDetect.cpp). Actual animation support depends on the controller mode, firmware version, and connection. OpenRazer serves as an identification data source without installing its drivers.

### New identifiers

- From OpenRazer: 003F, 005F, 007E, 0095, 00A4, 00B3, 00DA, 00DB, 00DE, 00DF, 00E0, 00E5, 00E6, 00F1, 0215, 02CD, 02E0, 02E1, 02E3, 02EA, 0F07, 0F08, 0F0D, 0F12, 0F13, 0F17, 0F1A, 0F1D, 0F20, 0F26, 0F28, 0F2B.
- From [OpenRGB table](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/master/Controllers/RazerController/RazerDevices.h): 00E2, 00E3, 0F35, 0F52.
- From [OpenRazer change proposals](https://github.com/openrazer/openrazer/pulls): 0033, 0075, 023E, 0277, 027B, 02B1, 02B7, 02C2, 02C4, 02C9, 02CC, 02D0, 02EB, 051A–051D, 052C, 053C, 0555, 055C, 0565, 056E, 056F, 0576, 0577, 0579, 057A, 057C, 057D, 0904, 0F43, 0F53. We only recognize these models.
- From the [UnSynapsed catalog](https://github.com/remesis/UnSynapsed/blob/c953bd083137baa9a2c18e91a9ffbaa04f408a06/devices/catalog.tsv) (MIT): 149 identifiers, from the 2000s Diamondback and Lycosa to DeathAdder V4 Pro Carbon Fiber Edition and Viper V4 HyperSpeed. Fourteen of them have settings and we only recognize the rest. BlackWidow V4 Low Profile HyperSpeed (02CC) and Tartarus V2 Pro (02EB), recognized earlier, gained the polling rate.
- From change proposals and [OpenSnek measurements](https://github.com/gh123man/OpenSnek): 00EA and 00EB, along with settings.

We omit Bluetooth numbers from manufacturer `068E`, `0F57`, which is audio in the Thunderbolt 5 station already recognized as `0F53`, and `0F21` described below. We also omit gamepads, cameras, capture cards, chairs, shared receivers without a fixed model, and second numbers of a device that is already in the catalog.

## Choosing a physical device

[Identification module](../integrations/razer/src/detect.rs) checks the manufacturer, [SDK device type](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/RGBController/RGBControllerInterface.h), and [controller name or variant](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerDevices.cpp). When OpenRGB provides an HID path, the hub verifies VID and PID and establishes the physical USB parent via [hub API](../core/runtime/src/adapters.rs). After disconnection, it does not select a substitute mouse. Without a path, the hub requires a connected unit that matches the name and all available IDs exactly.

Some devices share USB IDs. OpenRGB 1.1 assigns `1532:0F21` to both Kraken Kitty Black Edition headsets and Thunderbolt 4 Dock Chroma stations. We omit this pair. Kraken Kitty Black Edition V2 (`1532:0560`) has a separate entry. Accessories, unknown numbers, and additional controllers sharing a receiver path with a different PID do not receive commands based solely on the brand.

## LED strips and ARGB headers

| Model | PID | OpenRGB 1.1 headers |
| --- | --- | --- |
| Chroma HDK | `0F09` | 4 × 16 LED |
| Chroma PC Case Lighting Kit | `0F0E` | 2 × 16 LED |
| Chroma Addressable RGB Controller | `0F1F` | 6 variable-length headers |

The HDK and the case kit have a [fixed zone layout](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerDevices.cpp). [The HDK supports four strips](https://www.razer.com/newsroom/product-news/razer-takes-chroma-lighting-beyond-peripherals-with-the-hardware-development-kit), so OpenRGB can also display unused connectors.

For the [Chroma Addressable RGB Controller](https://dl.razerzone.com/master-guides/RazerSynapse3/CHROMAADDRESSABLERGBCONTROLLER-00003870-en.pdf#page=7), open **Settings → RGB outputs**. Find the controller and set the number of LEDs for each connector according to the numbering on the case. Leave unused connectors at 0. The hub allows up to 80 LEDs per connector and 240 total on the controller. Click **Apply lengths**, then check colors in **Lighting**. On the 2D map, the entire controller occupies one element. The effect passes through the used connectors in the order of their numbers.

[OpenRGB 1.1 Controller](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerController/RGBController_RazerAddressable.cpp) starts with six empty zones. The hub stores their lengths in `%LOCALAPPDATA%\NGineHub\razer-strips\<USB identifier>.json`. [Upon re-scanning](../core/runtime/src/openrgb/razer_strip.rs), it checks the model, HID path, and USB parent. In its private session, the hub sends [ResizeZone](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/NetworkServer.cpp) only for changed connectors. Every change is confirmed by re-reading all six zones. A device without a serial number may require re-setting the length after changing the USB port.

Connect **one 0F1F controller** per session. [OpenRGB Detector](https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/release_1.1/Controllers/RazerController/RazerControllerDetect.cpp) selects two interfaces by model. With several identical controllers, both interfaces may come from different units. In this situation, the hub suspends control of this model. After disconnecting an additional unit, restart the OpenRGB session.

## Verification

`cargo test --locked -p ngine-core --lib openrgb` covers, among others, initially empty connectors, length boundaries, changing connector order with the same total LEDs, saving and resetting settings, and handling the SDK packet via a local test server. Tests do not send commands to hardware.

`cargo test --locked -p razer --lib` checks PID order and uniqueness, compatibility with the local detector list, map assignment, no match for foreign brands, two identical mice, and disconnection during scanning. Tests use example USB and HID descriptions. Physical LED reaction requires separate testing on the specific device.
