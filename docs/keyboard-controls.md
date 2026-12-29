# Keyboard controls

The [device panel](device-panels.md) shows the controls available for the selected keyboard. The response page groups settings by switch. Travel is shown in millimetres. Matrix locations are zero-based and remain stable across a remap. A colour grid can be used without key remapping.

The keyboard illustration supplies the enclosure. The editor adds the keys using the layout for that model or data from the connected device. Check the physical layout before changing assignments. If the editor has no verified key positions, use the layer selector and matrix dropdown. A similar-looking keyboard may use a different matrix or LED order.

For the [Genesis Thor 230 TKL](review-genesis.md#live-colors), the 87 mapped positions support temporary RGB output. The Lite variant has a different product ID and is detected only.

## WootNGine

On Windows the ARM path checks the numbered HID collection, firmware version, profile and message layout. Eligible USB product families are 1230, 1310, 1320, 1340, 1400 and 1410 under 31E3, including their controller-mode variants. Firmware 2.2+ in the 2.x series can expose profile actuation, Rapid Trigger and debounce. Per-switch actuation depends on a valid 0x31 reply. Per-switch Rapid Trigger, separate press and release distances and continuous operation require 0x3D on 2.10+. Up to ten groups are supported before 2.13 and thirty from 2.13. Only edited sections are written. DKS and SOCD have read-only counts. See [WootNGine](review-wooting.md) for legacy lighting and profiles.

The ten-second preview reads the selected switch on request. The additional analogue HID collection has either physical matrix positions (FF53) or logical usages (FF54). A remap can affect FF54. No raw pressure data enters the diagnostic log. Leaving the response tab, hiding the panel or starting another operation stops the preview.

## QmkNGine

* VIA on Anvil Native 7470:0002 (version 11, 12 by 8) and Keychron K3 Max ANSI RGB 3434:0A30 (version 12, 6 by 16, four layers) supports layer reads and individual key changes. The shared receiver 3434:D030 must identify the paired 3434:0A30 in its version reply. The receiver has no continuous lighting output. Checks run again before each write.
* For a physical drawing put an uncompressed raw VIA JSON definition in the NGineHub data directory under `via/vid-pid.json` using four lowercase hexadecimal digits per ID. The K3 example is `via/3434-0a30.json` in both connection modes. The maximum size is one MiB. Both USB IDs, matrix bounds and layout selection are checked. Other VIA devices can expose their layers this way. An encoder marked with an `e` in the tenth KLE label supports assignment per direction and layer. The panel reports macro slot and storage capacity. Macro contents are neither collected nor replaced. Writes exclude reset, bootloader and macro execution codes.
* Vial continues to read the onboard layout and expose base and Fn assignments. Unrecognised collections are left alone.
* Keychron wired HE boards use the VIA layer editor for 74 product IDs. Matrix dimensions come from [Keychron's firmware and VIA files](https://www.keychron.com/pages/firmware-and-json-files-of-the-keychron-he-series-keyboards) and [Launcher device metadata](https://launcher.keychron.com/static/device/875825936/json/v3.json). Supported families include Q0, Q1, Q2, Q3, Q4, Q5, Q6, Q11, Q12, K2, K4, K6, K8, K10 and Q1/Q3/Q6 HE 8K. Different revisions have different matrix widths. The user can add a physical drawing as described above.
* [KC_HE](https://github.com/OpenMouse-Project/keyboard-protocol/blob/main/docs/keychron-support.md) runs only after a wired VIA identity check. The app reads the active bank, profile count and supported slot format before interpreting thresholds. It exposes per-key actuation from 0.2 to 3.3 mm and separate RT distances from 0.1 to 3.3 mm on eligible v1–4 firmware. Each write addresses one ordinary switch in the same profile. Keys with special bindings are excluded. Preview also requires a reported axis and a valid range. Seven-byte v5 records and HE 8K magnetic settings stay read-only, with sample readouts for W, A, S, D and Space when available. Hardware profile selection stays with the switches on HE 8K.
* AULA MINI60HE MAX (0C45:80A1 cable, FEFC receiver) requires the 1.53 device reply. The receiver uses 24-byte chunks with pacing. The panel provides polling, sleep, shortcut locks, Windows or macOS mode, dead zones, stable operation, automatic calibration preference, per-slot actuation and Rapid Trigger. Plain HID assignments in both layers can change. Existing SOCD bindings support priority changes. Internal bindings remain untouched. Edit custom colours in the matrix and choose effect 20. Flash pages are compared before writes and read back. Live RGB is disabled on both transports.
* [AULA HERO 68 XS](https://github.com/OpenMouse-Project/keyboard-protocol/blob/main/docs/aula-support.md) uses Bytech V3 on cable 372E:103E or receiver 372E:106C. The driver requires model 120000000010 and firmware 0117. The receiver exchanges acknowledged fragments. Refresh the device panel for battery and charging status. Changes to polling, layout and stored lighting use a fresh identity check and readback. The selected effect determines whether the stored colours are visible.
* MCHOSE Ace 68 Air II, Air III, V2 III and Mix 87 III require a GL8KH-PRO response. Available settings include profile order and selection, polling, key locks, debounce, brightness, speed, custom colours and magnetic thresholds on unambiguous factory keys. The active effect determines visibility of custom colours.
* MADLIONS MAD68 HE 373B:105C uses its own commands on FF60:61. Polling is read only. Sleep and lighting can be changed. Invalid or zero magnetic limits suppress threshold writes. Key labels come from current assignments.
* Redragon K721WRB and Wraith W75 V1 share 0416:7372. The board and maker fields distinguish the supported variants. The implementation uses a limited set of identified positions. Kochi Hummingbird 68 supports Windows or macOS layout switching.
* [AULA F99 Pro](https://github.com/xx12ek/aula-f99-pro-hub/blob/main/docs/PROTOCOL.md) uses receiver 3554:FA09. Refreshing the panel reads identity, battery and the 128-byte settings page. The stored effect number, brightness and speed can be edited in standard mode. The full page is compared before and after the write. Custom mode, onboard control, wired operation, key assignments and individual LEDs are outside this receiver path.

## DarkNGine

ALU87B Gamma offers DKS, Mod-Tap, Toggle, END, macros, a travel preview and switch calibration on the response page. Other Dark Project keyboards have numbered [onboard macros](review-dark.md#macros) and a choice of [what Snap Tap does](review-dark.md#snap-tap). The SONiX models also have [Mod-Tap, Toggle and DKS](review-dark.md#dks-mod-tap-and-toggle-on-sonix). See [how they work and what to check first](review-dark.md#alu87b-gamma). Terra keyboards with Vial firmware take their key positions from the keyboard itself, like boards in QmkNGine.

## Other wired firmware

[Attack Shark](https://github.com/OpenMouse-Project/keyboard-protocol/blob/main/docs/attackshark-support.md) R82 HE and X68 HE share 3151:502D. The panel requires the matching [RY5088 identity](https://github.com/dot-agi/ry5088-flasher/blob/main/docs/firmware.md), model 2844 or 2902, and firmware 3.00 or later. K85 3151:4015 uses YC3121 model 1466 and a separate one-byte format, limited to version 2.01. The editor uses matrix indices. The reference list reports current assignments, which can differ from the physical legends. Activation and release can be adjusted independently. Firmware 5.x stores half-hundredths of a millimetre. The editor rounds to 0.01 mm and the list shows the exact values. An unchanged slot keeps its original value.

Before any Attack Shark edit the driver reads both columns and the key assignment pages twice and compares the profile, model and firmware. Each individual change can commit to device memory. The next edit waits for a full readback. A failed operation may leave earlier changes on the keyboard. No firmware update, calibration, macro access, Rapid Trigger or key remapping is implemented on this path.

[Glorious stock firmware](https://github.com/djshiye/wheelguard/blob/master/docs/gmmk-protocol.md) exposes write-only commands. Select a stored profile to switch to its first layer. The panel starts with no selected profile. The unit cannot confirm the selected bank, rate or persistence. A rate initially displayed as 1000 Hz is an assumption. Changes are sent only on request.

| Keyboard, cable only | Profile switch | Polling |
| --- | --- | --- |
| GMMK Pro, GMMK 2 and GMMK Numpad | 1–3 | 125–1000 Hz |
| GMMK 3 and GMMK 3 Pro including Wireless | 1–3 | Omitted because of coupled timer and lighting fields |
| GMMK 3 HE and GMMK 3 Pro HE including Wireless | 1–3 | 125–8000 Hz after selecting a profile, limited to that bank |

These are 81 USB variants including ANSI, ISO, sizes and revisions. Glorious 2.4 GHz receivers, Bluetooth, GMBK and Eternal are excluded. Firmware exposing a VIA collection follows the QMK path. The driver excludes assignments, magnetic tuning, macros, standby and debounce commands that could replace unrelated settings.

## Verification

These are expected capabilities from protocol descriptions and simulation. No physical device was changed or tested. Tests cover identity mismatch, stale profile and key data, unsupported selectors, group capacity, preservation of unknown bytes and neighbouring entries, pressure samples and matrix selection. Further validation is needed for wire timings, physical switch locations, wireless variants and firmware-specific persistence.

Reference material includes [QMK VIA](https://github.com/qmk/qmk_firmware/blob/master/quantum/via.c), [Wooting's analogue protocol](https://github.com/WootingKb/wooting-analog-sdk/blob/develop/wooting-analog-sdk/src/device.rs) and [OpenMouse protocol documentation](https://github.com/OpenMouse-Project/keyboard-protocol/tree/main/docs). The Rust code and simulations use independent implementations. No third-party product maps, code or test fixtures are bundled with these changes.
