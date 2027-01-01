# MSI VERSA PRO WIRELESS and MOUSE DOCK PRO

NGineHub reads and changes the settings of the VERSA PRO WIRELESS mouse, `0DB0:1FC6`, and lights the mouse and its MOUSE DOCK PRO charger, `0DB0:1188`, without MSI Center. The protocol was recorded with USBPcap while MSI Center and Mystic Light changed one setting at a time. The mouse had firmware `0016` and the dock `0013`. No code was taken from MSI software.

## Reports

- Interface 1, usage `00FF:0001`, 64 bytes in both directions, no report ID. Requests go to endpoint `02`, replies come from `82` in about 2 ms.
- The dock uses the same frames on interface 2, usage `FF00:0001`.
- The mouse reports changes made with its own buttons on endpoint `85`, usage `FF0D:00B0`. The app does not need them.

| Byte | Meaning |
| --- | --- |
| 0–1 | `0D B0` |
| 2 | `01` read, `02` write |
| 3 | `00` mouse, `01` receiver |
| 4 | `00` |
| 5–6 | group and command |
| 7 | data length. Lighting commands put `20` for the mouse and `00` for the dock here, whatever the real length |
| 8… | data |

A reply repeats the header and the data. The mouse sometimes repeats its previous reply, so the app compares the group, the command and the data before accepting it.

A moving mouse replies in about 4 ms and a resting one in 13 ms. A resting mouse loses about one reply in seven when the next command follows at once, and none when commands start 20 ms apart. A mouse that is about to sleep took up to 0.7 s in the recording. The app keeps the 20 ms spacing and waits longer with each attempt.

The radio link of a resting mouse takes one command per 14 ms and drops the rest. We sent DPI changes without waiting for replies and read them back: 24 of 24 arrived when sent every 14 ms, 18 every 10 ms, 12 every 7 ms and 6 every 3 ms. The reply comes one slot later, so waiting for it is not needed to keep this pace.

## Commands

| Group and command | Data |
| --- | --- |
| `00 01` | firmware version |
| `00 02` | store the settings, no data. With data `03` and length `00` it stores the lights |
| `00 04` | profile, 1–3 |
| `00 05` | battery percent, then `01` on external power or `02` on battery |
| `00 06` | active DPI level, 1–5 |
| `00 07` | DPI of a level: level, X, Y. Each axis takes two bytes, high byte first, in steps of 100 DPI from 100 to 26,000 |
| `00 08` | button and its function |
| `00 09` | polling rate: 0 = 125 Hz, 1 = 250 Hz, 2 = 500 Hz, 3 = 1000 Hz |
| `00 0A` | prediction: 1 on, 2 off |
| `00 0B` | lift-off distance: 1 low, 2 high |
| `00 0C` | Motion Sync: 1 on, 2 off |
| `00 0D` | LED sleep: 1 on, 0 off |
| `00 0E` | SpeedShift. Gear I = 3, Gear II = 2, Gear III = 1 |
| `02 02` | detaches a macro from a button. MSI Center sends it before every button change |

The factory function of a button has the code of that button.

| Code | Button or function |
| --- | --- |
| `B0`, `B1`, `B2` | left, right and wheel click |
| `B3`, `B4` | back and forward |
| `B5`, `B6` | wheel tilt left and right |
| `B7` | DPI button on the underside |
| `B8` | silver button next to the left click, mute |
| `B9` | sniper button |
| `BA` | next LED effect |
| `BB`, `BC` | wheel up and down as buttons |

| Code | Function only |
| --- | --- |
| `04`–`65` | keyboard key, HID usage |
| `A0`–`A7` | left Ctrl, Shift, Alt, Win, then the right ones |
| `E8`, `E9` | wheel up and down |
| `EA`, `EB` | higher and lower DPI |
| `F0`–`F3` | play or pause, stop, previous, next |
| `F4`–`F6` | mute, volume down, volume up |
| `FF` | disabled |

The recorded polling rate matches the measured one. Reports arrived every 2 ms at 500 Hz and every 1 ms at 1000 Hz.

## Lights

`01 02` sets an effect on the whole mouse or dock at once. It lasts until power is lost. Mystic Light streams static colours this way about ten times a second. To keep an effect, Mystic Light sends `01 02`, the store command with data `03`, and `01 02` again.

| Data byte | Meaning |
| --- | --- |
| 0 | effect: `01` static, `02` breathing, `03` colour cycle, `05` wave, `06` radar, `08` dance, `0C` reaction to a click (mouse only), `FE` off |
| 1 | speed 1–3 |
| 2 | brightness 1–5 |
| 3 | direction. Wave: `01` right, `02` left, `04` down, `05` up. Radar: `01` counterclockwise, `02` clockwise, `08` alternating |
| 4 | wavelength 1–3 |
| 5 | `01` chosen colours, `02` rainbow |
| 6 | `00` |
| 7–12 | two RGB colours. Static, radar and reaction use only the first |

The mouse also has three zones. `01 03` selects a zone: `02` left side, `01` wheel and logo, `04` right side. `01 04` then sets it: effect, speed in units of 10 ms (two bytes, low first), brightness, direction, wavelength, colour mode, five zeros and a list of gradient stops. A stop is a position from 0 to 100 and an RGB colour. The mouse answers `01 04` with the effect number alone.

**Never read the lights of the mouse.** MSI Center does not do it. Each time we tried, the mouse stopped answering any command until it was woken up again. Without those reads it took every colour change. The app remembers the last effect it stored instead, and a test fails if the app ever asks the mouse for its lights.

The dock can be read, but its reply is damaged. It loses the green part of both colours: `0A 14 1E 28 32 3C` comes back as `0A 1E 1E 28 3C 00`. The app remembers the colours it stored there and marks other colours as not reported.

## Rules in the app

- Before a write the app checks that nothing changed in the meantime. After the write it stores the settings and reads them back.
- Any button can be changed, but at least one button other than the wheel must stay the left click. Otherwise nothing is sent.
- Live colours never use the store command. When the app stops lighting a device, it sends back the last stored effect.
- One colour on the whole mouse takes one command. Different zones take two commands each, so a full picture of three zones needs six slots, about 90 ms.
- While the picture moves, the app sends one command per 15 ms and does not wait for replies or repeat anything, because the next frame brings newer colours. Zones that differ by no more than 12 steps from their average move as one colour. Otherwise each frame updates the zone that is most out of date.
- When the picture stops, every zone gets its exact colour, with a reply and repeats. After about a second without any reply the mouse counts as asleep.
- Finding and opening the mouse takes about 350 ms, so the battery reading opens it before it takes its turn. Otherwise the lights would stop for half a second every minute.
- A still picture is repeated every 10 seconds, because a device that was asleep may return to its own effect.
- A battery level of 0 is treated as no reading.
- The low battery warning belongs to MSI Center, not to the mouse.

## Unknown

- The format of macros stored in the mouse. Macros in NGineHub work without it.
- Function `EC`. MSI Center shows it without a name, and the app shows it as "Other".
- How to store different effects for the three zones. Zones work with live colours.
- Whether the lights belong to a profile.

## Other MSI devices

We compared the recording with captures and drivers published by others. MSI uses at least three unrelated protocols, so a shared vendor ID says nothing about the commands.

| Frame | Devices | What agrees with our recording |
| --- | --- | --- |
| `0D B0` | VERSA PRO WIRELESS `1FC6`, STRIKE PRO WIRELESS `1620` | The same interface and battery command. [Another capture of the VERSA PRO](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4970) has the same frames. Its unexplained byte 8, `1A`, is the battery percent. [HaloBattery](https://github.com/HeyOkay/HaloBattery/issues/539) confirms the battery of the keyboard and the momentary zero. |
| `0F 20` | VERSA 300 ELITE WIRELESS `9E22`, CLUTCH GM31 LIGHTWEIGHT WIRELESS, receiver `0D3C` and cable `0D3B` | Nothing beyond the interface number. Byte 14 of the status holds the level and, in bit 7, charging. [Source](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/353). |
| `A0` | CLUTCH GM41 `0D4C`, `0D4B` | The mouse only sends a raw battery value while it moves. The published conversion rests on three readings between 53 and 57%, so the app does not use it. [Source](https://github.com/DARL0K/Wireless-Device-Battery-Monitor/pull/1). |

We found no public description of the settings of the first family. The STRIKE PRO shares its frame, but its settings were never recorded, so the app reads only its battery. The same goes for the second family.

VERSA 300 WIRELESS `CBE2` and FORGE GM340 `CAAA` have collections nobody has described yet. The app does not list them.
