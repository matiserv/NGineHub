# QMK keyboards

[qmk.rs](../../core/runtime/src/protocols/qmk.rs) supports Nubi NK68 CNC, Terra Nova, and Terra Nostra with Vial firmware, KD83A and KD87A BFG Edition with VIA firmware, and any other QMK keyboard with Vial or VIA. For the latter, we use the [QmkNgine](../review-via.md) integration.

Sources are [quantum/vialrgb.c](https://github.com/vial-kb/vial-qmk/blob/vial/quantum/vialrgb.c), [quantum/via.c](https://github.com/qmk/qmk_firmware/blob/master/quantum/via.c), and [VIA definitions](https://github.com/the-via/keyboards/tree/master/v3/darkproject). We have not tested operation on physical keyboards.

Communication uses HID usage page `FF60`, usage `61`, and 32-byte reports.

| Action | Vial | VIA |
| --- | --- | --- |
| Read | `08 41` | `08 03` and value number |
| Change | `07 41`, effect, speed, hue, saturation, brightness | `07 03`, value number, data |
| Persistent write | `09` | `09 03` |

In VIA, value 1 is brightness, 2 is effect, 3 is speed, and 4 is hue and saturation. Vial has an additional live control mode with number 1, so subsequent effects in VIA have a number one less.

Write `09` only occurs when the read shows the sent values. If the firmware does not accept them, the previous values are returned.

Without the `09` command, the change disappears after power disconnection. The integration does not send `0B`, which starts the bootloader, nor memory clearing commands. [port.rs](../../core/runtime/src/protocols/qmk/port.rs) has a list of allowed commands and key codes. It will not send anything else, even by mistake.

## Live colors

Frames go to RAM, so [live.rs](../../core/runtime/src/protocols/qmk/live.rs) never sends `09`.

| Step | Vial | VIA |
| --- | --- | --- |
| Check | `08 40` highest brightness, `08 42` effect list, which must contain 1 | none |
| LED layout | `08 43` number of LEDs, `08 44` and number: x, y, flags, row, column | the entire keyboard is one zone |
| LED key | `04 00`, row, column: code from the first layer | none |
| Capture | `08 41`, then `07 41 01 00` with speed, hue, saturation, and brightness of the keyboard | read values 1–4, then `07 03 02 01` |
| Frame | `07 42`, number of the first LED (2 bytes), number up to 9, then hue, saturation, and brightness of each LED | `07 03 04`, hue, saturation, then `07 03 01`, brightness |
| Release | `07 41` with the previous effect | previous values 2, 3, 4, and 1 |

- We only send LEDs that have changed color. After an error, the app transmits the next frame in full.
- An LED without a known key, for example Fn or under the case, takes the color from the nearest one.
- The keyboard outside the model list receives the color of each LED separately, in the firmware order.
- `08 44` in the source uses only the lower byte of the number, so we support at most 256 LEDs.
- Writing from the panel during animation temporarily restores the keyboard effect. Otherwise, `09` would persist animation mode.
- When the keyboard was in mode 1 during a program interruption, we release it in a constant color. Its own effect will return after disconnection.

The Vial keyboard has the marker `vial:f64c2b3c` in the USB serial number. Windows provides this without opening the device.

## Open questions models

Other devices can expose the same `FF60`, `61` collection. [presence.rs](../../core/runtime/src/protocols/qmk/presence.rs) searches for it in Windows descriptions without opening devices. Then [keymap.rs](../../core/runtime/src/protocols/qmk/keymap.rs) asks in this order and does not change anything else:

| Question | Correct Answer |
| --- | --- |
| `FE 00`, only with Vial marker | Vial protocol 0–6 (4 bytes) and non-zero layout number (8 bytes) |
| `FE 05`, only with Vial marker | second byte different from 1. While unlocking, the keyboard echoes the request without answering |
| `FE 01`, only with Vial marker | layout description size, from 1 byte to 32 KiB |
| `01` | `01`, VIA version from 9 to 13 (2 bytes), then zeros |

### Lighting

Vial first receives query `08 40`. If there is no VialRGB, and also in every VIA keyboard, the app probes for a brightness setting in the order shown below.

| VIA Version | Question | Order of features to probe |
| --- | --- | --- |
| from 11 | `08`, channel, number | RGB matrix `3`, case `2`, single-color matrix `5`, normal lighting `1` |
| to 10 | `08`, number | case from `80`, normal lighting from `09` |

Firmware without the requested feature echoes the request or returns `FF`. Therefore, the app asks twice with different padding. If different things arrive every time, it was only an echo.

- Effect numbers depend on compilation options. Only 0 (off) and 1 (solid color) are certain, so the rest have only numbers in the list.
- Up to version 10, the keyboard does not report that the lighting is off. It turns it off with 0% brightness.
- Speed is only in the matrices. In the case lighting, most effects have it in the number.

### Keys

| Action | Bytes |
| --- | --- |
| Layout description | `FE 02`, page (2 bytes, lower first): 32 bytes of the XZ archive |
| Layout variant | `02 02`: 4 bytes, higher first |
| Number of layers | `11` |
| Read layer | `12`, address (2 bytes), length up to 28 |
| Read key | `04`, layer, row, column |
| Change key | `05`, layer, row, column, code (2 bytes) |

`05` writes the key permanently. The app sends only the keys the user changed and immediately reads them. Layer codes depend on the Vial protocol:

| | Vial to 5 | Vial 6 |
| --- | --- | --- |
| Layer while holding | `5100` | `5220` |
| Enable or disable layer | `5300` | `5260` |
| Mouse buttons | `F4` | `D1` |

The bootloader, restart, and setting clearing codes are not on the list and the transport will not pass them.

Sources for this part are [via.c in QMK](https://github.com/qmk/qmk_firmware/blob/master/quantum/via.c), [vial.c and via.c in Vial](https://github.com/vial-kb/vial-qmk/tree/vial/quantum), [vial-gui](https://github.com/vial-kb/vial-gui) and [VIA application](https://github.com/the-via/app).
