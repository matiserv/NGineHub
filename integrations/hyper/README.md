# HyperNGine

A lightweight NGENUITY replacement for HyperX devices. Rust + [GPUI](https://gpui.rs).

The initial project only had hardware confirmation for QuadCast 2. The rest were recreated using NGENUITY 2.35 commands.
Model descriptions are in `src/models.rs`. See [code overview and model verification](../../docs/review-hyper.md).

The app does not know firmware update commands or factory reset. This is guarded by
a test that passes every command through every model.

## Microphones

| Model | Mute | Polar pattern | Filter | Lighting |
|---|---|---|---|---|
| QuadCast 2 | yes | 4, via app | yes | red |
| QuadCast 2 S | yes | 4, via app | yes | colored, 108 LEDs |
| QuadCast S | via Windows | 4, knob only | no | colored |
| DuoCast (with monitoring) | yes | 2, via app | yes | colored |
| SoloCast | yes | no | no | no |

## Headsets

Windows controls volume and microphone sensitivity on all models. "Windows" in the mute column means that
the headsets do not have a command for it.

| Model | Battery | Mute | Sidetone | Sleep Mode |
|---|---|---|---|---|
| Cloud II Wireless | yes | Windows | yes | yes |
| Cloud II Wireless DTS | yes | yes | yes | yes |
| Cloud II Core Wireless, Cloud III Wireless, Cloud III S Wireless | yes | yes | yes | yes |
| Cloud Alpha Wireless | yes | yes | yes | yes |
| Cloud Stinger 2 Wireless | yes | Windows | yes | yes |
| Cloud Flight S | yes | Windows | yes | no |
| Cloud Flight 2 (with lighting) | yes | Windows | no | yes |
| Cloud Flight Wireless, Cloud MIX Buds | yes | Windows | no | no |
| Cloud Mix 2 (with ambient noise cancellation) | yes | yes | yes | no |
| Cloud Mix Buds 2 (with ambient noise cancellation) | yes | yes | no | no |
| Laptop built-in receiver | yes | yes | yes | yes |
| Cloud Alpha 2 Wireless, via station (with lighting) | yes | Windows | yes | no |
| Cloud III wired, including 2026, Cloud Alpha S (Kingston) | no | Windows | yes | no |
| Cloud Alpha S (HP), Stinger S, Stinger Core 7.1, Stinger Core Wireless | no | Windows | no | no |

Cloud III S also has an equalizer and voice messages, Cloud Alpha Wireless has voice messages,
and Cloud II Core Wireless has a microphone noise gate.

## Mice, mouse pads, keyboards

| Model | Lighting | Resolution | Battery |
|---|---|---|---|
| Pulsefire Haste 2, Saga | yes | yes | no |
| Pulsefire Haste 2 Wireless, Mini, Pro, S, Core Wireless | yes | yes | yes |
| Pulsefire Saga Pro, Fuse Wireless | yes | yes | yes |
| Pulsefire Dart, Haste Wireless | yes | yes | yes |
| Pulsefire FPS Pro (newer version) | yes | yes | no |
| Pulsefire Surge, Raid, Core, Haste, FPS Pro (older) | yes | no | no |
| Pulsefire Mat RGB, FURY Ultra | yes | | |
| Alloy Origins, Origins Core, 60, 65, Elite RGB, Elite 2, FPS RGB, Rise, Rise 75, Origins 2 65, Eve 1800 | yes | | no |
| Alloy MKW100 | onboard effects only | | no |
| Alloy Rise 75 Wireless | yes | | yes |

Macros and key assignment changes are not available.

## Device Memory

Settings cards are shared across all brands. Choose **Save to device** to store supported settings.

- **Pulsefire Haste Wireless, Dart (Kingston), Haste 2 Wireless, Saga Pro**: DPI levels with colors, polling rate and lighting.
- **DuoCast, QuadCast S, QuadCast 2 S**: lighting that works without the app.
- **Alloy FPS RGB, Alloy Origins**: three profiles, and **Alloy MKW100** one effect set.
- **Cloud Alpha 2 Wireless**: base station audio settings and key colors.

In other models, changes only work until disconnected. The panel states this explicitly. Mice without
described memory receive selected DPI after every connection. **Restore factory settings** disables this. Live effects never reach the memory. Details and sources are in [overview](../../docs/review-hyper.md).

### Several devices of the same model

Select a specific mouse, keyboard, or mouse pad from the list of recognized devices in the hub.
DPI and RGB settings are assigned to the USB identifier.
Older model-shared settings serve as a starting point for every unit.

Without a serial number, Windows may link a profile to a port. The cable and radio receiver
have separate identifiers and may appear as two entries. Simultaneous support for
multiple identical microphones or headsets remains limited to one unit due to independent audio device identifiers in Windows.

### Lighting

Effects, their options, saving, and live preview are shared across all brands. HyperNGine only provides
the LED layout and sends computed colors. The appearance of each unit is in `%LOCALAPPDATA%\NGineHub\lights.json`. Lights from older versions are transferred there
from `hyperngine.ini` upon the first device connection.

The color is determined in the order: microphone mute (off), Shared RGB, the local effect,
and finally the factory effect itself. The app sends nothing to sleeping devices.
Shared RGB only covers hardware visible on the saved 2D map. QuadCast 2 has red
LEDs, so it displays the effect intensity without its color.

## Unsupported features

- **Live effects in Alloy MKW100**: every change would be saved to the keyboard's onboard memory.
- **Haste 2 Core wired**: NGENUITY does not support it either.
- **3-in-1 receiver (TIO)**: connecting several devices to one receiver requires separate addressing.
- **Older mouse resolution**: we do not know the description of their memory.

Closing the window hides the app in the tray. Only **Quit** from the icon menu closes it.

## Compilation

Requires Rust and Visual Studio Build Tools (C++).

```powershell
cargo build --release --locked -p nginehub -p launchers
cargo test -p hyperngine
```

The launcher `target/release/hyperngine.exe` opens the HyperX panel in `nginehub.exe`. Keep the two executables together.
[Shared Installer](../../installer/setup.nsi) installs the app for the current
user. Upon update, it closes the panel with the command `hyperngine.exe --quit`.
Autostart is enabled on the brand card in the hub or in the app settings.
Both versions use the `hyperngine.ini` file
next to the apps.

If the linker reports `LNK1104`, check whether the project path is too long for Windows (260 character limit).
Move the project closer to the drive root or set `CARGO_TARGET_DIR` to a short directory.

## What is where

| File | Role |
| --- | --- |
| `src/models.rs`, `src/layouts.rs` | supported models and their LED placement |
| `src/devices.rs` | what the model description consists of |
| `src/protocol.rs`, `src/protocol/` | byte commands, bytes to state |
| `src/state.rs`, `src/controls.rs` | device state and its description for the shared panel |
| `src/memory.rs`, `src/memory/` | memory write, one file per device family |
| `src/wire.rs`, `src/panel.rs` | step-by-step communication and its path from the panel to the hub |
| `src/hid.rs` | connecting and communicating with devices |
| `src/lighting.rs` | sending frames with core effects |
| `src/audio.rs` | sensitivity and volume via Windows Core Audio |
| `src/config.rs`, `src/migration.rs` | configuration file next to the app and lighting from older versions |
| `src/hub.rs` | shared state of all devices |
| `src/tray.rs` | tray |
| `../../core/ui/` | shared panel, controls, and icons |
| `../../installer/` | shared NSIS installer |

## Protocol

Bytes for all device families are in `src/protocol/` and `src/lighting.rs`, and their meaning is verified
by tests in the same files. Below are microphones.

**QuadCast 2, QuadCast 2 S, DuoCast, SoloCast.** Write is `report command value`, and the command
reads the state with bit `80`. The report has number `77` (QuadCast) or `66` (DuoCast, SoloCast).

| Command | Meaning |
| --- | --- |
| `05` | polar pattern |
| `06` (SoloCast `01`) | mute: 0 or 1 |
| `07` | high-pass filter: 0 or 1 |

Newer SoloCast version: write `30 81 n`, read `30 01`, response `03 00 n`.

**QuadCast S** only reports state: `05 10 n` (0 is muted) and `05 11 n` (polar pattern).

**Lighting, two zones.** Each frame is two feature reports:

```
04 F2 00 00 00 00 00 00 01
81 R G B 81 R G B
```

**Lighting, QuadCast 2 S.** Output reports: `44 01 06`, followed by six packets
`44 02 <number> 00` with colors for the next 20 LEDs.
