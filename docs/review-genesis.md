# GeneNGine on Windows

GeneNGine can save onboard settings on selected Genesis mice and keyboards. The Thor 230 TKL uses temporary lighting frames. Support for headsets, microphones and some other models is limited to detection.

| Device | USB | Settings | Readback |
| --- | --- | --- | --- |
| Zircon XIII | `25A7:FA7B`, `25A7:FA7C` | 8 DPI levels with colors, polling rate, lift-off distance, debounce, angle snapping, sleep, lighting, buttons | yes |
| Xenon 770 | `258A:0027` | 6 DPI levels with colors, polling rate, lighting, buttons | yes |
| Zircon 500 | `248A:5B2E`, `248A:5B2F`, `331A:5024` | 8 DPI levels with colors, polling rate, lift-off distance, debounce, sleep, lighting, buttons | active level, number of levels, and battery only |
| Xenon 200 | `258A:1007` | lighting | yes |
| Thor 230 TKL | `331A:5020` | [temporary per-key lighting](#live-colors) in Static mode | no |
| Thor 300 RGB | `258A:0090` | lighting | no |
| Thor 303 TKL | `331A:500E` | lighting | no |
| Thor 404 TKL | `331A:501C`, `331A:501B` | lighting, game mode, and key locks | no |
| Zircon 500 G2, 660, 660 Pro | `331A:503C`, `331A:502D`, `331A:502E` | nothing, panel shows battery | battery only |
| Zircon 880 Pro 8K | `331A:5032`, `331A:503F` | nothing, panel shows battery | battery only |

The full list is in the [catalog](../integrations/genesis/src/catalog.rs). The Zircon XIII protocol is documented under [Compx](protocols/compx.md), and the rest are in [protocols/](../integrations/genesis/src/protocols/) modules.

If the device does not report settings, the app remembers the last local write in `%LOCALAPPDATA%\NGineHub\genesis`. The panel warns that these are not values from the device.

## Persistence

- Zircon XIII, Xenon 770, Thor 303 TKL, and Thor 404 TKL remember settings according to source authors.
- Xenon 200 and Thor 300 RGB: OpenRGB marks writes as automatic. Persistence after disconnection has not been tested.
- Zircon 500: the manual lists onboard memory, but persistence after disconnection is also unverified.

The panel warns about this for the last three.

## Live colors

Check the USB ID first. The **Thor 230 TKL** uses `331A:5020`. The **Thor 230 Lite** (`331A:501F`) is detected only.

1. If the keyboard is already in **Static** mode, leave it there. Otherwise, make a note of your current effect before selecting **Static** in the Genesis software. This replaces the effect stored on the keyboard.
2. Exit **OemDrv** completely. Open NGineHub and find the keyboard under **RGB Studio → 2D layout**. Show it on the map and check that the active profile includes it.
3. Choose an effect under **Effects** and select **Enable shared RGB**. The [live driver](../integrations/genesis/src/thor230.rs) sends temporary frames at about 9 Hz. It clears the live colors when it releases the keyboard. To restore an earlier stored effect, select it again in the Genesis software after closing NGineHub.

NGineHub does not change the stored mode or send persistent per-key reports. The [offline check](usb-razer-genesis.md#genesis-thor-230-tkl-331a5020) compared all 87 LED addresses with a public controller description. The test frames are synthetic. Physical lighting and timing still need hardware verification.

## Side effects of saving

- Thor 303 TKL accepts the effect only with the entire key table. Saving likely resets custom Genesis key assignments to factory defaults.
- Thor 404 TKL loses individual key colors and settings of other effects when saving lighting.
- Zircon 500 accepts all DPI levels at once, and combines the sleep timer and lights-off-while-moving setting.

The panel warns about each of these at the save button.

## Shared USB IDs

The IDs `25A7`, `248A`, `258A`, `30FA`, `0BDA`, `28F8`, and `35DE` do not belong to Genesis. The panel then shows the name from USB and the model with a question mark. Before reading and saving settings, the app checks:

| Mouse or Keyboard | Condition |
| --- | --- |
| Zircon XIII | CID `0E` and MID `02` |
| Zircon 500 | designation `M147` or `M137` and sensor `25` |
| Xenon 770 | firmware `3110` |
| Xenon 200 | report `04` has 154 bytes, and `08` has 9 |
| Thor 300 RGB | USB product name contains "Thor 300" |

Thor 300 RGB does not have a more reliable identifier. Under `258A:0090`, we also saw a keyboard from another brand with the general name "Mechanical Keyboard". If the real Thor 300 presents itself this way, the app will recognize it, but it will not connect to it. We need the USB product name from the owner.

## Detection only

| Model | Reason |
| --- | --- |
| Thor 210 RGB | source sends random bytes and does not know if the save is permanent |
| Thor 303 `331A:5018`, `331A:500D`, `331A:5019` | no one has checked if they have the Thor 303 TKL protocol |
| Thor 230 Lite, 300 without RGB, 404 `331A:5035`, 660 | no protocol description |
| Krypton 510, Xenon 220 G2, Zircon 660 Pro cable | no protocol description |
| Neon 764, Neon XV, Toron 706, HX88 | no protocol description |
| Radium 250, 350D, and 600 G2 | no protocol description |

We do not know models `331A:5001`, `5002`, `5008`, `550B`, and `5519`, so the panel displays their USB product name. The app does not detect Bluetooth or Mangan 300 gamepad connections.

## Sources

- [zircon](https://github.com/Made47/zircon) (MIT), Zircon XIII.
- [zircon500-linux-cli](https://github.com/cukierbezsoli/zircon500-linux-cli), tested by author with cable, and describes the related mouse [inphic-in9](https://github.com/fallenyang/inphic-in9) (MIT).
- [Genesis-Xenon770-linux](https://github.com/henick408/Genesis-Xenon770-linux) (MIT) and [libratbag](https://github.com/libratbag/libratbag) (MIT).
- [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), Xenon 200 and Thor 300 RGB. We only took the byte description.
- [mjolnir](https://github.com/baierjan/mjolnir) (MIT), Thor 300 RGB.
- [Genesis-Thor-303-TKL-Linux](https://github.com/DanFormerly/Genesis-Thor-303-TKL-Linux) (MIT), tested after disconnecting the keyboard. The table of keys originates from it.
- [thor-404-controller](https://github.com/rrivvi/thor-404-controller) (Unlicense), tested on `331A:501C`, and [404tkl-rust](https://github.com/Zenypher/404tkl-rust), which describes the same packets on `331A:501B`.
- [thor230-rgb](https://github.com/tparzonka/thor230-rgb), measurements of the Thor 230 live overlay and the distinction between volatile frames and flash writes.
- [Wireless-Device-Battery-Monitor](https://github.com/ferloom/Wireless-Device-Battery-Monitor) and [battery-hub](https://github.com/battery-hub/battery-hub), battery. Zircon 500 G2 and 660 Pro were not tested.

## Limitations

- Tests use simulated devices. We have no results from physical units.
- The Xenon 770 has a confirmed sensitivity pattern up to 6200 DPI. Higher values from the mouse appear as "Other" and remain unchanged until another is selected.
- We do not change the active level of the Xenon 770 because the manufacturer's software does not save it either.
- Macros, click sequences, and key shortcuts remain unchanged where they can be read. We do not create new ones.
- We do not change the keys of the Thor 404. Writing replaces the entire table, and the previous one cannot be read.
- The Thor 404 confirms `04 02` and `04 AB`. If it refuses one of them halfway, the app finishes the announced sequence and then reports the error. Nobody has described the replies to the other packets, so a refusal there stays unnoticed.
- No source describes a confirmation for the Thor 300 RGB and Thor 303 TKL, so the panel shows what the app sent.
- Tests check that the command list excludes pairing, memory clearing, factory resets and firmware updates.
- When the mouse is connected by cable, the app hides one receiver of the same model.

Run `cargo test --locked -p genesis --lib`.
