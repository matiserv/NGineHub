# Razer USB coverage in v0.4.3

See [hardware protocol references](licenses.md#hardware-protocol-references) for source licenses and the separate MIT notice for imported catalog entries.

The table covers all 498 USB product IDs for vendor `1532`. Each row is a
driver capability, subject to a matching physical instance and a valid
device response. Wired, receiver and edition variants have separate rows
where they have separate product IDs. An attached receiver alone does not
prove that its peripheral is awake. These are software and fixture results.
No additional model was tested on physical hardware for this release.

| Class | USB IDs | OpenRGB | Native live colour | Native input or device settings | Native audio | USB only |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Headsets | 94 | 16 | 1 | 1 | 65 | 21 |
| Keyboards | 176 | 91 | 27 | 115 | 0 | 9 |
| Microphones | 13 | 1 | 3 | 0 | 6 | 6 |
| Mice | 163 | 60 | 6 | 139 | 0 | 14 |
| Mouse pads | 9 | 8 | 0 | 8 | 0 | 0 |
| Speakers | 14 | 4 | 2 | 2 | 11 | 0 |
| Accessories | 29 | 15 | 6 | 16 | 0 | 2 |
| All | 498 | 195 | 45 | 281 | 82 | 52 |

Columns overlap. 446 IDs have at least one route for direct hardware access
or shared lighting. A USB-only row can still have Windows audio endpoints or
global input actions. Those features are excluded from these numbers.

## Reading the table

- **OpenRGB** requires an available controller with a usable mode in the
  managed OpenRGB session. **One colour** is a native live colour shared by
  the responding Chroma zones. These drivers check the zone list, current
  effect and supported modes. They yield to detected owners. A custom mode
  left behind by a closed process can be reclaimed after those checks.
  They use the volatile selector. The driver checks ownership before the
  first frame, at one-second intervals while sending and before restoring
  saved effects. A previously active custom frame has no pixel readback.
- Manual RGB addresses the controller matrix. The editor uses row and
  column numbers because binding codes and LED positions are independent.
  Explicitly saving edits sends all cells, including unpainted black ones.
  Only the command acknowledgement is available. The conditional live
  path also requires a readable effect and advertised custom mode.
- **3 ARGB** is the wireless controller `0F2C`. The two USB interfaces carry
  configuration and frames separately. There are three outputs, up to 120
  LEDs each and 240 in total. The panel retains the initial length of a
  configured connected port. Changing the length is a separate verified
  operation. An unused port remains off. The last packet latches all three.
  The six-port `0F1F` has its own OpenRGB implementation.
- **6 LED** is the USB radio path of Barracuda X Chroma. **Effects** are
  onboard settings. **Readback** identifies which devices report their
  active effect. DPI and polling figures are upper limits of the selected
  protocol table. Individual firmware can refuse optional settings.
- **Battery estimate** on Barracuda X uses voltage and can increase during
  charging. `0550` and `0552` use different reports. A valid level of
  zero is retained. A failed or invalid query yields no fresh sample.
  **GameChatBalance**
  includes a read-only source for the software mixer and a hardware control
  for explicit changes. Headset and speaker controls are gated by USB
  transport. A connected Windows microphone can have additional controls.
- Nommo custom EQ exposes ten raw values from 0 to 24, with 12 at the centre.
  The band labels use nominal octave centres. Editing requires an active
  Custom bank. Only V2 Pro has a verified Custom recall selector. V2 X swaps
  the music and movie selectors and can clear the curve on a preset switch.
  The driver hides that switch while the saved curve has non-neutral values.
  Clio and Clio X support preset selection. No THX installation is required.
- The 281 native input and settings IDs count the onboard tables and Turret.
  Separate conditional read probes (including the legacy routes below),
  display-only and mixer-only IDs also appear in the per-device list.
- [Early USB protocol observations](https://github.com/mbuesch/razer/tree/master/librazer)
  identify the active slot on Boomslang CE and Copperhead, and the firmware
  version on DeathAdder and Lachesis 4000. These are class control reads,
  available only with an existing WinUSB binding or permitted Linux usbfs
  access. The bundled hidraw rules grant no extra usbfs permissions.
  A busy interface or denied access leaves detection only. The
  implementation never detaches a kernel driver or resets a USB hub.
  DeathAdder 3.5G can also use its existing [DANew filter](https://github.com/hexawyz/Exo/tree/master/src/Exo/Devices/Exo.Devices.Razer.Legacy)
  on Windows. The shared driver handle requires one unambiguous unit.
  No defaults are pushed. The older Imperator requires a matching 91-byte
  HID feature collection on interface zero. Its read-only global query
  reports a profile and polling rate. Only a valid stage and X/Y pair
  enable DPI details. No serial numbers or profile names are requested.
- Krait has no documented safe read here. The [Orochi 2011 driver](https://github.com/openrazer/openrazer/blob/master/driver/razermouse_driver.c)
  uses cached polling state, so this release leaves 0013 at detection.
  DeathStalker Ultimate and Blade Switchblade displays
  use a separate WinUSB interface. No driver replacement, firmware writing,
  thermal controls or Bluetooth probing is performed.

Open **Tools → Screens** or use the **Screens** shortcut on the device.
The 11 Switchblade LCD surfaces have independent ScreenNGine layouts, one
800 × 480 panel and ten 115 × 115 keys. The driver requires Windows and
an existing WinUSB binding on MI_03 with two 512-byte bulk OUT pipes.
It caps each surface at 2 FPS and skips unchanged RGB565 images. A partial
transfer stops the whole display session until the worker restarts. There
is no image readback. The last picture may stay after release. Key positions
on the Blade are inferred from the DeathStalker USB captures.

The wired Nari Essential (051F) is detection-only. The battery exchange
for 051E is never sent on 051F.
Seiren V2 microphone controls require an eight-byte output collection.
Kraken TE (0520) exposes hardware sidetone. Its recording level and mute
use the Windows recording endpoint in AudioNGine. The hardware monitor
does not change microphone capture. Mabel power and mute controls appear
only after successful device queries.

## Review of the remaining USB-only IDs

The table below tracks all 52 remaining detection-only IDs. The main
protocol boundaries found in the second pass were as follows.

- Legacy lighting and DPI changes can require a complete configuration.
  The conditional reads above provide insufficient information to
  reconstruct this safely. Razer's newer RzUdd and old DAdder filters
  are outside the DANew route.
- Earlier Chroma and monochrome keyboards and mice without an exact
  effect selector stay on detection. Compatible modern models share one
  volatile colour until a per-model LED matrix and latch are verified.
- The [Kraken V3 Pro serial protocol](https://github.com/A1mAssist/OpenSynapse/blob/main/src/OpenSynapse.Windows/Protocols/RazerNxpHeadsetProtocol.cs)
  uses a Windows serial interface on 052C. The separate 052D cable is
  detection-only. The 053E mixer can provide ChatMix input on Windows.
- Windows recording and playback controls can remain available for an
  audio device without verified native microphone or headphone reports.
  Audio endpoints and programmable desktop bindings are outside the USB
  feature totals. No serial port or third-party driver was installed.

## Protocol references

The model and interface evidence comes from the
[UnSynapsed catalogue](https://github.com/remesis/UnSynapsed/blob/main/devices/catalog.tsv),
[protocol descriptions](https://github.com/remesis/UnSynapsed/tree/main/crates/engine/src/catalog),
[OpenSynapse audio inventory](https://github.com/A1mAssist/OpenSynapse/blob/main/docs/SUPPORTED_DEVICES.md)
and [OpenRazer](https://openrazer.github.io/). Additional checks used the
[Barracuda X reports](https://github.com/mehdibouchami/razer-barracuda-x-battery),
[Nommo Pro measurements](https://github.com/aderiz/nommo-mac/blob/main/docs/PROTOCOL.md),
[Nommo V2 reports](https://github.com/feroxes/razer-nommo-v2-macos/blob/main/docs/PROTOCOL.md),
[older mouse transports](https://github.com/mbuesch/razer) and
[Switchblade interface notes](https://github.com/remesis/UnSynapsed/blob/main/docs/switchblade.md).
The [existing MIT notice](../integrations/razer/data/unsynapsed-LICENSE.txt)
covers the imported catalogue data. Native implementations use protocol facts.
See also the [settings reference](razer-settings.md).

## Capabilities by connection and product ID

| PID | USB product or variant | Class | Live lighting | Device controls and readings |
| --- | --- | --- | --- | --- |
| 0001 | Diamondback (1600 DPI) | Mouse | — | USB only |
| 0002 | Diamondback Optical Mouse | Mouse | — | USB only |
| 0003 | Krait | Mouse | — | USB only |
| 0005 | Boomslang Collector's Edition | Mouse | — | active profile (USB control, read only) |
| 0007 | DeathAdder | Mouse | — | firmware (USB control, read only) |
| 0009 | Habu | Mouse | — | USB only |
| 000A | Mamba | Mouse | — | USB only |
| 000C | Lachesis (4000 DPI) | Mouse | — | firmware (USB control, read only) |
| 000D | Diamondback 3G | Mouse | — | USB only |
| 000E | Megalodon | Headset | — | USB only |
| 0012 | Salmosa | Mouse | — | USB only |
| 0013 | Orochi 2011 | Mouse | — | USB only |
| 0015 | Naga | Mouse | — | 1000 Hz |
| 0016 | DeathAdder 3.5G | Mouse | — | firmware (DANew or USB control, read only) |
| 0017 | Imperator (5600 DPI) | Mouse | — | profile, polling and DPI (legacy HID, read only) |
| 0019 | Marauder | Keyboard | — | USB only |
| 001A | Spectre | Mouse | — | USB only |
| 001B | Banshee | Headset | — | USB only |
| 001C | Abyssus 3500 | Mouse | — | USB only |
| 001E | Lachesis (5600 DPI) | Mouse | — | USB only |
| 001F | Naga Epic | Mouse | — | 1000 Hz, battery, threshold, sleep |
| 0020 | Abyssus 1800 | Mouse | — | 1000 Hz |
| 0022 | TRON Gaming Mouse | Mouse | — | USB only |
| 0023 | TRON Gaming Keyboard | Keyboard | — | USB only |
| 0024 | Mamba 2012 (Wired) | Mouse | OpenRGB | DPI ≤6400, 1000 Hz, battery, threshold, sleep |
| 0025 | Mamba 2012 (Wireless) | Mouse | OpenRGB | DPI ≤6400, 1000 Hz, battery, threshold, sleep |
| 0029 | DeathAdder 3.5G Black | Mouse | — | firmware (USB control, read only) |
| 002A | Star Wars: The Old Republic Gaming Mouse | Mouse | — | P1 read probe (conditional) |
| 002B | Star Wars: The Old Republic Gaming Keyboard | Keyboard | — | P1 read probe (conditional) |
| 002C | Star Wars: The Old Republic Gaming Headset | Headset | — | USB only |
| 002E | Naga 2012 | Mouse | — | 1000 Hz |
| 002F | Imperator 2012 | Mouse | — | DPI ≤6400, 1000 Hz |
| 0032 | Ouroboros | Mouse | — | DPI ≤8200, 1000 Hz, battery, threshold, sleep, ZonePower(Wheel), ZoneBrightness(Wheel) |
| 0033 | Ouroboros (Wireless) | Mouse | — | 1000 Hz, ZonePower(Wheel), ZoneBrightness(Wheel) |
| 0034 | Taipan | Mouse | — | DPI ≤8200, 1000 Hz |
| 0035 | Krait 2013 | Mouse | — | P1 read probe (conditional) |
| 0036 | Naga Hex (Red) | Mouse | — | 1000 Hz |
| 0037 | DeathAdder 2013 | Mouse | — | 1000 Hz |
| 0038 | DeathAdder 1800 | Mouse | — | 1000 Hz |
| 0039 | Orochi 2013 | Mouse | — | DPI ≤6400, 1000 Hz |
| 003C | Abyssus 1800 | Mouse | — | P1 read probe (conditional) |
| 003E | Naga Epic Chroma | Mouse | OpenRGB | DPI ≤8200, 1000 Hz, battery, threshold, sleep |
| 003F | Naga Epic Chroma (Dock) | Mouse | — | DPI ≤8200, 1000 Hz, battery, threshold, sleep |
| 0040 | Naga 2014 | Mouse | — | DPI ≤8200, 1000 Hz |
| 0041 | Naga Hex | Mouse | — | 1000 Hz |
| 0042 | Abyssus 2014 | Mouse | — | 1000 Hz |
| 0043 | DeathAdder Chroma | Mouse | OpenRGB | DPI ≤10000, 1000 Hz |
| 0044 | Mamba 2015 (Wired) | Mouse | OpenRGB | DPI ≤16000, 1000 Hz, battery, threshold, sleep |
| 0045 | Mamba 2015 (Wireless) | Mouse | OpenRGB | DPI ≤16000, 1000 Hz, battery, threshold, sleep |
| 0046 | Mamba Tournament Edition | Mouse | OpenRGB | DPI ≤16000 |
| 0048 | Orochi | Mouse | — | DPI ≤8200, 1000 Hz, threshold, sleep |
| 004B | DeathAdder TP | Mouse | — | USB only |
| 004C | Diamondback | Mouse | OpenRGB | DPI ≤16000, 1000 Hz, RGB 1×21 (manual, write only) |
| 004D | DeathAdder Pro | Mouse | — | DPI ≤2000, 1000 Hz, Brightness, ZoneBrightness(Wheel), ZonePower(Logo), ZoneColour(Logo), ZoneEffect(Logo), ZonePower(Wheel), ZoneColour(Wheel), ZoneEffect(Wheel) |
| 004E | Taipan 3500 | Mouse | — | USB only |
| 004F | DeathAdder 2000 | Mouse | — | DPI ≤2000, 1000 Hz |
| 0050 | Naga Hex V2 | Mouse | OpenRGB | DPI ≤16000, 1000 Hz |
| 0053 | Naga Chroma | Mouse | OpenRGB | DPI ≤16000, 1000 Hz |
| 0054 | DeathAdder 3500 | Mouse | — | DPI ≤3500, 1000 Hz |
| 0059 | Lancehead 2017 (Wired) | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 005A | Lancehead 2017 (Wireless) | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 005B | Abyssus V2 | Mouse | — | DPI ≤5000, 1000 Hz |
| 005C | DeathAdder Elite | Mouse | OpenRGB | DPI ≤16000, 1000 Hz, effects |
| 005E | Abyssus 2000 | Mouse | — | DPI ≤2000, 1000 Hz |
| 005F | DeathAdder 2000 | Mouse | — | DPI ≤2000, 1000 Hz |
| 0060 | Lancehead Tournament Edition | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz, effects + readback |
| 0062 | Atheris | Mouse | — | DPI ≤7200, stages, 1000 Hz, battery, threshold, sleep |
| 0063 | Jugan | Mouse | one colour | DPI ≤7200, 1000 Hz |
| 0064 | Basilisk | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz, effects + readback |
| 0065 | Basilisk Essential | Mouse | OpenRGB | DPI ≤6400, stages, 1000 Hz, effects |
| 0067 | Naga Trinity | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz |
| 0068 | Firefly Hyperflux | Mousepad | OpenRGB | effects |
| 0069 | Mamba Hyperflux (Wired) | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz |
| 006A | Abyssus Elite D.Va Edition | Mouse | OpenRGB | DPI ≤7200, 1000 Hz, effects |
| 006B | Abyssus Essential | Mouse | OpenRGB | DPI ≤7200, 1000 Hz, effects |
| 006C | Mamba Elite | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz, effects |
| 006E | DeathAdder Essential | Mouse | OpenRGB | DPI ≤6400, 1000 Hz, effects |
| 006F | Lancehead 2019 (Wireless) | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 0070 | Lancehead 2019 (Wired) | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 0071 | DeathAdder Essential White Edition | Mouse | OpenRGB | DPI ≤6400, 1000 Hz, effects |
| 0072 | Mamba 2018 (Wireless) | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 0073 | Mamba 2018 (Wired) | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 0074 | Abyssus Lite | Mouse | one colour | DPI ≤6400, 1000 Hz |
| 0075 | Turret Mouse for Xbox One | Mouse | one colour | DPI ≤16000, stages, 1000 Hz stored, battery, threshold, sleep |
| 0077 | Pro Click | Mouse | — | DPI ≤16000, stages, 1000 Hz, battery, threshold, sleep |
| 0078 | Viper | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz, effects |
| 007A | Viper Ultimate (Wired) | Mouse | OpenRGB | DPI ≤20000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 007B | Viper Ultimate (Wireless) | Mouse | OpenRGB | DPI ≤20000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 007C | DeathAdder V2 Pro (Wired) | Mouse | OpenRGB | DPI ≤20000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 007D | DeathAdder V2 Pro (Wireless) | Mouse | OpenRGB | DPI ≤20000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 007E | Mouse Dock Chroma | Strip | OpenRGB | effects |
| 0080 | Pro Click | Mouse | — | DPI ≤16000, stages, 1000 Hz, battery, threshold, sleep |
| 0083 | Basilisk X HyperSpeed | Mouse | — | DPI ≤16000, stages, 1000 Hz, battery, threshold, sleep |
| 0084 | DeathAdder V2 | Mouse | OpenRGB | DPI ≤20000, stages, 1000 Hz, effects |
| 0085 | Basilisk V2 | Mouse | OpenRGB | DPI ≤20000, stages, 1000 Hz, effects |
| 0086 | Basilisk Ultimate (Wired) | Mouse | OpenRGB | DPI ≤20000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 0088 | Basilisk Ultimate (Wireless) | Mouse | OpenRGB | DPI ≤20000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 008A | Viper Mini | Mouse | OpenRGB | DPI ≤8500, stages, 1000 Hz, effects |
| 008C | DeathAdder V2 Mini | Mouse | OpenRGB | DPI ≤8500, stages, 1000 Hz, effects |
| 008D | Naga Left Handed | Mouse | OpenRGB | DPI ≤20000, stages, 1000 Hz, effects |
| 008F | Naga Pro (Wired) | Mouse | OpenRGB | DPI ≤20000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 0090 | Naga Pro (Wireless) | Mouse | OpenRGB | DPI ≤20000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 0091 | Viper 8kHz | Mouse | OpenRGB | DPI ≤20000, stages, 8000 Hz stored, effects |
| 0093 | Naga Classic | Mouse | OpenRGB | DPI ≤16000, stages, 1000 Hz |
| 0094 | Orochi V2 | Mouse | — | DPI ≤18000, stages, 1000 Hz, battery, threshold, sleep |
| 0095 | Orochi V2 (Bluetooth) | Mouse | — | DPI ≤18000, stages, 1000 Hz, battery, threshold, sleep |
| 0096 | Naga X | Mouse | — | DPI ≤18000, stages, 1000 Hz, effects |
| 0098 | DeathAdder Essential V2 | Mouse | OpenRGB | DPI ≤6400, stages, 1000 Hz, effects |
| 0099 | Basilisk V3 | Mouse | OpenRGB | DPI ≤26000, stages, 1000 Hz, wheel, effects |
| 009A | Pro Click Mini | Mouse | — | DPI ≤12000, stages, 1000 Hz, battery, threshold, sleep |
| 009C | DeathAdder V2 X HyperSpeed | Mouse | — | DPI ≤14000, stages, 1000 Hz, battery, threshold, sleep |
| 009E | Viper Mini Signature Edition | Mouse | — | DPI ≤30000, stages, 1000 Hz stored, battery, threshold, sleep |
| 009F | Viper Mini Signature Edition | Mouse | — | DPI ≤30000, stages, 8000 Hz stored, battery, threshold, sleep |
| 00A1 | DeathAdder V2 Lite | Mouse | — | DPI ≤8500, stages, 1000 Hz, effects |
| 00A3 | Cobra | Mouse | OpenRGB | DPI ≤8500, stages, 1000 Hz, effects |
| 00A4 | Mouse Dock Pro | Strip | OpenRGB | effects + readback |
| 00A5 | Viper V2 Pro | Mouse | — | DPI ≤30000, stages, 1000 Hz, battery, threshold, sleep |
| 00A6 | Viper V2 Pro | Mouse | — | DPI ≤30000, stages, 1000 Hz, battery, threshold, sleep |
| 00A7 | Naga Pro V2 (Wired) | Mouse | OpenRGB | DPI ≤30000, stages, 1000 Hz, buttons, battery, threshold, sleep, effects + readback |
| 00A8 | Naga Pro V2 (Wireless) | Mouse | OpenRGB | DPI ≤30000, stages, 1000 Hz, buttons, battery, threshold, sleep, effects + readback |
| 00AA | Basilisk V3 Pro (Wired) | Mouse | OpenRGB | stages, 1000 Hz, profiles, buttons, wheel, battery, threshold, sleep, effects + readback |
| 00AB | Basilisk V3 Pro (Wireless) | Mouse | OpenRGB | stages, 1000 Hz, profiles, buttons, wheel, battery, threshold, sleep, effects + readback |
| 00AF | Cobra Pro (Wired) | Mouse | OpenRGB | DPI ≤30000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 00B0 | Cobra Pro (Wireless) | Mouse | OpenRGB | DPI ≤30000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 00B2 | DeathAdder V3 | Mouse | — | DPI ≤30000, stages, 8000 Hz stored |
| 00B3 | HyperPolling Wireless Dongle | Mouse | — | DPI ≤30000, stages, 8000 Hz stored, battery, threshold, sleep |
| 00B4 | Naga V2 HyperSpeed | Mouse | — | DPI ≤30000, stages, 1000 Hz, buttons, battery, threshold, sleep |
| 00B6 | DeathAdder V3 Pro | Mouse | — | DPI ≤30000, stages, 1000 Hz, battery, threshold, sleep |
| 00B7 | DeathAdder V3 Pro | Mouse | — | DPI ≤30000, stages, 1000 Hz, battery, threshold, sleep |
| 00B8 | Viper V3 HyperSpeed | Mouse | — | DPI ≤30000, stages, 1000 Hz, buttons, lift-off, battery, threshold, sleep |
| 00B9 | Basilisk V3 X HyperSpeed | Mouse | OpenRGB | DPI ≤18000, stages, 1000 Hz, buttons, battery, threshold, sleep, effects + readback |
| 00BE | DeathAdder V4 Pro | Mouse | — | DPI ≤45000, stages, 8000 Hz stored, battery, threshold, sleep |
| 00BF | DeathAdder V4 Pro | Mouse | — | DPI ≤45000, stages, 8000 Hz stored, battery, threshold, sleep |
| 00C0 | Viper V3 Pro | Mouse | — | DPI ≤35000, stages, 1000 Hz, battery, threshold, sleep |
| 00C1 | Viper V3 Pro | Mouse | — | DPI ≤35000, stages, 8000 Hz stored, lift-off + landing (firmware dependent), battery, threshold, sleep |
| 00C2 | DeathAdder V3 Pro | Mouse | — | DPI ≤30000, stages, 1000 Hz, battery, threshold, sleep |
| 00C3 | DeathAdder V3 Pro | Mouse | — | DPI ≤30000, stages, 1000 Hz, battery, threshold, sleep |
| 00C4 | DeathAdder V3 HyperSpeed | Mouse | — | DPI ≤26000, stages, 1000 Hz, battery, threshold, sleep |
| 00C5 | DeathAdder V3 HyperSpeed | Mouse | — | DPI ≤26000, stages, 1000 Hz, battery, threshold, sleep |
| 00C7 | Pro Click V2 Vertical Edition | Mouse | — | DPI ≤30000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 00C8 | Pro Click V2 Vertical Edition | Mouse | — | DPI ≤30000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 00CB | Basilisk V3 35K | Mouse | OpenRGB | DPI ≤35000, stages, 1000 Hz, buttons, wheel, effects + readback |
| 00CC | Basilisk V3 Pro 35K (Wired) | Mouse | OpenRGB | DPI ≤35000, stages, 1000 Hz, wheel, battery, threshold, sleep, effects |
| 00CD | Basilisk V3 Pro 35K (Wireless) | Mouse | OpenRGB | DPI ≤35000, stages, 1000 Hz, wheel, battery, threshold, sleep, effects |
| 00CF | HyperFlux V2 Hard Edition | Mousepad | — | AutomaticPairing |
| 00D0 | Pro Click V2 | Mouse | — | DPI ≤30000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 00D1 | Pro Click V2 | Mouse | — | DPI ≤30000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 00D3 | Basilisk Mobile | Mouse | — | DPI ≤18000, stages, 1000 Hz, battery, threshold, sleep |
| 00D4 | Basilisk Mobile | Mouse | — | DPI ≤18000, stages, 1000 Hz, battery, threshold, sleep |
| 00D6 | Basilisk V3 Pro 35K Phantom Green (Wired) | Mouse | OpenRGB | DPI ≤35000, stages, 1000 Hz, wheel, battery, threshold, sleep, effects |
| 00D7 | Basilisk V3 Pro 35K Phantom Green (Wireless) | Mouse | OpenRGB | DPI ≤35000, stages, 1000 Hz, wheel, battery, threshold, sleep, effects |
| 00DA | Cobra HyperSpeed (Wired) | Mouse | — | DPI ≤26000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 00DB | Cobra HyperSpeed (Wireless) | Mouse | — | DPI ≤26000, stages, 1000 Hz, battery, threshold, sleep, effects |
| 00DD | Boomslang 20th Anniversary Edition | Mouse | — | DPI ≤45000, stages, 8000 Hz stored, battery, threshold, sleep |
| 00DE | Viper V3 Pro SE (Wired) | Mouse | — | DPI ≤35000, stages, 1000 Hz, battery, threshold, sleep |
| 00DF | Viper V3 Pro SE (Wireless) | Mouse | — | DPI ≤35000, stages, 1000 Hz, battery, threshold, sleep |
| 00E0 | Orochi V2 (2026) | Mouse | — | DPI ≤18000, stages, 1000 Hz, battery, threshold, sleep |
| 00E2 | Basilisk V4 Pro (Wired) | Mouse | one colour | DPI ≤50000, stages, 8000 Hz, wheel, battery, threshold, sleep, SmartDimming |
| 00E3 | Basilisk V4 Pro (Wireless) | Mouse | one colour | DPI ≤50000, stages, 8000 Hz, wheel, battery, threshold, sleep, SmartDimming |
| 00E5 | Viper V4 Pro (Wired) | Mouse | — | DPI ≤50000, stages, 8000 Hz stored, battery, threshold, sleep |
| 00E6 | Viper V4 Pro (Wireless) | Mouse | — | DPI ≤50000, stages, 8000 Hz stored, battery, threshold, sleep |
| 00E7 | Naga Pro V3 (Wired) | Mouse | OpenRGB | DPI ≤50000, stages, 1000 Hz, battery, sleep, effects + readback |
| 00E8 | Naga Pro V3 (Wireless) | Mouse | OpenRGB | DPI ≤50000, stages, 1000 Hz, buttons, battery, sleep, effects + readback |
| 00EA | Basilisk V4 HyperSpeed (Wireless) | Mouse | — | stages, 1000 Hz, battery, threshold, sleep, effects + readback |
| 00EB | Basilisk V4 HyperSpeed (Wired) | Mouse | — | stages, 1000 Hz, battery, threshold, sleep, effects + readback |
| 00EF | DeathAdder V4 Pro Carbon Fiber Edition (Wired) | Mouse | — | DPI ≤50000, stages, 8000 Hz stored, battery, threshold, sleep |
| 00F0 | DeathAdder V4 Pro Carbon Fiber Edition (Wireless) | Mouse | — | DPI ≤50000, stages, 8000 Hz stored, battery, threshold, sleep |
| 00F1 | Mouse Dock V2 Pro | Strip | — | effects |
| 0101 | Copperhead | Mouse | — | active profile (USB control, read only) |
| 0102 | Tarantula | Keyboard | — | USB only |
| 0105 | ProType | Keyboard | — | USB only |
| 0106 | ProType | Keyboard | — | USB only |
| 0109 | Lycosa | Keyboard | — | P1 read probe (conditional) |
| 010B | Arctosa | Keyboard | — | P1 read probe (conditional) |
| 010D | BlackWidow Ultimate 2012 | Keyboard | — | game mode |
| 010E | BlackWidow Stealth Edition | Keyboard | — | game mode |
| 010F | Anansi | Keyboard | — | game mode |
| 0110 | Cyclosa | Keyboard | — | P1 read probe (conditional) |
| 0111 | Nostromo | Keyboard | — | Brightness, ProfileLight(1), ProfileLight(2), ProfileLight(3) |
| 0113 | Orbweaver | Keyboard | — | Brightness, ProfileLight(1), ProfileLight(2), ProfileLight(3) |
| 0114 | DeathStalker Ultimate | Keyboard | — | P1 read probe (conditional), 11 LCD (WinUSB) |
| 0116 | Blade Pro (2014) | Keyboard | — | P1 read probe (conditional), 11 LCD (WinUSB) |
| 0118 | DeathStalker (Essential) | Keyboard | — | game mode |
| 0119 | DeathStalker Essential | Keyboard | — | P1 read probe (conditional) |
| 011A | BlackWidow Ultimate 2013 | Keyboard | — | game mode |
| 011B | BlackWidow Stealth | Keyboard | — | game mode |
| 011C | BlackWidow Tournament Edition 2014 | Keyboard | — | game mode |
| 011D | Blade 14 (2013) | Keyboard | — | P1 read probe (conditional) |
| 011E | Edge Keyboard Dock | Keyboard | — | P1 read probe (conditional) |
| 011F | DeathStalker Essential 2014 | Keyboard | — | GameIndicator |
| 0200 | Reclusa | Keyboard | — | USB only |
| 0201 | Tartarus | Keyboard | — | Brightness, ProfileLight(1), ProfileLight(2), ProfileLight(3) |
| 0202 | DeathStalker Expert | Keyboard | — | game mode |
| 0203 | BlackWidow Chroma | Keyboard | OpenRGB | game mode |
| 0204 | DeathStalker Chroma | Keyboard | OpenRGB | game mode |
| 0205 | Blade Stealth (2016) | Keyboard | OpenRGB | — |
| 0207 | Orbweaver Chroma | Keyboard | OpenRGB | — |
| 0208 | Tartarus Chroma | Keyboard | OpenRGB | — |
| 0209 | BlackWidow Chroma Tournament Edition | Keyboard | OpenRGB | game mode |
| 020D | Cynosa Pro (2014) | Keyboard | — | Brightness, ZonePower(Extra(1)), ZoneColour(Extra(1)), ZoneEffect(Extra(1)) |
| 020E | Cynosa | Keyboard | — | P1 read probe (conditional) |
| 020F | Blade (2016) | Keyboard | OpenRGB | — |
| 0210 | Blade Pro (2016) | Keyboard | OpenRGB | — |
| 0211 | BlackWidow Overwatch | Keyboard | OpenRGB | game mode |
| 0214 | BlackWidow Ultimate 2016 | Keyboard | — | game mode |
| 0215 | Core | Strip | OpenRGB | — |
| 0216 | BlackWidow X Chroma | Keyboard | OpenRGB | game mode |
| 0217 | BlackWidow X Ultimate | Keyboard | — | game mode |
| 0218 | BlackWidow X Ultimate SE | Keyboard | — | USB only |
| 0219 | BlackWidow X | Keyboard | — | USB only |
| 021A | BlackWidow X Chroma Tournament Edition | Keyboard | OpenRGB | game mode |
| 021B | BlackWidow X Tournament Edition | Keyboard | — | USB only |
| 021E | Ornata Chroma | Keyboard | OpenRGB | game mode, effects |
| 021F | Ornata | Keyboard | — | game mode, effects |
| 0220 | Blade Stealth (Late 2016) | Keyboard | OpenRGB | — |
| 0221 | BlackWidow Chroma V2 | Keyboard | OpenRGB | game mode |
| 0224 | Blade (Late 2016) | Keyboard | OpenRGB | — |
| 0225 | Blade Pro (2017) | Keyboard | OpenRGB | — |
| 0226 | Huntsman Elite | Keyboard | OpenRGB | game mode, RGB 9×22 (manual, write only), effects |
| 0227 | Huntsman | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), effects |
| 0228 | BlackWidow Elite | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), effects |
| 022A | Cynosa Chroma | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), effects |
| 022B | Tartarus V2 | Keyboard | OpenRGB | game mode, effects |
| 022C | Cynosa Chroma Pro | Keyboard | — | game mode, effects |
| 022D | Blade Stealth (2017) | Keyboard | OpenRGB | — |
| 022F | Blade Pro (2017 FullHD) | Keyboard | OpenRGB | — |
| 0232 | Blade Stealth (Late 2017) | Keyboard | OpenRGB | — |
| 0233 | Blade 15 (2018 Advanced) | Keyboard | OpenRGB | — |
| 0234 | Blade Pro (2019) | Keyboard | OpenRGB | — |
| 0235 | BlackWidow Lite | Keyboard | — | game mode, effects |
| 0237 | BlackWidow Essential | Keyboard | — | game mode, RGB 6×22 (manual, write only), effects |
| 0239 | Blade Stealth (2019) | Keyboard | OpenRGB | — |
| 023A | Blade 15 (2019 Advanced) | Keyboard | OpenRGB | — |
| 023B | Blade 15 (2018 Base) | Keyboard | OpenRGB | — |
| 023E | Turret Keyboard (Wired) | Keyboard | one colour | battery |
| 023F | Cynosa Lite | Keyboard | OpenRGB | game mode, effects |
| 0240 | Blade 15 (2018 Mercury) | Keyboard | OpenRGB | — |
| 0241 | BlackWidow 2019 | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), effects |
| 0243 | Huntsman Tournament Edition | Keyboard | OpenRGB | game mode, RGB 6×18 (manual, write only), effects |
| 0244 | Tartarus Pro | Keyboard | OpenRGB | effects + readback |
| 0245 | Blade 15 (2019 Mercury) | Keyboard | OpenRGB | — |
| 0246 | Blade 15 (2019 Base) | Keyboard | OpenRGB | — |
| 0249 | Pro Type | Keyboard | — | battery, Brightness |
| 024A | Blade Stealth (Late 2019) | Keyboard | OpenRGB | — |
| 024B | Blade Advanced (Late 2019) | Keyboard | one colour | Brightness, LidLogo |
| 024C | Blade Pro (Late 2019) | Keyboard | OpenRGB | — |
| 024D | Blade 15 (2019 Studio) | Keyboard | OpenRGB | — |
| 024E | BlackWidow V3 | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), effects |
| 024F | BlackWidow X TKL | Keyboard | — | game mode, Brightness |
| 0250 | Huntsman Essential | Keyboard | — | game mode, Brightness |
| 0251 | Pokémon Pikachu Keyboard | Keyboard | — | game mode, Brightness |
| 0252 | Blade Stealth (2020) | Keyboard | OpenRGB | — |
| 0253 | Blade 15 (2020 Advanced) | Keyboard | OpenRGB | — |
| 0255 | Blade 15 (2020 Base) | Keyboard | OpenRGB | — |
| 0256 | Blade Pro 17 (2020) | Keyboard | OpenRGB | — |
| 0257 | Huntsman Mini | Keyboard | OpenRGB | game mode, RGB 5×15 (manual, write only), effects + readback |
| 0258 | BlackWidow V3 Mini (Wired) | Keyboard | OpenRGB | game mode, battery, effects |
| 0259 | Blade Stealth (Late 2020) | Keyboard | OpenRGB | — |
| 025A | BlackWidow V3 Pro (Wired) | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), battery, threshold, effects |
| 025C | BlackWidow V3 Pro (Wireless) | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), battery, threshold, effects |
| 025D | Ornata Chroma V2 | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), effects |
| 025E | Cynosa Chroma V2 | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), effects |
| 0266 | Huntsman V2 Analog | Keyboard | OpenRGB | game mode, RGB 8×22 (manual, write only), effects |
| 0268 | Blade 15 (Late 2020) | Keyboard | OpenRGB | — |
| 0269 | Huntsman Mini (JP) | Keyboard | — | game mode, effects |
| 026A | Book 13 (2020) | Keyboard | OpenRGB | — |
| 026B | Huntsman V2 TKL | Keyboard | OpenRGB | 8000 Hz, game mode, RGB 6×18 (manual, write only), effects |
| 026C | Huntsman V2 | Keyboard | OpenRGB | 8000 Hz, game mode, RGB 6×22 (manual, write only), effects |
| 026D | Blade 15 (2021 Advanced) | Keyboard | OpenRGB | — |
| 026E | Blade 17 Pro (Early 2021) | Keyboard | one colour | Brightness, LidLogo |
| 026F | Blade 15 (2021 Base) | Keyboard | OpenRGB | — |
| 0270 | Blade 14 (2021) | Keyboard | OpenRGB | — |
| 0271 | BlackWidow V3 Mini (Wireless) | Keyboard | OpenRGB | game mode, battery, effects |
| 0276 | Blade 15 (Late 2021 Advanced) | Keyboard | OpenRGB | — |
| 0277 | Pro Type Ultra (Wired) | Keyboard | — | battery, Brightness |
| 0279 | Blade Pro 17 (2021) | Keyboard | OpenRGB | — |
| 027A | Blade 15 (2021 Base) | Keyboard | OpenRGB | — |
| 027B | Pro Type Ultra (Wireless) | Keyboard | — | battery, Brightness |
| 0282 | Huntsman Mini Analog | Keyboard | OpenRGB | game mode, RGB 5×15 (manual, write only), effects |
| 0287 | BlackWidow V4 | Keyboard | OpenRGB | 8000 Hz, game mode, effects |
| 028A | Blade 15 (2022) | Keyboard | OpenRGB | — |
| 028B | Blade 17 (2022) | Keyboard | one colour | Brightness, LidLogo |
| 028C | Blade 14 (2022) | Keyboard | OpenRGB | — |
| 028D | BlackWidow V4 Pro | Keyboard | OpenRGB | 8000 Hz, game mode, effects |
| 028E | Cynosa Pro | Keyboard | — | game mode, Brightness |
| 028F | Ornata V3 | Keyboard | OpenRGB | game mode, RGB 1×10 (manual, write only), effects |
| 0290 | DeathStalker V2 Pro (Wireless) | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), battery, effects |
| 0292 | DeathStalker V2 Pro (Wired) | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), battery, effects |
| 0293 | BlackWidow V4 X | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), effects |
| 0294 | Ornata V3 X | Keyboard | OpenRGB | game mode, RGB 1×1 (manual, write only), effects |
| 0295 | DeathStalker V2 | Keyboard | OpenRGB | game mode, RGB 6×22 (manual, write only), effects |
| 0296 | DeathStalker V2 Pro TKL (Wireless) | Keyboard | OpenRGB | game mode, RGB 6×17 (manual, write only), battery, effects |
| 0298 | DeathStalker V2 Pro TKL (Wired) | Keyboard | OpenRGB | game mode, RGB 6×17 (manual, write only), battery, effects |
| 029D | Blade 14 (2023) | Keyboard | OpenRGB | — |
| 029E | Blade 15 (2023) | Keyboard | one colour | Brightness, LidLogo |
| 029F | Blade 16 (2023) | Keyboard | one colour | Brightness, LidLogo |
| 02A0 | Blade 18 (2023) | Keyboard | one colour | Brightness, LidLogo |
| 02A1 | Ornata V3 Rev2 | Keyboard | OpenRGB | game mode, RGB 1×10 (manual, write only), effects |
| 02A2 | Ornata V3 X Rev2 | Keyboard | OpenRGB | game mode, RGB 1×1 (manual, write only), effects |
| 02A3 | Ornata V3 TKL | Keyboard | OpenRGB | game mode, RGB 1×8 (manual, write only), effects |
| 02A5 | BlackWidow V4 75% (Wired) | Keyboard | OpenRGB | 8000 Hz, game mode, effects |
| 02A6 | Huntsman V3 Pro | Keyboard | OpenRGB | game mode, per-key actuation + rapid trigger (RAM), RGB 6×22 (manual, write only), effects |
| 02A7 | Huntsman V3 Pro TKL White | Keyboard | OpenRGB | game mode, per-key actuation + rapid trigger (RAM), RGB 6×22 (manual, write only), effects |
| 02B0 | Huntsman V3 Pro Mini | Keyboard | matrix (conditional) | game mode, per-key actuation + rapid trigger (RAM), RGB 5×15 (manual, write only), effects |
| 02B1 | Huntsman V3 X TKL | Keyboard | one colour | — |
| 02B3 | BlackWidow V4 Pro 75% (Wired) | Keyboard | OpenRGB | — |
| 02B4 | BlackWidow V4 Pro 75% (Wireless) | Keyboard | OpenRGB | — |
| 02B6 | Blade 14 (2024) | Keyboard | one colour | Brightness, LidLogo |
| 02B7 | Blade 16 (2024) | Keyboard | one colour | Brightness, LidLogo |
| 02B8 | Blade 18 (2024) | Keyboard | one colour | Brightness, LidLogo |
| 02B9 | BlackWidow V4 Mini Hyperspeed | Keyboard | matrix (conditional) | game mode, RGB 5×14 (manual, write only), battery, effects |
| 02BA | BlackWidow V4 Mini Hyperspeed | Keyboard | matrix (conditional) | game mode, RGB 5×14 (manual, write only), battery, effects |
| 02C2 | Pro Type Ergo (Wireless) | Keyboard | one colour | battery, Brightness, FunctionRow |
| 02C4 | Pro Type Ergo (Wired) | Keyboard | one colour | battery, Brightness, FunctionRow |
| 02C5 | Blade 14 (2025) | Keyboard | one colour | Brightness, LidLogo, FunctionRow |
| 02C6 | Blade 16 (2025) | Keyboard | one colour | Brightness, LidLogo, FunctionRow |
| 02C7 | Blade 18 (2025) | Keyboard | one colour | Brightness, LidLogo, FunctionRow |
| 02C9 | BlackWidow V4 Low Profile HyperSpeed (Wireless) | Keyboard | one colour | 4000 Hz, battery, SwitchGaming |
| 02CC | BlackWidow V4 Low Profile HyperSpeed (Wired) | Keyboard | one colour | 1000 Hz, battery, SwitchGaming |
| 02CD | Joro | Keyboard | one colour | game mode, battery, effects |
| 02CF | Huntsman V3 Pro 8KHz | Keyboard | matrix (conditional) | 8000 Hz, game mode, per-key actuation + rapid trigger (RAM), RGB 6×22 (manual, write only), effects |
| 02D0 | Huntsman V3 Pro TKL 8KHz | Keyboard | one colour | 8000 Hz, per-key actuation + rapid trigger (RAM) |
| 02D1 | Huntsman V3 Pro Mini 8KHz | Keyboard | — | 8000 Hz |
| 02D2 | BlackWidow V4 Low Profile TKL (Wireless) | Keyboard | OpenRGB | 1000 Hz, game mode, battery, effects |
| 02D4 | BlackWidow V4 Low Profile TKL (Wired) | Keyboard | OpenRGB | 1000 Hz, game mode, battery, effects |
| 02D5 | BlackWidow V4 TKL (Wireless) | Keyboard | OpenRGB | 1000 Hz, game mode, RGB 6×18 (manual, write only), battery, effects |
| 02D7 | BlackWidow V4 TKL (Wired) | Keyboard | OpenRGB | 1000 Hz, game mode, RGB 6×18 (manual, write only), battery, effects |
| 02D8 | Huntsman Signature Edition | Keyboard | — | 8000 Hz, per-key actuation + rapid trigger (RAM) |
| 02DA | Joro (Wireless) | Keyboard | one colour | battery, FunctionRow |
| 02E0 | Blade 16 (2026) | Keyboard | — | Brightness, LidLogo, FunctionRow |
| 02E1 | Blade 18 (2026) | Keyboard | — | Brightness, LidLogo, FunctionRow |
| 02E3 | Reclusa X Mini 65% | Keyboard | — | 1000 Hz, game mode, effects |
| 02E4 | Huntsman V3 HE Magnetic Mini | Keyboard | OpenRGB | — |
| 02E5 | Huntsman V3 TKL 8KHz | Keyboard | — | 8000 Hz, per-key actuation + rapid trigger (RAM) |
| 02E6 | Huntsman V3 Pro Low-Profile TKL 8KHz | Keyboard | — | 8000 Hz, per-key actuation + rapid trigger (RAM) |
| 02EA | Huntsman V3 HE Magnetic TKL 8KHz | Keyboard | matrix (conditional) | 8000 Hz, game mode, RGB 6×22 (manual, write only), effects |
| 02EB | Tartarus V2 Pro | Keyboard | — | 8000 Hz |
| 02F0 | BlackWidow V4 75% Xbox 25th Anniversary | Keyboard | — | 8000 Hz |
| 02F4 | Reclusa Mini 65% (Wired) | Keyboard | — | 8000 Hz, battery |
| 02F5 | Reclusa Mini 65% (Wireless) | Keyboard | — | 1000 Hz, battery |
| 0501 | Kraken 7.1 | Headset | OpenRGB | — |
| 0502 | Kraken USB | Headset | — | USB only |
| 0503 | Seiren | Microphone | — | USB only |
| 0504 | Kraken 7.1 Chroma | Headset | OpenRGB | — |
| 0506 | Kraken 7.1 | Headset | OpenRGB | — |
| 0507 | Kraken USB Crossfire | Headset | — | USB only |
| 0508 | Seiren Pro | Microphone | — | USB only |
| 050D | Kraken 7.1 Special Edition | Headset | — | USB only |
| 050F | ManO'War 7.1 | Headset | — | USB only |
| 0510 | Kraken 7.1 V2 | Headset | OpenRGB | — |
| 0511 | Seiren X | Microphone | — | USB only |
| 0512 | USB Audio Enhancer | Headset | — | USB only |
| 0514 | Electra V2 USB | Headset | — | USB only |
| 0516 | Seiren Elite | Microphone | — | USB only |
| 0517 | Nommo Chroma | Speakers | OpenRGB | effects |
| 0518 | Nommo Pro | Speakers | OpenRGB | effects |
| 0519 | Kraken ANC V2 | Headset | — | USB only |
| 051A | Nari Ultimate (Wireless) | Headset | — | battery, Brightness, Haptics, SleepTime, Sidetone |
| 051B | Nari Ultimate (Wired) | Headset | — | USB only |
| 051C | Nari (Wireless) | Headset | — | battery, Brightness, SleepTime, Sidetone |
| 051D | Nari (Wired) | Headset | — | USB only |
| 051E | Nari Essential (Wireless) | Headset | — | battery, SleepTime, Sidetone |
| 051F | Nari Essential (Wired) | Headset | — | USB only |
| 0520 | Kraken Tournament Edition | Headset | — | Sidetone |
| 0521 | Kraken Kitty Edition | Headset | — | Brightness |
| 0522 | Hammerhead USB-C ANC | Headset | — | USB only |
| 0524 | Seiren Emote (USB Audio) | Microphone | — | USB only |
| 0526 | Kraken X USB | Headset | — | Brightness |
| 0527 | Kraken Ultimate | Headset | OpenRGB | — |
| 0528 | BlackShark V2 Pro (Wireless) | Headset | — | battery, SleepTime, Sidetone |
| 0529 | USB Sound Card | Headset | — | USB only |
| 052C | Kraken V3 Pro | Headset | — | Windows CDC, battery, Sidetone, SleepTime, Haptics, RGB (write only) |
| 052D | Kraken V3 Pro (Wired) | Headset | — | USB only |
| 052E | BlackShark V2 Pro (Wired) | Headset | — | USB only |
| 0531 | Seiren Mini | Microphone | — | USB only |
| 0532 | Leviathan V2 | Speakers | OpenRGB | SubwooferLevel, Brightness |
| 0533 | Kraken V3 HyperSense | Headset | OpenRGB | Brightness, Haptics |
| 0536 | Barracuda X | Headset | — | battery |
| 0537 | Kraken V3 X | Headset | OpenRGB | Brightness |
| 0539 | Barracuda Pro (Wired) | Headset | — | battery, Sidetone |
| 053A | Barracuda Pro (Wireless) | Headset | — | battery, Sidetone |
| 053B | Barracuda (Wired) | Headset | — | Sidetone |
| 053C | Barracuda | Headset | — | Sidetone |
| 053D | USB Audio | Headset | — | USB only |
| 053E | Audio Mixer | Speakers | — | ChatMix input (Windows) |
| 0542 | Seiren V2 Pro | Microphone | — | MicrophoneVolume, MicrophoneMute, HighPassFilter, VolumeLimiter |
| 0543 | Seiren V2 X | Microphone | — | MicrophoneVolume, MicrophoneMute, HighPassFilter, VolumeLimiter |
| 0544 | Kaira Pro 2.4 | Headset | — | USB only |
| 0548 | Leviathan V2 Pro | Speakers | one colour | sleep, SubwooferLevel |
| 0549 | Kraken V3 | Headset | OpenRGB | Brightness |
| 054A | Leviathan V2 X | Speakers | OpenRGB | sleep |
| 054E | Barracuda X | Headset | — | battery |
| 0550 | Barracuda X 2022 (YS-Tech 2.4) | Headset | — | battery, voltage fallback |
| 0552 | Barracuda X 2.4 (Macronix) | Headset | — | battery, voltage fallback |
| 0554 | Kraken Kitty V2 Pro | Headset | OpenRGB | Brightness |
| 0555 | BlackShark V2 Pro 2.4 | Headset | — | battery, Sidetone |
| 055A | Nommo V2 Pro | Speakers | — | sleep, EQ presets + custom 10 bands, SubwooferLevel, Brightness |
| 055C | Nommo V2 | Speakers | — | sleep, EQ presets + custom 10 bands, SubwooferLevel, Brightness |
| 055E | Nommo V2 X | Speakers | — | EQ presets + custom 10 bands |
| 0560 | Kraken Kitty Black Edition V2 | Headset | OpenRGB | — |
| 0565 | BlackShark V2 HyperSpeed (Wireless) | Headset | — | battery, Sidetone |
| 0567 | Kraken V4 Pro (Wired) | Headset | — | battery, Sidetone, GameChatBalance |
| 0568 | Kraken V4 Pro (Wireless) | Headset | — | battery, Sidetone, GameChatBalance |
| 056A | Seiren V3 Mini | Microphone | — | MicrophoneMute |
| 056B | Kraken V4 (Wired) | Headset | OpenRGB | battery, Sidetone, GameChatBalance, Brightness |
| 056C | Kraken V4 (Wireless) | Headset | OpenRGB | battery, Sidetone, GameChatBalance, Brightness |
| 056D | Kraken V4 X | Headset | — | Brightness |
| 056E | BlackShark V2 HyperSpeed (Wired) | Headset | — | battery, Sidetone |
| 056F | Seiren V3 Chroma | Microphone | one colour | MicrophoneGate |
| 0570 | Clio | Speakers | — | battery, EQ presets |
| 0574 | Barracuda X Chroma | Headset | 6 LED | battery, Sidetone, Brightness, MicrophoneMute, SleepTime |
| 0576 | BlackShark V3 Pro (Wired) | Headset | — | battery, Sidetone, GameChatBalance |
| 0577 | BlackShark V3 Pro (Wireless) | Headset | — | battery, Sidetone, GameChatBalance |
| 0579 | BlackShark V3 (Wired) | Headset | — | battery, Sidetone, GameChatBalance |
| 057A | BlackShark V3 (Wireless) | Headset | — | battery, Sidetone, GameChatBalance |
| 057C | BlackShark V3 X (Wired) | Headset | — | battery, Sidetone, MicrophoneNoiseReduction |
| 057D | BlackShark V3 X (Wireless) | Headset | — | battery, Sidetone, MicrophoneNoiseReduction |
| 0583 | Barracuda Pro | Headset | — | battery, Sidetone |
| 0584 | Barracuda | Headset | — | Sidetone |
| 0587 | Kraken Kitty V3 Pro (Wired) | Headset | OpenRGB | battery, Sidetone, GameChatBalance, Brightness |
| 0588 | Kraken Kitty V3 Pro (Wireless) | Headset | OpenRGB | battery, Sidetone, GameChatBalance, Brightness |
| 058C | Hammerhead V3 | Headset | — | 8-band EQ, MicrophoneMute, MicrophoneVolume |
| 058E | Seiren V3 Pro | Microphone | one colour | 8-band EQ, MicrophoneMute, MicrophoneVolume |
| 0592 | Barracuda V2 Pro (Wireless) | Headset | — | battery, Sidetone |
| 0593 | Barracuda V2 Pro (Wired) | Headset | — | battery, Sidetone |
| 059F | Kraken V4 X Sensa HD Haptics | Headset | — | Brightness |
| 05A2 | Clio X | Speakers | — | battery, EQ presets |
| 05A3 | Leviathan V2 | Speakers | one colour | SubwooferLevel, Brightness |
| 05A4 | Kraken Kitty V3 BT | Headset | — | battery, MicrophoneNoiseReduction |
| 05A6 | Seiren V3 Chroma 32-Bit | Microphone | one colour | 8-band EQ, MicrophoneMute, MicrophoneVolume |
| 05AB | Mako | Speakers | — | Brightness |
| 05AD | Mako X | Speakers | — | Brightness |
| 05B2 | Barracuda V2 X (Wireless) | Headset | — | battery, Sidetone, MicrophoneNoiseReduction |
| 05B3 | Barracuda V2 X (Wired) | Headset | — | battery, Sidetone, MicrophoneNoiseReduction |
| 05B6 | Kraken Kitty V3 | Headset | — | Brightness, MicrophoneNoiseReduction |
| 05B9 | Hammerhead V3 Chroma | Headset | — | Brightness, Sidetone |
| 0904 | Turret Keyboard (Wireless) | Keyboard | — | keyboard + mouse battery and brightness (read only) |
| 0A02 | ManO'War (Wireless) | Headset | — | RGB effects (acknowledgement only) |
| 0A22 | Turret Mouse (Gears of War 5) | Mouse | one colour | DPI ≤16000, stages, 1000 Hz, battery, threshold, sleep |
| 0A23 | Turret Keyboard (Gears of War 5) | Keyboard | one colour | battery |
| 0A24 | BlackWidow V3 TKL | Keyboard | OpenRGB | game mode, RGB 6×18 (manual, write only), effects |
| 0A3A | Hammerhead HyperSpeed 2.4 | Headset | — | USB only |
| 0A4E | BlackShark V3 Pro for Xbox (Wired) | Headset | — | battery, Sidetone, GameChatBalance |
| 0A51 | BlackShark V3 for Xbox (Wired) | Headset | — | battery, Sidetone, GameChatBalance |
| 0A54 | BlackShark V3 X HyperSpeed for Xbox (Wired) | Headset | — | battery, Sidetone, MicrophoneNoiseReduction |
| 0A55 | BlackShark V3 Pro for Xbox (Wireless) | Headset | — | battery, Sidetone, GameChatBalance |
| 0A58 | BlackShark V3 for Xbox (Wireless) | Headset | — | battery, Sidetone, GameChatBalance |
| 0A5B | BlackShark V3 X HyperSpeed for Xbox (Wireless) | Headset | — | battery, Sidetone, MicrophoneNoiseReduction |
| 0A61 | Hammerhead V3 HyperSpeed | Headset | — | earbud battery |
| 0A64 | Hammerhead V3 X HyperSpeed | Headset | — | earbud battery |
| 0A68 | Hammerhead V3 X HyperSpeed for Xbox | Headset | — | earbud battery |
| 0A6C | Hammerhead V3 X HyperSpeed for PlayStation | Headset | — | earbud battery |
| 0A81 | Hammerhead V3 X HyperSpeed Kuromi Edition | Headset | — | earbud battery |
| 0C00 | Firefly | Mousepad | OpenRGB | — |
| 0C01 | Goliathus | Mousepad | OpenRGB | effects |
| 0C02 | Goliathus Extended | Mousepad | OpenRGB | effects |
| 0C04 | Firefly V2 | Mousepad | OpenRGB | effects |
| 0C05 | Strider Chroma | Mousepad | OpenRGB | effects |
| 0C06 | Goliathus Chroma 3XL | Mousepad | OpenRGB | effects |
| 0C08 | Firefly V2 Pro | Mousepad | OpenRGB | effects |
| 0F03 | Tiamat 7.1 V2 | Headset | OpenRGB | — |
| 0F07 | Chroma Mug Holder | Strip | OpenRGB | — |
| 0F08 | Base Station Chroma | Strip | OpenRGB | effects |
| 0F09 | Chroma HDK | Strip | OpenRGB | effects |
| 0F0D | Laptop Stand Chroma | Strip | OpenRGB | effects |
| 0F0E | Chroma PC Case Lighting Kit | Strip | OpenRGB | — |
| 0F12 | Raptor 27 | Strip | — | effects |
| 0F13 | Lian Li O11 Dynamic | Strip | — | effects |
| 0F17 | Tomahawk ATX | Strip | — | effects |
| 0F19 | Kraken Kitty Edition | Headset | OpenRGB | effects |
| 0F1A | Core X | Strip | OpenRGB | effects |
| 0F1B | Seiren Emote | Microphone | OpenRGB | — |
| 0F1D | Mouse Bungee V3 Chroma | Strip | — | effects |
| 0F1F | Chroma Addressable RGB Controller | Strip | OpenRGB | effects |
| 0F20 | Base Station V2 Chroma | Strip | OpenRGB | effects |
| 0F26 | Charging Pad Chroma | Strip | OpenRGB | effects |
| 0F27 | Tomahawk Gaming Desktop | Strip | one colour | — |
| 0F28 | Raptor 27 (165 Hz) | Strip | — | effects |
| 0F2B | Laptop Stand Chroma V2 | Strip | OpenRGB | effects |
| 0F2C | Chroma Wireless ARGB Controller | Strip | 3 ARGB | — |
| 0F35 | Hanbo Chroma | Strip | OpenRGB | — |
| 0F43 | Laptop Cooling Pad | Strip | one colour | — |
| 0F51 | Core X V2 | Strip | — | USB only |
| 0F52 | Thunderbolt 5 Dock Chroma | Strip | OpenRGB | — |
| 0F53 | Thunderbolt 5 Dock | Strip | — | USB only |
| 0F59 | Monitor Stand Chroma | Strip | one colour | — |
| 0F5C | Handheld Dock Chroma | Strip | one colour | — |
| 0F6A | Base Station V3 Chroma | Strip | one colour | — |
| 101B | BlackShark V3 Pro for PlayStation (Wireless) | Headset | — | battery, Sidetone, GameChatBalance |
| 101C | BlackShark V3 Pro for PlayStation (Wired) | Headset | — | battery, Sidetone, GameChatBalance |
| 101E | BlackShark V3 for PlayStation | Headset | — | battery, Sidetone, GameChatBalance |
| 1021 | BlackShark V3 X HyperSpeed for PlayStation (Wireless) | Headset | — | battery, Sidetone, MicrophoneNoiseReduction |
| 1022 | BlackShark V3 X HyperSpeed for PlayStation (Wired) | Headset | — | battery, Sidetone, MicrophoneNoiseReduction |
| 1507 | Hammerhead Pro HyperSpeed 2.4 | Headset | — | USB only |
| B005 | Viper V4 HyperSpeed | Mouse | — | DPI ≤33000, stages, 8000 Hz stored, battery, threshold, sleep |
| B007 | DeathAdder V4 HyperSpeed | Mouse | — | DPI ≤33000, stages, 8000 Hz stored, battery, threshold, sleep |
| B00A | Basilisk V3 Pro 35K Xbox 25th Anniversary (Wired) | Mouse | — | DPI ≤35000, stages, 1000 Hz, wheel, battery, threshold, sleep |
| B00B | Basilisk V3 Pro 35K Xbox 25th Anniversary (Wireless) | Mouse | — | DPI ≤35000, stages, 1000 Hz, wheel, battery, threshold, sleep |
