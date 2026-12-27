# Logitech legacy USB and ASTRO coverage

## Change since 475e3c5

The previous Windows list had 25 detection-only Logitech names. Of these names, 20 gain at least one device function on the USB variants below. G400s and the G19 display need an existing WinUSB interface. G19 lighting and G-keys use HID independently. G5 support is limited to C041. The old combined G11/G15 entry is now G11. G15 LCD and G15 v2 have separate USB entries. G9x MW3 is also distinguished from G9x.

**Verification used simulated reports only.** No newly covered variant was tested physically. The tests exercise decoding, permitted requests, model selection, range checks and packet boundaries. Physical interface discovery, timeouts, firmware persistence and the interaction between original firmware shortcuts and macro assignments still need hardware verification.

## Mice

All IDs use Logitech VID `046D`. The app can select verified profiles on the wired five-slot mice. Changing stored assignments, DPI stages or lighting would require erasing and rewriting flash pages, including the directory. An interrupted write could lose profiles, so no page programming or macro programming is offered.

| Model and connection | Live DPI | Polling | Profile read |
| --- | --- | --- | --- |
| G5 `C041`, cable | Read 400, 800, 1600 or 2000 if reported | Read | None |
| G5 `C049`, G3 `C042/C051` and G100s `C247` | Detection only, no verified configuration registers | — | — |
| G9 `C048`, cable | Read short register, 200-DPI table | Read | Up to five G9 layouts |
| G9x `C066`, MW3 `C249`, cable | Read two different DPI tables | Read | Up to five G500 layouts |
| G500 `C068`, cable | Read | Read | One G500 layout |
| G500s `C24E`, cable | Read and set equal axes, 50–8200 by 50 | Read | One G500 layout |
| G700 `C06B`, cable | Read | Read | Up to five G700 layouts |
| G700s `C07C`, cable | Read and set equal axes, 50–8200 by 50 | Read | Up to five G700 layouts |
| G700 or G700s receiver `C531` | Read if reported | Read if reported | No profile access |
| G400 `C245`, cable | Read and set 400, 800, 1800, 3600. The special frozen setting stays locked | Read and set 125, 250, 500, 1000 Hz | None |
| G400s `C24C`, existing WinUSB interface 1 | Write-only 400, 800, 1800, 3600. The mouse handles its own DPI buttons after a change | — | None |

HID++ 1.0 uses the short and long FF00 collections on interface 1, direct index 0. Directory and data reads are bounded to 512-byte pages with a CRC check, valid page numbers and zero offsets. The panel lists DPI stages and polling rate, marks the active profile with a dot and decodes its known button assignments. HID usage codes identify keyboard and media bindings. Profile names and macro pages stay private. The two writable DPI models check the old value and read back register 63 after a RAM update. A different DPI stage, profile or reconnect can undo the change. G9 and G9x conversions vary between sources. Confirm those values and the 23.53-step tables against the actual mouse.

G9, both G9x variants and wired G700/G700s can change the active index in register 0F. The directory must have at least two consecutive valid entries, an identifiable active slot and valid checksums on every listed page. The driver rereads those conditions before switching, then checks the result. Factory and EEPROM modes remain untouched.

G700 and G700s report a battery range and charging state in register 07, without a measured percentage. On C531, the receiver pairing register must identify WPID 1023 or 102A before the app asks slot one about charge, DPI or polling. A missing register omits the corresponding row. No commands change the pairing. See the [Solaar receiver description](https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/receiver.py), [model IDs](https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/descriptors.py) and [battery format](https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/hidpp10.py).

The G400 driver requires HID feature reports 20 and 8E. The G400s uses an entirely separate vendor control transfer. Ordinary Windows HID installations may only see its name. NGineHub does not install a USB driver, detach the default driver or send a G400 feature report to a G400s.

Sources include the [PeriHub protocol notes](https://github.com/hex-dump/perihub/blob/main/docs/protocols/logitech-hidpp10.md), [libratbag models](https://github.com/libratbag/libratbag/tree/master/data/devices), [register layouts](https://github.com/libratbag/libratbag/blob/master/src/hidpp10.c), [G400 configuration](https://github.com/rprichard/logitech-g400-config) and [G400s control transfer](https://tnsp.org/~ccr/files/g400s_hack.c).

## Keyboards and gamepads

| USB model | G-keys and M banks | Lighting | LCD |
| --- | --- | --- | --- |
| G13 `C21C` | G1–G22, M1–M3 | One live RGB zone and four mode LEDs | Optional clock |
| G11 `C225` | G1–G18, M1–M3 | Backlight 0–2 and four mode LEDs | None |
| G15 `C222` | G1–G18, M1–M3 | Backlight 0–2 and four mode LEDs | Brightness 0–2 and clock |
| G15 v2 `C227` | G1–G6, M1–M3 | Backlight 0–2 and four mode LEDs | Brightness 0–2 and clock |
| G510 `C22D`, USB audio variant `C22E` | G1–G18, M1–M3 | One live RGB zone and four mode LEDs | Optional clock |
| G105 `C248` | G1–G6, M1–M3 | Four mode LEDs | None |
| G710+ `C24D` | G1–G6, M1–M3 | Four mode LEDs and two white brightness settings, 0–4 | None |
| [G110](https://github.com/martynsmith/lg4l/blob/master/hid-g110.c) `C22B` | G1–G12, M1–M3 | Red/blue mix, 16 brightness values. Green has no emitter | None |
| [G19](https://github.com/martynsmith/lg4l/blob/master/hid-g19.c) `C229` | G1–G12, M1–M3 | One RGB zone, four mode LEDs | [ScreenNGine RGB565 output](screen-devices.md) with existing WinUSB |

G110 and G19 use input report 02 when the vendor collection already emits it. There is no forced initialization sequence. Firmware shortcuts can still fire. Lighting requires readable feature 07 for restoration. G110 leaves the shared startup/indicator report 03 alone. On G19 the lighting and mode indicators use the normal HID interface independently of the USB bulk endpoint for images.

Open **Tools → Screens** to set up a G13, G15, G510 or G19 display. A saved, enabled ScreenNGine layout takes priority over the local session clock. Disable **Use ScreenNGine** and select **Apply** to return to the clock on models that support it.

G-key assignments run in the full LogiNGine engine. No firmware macro recording, per-key RGB or onboard bank programming is performed. G105, G710+ and G510 suppress built-in shortcuts only after a readable mapping is captured for restoration. Other firmware may still emit F-keys alongside G-key actions. Mode LEDs map to M1, M2, M3 and MR. The shared RGB path snapshots and restores the current live color. It never writes the G510 power-on color.

The clock uses the existing 992-byte HID output report 3, when exposed, for six vertical pages of the 160 × 43 monochrome screen. It is an opt-in session feature. Turning it off clears the screen. The previous image is unavailable for readback. The app does not change drivers. Close G HUB, LGS and LCDMon before using these features.

Protocol sources include [Linux hid-lg-g15](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-lg-g15.c), [USB IDs](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-ids.h), [sidewinderd](https://github.com/tolga9009/sidewinderd/tree/master/src/vendor/logitech), [G710+ reports](https://github.com/Wattos/logitech-g710-linux-driver), [LCDHost GamePanel](https://github.com/linkdata/LCDHost/tree/master/plugins/LH_Lg160x43) and [G19LCD limitations](https://github.com/endlessmind/G19LCD).

## Headsets

| Model and path | Read | Set |
| --- | --- | --- |
| [G930](https://github.com/Sapd/HeadsetControl/blob/master/lib/devices/logitech_g930.hpp) `0A1F`, receiver | Battery estimate from three feature reads, no charging flag | Sidetone 0–128 |
| [ASTRO A20 X](https://github.com/Sapd/HeadsetControl/blob/master/lib/devices/logitech_astro_a20x.hpp) `0B2E`, USB | Battery and charging directly over Centurion interface 3 | None |
| ASTRO A20 X `0B35`, transmitter | Battery and charging through the Centurion bridge on interface 5 | None |
| [ASTRO A50 Gen 5](https://github.com/Sapd/HeadsetControl/blob/master/lib/devices/logitech_astro_a50.hpp) `0B1C`, USB dock | Battery, dock charging, volume and Game/Chat position | Volume 0–21 with readback, sidetone 0–6, gate 0–2, dock light, ten EQ bands |
| G35, G330, G430 | Detection only on the hardware path | No native controls |

The A50 hardware balance is a read-only source ranging from −100 for game to +100 for chat. The EQ sends a complete block at fixed 20–20000 Hz centers and Q = 1, with gain −6 to +6 dB in half-decibel steps. The other bands start flat. Write-only controls show estimated initial values, so changing one EQ band also replaces the remaining bands. The volume is checked before and after writing. A50 X, Bluetooth paths and other transmitter revisions do not inherit this dock protocol. System audio controls are independent of HID support.
