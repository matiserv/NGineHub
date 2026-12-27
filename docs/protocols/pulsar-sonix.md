# Pulsar mice with Sonix controllers

[AimNGine](../review-aim.md) uses this protocol for the wired Xlite, X2, X2H and X2A, the V3 series, Xlite V4, X3 and Feinmann F01. The code is in [sonix.rs](../../integrations/aim/src/protocols/sonix.rs). Do not confuse it with the [SONiX keyboard protocol](sonix.md).

We did not test it on a physical mouse. Owners of an X2A, an X3 and a Feinmann F01 confirmed the described bytes in the projects listed below.

## Frame

Both directions use one 64-byte Feature report without a number. The app sends a command and then reads the same report until the answer to that command appears.

| Byte | Content |
| --- | --- |
| 0 | zero in a query, status in a reply |
| 1–3 | category, register, part |
| 6 | profile, or the first data byte of a query without a profile |
| 7–61 | data |
| 62–63 | sum of bytes 0–61, low byte first |

Reads set the highest bit of the register. The stage table answers with a different third byte than the query, so the app does not compare it.

| Status | Meaning |
| --- | --- |
| `01` | done |
| `02` | the mouse is still working on it |
| `03` | the mouse does not know the command |
| `05` | the receiver has no link to the mouse |

A mouse that has just been connected loses queries for about a second. The app repeats an unanswered command with the same bytes. Every write sets a whole value, so a repeat changes nothing.

## Commands

| Field | Write | Data |
| --- | --- | --- |
| Active profile | `02 06 01` | number from 1 |
| Polling rate | `01 09 02` | `01` = 125 Hz, `02` = 250, `04` = 500, `08` = 1000, `10` = 2000, `20` = 4000, `40` = 8000 |
| Debounce | `04 03 03` | milliseconds |
| Angle snapping, Ripple Control, Motion Sync | `07 04 02`, `07 03 02`, `07 05 02` | 0 or 1 |
| Sleep | `08 05 03` | multiples of 30 seconds, up to 15 minutes |
| Lift-off distance | `07 02 03` | mode and value, see below |
| DPI stages | `05 04 21`, read `05 84 15` | active stage, count, five bytes per stage: number, X, Y |
| Stage color | `05 05 05` | stage number, RGB |
| Button | `04 01 06` | button, kind, two parameters |

Read-only queries return the firmware version (`01 87 04`), the paired mouse (`01 84 04`), the profile list (`02 82 10`), battery (`08 81 01`) and charging (`08 83 01`).

The first wired models store the lift-off distance as a position repeated in two bytes. Newer models use mode `02` and tenths of a millimeter. For X2 V3, X2A V3 and X2 V3 eS no one has read this field, so the panel hides it.

The mouse takes the DPI stages only as a whole table. The app reads the current one before a write and changes only the selected values, so a stage switched with the mouse button stays.

## Receivers

The 1K and 8K receivers (`5402`, `5403`) serve the whole V3 series. The app asks for the paired mouse and stops if the model is not in the catalog. The 8K receiver sends this answer under the header of the previous query, so the app always asks for the firmware version first.

The Feinmann F01 receiver (`5404`) confirms a write before it reaches the mouse. The app waits 300 ms after each write to it and then checks the value by reading it.

## What the integration does not send

The protocol has a command that restores factory settings. It clears more than the active profile, so the code has no way to send it. The same applies to pairing and firmware updates.

## Sources

We wrote the implementation independently from the facts described in these projects.

- [PeriHub](https://github.com/hex-dump/perihub) (MIT, commit `acb5933`): protocol description and reports from mouse owners.
- [pulsar-mouse-linux](https://github.com/packerlschupfer/pulsar-mouse-linux) (MIT, commit `7c7198d`).

Run `cargo test --locked -p aim --lib sonix`.
