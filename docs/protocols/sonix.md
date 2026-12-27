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
| Fn Keys | `16` | `26` | 512 |
| Actuation Point and Rapid Trigger | `17` | `27` | 1024 |

`90` selects a profile, and `0F` with argument `FF` restores factory settings.

Before writing, the integration compares the active profile from the info block with the one on the page. If they differ, it writes nothing. Otherwise it reads the block, changes the selected bytes, and sends the whole thing. Unknown bytes remain unchanged. At the end, it reads the block again and compares the values. Unchanged blocks are not written.

## What the integration does not send

Codes `80`–`88` and `4F` are used for firmware updates and changing the serial number. The code does not have a way to send them.

## Persistence

The protocol has no separate commit command. The manufacturer's configurator reads all blocks from the keyboard after connection, from which we infer that the write is persistent. This needs further confirmation by disconnecting the keyboard after writing.
