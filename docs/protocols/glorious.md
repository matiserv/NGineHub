# Glorious mice

[AimNGine](../review-aim.md) reads and writes the settings of the wired Model O, O- and D. For wireless models it shows only the battery level. The code is in [glorious.rs](../../integrations/aim/src/protocols/glorious.rs).

We did not test it on a physical mouse.

## Wired mice

These mice use a SinoWealth controller and keep their settings in one block, which can only be written as a whole. The app talks to the collection on usage page `FF00`.

Queries are Feature report `05` with six bytes: `05 command 00 00 00 00`.

| Command | Meaning |
| --- | --- |
| `01` | firmware version, four characters |
| `11` | settings block of the active profile |

The block arrives in Feature report `04` or `06`, depending on the mouse. The full report has 520 bytes. Windows returns all of it without saying where the block ends. Both supported mice have a block of 131 bytes.

| Offset | Content |
| --- | --- |
| 1 | command, `11` |
| 3 | zero when read, block length minus eight when written |
| 9 | sensor |
| 10 | low half: polling rate, `1` = 125 Hz, `2` = 250, `3` = 500, `4` = 1000. Bit 7: separate X and Y |
| 11 | low half: number of enabled stages, high half: active stage from 1 |
| 12 | disabled stages, one bit each |
| 13–20 | eight DPI stages in steps of 100 |

| Sensor | Highest DPI | Stage value |
| --- | ---: | --- |
| `06` | 12,000 | DPI / 100 − 1 |
| `08` | 7,200 | DPI / 100 |
| `0E` | 10,200 | DPI / 100 − 1 |
| `0F` | 16,000 | DPI / 100 |

The app checks the firmware version before every read and write. It accepts only `V103` on Model O and O- (`258A:0036`) and `V102` on Model D (`258A:0033`), because other versions can place the fields differently. Lighting and button bytes go back unchanged. After a write the mouse returns an incomplete block for a moment, so the app reads it again until it matches.

With separate X and Y axes a stage takes two bytes. The panel then hides the stages and leaves them unchanged.

The Model O Eternal (`3794:A000`) uses a different protocol. Firmware `1009` with the PMW3360 sensor supports verified reads and edits of DPI levels and polling rate. See [the revision checks](../coverage-extra.md).

## Wireless mice

The mouse and its receiver answer the same battery query on interface 2. It is an unnumbered 64-byte Feature report. In the table, byte 0 is the zero that HID places before such a report.

| Direction | Bytes |
| --- | --- |
| Query | 3–6: `02 02 00 83` |
| Reply | 1: status, 6: `83`, 7: charging, 8: percent |

Status `A1` means a valid reply. `A0` and `A4` mean that the mouse is asleep. The app sends nothing else to these mice.

## What the integration does not send

The mouse also has commands for switching profiles and entering the firmware update mode. The code has no way to send them.

## Sources

We wrote the implementation independently from the facts described in these projects.

- [PeriHub](https://github.com/hex-dump/perihub) (MIT, commit `acb5933`): wired mice, with reports from their owners.
- [Lumen](https://github.com/rahmidaniel/Lumen) (MIT, commit `f021bb2`): battery of wireless mice.

Run `cargo test --locked -p aim --lib glorious`.
