# Mice with Compx controllers

Zircon XIII uses this protocol in [GeneNGine](../review-genesis.md), and the same memory map is used by Dark Project, Lamzu, Pulsar, VXE, Zaopin, Endgame Gear WE ([AimNGine](../review-aim.md)), and Endorfy LIV Plus ([EndoNGine](../review-endorfy.md)) mice. The code is in [compx.rs](../../core/runtime/src/protocols/compx.rs).

The description was created based on the [zircon](https://github.com/Made47/zircon) (MIT) project, which its author tested on Zircon XIII. Command names are supplemented by [compx-mouse-tool](https://github.com/commitblyat/compx-mouse-tool). The Motion Sync and Ripple Control addresses and the Noctua table come from [PeriHub](https://github.com/hex-dump/perihub) (MIT) and [pulsar-mouse-linux](https://github.com/packerlschupfer/pulsar-mouse-linux) (MIT), and the VXE and Zaopin differences from [hrtz](https://github.com/azaek/hrtz) (facts only). We did not test it on a physical mouse.

## Recognition

Mice from many brands, including Pulsar, Lamzu, Redragon, and AJAZZ, use the same USB IDs. Therefore, the mouse must first provide a CID and MID pair matching the catalog. For unrelated devices, the integration checks only the connection and IDs without reading memory.

The app repeats this check before a write. If another model has taken over the receiver since the page was read, nothing is written.

The exception is mice with their own USB IDs whose CID and MID have not been described: Endgame Gear WE and Endorfy LIV Plus. They only receive commands from their description, namely `04`, `07`, and `08`.

## Frame

The frame has 17 bytes: `08 command 00 address(2) length data(10) checksum`. The checksum is `55` minus all preceding bytes. In the response, the third byte provides the status, and zero indicates success.

| Variant | Query | Response |
| --- | --- | --- |
| `Transport::Feature` | Feature report `08`, page `FF02` | Input report `09`, page `FF01` |
| `Transport::Output` | Output report `08`, page `FF02` | Input report `08`, same collection |

The app waits 8 ms before every frame, because receivers drop frames sent back to back.

Both use interface 1. When querying the battery itself, the interface can be arbitrary, and the report number identifies the collection.

| Command | Meaning |
| --- | --- |
| `01` | introduce: CID, MID, and connection type |
| `02` | start and end work with the app |
| `03` | is the mouse connected |
| `04` | battery: level in percent and charging status |
| `07`, `08` | memory write and read, up to 10 bytes |

## Memory

The pair is a value and its complement to `55`. The record is three bytes plus the checksum.

| Address | Content |
| --- | --- |
| `00` | polling rate, pair: `1` = 1000 Hz, `2` = 500, `4` = 250, `8` = 125, `10` = 2000, `20` = 4000, `40` = 8000 |
| `02`, `04` | number of DPI levels and active level counted from zero, pair |
| `0A` | lift-off distance in millimeters, pair |
| `0C`–`2B` | 8 DPI records |
| `2C`–`4B` | 8 color level records |
| `60`–`9F` | 16 button records |
| `A0`–`A6` | lighting: effect, RGB, speed, brightness, checksum |
| `A9`, `AD`, `AF` | debounce in ms, sleep in tens of seconds, angle snapping, pairs |
| `AB`, `B1` | Motion Sync, Ripple Control, pairs |
| from `100` | keys assigned to buttons, every 32 bytes |
| from `1B00` | Feinmann F01 Noctua DPI, 6 bytes per stage: X − 1, Y − 1, flags, checksum |

A write starts by reading memory. The app changes only selected fields and checks each by reading it back immediately. At the end, the entire description is compared. A field with an incorrect checksum does not appear in the panel and remains unchanged.

## Family differences

The `Layout` describes them, and the usual layout is `Layout::USUAL`.

| Family | Difference |
| --- | --- |
| Lamzu `25A7` | the mouse skips the sleep time, so we do not show it |
| Pulsar `3554` | sleep at address `B7`, max 180 × 10 s; the mouse skips the number of DPI levels and the active level |
| Pulsar CrazyLight `3710` | sleep at `AD` and `B7`; DPI every 10 to 10 000, and higher every 50 with marker `22`; lift-off `3` = 0.7 mm |
| Pulsar Feinmann F01 Noctua (MID `65`) | DPI in single steps up to 42,000 in the table at `1B00`; the sensor ignores the records at `0C`; lift-off `1`–`11` = 0.7–1.7 mm |
| VXE R1 | sleep at `AD` and `B7`; MID `7D` has DPI every 10 and lift-off `1`–`11` = 0.7–1.7 mm |
| Zaopin Z1 Pro Max, Z2 | sleep at a different address and in a different unit, so we do not show it |
| Endgame Gear WE | memory access in groups of 8 bytes, no handshake |
| Endorfy LIV Plus | no handshake, confirmed only DPI levels, polling rate, and debounce |

The connection type in response `01` determines the maximum Pulsar polling rate. `1` = 4000 Hz, `3` and `5` = 8000 Hz, `4` = 2000 Hz, others = 1000 Hz.

`CompxBattery` queries the mouse only for the battery and does not write anything. We use it where the memory layout has not been tested.

## Excluded commands

Codes `05`, `09`, `0D`, and `13` are for pairing, memory clearing, and firmware updates. The code does not have a way to send them. We also do not write macros or click sequences.

## Persistence

Settings are in the EEPROM memory at addresses that can be read again.
