# Logitech G device capabilities and LogiNGine support

This inventory dates from December 25, 2026. We checked the G29 on physical hardware. Information on other models comes from local G HUB 2026.8 files and the source code of OpenLogi, Solaar, libratbag, the Linux kernel and OpenRGB.

## Device families

| Family | Features | Support |
|---|---|---|
| Mice (G203–G903, G502, PRO, PRO X SUPERLIGHT, and others) | DPI, polling rate, lighting, battery, buttons, onboard memory profiles | Shared HID++, along with button actions and profile editing in formats 1–5 and 7 |
| Keyboards (G213–G915, PRO, PRO X TKL) | global and per-key lighting, G, M, and MR keys, brightness, polling rate, game mode | Shared HID++, along with per-key lighting, M1–M3 sets, Fn inversion with readback and a read-only game mode state; without MR or onboard memory profiles |
| Headsets G533, G535, G633/635, G733, G933/935, PRO X | sidetone, equalizer, battery, lighting | Shared HID++ |
| Headsets PRO X 2, PRO X 3, G522, G325 | battery, sidetone, sleep, equalizer | Separate "Centurion" protocol: battery, sidetone, and sleep; G325 also includes noise reduction and volume limiter; without equalizer |
| Speakers G560 | lighting | Shared HID++ |
| Steering Wheels G25, G27, DFGT, G29, G923 PS | 40–900° range, LEDs (G27, G29) | same commands as G29 |
| Steering Wheels G920, G923 Xbox | range, force via function 8123 | name and data from HID++, force remains in the Logitech driver |
| Steering Wheels PRO, RS50 | up to 2700° range, power, damping, filter | range via function 8138 |
| G602 | DPI and polling rate | Shared HID++; sensor numbers and sensitivity list are reported differently than other mice |
| G300, G600 | three onboard memory profiles: DPI, polling rate, color, buttons | proprietary HID reports, without HID++ |
| Legacy mice, GamePanel, G930, ASTRO A20 X and A50 Gen 5 | Varies by USB ID and interface | See [legacy protocols and limits](../../docs/logitech-coverage.md) |
| G19, G110 | G1–G12 and M banks, live RGB on G19, red/blue on G110 | G19 LCD via existing WinUSB, see [ScreenNGine display adapters](../../docs/screen-devices.md) |
| G3, G5 C049, G100s, G35, G330, G430 | various | Detection only on the hardware path |
| G435, joysticks, cameras | proprietary protocols | not included |

## Intentional limits

- LogiNGine only writes to onboard memory when you press the save button. For mouse profiles, it backs up the profile to disk, writes only changed sectors, reads them back and rolls back the write if the data differs.
- It does not save macros to the mouse memory. Existing macros remain unchanged.
- You cannot remove the left-click action.
- It does not update device firmware. Failed updates can permanently damage the device.
- It does not use functions marked as internal or hidden.
- It does not pair or switch wireless devices.
- The panel only marks settings as persistent when the evidence supports this. See [Onboard storage](#onboard-storage).

## Onboard storage

| Device | Saved on the device | Requires LogiNGine |
|---|---|---|
| Mouse with 8100 memory in format 1–5 | DPI, polling rate up to 1000 Hz, buttons, lighting, angle snapping, if the profile has it | shared LogiNGine effects, macros, and shortcuts |
| Mouse with format 7 and a saved profile | DPI, polling rate up to 8000 Hz for the connection in use, buttons, lighting | shared LogiNGine effects, macros, and shortcuts |
| Mouse with format 7 and no saved profile, or with format 6 | nothing, the panel only shows the profiles | DPI, polling rate |
| Lighting 8070 from version 2 and 8071, when zones report write support | one manufacturer effect with color, tempo, and brightness | shared key effects and colors |
| Brightness 8040 | if the device sets the write bit | otherwise |
| G300, G600 | entire profile | – |
| Headset sidetone, equalizer, and sleep time | unknown, so the panel indicates “until disconnected” | LogiNGine reapplies them on connection (HID++) |

On startup or a profile change, a mouse with 8100 memory overwrites effects set via 8070 or 8071 with lighting from the active profile. LogiNGine therefore saves lighting only in the profile for these mice.

Each function interprets the write byte differently and needs its own constant.

### Memory formats 6 and 7

Found in PRO X SUPERLIGHT 2, 2c and 2 DEX, PRO 2 LIGHTSPEED, G304 X and G305 X. Firmware from April 2025 changed format 6 to 7 in the first three PRO models. A sector always has 255 bytes, and numbers are little-endian.

| Offset | Content |
|---|---|
| 0, 1 | polling rate through the receiver and on the cable, 0–6: 125–8000 Hz |
| 2, 3 | default level and the level while the DPI button is held |
| 4 + 5n | five DPI levels: X, Y (2 bytes each), lift-off height 1–3. X equal to 0 or FFFF means an unused level |
| 37 | BHOP mode, only in format 7 |
| 44, 46 | sleep and power-off times |
| 48, 112 | up to 16 buttons and up to 12 buttons of the second layer |
| 160 | name, UTF-16, 48 bytes |
| 208, 230 | two lights and two idle lights, 11 bytes each |
| 253 | checksum |

The offsets agree in [PeriHub](https://github.com/hex-dump/perihub/blob/main/docs/protocols/logitech-onboard-profiles.md), [libratbag 1896](https://github.com/libratbag/libratbag/pull/1896), [hrtz](https://github.com/azaek/hrtz) and [ratslap-g305x](https://github.com/pablobc-mx/ratslap-g305x). [libratbag 1911](https://github.com/libratbag/libratbag/pull/1911) places the default level at byte 1, but [the profile an owner of a PRO X 2 DEX posted](https://github.com/libratbag/libratbag/issues/1572) starts with `04 03 00 00 40 06 40 06 02`, which only fits the table above. Owners of the PRO X SUPERLIGHT 2, 2 DEX, PRO 2 LIGHTSPEED and G305 X report working DPI, polling rate and button changes with these programs. LogiNGine itself was tested only with a simulated mouse.

- LogiNGine changes only the bytes of an edited field. BHOP, sleep times, and the lift-off height stay as they were. A changed level gets the same DPI on both axes.
- **A mouse without a saved profile list stays under app control.** In [libratbag 1896](https://github.com/libratbag/libratbag/pull/1896) such a mouse lost its button assignments after switching to onboard mode, until it was unplugged. LogiNGine checks the list before every switch and never writes the first one. Save a profile in G HUB once to unlock editing.
- Selecting a profile and ending a write use the short report `10`. The G305 X refuses the long one.
- The G305 X reports one sector, although it accepts writes to every profile. The limit therefore comes from the number of profiles.
- Format 6 is read-only, because fewer owners confirmed writes to it, and the G309 that also uses it was never checked.

| Function | Byte 12 | Meaning |
|---|---|---|
| 8070 fn3 | 0 | RAM only |
| 8070 fn3 | 1 | RAM and EEPROM |
| 8071 fn1 | 1 | RAM only |
| 8071 fn1 | 3 | RAM and EEPROM |

In 8310, the first byte 02 of the equalizer write command probably means memory, but no source confirms this. We send 00.

## HID++ 2.0 commands

The packet format is `[report, device, feature index, function<<4 | software ID, parameters…]`. Report `10` has 7 bytes, `11` has 20 bytes, `12` has 64 bytes. Multi-byte numbers are big-endian unless otherwise stated. Device `FF` refers to a wired device or the receiver itself. Devices behind the receiver use indices starting at 1.

| Function | Calls |
|---|---|
| 0000 | fn0 `[id]` → `[location, flags, version]`; fn1 `[0,0,x]` → `[version, minor version, x]` |
| 0001 | fn0 → `[number]`; fn1 `[i]` → `[id, flags, version]`; flags 20 internal, 40 hidden |
| 0003 | fn0 → `[modules, number×4, –, –, model 3×u16]`; fn1 `[i]` → `[type, 3 letters, number, revision, build u16]` |
| 0005 | fn0 → `[length]`; fn1 `[from]` → characters; fn2 → `[type]`: 0 keyboard, 3 mouse, 8 headsets, 10 steering wheel, 14 speakers |
| 1000 | fn0 → `[%, next %, status]` |
| 1001 | fn0 → `[mV u16, flags]`, bit 7 external power |
| 1004 | fn0 → `[levels, bit 1: percentage available]`; fn1 → `[%, level, status]` |
| 1F20 | fn0 → `[mV u16, flags]`: 01 discharges, 03 charges, 07 full; from version 2 fn1 → `[minutes to sleep]`, fn2 `[minutes]`, 0 never |
| 2201 | fn0 → `[sensors]`; fn1 `[s]` → `[s, list u16 to zero]`, value from E000 is step; fn2 `[s]` → `[s, dpi, default]`; fn3 `[s, dpi]` |
| 2202 | fn1 `[s]` → `[s, levels, bit 0: Y axis, bit 1: height]`; fn2 `[s, axis, page]`; fn5 `[s]` → `[s, X, defaultX, Y, defaultY, height]`; fn6 `[s, X, Y, height]` |
| 8060 | fn0 → `[mask]`, bit n represents n+1 ms; fn1 → `[ms]`; fn2 `[ms]` |
| 8061 | fn0 `[connection]` → `[mask u16]`, 0 cable, 1 receiver; fn1 → `[–, mask]`; fn2 `[connection]` → `[n]`; fn3 `[n]`; n 0–6: 125–8000 Hz |
| 8040 | fn0 → `[max u16, …]`, min u16 at offset 4; fn1 → `[u16]`; fn2 `[u16]` |
| 8070 | fn0 → `[zones]`; fn1 `[z]` → `[z, location u16, effects]`; fn2 `[z, e]` → `[z, e, effect u16, …]`; fn3 `[z, e, P0…P9, **0**]`; fn8 `[1, 1]` takes over lights; fn14 `[z, 1]` → saved effect |
| 8071 | fn0 `[FF,FF,0]` → `[–, –, zones]`; fn0 `[z,FF,0]` → `[–, –, location u16, effects]`; fn0 `[z,e,0]` → `[–, –, effect u16]`; fn1 `[z, e, P0…P9, **1**]`; fn5 `[1, 1, 0]` takes over lights |
| 8010 | fn0 → `[number]`; fn2 `[1]` takes over, `[0]` releases; event 0: u32 mask **little-endian** |
| 8020 | fn0 → `[number]`; fn1 `[light mask]`; event 0: M1–M3 mask |
| 8080 | fn0 → `[types u16]`; fn1 `[type u16]` → `[number u16]`; fn3 in report `12`: `[type u16, number u16, (key, R, G, B)×n]`, n up to 14; fn5 shows |
| 8081 | fn0 `[0, page]` → zone map from byte 2; fn1 `[zone, R, G, B]×4`; fn6 `[R, G, B, zone×13]`; fn7 `[**0**, 0, 0, 0, 0]` shows. Zone is HID code minus 3, and for Ctrl, Shift, Alt, and Win minus 78 (hex) |
| 8110 | fn0 → `[number]`; fn1 start, fn2 stop; fn3 → `[button on location…]`; fn4 changes, 0 silences; event 0: u16 mask |
| 1B04 | fn0 → `[number]`; fn1 `[i]` → `[number u16, task u16, flags]`, bit 5: can take over; fn3 `[number u16, 3 take / 2 release, 0, 0]`; event 0: up to four u16 numbers |
| 8100 | fn0 → memory description; fn1 `[1 memory, 2 computer]`; fn2 → `[mode]`; fn3 `[sector u16]` selects profile; fn4 → `[sector u16]`; fn5 `[sector u16, location u16]` → 16 bytes; fn6 `[sector u16, 0, 0, size u16]`, fn7 `[16 bytes]`, fn8 end write |
| 8300 | fn0 → `[0–100]`; fn1 `[level]` |
| 8310 | fn0 → `[bands, ±dB, –, min i8, max i8]`; fn1 `[i]` → `[i, Hz u16×7]`; fn2 `[1]` → i8 gains; fn3 `[**0**, i8…]` |

Effects: 01 solid (RGB), 03 cycle (period P5–P6, brightness P7), 0A breath (RGB, period P3–P4, brightness P6). Bold byte indicates change without saving to memory.

### Shared RGB

The hub can run `logingine-engine.exe --rgb-only` without enabling device management. This mode reads device identifiers, HID++ zone effects and the keyboard LED list.
It does not run steering wheel support, calibration, macro, or game profile support. It does not change memory mode or button assignments. When synchronization is disabled and no connected device uses app-managed lighting, it releases lights and stops. Opening the LogiNGine panel switches the same process to full support after releasing existing USB handles.

Synchronization works on mice, keyboards, headsets, and speakers, also through supported receivers. The device must report a solid color in all zones and accept light control from the computer. Hardware requiring profile switching in memory may refuse such a command.
Each zone and each key receives color from its location on the desk. The engine sends only what has changed since the previous frame, and considers only instances visible on the 2D map. Each mouse has a separate identifier, also through the receiver. Hiding the device on the map or disabling synchronization restores the per-device lighting. If no lighting is configured, LogiNGine returns control to the device. HID++ simulation tests verify that the change goes only to RAM. For [8070](https://github.com/mevdschee/logirgb/blob/main/research/8070-color-led-effects.md) in versions 1–5, byte 12 function 3 has value 0. For [8071](https://github.com/mevdschee/logirgb/blob/main/research/8071-rgb-effects.md) in versions 1–4, byte 12 function 1 has value 1. Individual hardware revisions still need testing.

### Device appearance

The effects, palettes, and key colors come from the shared NGineHub catalog, and their
write location is `%LOCALAPPDATA%\NGineHub\lights.json`. The engine renders frames and sends
them only to RAM, using the same commands as Shared RGB. Every sent frame is also published
for preview in the panel. The device itself provides the zone locations: 1
main, 2 logo, 3 left, 4 right. The G key, logo, or icon takes color from the nearest
regular key. After three consecutive rejections, the engine stops sending frames until the next
settings change.

Effects saved by older versions in `lifengine.json` are transferred once by the engine,
upon the first connection of the device. The manufacturer's effect in onboard memory
is set in the shared panel tabs.

### Device detection in the hub

The scan asks Windows for current USB identifiers. It uses the driver table
and `core/src/catalog.rs`. Numbers come from
[libratbag](https://github.com/libratbag/libratbag/tree/master/data/devices),
[OpenRGB](https://github.com/CalcProgrammer1/OpenRGB/blob/master/Controllers/LogitechController/LogitechControllerDetect.cpp),
[g810-led](https://github.com/MatMoul/g810-led/blob/master/src/classes/Keyboard.h),
[HeadsetControl](https://github.com/Sapd/HeadsetControl/tree/master/lib/devices),
[usb.ids](https://github.com/usbids/usbids/blob/master/usb.ids)
and [G560 and G635](https://manuals.plus/devices/usb/046d/device/0a78). We only know numbers C09A, C09B, C0A0, C0A4, C0A7, and C0A8 from
issues reported to libratbag and dumps, not from released code. An owner confirmed C09F in
[hrtz](https://github.com/azaek/hrtz/issues/36). Number C232 is not in the table because sources assign it to different devices. Receiver numbers are from
[Solaar](https://github.com/pwr-Solaar/Solaar/blob/master/lib/logitech_receiver/base_usb.py).
A device from the catalog is always named as in the catalog, so the name does not
change after the engine starts. One USB device equals one entry. We ignore the HID channel,
which cannot be associated with it (for example, the virtual mouse G HUB). The running engine also passes the names of devices known from the last HID++ scan. Simply connecting a receiver does not confirm the presence of the assigned mouse or keyboard. Reading the list does not start the engine or send USB commands.

## Onboard mouse profile

Sector 0 is the index: `[sector u16, enabled, 0]` for a profile, end `FFFF 0000`. Factory sectors start at 0101 and remain untouched. The last two bytes of each sector are a CRC-16 sum (polynomial 1021, start FFFF).

| Bytes | Content |
|---|---|
| 0 | milliseconds between reports |
| 1–2 | DPI level number at start and while holding |
| 3–12 | five DPI levels, u16 **little-endian**, 0 is off |
| 32–95, 96–159 | 16 buttons: regular and G-Shift, 4 bytes each |
| 160–207 | name, UTF-16LE |
| 208–251 | four lighting descriptions, 11 bytes each |

Button: `80 01 mask u16` mouse, `80 02 modifiers key` keyboard, `80 03 u16`
media, `90 code` mouse action, `80 00` nothing, `00 …` macro.

## G300 and G600

Layout from libratbag (MIT):
[G300](https://github.com/libratbag/libratbag/blob/master/src/driver-logitech-g300.c),
[G600](https://github.com/libratbag/libratbag/blob/master/src/driver-logitech-g600.c).
Reports F3, F4, and F5 are three profiles, and F0 selects a profile (`80 | nr<<4`) and a
sensitivity level (`40 | nr<<1`). We write the entire report, but only change the bytes
described below. We send the rest as provided by the mouse.

| Field | G300, 35 bytes | G600, 154 bytes |
|---|---|---|
| Color | 1, bits 0–2 | 1–3 RGB |
| Effect and cycle time in seconds | none | 4: 0 static, 1 breath, 2 cycle; 5: 1–15 |
| Frequency | 2: 0–3 to 1000, 125, 250, 500 Hz | 11: 1000 / (n + 1) Hz |
| Regular level | most significant bit of the level | 13, from 1 |
| Four DPI levels | 3–6, step 250, up to 2500 | 14–17, step 50, 200–8200, 0 off |
| Buttons, 3 bytes each | offset 8, nine buttons | offset 31, twenty buttons |

The app does not change the second layer buttons of G600 or its color.

## Centurion

Facts from [HeadsetControl](https://github.com/Sapd/HeadsetControl/tree/master/lib/devices),
without copying code (GPL-3). The frame has 64 bytes on interface 3, usage page FFA0:
`[51]` in PRO X 2 or `[50 23]` in others, then length + 1, 0, and content.
Function 0003 of the receiver is a bridge. The query to the headset has the form
`[bridge, 11, 0, length, 0, function, nr<<4 | 1, parameters…]`, and the response
comes as a bridge event.

| Function | Calls |
|---|---|
| 0104 | fn0 → `[%, –, charging]` |
| 0108 | fn0 → `[minutes, dimming, off]`; fn1 is the same in G522 and PRO X 3, and only minutes in PRO X 2 and G325 |
| 0604 | fn0 → `[microphone, –, –, level]`; fn1 `[microphone, FF, level]`, 0–9, and 0–100 in PRO X 2 |
| 0602, 060D | only G325: noise reduction and limiter; fn0 read, fn1 `[0 or 1]` |

We cannot read the equalizer (020D, 0636), voice messages (060B), or mute indicator (0601) back, or we do not know their full description, so they are omitted. ASTRO A20 X reports battery and charging only. It has not been tested on hardware.
