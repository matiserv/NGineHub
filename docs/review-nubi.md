# NubiNGine on Windows

NubiNGine reads Nubi keyboard settings and saves them to onboard memory. Saved settings continue to work on another computer without NubiNGine. It also supports the AJAZZ AK820 and AK820 Pro, each with its own limits.

| Model | USB | Available settings |
| --- | --- | --- |
| NK68 Pro, ANSI and ISO | `05AC:024F`, `05AC:0256`, `0C45:80AF` | lighting, keys, Fn layer, Snap Tap, game mode locks |
| NK68 Pro via receiver | `0C45:FEFE` | same, plus battery status and an idle timeout |
| NK84, ANSI and ISO | `0C45:8009`, `0C45:800A` | like NK68 Pro |
| NK68 HE, NK84 HE, NK87 HE | `0C45:80C9`, `0C45:80D6`, `0C45:80D7` | like NK68 Pro plus polling rate, actuation point, Rapid Trigger, dead zones, and calibration |
| NK87 | `0C45:8016` | like NK68 Pro, but the light is only white |
| NK68 CNC | any USB ID with the Vial marker | lighting |
| AJAZZ AK820 Pro, cable | `0C45:8009`, `0C45:800A` | live per-key colors, shortcut locks, Fn, sleep, response, uploads to the 128 × 128 display and its clock |
| AJAZZ AK820 Pro, receiver | `0C45:FDFD` | battery |
| AJAZZ AK820, cable | `320F:505B` | polling rate, Fn, Windows lock, response and lighting, with readback |

The NK84 and the AK820 Pro share USB IDs. The product name tells them apart. See the [AJAZZ notes](v0.4.3.md#ajazz) for the limits of each connection.

The NK68 CNC and the AK820 Pro on its cable can join Shared RGB. Live colors go to RAM, and the previous effect returns when the hub releases control. For other models, we use only onboard effects until we can confirm that live output avoids persistent writes.

See the [catalog](../integrations/nubi/src/catalog.rs). Read the protocol notes for [SONiX](protocols/sonix.md) and [QMK](protocols/qmk.md).

## Limitations

- Tests use simulated keyboards. We have no results from physical units.
- NK68 CNC live colors follow the Vial implementation and require firmware with direct mode. They still need a hardware test.
- You can set the actuation point and Rapid Trigger for all keys or for a single key. Changing the global value overwrites the values of individual keys.
- When Snap Tap is on, you can choose whether the last pressed key, one chosen key or neither of them works while both are held.
- Macros, DKS, and Mod Tap remain in memory unchanged. You can change them in the manufacturer's configurator.
- The Fn key cannot be reassigned to avoid losing access to its layer.
- NK68 CNC does not have a USB ID in public sources. We recognize it by the name containing `NK68` and the Vial marker.
- We do not support NM1 and NM2 mice, the NH1 headset or the NMIC1 microphone. We could not find their USB IDs or protocol.

Run `cargo test --locked -p nubi --lib`.
