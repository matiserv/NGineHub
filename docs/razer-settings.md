# RazeNGine — onboard settings

The device card reads its settings automatically. Changes in the panel remain a preview until you click **Save to device**. The app then sends only what has changed and re-reads the device. Only settings stored in onboard memory survive a power cycle. Readback confirms the current value. Persistence of audio settings depends on the device and firmware.

Each connected device has one panel. Two instances of the same model have separate panels, and commands go only to the selected unit.

Close Synapse before the first read. If the panel reports an unexpected response, suspend Shared RGB and re-read the settings because the lighting uses the same connection.

## What is saved on the device

| Setting | Persistence |
|---|---|
| Sensitivity and DPI stages | Saved in mouse memory |
| Effects, colors, and brightness | Saved in device memory |
| Buttons, scroll wheel | Saved in mouse memory |
| Sleep and battery threshold | The device stores the value, but the protocol does not have a dedicated persistent save command |
| Polling rate 2000–8000 Hz and 009E | Separate save in memory after verifying the new value |
| Other models' polling rates | Sources do not confirm persistence. The panel warns about this upon saving |
| Game mode | Saved in memory. Exceptions are Huntsman V2 and V2 TKL (026B, 026C), which forget it after disconnection |

Shared RGB uses volatile effects for live frames. A change to the number of LEDs on the wireless ARGB controller is a separate configuration command with readback.

## Scope

The input and onboard protocol tables cover 280 of the 498 device IDs in the [catalog](../integrations/razer/src/catalog.rs). Wired versions and receivers are counted separately.

| Function | Number of identifiers |
|---|---:|
| Current sensitivity | 125 |
| DPI stages | 99 |
| Polling rate | 161, including 16 with persistent save |
| Lighting in memory | 138, including 15 with effect read |
| Game mode | 75 |
| Battery status | 113 |
| Sleep time | 87 |
| Battery warning threshold | 87 |
| Mode, acceleration, and scroll wheel automation | 12 |
| Button assignments | 9 |

A separate [coverage table](razer-coverage.md) lists 82 native audio IDs and 45 native live lighting IDs, including the exact controls by connection. Other models can use the managed OpenRGB session when a compatible controller is present.

### Connection-specific controls in 0.4.3

- The [Turret receiver](https://github.com/openrazer/openrazer/pull/2925) (0904) reports keyboard and mouse battery and brightness separately. Only the keyboard supplies the receiver card's battery indicator. A wired 023E or 0075 suppresses wireless queries for that role across receivers because the protocol provides no reliable pairing identity here. This route is read-only and excludes 0A22 and 0A23. It adds one telemetry ID to the 280 input and onboard tables above.
- [Ouroboros](https://github.com/openrazer/openrazer/pull/2511) wheel brightness and power depend on valid replies for 0032 and 0033. The 0033 path does not report battery. [Cynosa Pro](https://github.com/john-sevsk/cynpro) (020D) and [DeathAdder Pro](https://github.com/openrazer/openrazer/issues/495) (004D) support green, blue and cyan with static or breathing effects. The mouse wheel and logo have separate controls. Cycling and unknown palette values are excluded from edits.
- Huntsman V3 uses working profile zero for per-key actuation and Rapid Trigger. Only documented physical addresses with valid replies are writable. No global setting, persistent profile selection or firmware update is involved. See [EasyRazer protocol notes](https://github.com/janeblower/easyrazer/blob/master/docs/en/devices/huntsman-v3-analog/protocol.md).
- Manual matrix edits use row and column coordinates, independently of analog addresses. The Diamondback upload covers 21 LEDs and latches each full frame. Other models use separate transaction numbers for row uploads and activation where required. See [keyboard protocol observations](https://github.com/OpenMouse-Project/keyboard-protocol/blob/main/docs/razer-support.md), [Diamondback observations](https://github.com/OpenMouse-Project/mouse-protocol/blob/main/docs/diamondback-custom-lighting.md) and [OpenRazer](https://github.com/openrazer/openrazer).
- Viper V3 Pro receiver firmware can report paired lift and landing distances. Landing must be below lift. A zero-filled reply never enables the controls. Viper V3 HyperSpeed and DeathAdder V3 Pro stock receivers use polling up to 1000 Hz. Naga V2 HyperSpeed and the wired Naga V2 Pro have separate button maps. See [mouse test notes](https://github.com/OpenMouse-Project/mouse-protocol/blob/main/docs/razer-testing.md).
- [Kraken V3 Pro](https://github.com/immortalbob/razer-peripherals-protocol/blob/main/razer-kraken-v3-pro.md) uses the exclusive Windows serial interface MI_04 on 052C. Closing the port restores line settings. Sleep and sidetone can persist. Haptics and one-shot colour require battery operation. Colour has acknowledgement only and can remain until power-off. The cable 052D is excluded.
- The [ManO’War captures](https://github.com/jnylen/razer-manowar-wireshark) document feature FF on interface 3. Only explicitly saved RGB effects use this transport. [Protocol 25](https://github.com/A1mAssist/OpenSynapse/tree/main/src/OpenSynapse.Windows/Protocols) microphone volume, mute and signed eight-band EQ use a separate 65-byte frame. The 053E mixer reads channels 1 and 2 as an optional ChatMix source. Legacy P1 firmware probes are read-only and require a matching unnumbered 91-byte feature collection on Windows.

### Mice

The tables below do not list every ID. See [coverage by USB variant](razer-coverage.md) for the complete list.

| PID | Model | Max DPI | Stages | Max Hz | Lighting | Power | Other |
|---|---|---:|---|---:|---|---|---|
| 0015 | Naga | — | — | 1000 | — | — | — |
| 001F | Naga Epic | — | — | 1000 | — | status, sleep, threshold | — |
| 0020 | Abyssus 1800 | — | — | 1000 | — | — | — |
| 0024 | Mamba 2012 (wired) | 6 400 | — | 1000 | — | status, sleep, threshold | — |
| 0025 | Mamba 2012 (receiver) | 6 400 | — | 1000 | — | status, sleep, threshold | — |
| 002E | Naga 2012 | — | — | 1000 | — | — | — |
| 002F | Imperator 2012 | 6 400 | — | 1000 | — | — | — |
| 0032 | Ouroboros | 8 200 | — | 1000 | — | status, sleep, threshold | — |
| 0034 | Taipan | 8 200 | — | 1000 | — | — | — |
| 0036 | Naga Hex (Red) | — | — | 1000 | — | — | — |
| 0037 | DeathAdder 2013 | — | — | 1000 | — | — | — |
| 0038 | DeathAdder 1800 | — | — | 1000 | — | — | — |
| 0039 | Orochi 2013 | 6 400 | — | 1000 | — | — | — |
| 003E | Naga Epic Chroma | 8 200 | — | 1000 | — | status, sleep, threshold | — |
| 003F | Naga Epic Chroma (Dock) | 8 200 | — | 1000 | — | status, sleep, threshold | — |
| 0040 | Naga 2014 | 8 200 | — | 1000 | — | — | — |
| 0041 | Naga Hex | — | — | 1000 | — | — | — |
| 0042 | Abyssus 2014 | — | — | 1000 | — | — | — |
| 0043 | DeathAdder Chroma | 10 000 | — | 1000 | — | — | — |
| 0044 | Mamba 2015 (wired) | 16 000 | — | 1000 | — | status, sleep, threshold | — |
| 0045 | Mamba 2015 (receiver) | 16 000 | — | 1000 | — | status, sleep, threshold | — |
| 0046 | Mamba Tournament Edition | 16 000 | — | — | — | — | — |
| 0048 | Orochi | 8 200 | — | 1000 | — | sleep, threshold | — |
| 004C | Diamondback | 16 000 | — | 1000 | — | — | — |
| 004F | DeathAdder 2000 | 2 000 | — | 1000 | — | — | — |
| 0050 | Naga Hex V2 | 16 000 | — | 1000 | — | — | — |
| 0053 | Naga Chroma | 16 000 | — | 1000 | — | — | — |
| 0054 | DeathAdder 3500 | 3 500 | — | 1000 | — | — | — |
| 0059 | Lancehead 2017 (wired) | 16 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 005A | Lancehead 2017 (receiver) | 16 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 005B | Abyssus V2 | 5 000 | — | 1000 | — | — | — |
| 005C | DeathAdder Elite | 16 000 | — | 1000 | effect and brightness | — | — |
| 005E | Abyssus 2000 | 2 000 | — | 1000 | — | — | — |
| 005F | DeathAdder 2000 | 2 000 | — | 1000 | — | — | — |
| 0060 | Lancehead Tournament Edition | 16 000 | yes | 1000 | effect with readback and brightness | — | — |
| 0062 | Atheris | 7 200 | yes | 1000 | — | status, sleep, threshold | — |
| 0064 | Basilisk | 16 000 | yes | 1000 | effect with readback and brightness | — | — |
| 0065 | Basilisk Essential | 6 400 | yes | 1000 | effect and brightness | — | — |
| 0067 | Naga Trinity | 16 000 | yes | 1000 | — | — | — |
| 006A | Abyssus Elite D.Va Edition | 7 200 | — | 1000 | effect and brightness | — | — |
| 006B | Abyssus Essential | 7 200 | — | 1000 | effect and brightness | — | — |
| 006C | Mamba Elite | 16 000 | yes | 1000 | effect and brightness | — | — |
| 006E | DeathAdder Essential | 6 400 | — | 1000 | effect and brightness | — | — |
| 006F | Lancehead 2019 (receiver) | 16 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |

| 0070 | Lancehead 2019 (wired) | 16 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 0071 | DeathAdder Essential White Edition | 6 400 | — | 1000 | effect and brightness | — | — |
| 0072 | Mamba 2018 (receiver) | 16 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 0073 | Mamba 2018 (wired) | 16 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 0077 | Pro Click | 16 000 | yes | 1000 | — | status, sleep, threshold | — |
| 0078 | Viper | 16 000 | yes | 1000 | effect and brightness | — | — |
| 007A | Viper Ultimate (wired) | 20 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 007B | Viper Ultimate (receiver) | 20 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 007C | DeathAdder V2 Pro (wired) | 20 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 007D | DeathAdder V2 Pro (receiver) | 20 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 0080 | Pro Click | 16 000 | yes | 1000 | — | status, sleep, threshold | — |
| 0083 | Basilisk X HyperSpeed | 16 000 | yes | 1000 | — | status, sleep, threshold | — |
| 0084 | DeathAdder V2 | 20 000 | yes | 1000 | effect and brightness | — | — |
| 0085 | Basilisk V2 | 20 000 | yes | 1000 | effect and brightness | — | — |
| 0086 | Basilisk Ultimate (wired) | 20 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 0088 | Basilisk Ultimate (receiver) | 20 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 008A | Viper Mini | 8 500 | yes | 1000 | effect and brightness | — | — |
| 008C | DeathAdder V2 Mini | 8 500 | yes | 1000 | effect and brightness | — | — |
| 008D | Naga Left Handed | 20 000 | yes | 1000 | effect and brightness | — | — |
| 008F | Naga Pro (wired) | 20 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 0090 | Naga Pro (receiver) | 20 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 0091 | Viper 8kHz | 20 000 | yes | 8000 | effect and brightness | — | — |
| 0094 | Orochi V2 | 18 000 | yes | 1000 | — | status, sleep, threshold | — |
| 0095 | Orochi V2 (Bluetooth) | 18 000 | yes | 1000 | — | status, sleep, threshold | — |
| 0096 | Naga X | 18 000 | yes | 1000 | effect and brightness | — | — |
| 0098 | DeathAdder Essential V2 | 6 400 | yes | 1000 | effect and brightness | — | — |
| 0099 | Basilisk V3 | 26 000 | yes | 1000 | effect and brightness | — | scroll wheel |
| 009A | Pro Click Mini | 12 000 | yes | 1000 | — | status, sleep, threshold | — |
| 009C | DeathAdder V2 X HyperSpeed | 14 000 | yes | 1000 | — | status, sleep, threshold | — |
| 009E | Viper Mini Signature Edition | 30 000 | yes | 1000 | — | status, sleep, threshold | — |
| 009F | Viper Mini Signature Edition | 30 000 | yes | 8000 | — | status, sleep, threshold | — |
| 00A1 | DeathAdder V2 Lite | 8 500 | yes | 1000 | effect and brightness | — | — |
| 00A3 | Cobra | 8 500 | yes | 1000 | effect and brightness | — | — |
| 00A5 | Viper V2 Pro | 30 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00A6 | Viper V2 Pro | 30 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00A7 | Naga Pro V2 (wired) | 30 000 | yes | 1000 | effect with readback and brightness | status, sleep, threshold | buttons |
| 00A8 | Naga Pro V2 (receiver) | 30 000 | yes | 1000 | effect with readback and brightness | status, sleep, threshold | buttons |
| 00AA | Basilisk V3 Pro (wired) | 30 000 | yes | 1000 | effect with readback and brightness | status, sleep, threshold | scroll wheel, buttons |
| 00AB | Basilisk V3 Pro (receiver) | 30 000 | yes | 1000 | effect with readback and brightness | status, sleep, threshold | scroll wheel, buttons |
| 00AF | Cobra Pro (wired) | 30 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 00B0 | Cobra Pro (receiver) | 30 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 00B2 | DeathAdder V3 | 30 000 | yes | 8000 | — | — | — |
| 00B3 | HyperPolling Wireless Dongle | 30 000 | yes | 8000 | — | status, sleep, threshold | — |
| 00B4 | Naga V2 HyperSpeed | 30 000 | yes | 1000 | — | status, sleep, threshold | buttons |
| 00B6 | DeathAdder V3 Pro | 30 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00B7 | DeathAdder V3 Pro | 30 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00B8 | Viper V3 HyperSpeed | 30 000 | yes | 1000 | — | status, sleep, threshold | buttons, lift-off |
| 00B9 | Basilisk V3 X HyperSpeed | 18 000 | yes | 1000 | effect with readback and brightness | status, sleep, threshold | buttons |
| 00BE | DeathAdder V4 Pro | 45 000 | yes | 8000 | — | status, sleep, threshold | — |
| 00BF | DeathAdder V4 Pro | 45 000 | yes | 8000 | — | status, sleep, threshold | — |
| 00C0 | Viper V3 Pro | 35 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00C1 | Viper V3 Pro | 35 000 | yes | 8000 | — | status, sleep, threshold | lift-off |
| 00C2 | DeathAdder V3 Pro | 30 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00C3 | DeathAdder V3 Pro | 30 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00C4 | DeathAdder V3 HyperSpeed | 26 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00C5 | DeathAdder V3 HyperSpeed | 26 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00C7 | Pro Click V2 Vertical Edition | 30 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 00C8 | Pro Click V2 Vertical Edition | 30 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |

| 00CB | Basilisk V3 35K | 35 000 | yes | 1000 | effect with readback and brightness | — | scroll wheel, buttons |
| 00CC | Basilisk V3 Pro 35K (wired) | 35 000 | yes | 1000 | effect and brightness | status, sleep, threshold | scroll wheel |
| 00CD | Basilisk V3 Pro 35K (receiver) | 35 000 | yes | 1000 | effect and brightness | status, sleep, threshold | scroll wheel |
| 00D0 | Pro Click V2 | 30 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 00D1 | Pro Click V2 | 30 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 00D3 | Basilisk Mobile | 18 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00D4 | Basilisk Mobile | 18 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00D6 | Basilisk V3 Pro 35K Phantom Green (wired) | 35 000 | yes | 1000 | effect and brightness | status, sleep, threshold | scroll wheel |
| 00D7 | Basilisk V3 Pro 35K Phantom Green (receiver) | 35 000 | yes | 1000 | effect and brightness | status, sleep, threshold | scroll wheel |
| 00DA | Cobra HyperSpeed (wired) | 26 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 00DB | Cobra HyperSpeed (receiver) | 26 000 | yes | 1000 | effect and brightness | status, sleep, threshold | — |
| 00DD | Boomslang 20th Anniversary Edition | 45 000 | yes | 8000 | — | status, sleep, threshold | — |
| 00DE | Viper V3 Pro SE (wired) | 35 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00DF | Viper V3 Pro SE (receiver) | 35 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00E0 | Orochi V2 (2026) | 18 000 | yes | 1000 | — | status, sleep, threshold | — |
| 00E5 | Viper V4 Pro (wired) | 50 000 | yes | 8000 | — | status, sleep, threshold | — |
| 00E6 | Viper V4 Pro (receiver) | 50 000 | yes | 8000 | — | status, sleep, threshold | — |
| 00E7 | Naga Pro V3 (wired) | 50 000 | yes | 1000 | effect with readback and brightness | status, sleep | — |
| 00E8 | Naga Pro V3 (receiver) | 50 000 | yes | 1000 | effect with readback and brightness | status, sleep | buttons |
| 00EA | Basilisk V4 HyperSpeed (receiver) | 32 000 | yes | 1000 | effect with readback and brightness | status, sleep, threshold | — |
| 00EB | Basilisk V4 HyperSpeed (wired) | 32 000 | yes | 1000 | effect with readback and brightness | status, sleep, threshold | — |
| 00EF | DeathAdder V4 Pro Carbon Fiber Edition (Wired) | 50 000 | yes | 8000 | — | status, sleep, threshold | — |
| 00F0 | DeathAdder V4 Pro Carbon Fiber Edition (Wireless) | 50 000 | yes | 8000 | — | status, sleep, threshold | — |
| B005 | Viper V4 HyperSpeed | 33 000 | yes | 8000 | — | status, sleep, threshold | — |
| B007 | DeathAdder V4 HyperSpeed | 33 000 | yes | 8000 | — | status, sleep, threshold | — |
| B00A | Basilisk V3 Pro 35K Xbox 25th Anniversary (Wired) | 35 000 | yes | 1000 | — | status, sleep, threshold | scroll wheel |
| B00B | Basilisk V3 Pro 35K Xbox 25th Anniversary (Wireless) | 35 000 | yes | 1000 | — | status, sleep, threshold | scroll wheel |

In the Power column, "status" is the battery percentage, and "threshold" is the level at which the mouse warns of depletion.

### Other devices

| PID | Model | Max Hz | Lighting | Battery | Game Mode |
|---|---|---:|---|---|---|
| 0068 | Firefly Hyperflux | — | effect and brightness | — | — |
| 007E | Mouse Dock Chroma | — | effect and brightness | — | — |
| 00A4 | Mouse Dock Pro | — | effect with readback and brightness | — | — |
| 00F1 | Mouse Dock V2 Pro | — | effect and brightness | — | — |
| 010D | BlackWidow Ultimate 2012 | — | — | — | yes |
| 010E | BlackWidow Stealth Edition | — | — | — | yes |
| 010F | Anansi | — | — | — | yes |
| 0118 | DeathStalker (Essential) | — | — | — | yes |
| 011A | BlackWidow Ultimate 2013 | — | — | — | yes |
| 011B | BlackWidow Stealth | — | — | — | yes |
| 011C | BlackWidow Tournament Edition 2014 | — | — | — | yes |
| 0202 | DeathStalker Expert | — | — | — | yes |
| 0203 | BlackWidow Chroma | — | — | — | yes |
| 0204 | DeathStalker Chroma | — | — | — | yes |
| 0209 | BlackWidow Chroma Tournament Edition | — | — | — | yes |
| 0211 | BlackWidow Overwatch | — | — | — | yes |
| 0214 | BlackWidow Ultimate 2016 | — | — | — | yes |
| 0216 | BlackWidow X Chroma | — | — | — | yes |
| 0217 | BlackWidow X Ultimate | — | — | — | yes |
| 021A | BlackWidow X Chroma Tournament Edition | — | — | — | yes |
| 021E | Ornata Chroma | — | effect and brightness | — | yes |
| 021F | Ornata | — | effect and brightness | — | yes |
| 0221 | BlackWidow Chroma V2 | — | — | — | yes |
| 0226 | Huntsman Elite | — | effect and brightness | — | yes |
| 0227 | Huntsman | — | effect and brightness | — | yes |
| 0228 | BlackWidow Elite | — | effect and brightness | — | yes |
| 022A | Cynosa Chroma | — | effect and brightness | — | yes |
| 022B | Tartarus V2 | — | effect and brightness | — | yes |
| 022C | Cynosa Chroma Pro | — | effect and brightness | — | yes |
| 0235 | BlackWidow Lite | — | effect and brightness | — | yes |
| 0237 | BlackWidow Essential | — | effect and brightness | — | yes |
| 023F | Cynosa Lite | — | effect and brightness | — | yes |
| 0241 | BlackWidow 2019 | — | effect and brightness | — | yes |
| 0243 | Huntsman Tournament Edition | — | effect and brightness | — | yes |
| 0244 | Tartarus Pro | — | effect with readback and brightness | — | — |
| 024E | BlackWidow V3 | — | effect and brightness | — | yes |
| 0257 | Huntsman Mini | — | effect with readback and brightness | — | yes |
| 0258 | BlackWidow V3 Mini (wired) | — | effect and brightness | yes | yes |
| 025A | BlackWidow V3 Pro (wired) | — | effect and brightness | yes | yes |
| 025C | BlackWidow V3 Pro (receiver) | — | effect and brightness | yes | yes |
| 025D | Ornata Chroma V2 | — | effect and brightness | — | yes |
| 025E | Cynosa Chroma V2 | — | effect and brightness | — | yes |
| 0266 | Huntsman V2 Analog | — | effect | — | yes |
| 0269 | Huntsman Mini (JP) | — | effect and brightness | — | yes |
| 026B | Huntsman V2 TKL | 8000 | effect and brightness | — | yes |
| 026C | Huntsman V2 | 8000 | effect and brightness | — | yes |
| 0271 | BlackWidow V3 Mini (receiver) | — | effect and brightness | yes | yes |
| 0282 | Huntsman Mini Analog | — | effect | — | yes |
| 0287 | BlackWidow V4 | 8000 | effect and brightness | — | yes |
| 028D | BlackWidow V4 Pro | 8000 | effect and brightness | — | yes |

| 028F | Ornata V3 | — | effect and brightness | — | yes |
| 0290 | DeathStalker V2 Pro (receiver) | — | effect and brightness | yes | yes |
| 0292 | DeathStalker V2 Pro (wired) | — | effect and brightness | yes | yes |
| 0293 | BlackWidow V4 X | — | effect and brightness | — | yes |
| 0294 | Ornata V3 X | — | effect and brightness | — | yes |
| 0295 | DeathStalker V2 | — | effect and brightness | — | yes |
| 0296 | DeathStalker V2 Pro TKL (receiver) | — | effect and brightness | yes | yes |
| 0298 | DeathStalker V2 Pro TKL (wired) | — | effect and brightness | yes | yes |
| 02A1 | Ornata V3 Rev2 | — | effect and brightness | — | yes |
| 02A2 | Ornata V3 X Rev2 | — | effect and brightness | — | yes |
| 02A3 | Ornata V3 TKL | — | effect and brightness | — | yes |
| 02A5 | BlackWidow V4 75% (wired) | 8000 | effect and brightness | — | yes |
| 02A6 | Huntsman V3 Pro | — | effect | — | yes |
| 02A7 | Huntsman V3 Pro TKL White | — | effect and brightness | — | yes |
| 02B0 | Huntsman V3 Pro Mini | — | effect | — | yes |
| 02B9 | BlackWidow V4 Mini Hyperspeed | — | effect and brightness | yes | yes |
| 02BA | BlackWidow V4 Mini Hyperspeed | — | effect and brightness | yes | yes |
| 02CC | BlackWidow V4 Low Profile HyperSpeed (Wired) | 1000 | — | — | yes |
| 02CD | Joro | — | effect and brightness | yes | yes |
| 02CF | Huntsman V3 Pro 8KHz | 8000 | effect | — | yes |
| 02D1 | Huntsman V3 Pro Mini 8KHz | 8000 | — | — | — |
| 02D2 | BlackWidow V4 Low Profile TKL (receiver) | 1000 | effect and brightness | yes | yes |
| 02D4 | BlackWidow V4 Low Profile TKL (wired) | 1000 | effect and brightness | yes | yes |
| 02D5 | BlackWidow V4 TKL (receiver) | 1000 | effect and brightness | yes | yes |
| 02D7 | BlackWidow V4 TKL (wired) | 1000 | effect and brightness | yes | yes |
| 02D8 | Huntsman Signature Edition | 8000 | — | — | — |
| 02E3 | Reclusa X Mini 65% | 1000 | effect and brightness | — | yes |
| 02E5 | Huntsman V3 TKL 8KHz | 8000 | — | — | — |
| 02E6 | Huntsman V3 Pro Low-Profile TKL 8KHz | 8000 | — | — | — |
| 02EA | Huntsman V3 HE Magnetic TKL 8KHz | 8000 | effect | — | yes |
| 02EB | Tartarus V2 Pro | 8000 | — | — | — |
| 02F0 | BlackWidow V4 75% Xbox 25th Anniversary | 8000 | — | — | — |
| 02F4 | Reclusa Mini 65% (Wired) | 8000 | — | yes | — |
| 02F5 | Reclusa Mini 65% (Wireless) | 1000 | — | yes | — |
| 0517 | Nommo Chroma | — | effect and brightness | — | — |
| 0518 | Nommo Pro | — | effect and brightness | — | — |
| 0A24 | BlackWidow V3 TKL | — | effect and brightness | — | yes |
| 0C01 | Goliathus | — | effect and brightness | — | — |
| 0C02 | Goliathus Extended | — | effect and brightness | — | — |
| 0C04 | Firefly V2 | — | effect and brightness | — | — |
| 0C05 | Strider Chroma | — | effect and brightness | — | — |
| 0C06 | Goliathus Chroma 3XL | — | effect and brightness | — | — |
| 0C08 | Firefly V2 Pro | — | effect and brightness | — | — |
| 0F08 | Base Station Chroma | — | effect and brightness | — | — |
| 0F09 | Chroma HDK | — | effect and brightness | — | — |
| 0F0D | Laptop Stand Chroma | — | effect and brightness | — | — |
| 0F12 | Raptor 27 | — | effect and brightness | — | — |
| 0F13 | Lian Li O11 Dynamic | — | effect and brightness | — | — |
| 0F17 | Tomahawk ATX | — | effect and brightness | — | — |
| 0F19 | Kraken Kitty Edition | — | effect and brightness | — | — |
| 0F1A | Core X | — | effect and brightness | — | — |
| 0F1D | Mouse Bungee V3 Chroma | — | effect and brightness | — | — |
| 0F1F | Chroma Addressable RGB Controller | — | effect and brightness | — | — |
| 0F20 | Base Station V2 Chroma | — | effect and brightness | — | — |
| 0F26 | Charging Pad Chroma | — | effect and brightness | — | — |
| 0F28 | Raptor 27 (165 Hz) | — | effect and brightness | — | — |
| 0F2B | Laptop Stand Chroma V2 | — | effect and brightness | — | — |

## Sensitivity and polling rate

Set the X and Y axes separately, from 100 DPI in 50 DPI increments. When the mouse has a DPI stage table, the panel displays all its positions and the active selection. Saving preserves the number of stages and their IDs. Changing the active stage also sets the current sensitivity immediately. We do not edit tables with unknown data. The panel then shows only the current sensitivity. Basilisk V3 Pro and V4 HyperSpeed require a set of five stages.

Mice number the stages from 0 or from 1. When the rows start from 0, the active stage still counts from 1. The panel handles both, so it shows the correct stage after OpenRazer has written the table.

UnSynapsed describes the tables of 0064, 0067, 006C, 0072, 0073, 0084, 0085, 0086, 0088, 008D and 0098 based on Razer's configurator. No other source confirms them. If the mouse does not answer, the panel shows only the current sensitivity, as before.

DeathAdder V3 Pro has a limit of [30,000 DPI from Razer specifications](https://mysupport.razer.com/app/answers/detail/a_id/20273). We limit Basilisk V4 HyperSpeed to 32,000 DPI because higher values [have not been checked on the vertical axis](https://github.com/gh123man/OpenSnek/blob/main/docs/research/BASILISK_V4_HYPERSPEED_USB.md).

## Lighting

The effect applies to all device zones simultaneously. The list contains only effects that the sources assign to the given model. If the panel does not know the effect, or if it is two-colored or different in individual zones, it appears as **Other, from device** and remains unchanged until you select another.

Most devices accept the effect but cannot read it. The panel indicates this and shows the last written value. Such a write cannot be confirmed by a read. Effect readback is documented for 0060, 0064, 00A4, 00A7, 00A8, 00AA, 00AB, 00B9, 00CB, 00E7, 00E8, 00EA, 00EB, 0244, and 0257.

- Huntsman V3 Pro TKL, V3 Pro 8KHz, and V3 HE (02A7, 02CF, 02EA) save the light in the active profile, so we first ask for its number.
- Mouse Dock Pro (00A4) responds only to the FF transaction.
- Charging Pad Chroma (0F26) returns to its own effects from the software control mode before writing.
- Brightness is not available where the sources read it with a different command than writing: 0266, 0282, 02A6, 02B0, 02CF, 02EA.
- Older keyboards, Blade, Core, and Chroma Mug Holder use a different effect format. The sources do not state whether it is saved in memory, so we do not send it.

## Additional mouse buttons

| Model and PID | Buttons | Write Location |
|---|---|---|
| Basilisk V3 Pro 00AA, 00AB | Scroll wheel click, both side buttons, DPI paddle, scroll wheel tilt, DPI button | Active profile |
| Basilisk V3 X HyperSpeed 00B9 | Scroll wheel click, both side buttons, Hypershift, DPI button | Memory 1 |
| Basilisk V3 35K 00CB | DPI paddle | Memory 1 |
| Naga V2 Pro 00A7, 00A8 | Rear side, tilt left, button 1 on the 12-button plate and buttons 4 and 6 on the 6-button plate | Profile 1 |
| Naga V3 Pro 00E8 | Scroll wheel click, both side buttons, tilts and all buttons on the 6- and 12-button plates | Profile 1 |

You can assign a mouse function or one of the 104 keys, including F13–F24, along with Ctrl, Shift, Alt, Win, or AltGr. For example, Ctrl+C is the C key with Ctrl selected. **Factory** restores factory bytes if we know them.

Macros and unknown functions cannot be overwritten. The left and right buttons, profile switch, and Hypershift layer remain unchanged. The panel does not know which Naga side plate is installed, so it shows buttons for both. When the Naga mouse has an active profile different from the first, the buttons are hidden. On the Naga V3 Pro, we skip slot 6A because it stopped responding after several attempts.

## Basilisk V3 Pro mouse memory

The mouse supports up to five profiles over USB (00AA) and via its receiver (00AB). The panel saves sensitivity, buttons, scroll wheel, and lighting in the active profile. The profile switch appears when you do not have unsaved changes. Numbers may not be consecutive, for example 1 and 3. Selecting an empty slot results in a message, and the mouse remains on the current profile. We do not create or delete profiles.

## Settings we do not write

- Stored actuation and Rapid Trigger profiles. On supported Huntsman models we change the working profile only.
- Sensor asymmetry, and the lift-off distance outside 00B8 and 00C1.
- The number of DPI stages.
- Receiver pairing, factory settings, and firmware.

Headset audio, matrix colors and per-key actuation depend on the model. See [coverage by USB variant](razer-coverage.md).

## How the connection works

The app selects the HID collection exactly for this USB instance. If more than one matches, nothing is sent. The collection selection follows the [OpenRGB 1.1 detectors](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/RazerController/RazerControllerDetect.cpp). The game mode for keyboards with such a detector uses the same collection as their lighting. For other models, OpenRazer specifies only the interface number, so that interface must expose a single collection.

Feature Report 0 has 90 bytes: status, transaction number, length, class, command, up to 80 bytes of data, and a checksum. The most significant bit of the command marks a read.

| Setting | Class | Read | Write | Data |
|---|---|---|---|---|
| Sensitivity | 04 | 85 | 05 | Memory, X, Y, two zeros |
| DPI stages | 04 | 86 | 06 | Memory, active stage, count, five entries of 7 bytes. The mice listed above, 00DD, 00EF, 00F0, B005, B007, B00A and B00B receive only the used entries, numbered from 0 |
| Standard Polling | 00 | 85 | 05 | 1000 Hz divisor |
| Extended Polling | 00 | C0 | 40 | Memory 00 or 01, 8000 Hz divisor |
| Receiver Polling 00EA | 00 | 8E | 0E | 01, 1000 Hz divisor |
| Game Mode | 03 | 80 | 00 | Memory, LED 08, status |
| Effect | 0F | 82 | 02 | Memory, LED, effect, parameters |
| Brightness | 0F | 84 | 04 | Memory, LED, 0–255 |
| Scroll wheel mode, acceleration, automation | 02 | 94, 96, 97 | 14, 16, 17 | Memory, status |
| Button | 02 | 8C | 0C | Memory, button, layer 00, 7 bytes |
| List and number of profiles | 05 | 81, 80 | — | Capacity, occupied numbers |
| Active profile | 05 | 84 | 04 | Number 1–5 |
| Battery | 07 | 80 | — | 0–255 |
| Sleep | 07 | 83 | 03 | Seconds, 60–900 |
| Battery threshold | 07 | 81 | 01 | 0–255 |

Transaction numbers depend on the model and command. See the [model table](../integrations/razer/src/settings/protocol/models.rs) and the [lighting table](../integrations/razer/src/settings/protocol/lighting/models.rs).

Before writing, RazeNGine reads the full device state and stops if the profile button or another app has changed it. After each write it verifies the value by reading it back when supported. A mismatch stops the sequence without retrying the write.

## Sources

- OpenRazer: [mice](https://github.com/openrazer/openrazer/blob/master/driver/razermouse_driver.c), [keyboards](https://github.com/openrazer/openrazer/blob/master/driver/razerkbd_driver.c), [accessories](https://github.com/openrazer/openrazer/blob/master/driver/razeraccessory_driver.c), [command formats](https://github.com/openrazer/openrazer/blob/master/driver/razerchromacommon.c), [model ranges](https://github.com/openrazer/openrazer/tree/master/daemon/openrazer_daemon/hardware). We use only protocol facts, no code.
- OpenSnek: [Basilisk V4 HyperSpeed](https://github.com/gh123man/OpenSnek/blob/main/docs/research/BASILISK_V4_HYPERSPEED_USB.md) and [USB protocol](https://github.com/gh123man/OpenSnek/blob/main/docs/protocol/USB_PROTOCOL.md), including effect reading, scroll wheel, buttons, profiles, and Naga V3 Pro.
- [UnSynapsed](https://github.com/remesis/UnSynapsed) (MIT, commit `c953bd0`): settings of the newest mice and keyboards and the DPI stages of older mice. For the models we already supported, its highest DPI, battery and current sensitivity commands match our tables.
- [Basilisk V3 Pro measurements in Windows](https://github.com/kev-landry/basilisk-configurator/blob/main/docs/protocol.md).
- [F13–F24 test on Naga V3 Pro](https://github.com/A1mAssist/OpenSynapse/issues/55) and [USB HID key table](https://usb.org/sites/default/files/hut1_3_0.pdf#page=92).

## Verification

[Tests](../integrations/razer/src/settings/protocol/tests.rs) communicate with a virtual device. The suite checks the 280 input and onboard tables, then exercises each available control on simulated input devices. Audio fixtures cover individual protocols and malformed packets. Separate cases check exact bytes, interruption after false confirmation, simultaneous change, macro protection, and empty profiles. We have not tested these settings on physical hardware.
