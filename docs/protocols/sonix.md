# Keyboards on the SONiX platform

[NubiNGine](../review-nubi.md) and some keyboards in [DarkNGine](../review-dark.md) use this protocol. The code is in [sonix.rs](../../core/runtime/src/protocols/sonix.rs).

The description was created from the public configurator scripts at [web.nubi.gg](https://web.nubi.gg) and [app.darkproject.eu](https://app.darkproject.eu). We did not test it on a physical keyboard.

## Detection

One USB ID can cover dozens of brands. The integration compares VID, PID, and the exact USB product name. Then, it opens collections from HID usage pages `FF68`, `FF80`, `FF60`, `FF00`, `FF01`, and `FF1B`. It uses the first one that correctly answers the device query.

## Packets

Reports are unnumbered. The first reply determines the length of 32 or 64 bytes.

| Byte | Query | Response |
| --- | --- | --- |
| 0 | `AA` | `55` |
| 1 | command | the same command |
| 2 | data byte count | data byte count |
| 3–4 | block offset, low byte first | the same position |
| 6 | `1` in the last block packet | |
| from 8 | data | data |

Every packet waits for a response. Keyboard notifications may arrive between the query and the response, so we check the first two bytes.

## Memory blocks

| Block | Read | Write | Size |
| --- | --- | --- | ---: |
| Info | `10` | | 48 |
| Settings | `11` | `21` | 56 |
| Keys | `12` | `22` | 512 |
| Lighting | `13` | `23` | 16 |
| Key colors | `14` | `24` | 512 |
| Fn Keys | `16` | `26` | 512 |
| Actuation Point and Rapid Trigger | `17` | `27` | 1024 |
| DKS table | `18` | `28` | 1024 |
| Macros | `15` | `25` | 400 and the contents |

`90` selects a profile, and `0F` with argument `FF` restores factory settings.

Before writing, the integration compares the active profile from the info block with the one on the page. If they differ, it writes nothing. Otherwise it reads the block, changes the selected bytes, and sends the whole thing. Unknown bytes remain unchanged. At the end, it reads the block again and compares the values. Unchanged blocks are not written.

Key colors use four bytes per key: its number, red, green and blue. The page shows them only with the per-key effect and only if every entry carries its own number or is empty. After a color change the lighting block is sent again, because the keyboard shows new colors only once the effect is selected.

## Key actions

A key action takes four bytes. Zeros mean the factory action.

| First byte | Function | Remaining bytes |
| --- | --- | --- |
| `06` | macro | number from 0, playback (0 once, 1 several times, 2 until pressed again), count |
| `08` | DKS | record in the DKS table |
| `09` | Mod-Tap | key when held, key when tapped, time in tens of ms |
| `0A` | Toggle | key |
| `0B` | Snap Tap | 3 last pressed, 1 first key, 2 second key, 4 neither, then both keys |

Both keys of a Snap Tap pair have the same action. The integration does not change `07`, `0C`, `0E` and `0F`.

A DKS record has 16 bytes. Bytes 0–3 are depths in tenths of a millimeter: start of the press, full press, start of the release and its end. Bytes 5, 7, 9 and 11 are the four keys. Bytes 12–15 belong to the four moments. Their lower four bits say which keys are tapped, and the upper four which are held until the next moment. A record without depths is free.

The macro block starts with 100 addresses of four bytes, low byte first. Zero means no macro. The contents start at byte 400: twice the number of steps in two bytes, two zeros and the steps. A step is a pause in ms (two bytes, low first), the key, and `B0` for a press or `30` for a release. The configurator allows 512 bytes for the contents. The addresses and the contents are one transfer, so only the last packet of the contents is marked as last. Addresses outside that range hide the macros.

Macros and the DKS table are written before the keys that refer to them. NubiNGine and SDK extensions do not read either of them and do not offer Mod-Tap or Toggle.

## What the integration does not send

Codes `80`–`88` and `4F` are used for firmware updates and changing the serial number. The code does not have a way to send them.

## Persistence

The protocol has no separate commit command. The manufacturer's configurator reads all blocks from the keyboard after connection, from which we infer that the write is persistent. This needs further confirmation by disconnecting the keyboard after writing.
