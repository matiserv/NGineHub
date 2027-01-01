# Keyboard coverage

See the [hardware protocol references and data notices](licenses.md#hardware-protocol-references). The Cooler Master drivers implement device reports in Rust. Plugin references identify wire behavior only. The Wooting V1 tables retain their original MPL-2.0 notice.

## Shared editor and keyboard protocols

The [shared editor](keyboard-controls.md) groups controls by switch. The device supplies ranges, steps, units and supported fields. A matrix can expose colour, remapping or both. Actuation, Rapid Trigger (RT), separate press and release distances, continuous RT, dead zones and SOCD priority depend on the driver. DKS assignments and secondary actions still lack a general write path. Analogue preview samples one switch for up to ten seconds on request.

The following paths are predictions based on protocol descriptions, device definitions and simulated reports. No new hardware test is claimed. A receiver must identify a supported keyboard before configuration. Applying changes can update flash. USB variants include different layouts, revisions and transports of the same model. See [the catalogue](../checked.md) for counts.

| Family and connection | Available | Boundary |
| --- | --- | --- |
| [Wooting ARM](review-wooting.md), USB on Windows | Profile, debounce, global and per-key actuation and RT. Firmware 2.10+ adds separate per-key RT groups via 3D/1D. FF53 or FF54 can provide preview. | [Main-layer DKS from 2.5 and SOCD from 2.9.1](review-wooting.md#dks-and-socd) require 2.x firmware and a complete onboard table. Other layers and unsupported functions are preserved. |
| [Razer Huntsman](razer-coverage.md) V3 Pro, TKL, Mini and selected 8 kHz variants | Per-key actuation and RT in the working profile. RGB uses separate matrix addresses. | No global replacement of individual flags. Regional keys and Fn excluded from analogue changes. |
| [SteelSeries Apex Pro TKL](steel-keys.md) 1628, 1642, 1632 cable, 1630 receiver | 1628 and 1642 support profile preview, actuation, RT and OLED. 1628 also offers the secondary threshold and Rapid Tap on compatible profiles. | Wireless editions keep their global controls. Selecting a profile for preview does not switch the active profile. |
| VIA and Vial | Built-in layer geometry for Anvil Native and K3 Max. K3 Max receiver D030 must report 0A30. Matching VIA JSON enables drawings, layers and encoder assignment. Vial supplies its layout. | VIA macro capacity only. Unrecognised collections stay closed. |
| Keychron Q and K HE, wired | 74 USB variants with matrix dimensions from Keychron. VIA layers, KC_HE v1–5 profile information, thresholds, DKS and Snap Tap capacities when reported. Eligible v1–4 boards expose profile selection, per-key actuation, RT and conditional preview. | HE 8K uses read-only magnetic controls. No HE radio, guessed TMR variants, dead zone writes, calibration or advanced binding writes. |
| AULA MINI60HE MAX, USB and receiver | Per-slot actuation, RT, dead zones, existing SOCD priority, two assignment layers and stored key colours. | Firmware identity and page sizes required. No live streaming. |
| AULA HERO 68 XS, USB and 8K receiver | Battery, polling, Windows or macOS layout, main lighting and edge colour using Bytech V3. | Model and firmware checked on each connection. No advanced key or live RGB writes. |
| MCHOSE Ace 68 Air II, Air III, V2 III and Mix 87 III | Profiles, polling, debounce, locks, stored lighting and thresholds on identified keys. | GL8KH-PRO response required. Ace 68 II is a separate variant. |
| MADLIONS MAD68 HE 373B:105C | Lighting, sleep, polling readout and thresholds within reported limits. | FF60:61 alone cannot qualify other ATK, EDGE, MADLIONS, Velota or RS boards. |
| Redragon K721WRB and Wraith W75 V1 | Maker and board checks on shared M484 0416:7372. Only identified positions exposed. | No inferred layout for other M484 firmware. |
| AULA F99 Pro with FA09 receiver | Battery and shared effect settings after validation of the receiver page. | No per-key control over this channel. |
| Attack Shark R82 HE and X68 HE, K85 | Device identification, individual magnetic settings where the firmware supplies matching pages. | A shared ID must identify its paired model. |
| Glorious GMMK stock firmware | Selected cable variants of Pro, 2, 3, 3 Pro, HE, Wireless and Numpad expose profiles or polling. | Receiver control excluded. QMK takes precedence when present. |
| AJAZZ AK820 and AK820 Pro | [Wired controls, finite TFT uploads, per-key live output and radio battery](v0.4.3.md#ajazz). | Cable protocols differ. No macro bank replacement. |
| Kochi Hummingbird 68 | Windows or macOS layout switch. | No broader profile support. |
| Existing Nubi and Dark Project SONiX paths | Per-key actuation and Rapid Trigger on magnetic models. Dark Project models also have [macros, Mod-Tap, Toggle and DKS](review-dark.md#dks-mod-tap-and-toggle-on-sonix). Lighting uses onboard effects and the key colors saved on the keyboard. | Keep unknown slots and unrelated settings intact. No protocol inferred from shared USB IDs. |

Candidates still outside the dedicated drivers include Glorious GMBK and Eternal, Wuque BABAO60 HE, BABAO80 HE and ZOOM TIGA HE, Cosmic Byte Artemis and Arbiter Studio Polar and Nimbus. The generic VIA path remains available to compatible firmware. Adding a dedicated family requires confirmed identities, packet framing and field or matrix addresses for that variant. Partial command overlap is insufficient for a stored write.

## Legacy Wooting and Cooler Master

Compared with `475e3c5`, seven previously detection-only USB IDs now have native per-key output. Wooting gains two out of two legacy IDs. Cooler Master gains five of its fifteen identification-only models. Verification used simulated reports, with no keyboard attached to the tests. No device in this table has a new hardware test.

| Device and connection | Lighting | Release | Profiles and assignments |
| --- | --- | --- | --- |
| Wooting One, USB `03EB:FF01` | Live per-key, TKL, four PWM pages | Reset to device effect | Select one of four profiles, read digital actuation point |
| Wooting Two, USB `03EB:FF02` | Live per-key, full size, five pages | Reset to device effect | Same four profile slots and threshold |
| Cooler Master MK850, USB `2516:0069` | Live RGB on 111 mapped positions including M1–M5 | Exit software mode and select effect 1 | No hardware macro editing or profile backup |
| SK620 Black `2516:0157` and White `2516:0159`, USB | 65 key positions and 41 perimeter LEDs | Hand control back to firmware | No profile editing |
| CK720, USB `2516:016B` | Live RGB on 69 mapped positions including ISO | Black final frame | No hardware profile commands |
| CK721, wired `2516:016D` | Live RGB on 68 mapped positions | Black final frame | No hardware profile commands |
| CK721 Line `01EE`, CK721 receiver `01C3` and Bluetooth | No output. Only `01EE` is catalogued | — | No verified wireless protocol |

All seven outputs support shared lighting. The app does not read key colors, send macros to these keyboards, change the actuation point or edit onboard profiles on these paths. Windows macro triggers are separate. No battery, sound or display interface is implemented for these IDs. Newer Wooting profiles are described in [the Wooting review](review-wooting.md).

On Wooting firmware 1.x the [legacy SDK](https://github.com/ApeironTsuka/wooting-sdk/blob/master/keyboard.js) describes four fixed slots. Command 5 reads the RGB profile index. Commands 23 and 7 select the requested slot and load its lighting. The driver temporarily releases live RGB when necessary, restores it after the switch, checks the index and requests a repaint. Command 12 gives the digital actuation point on an inverted 0–255 scale. This value is not a calibrated distance. Replies must carry status 88 hex and a valid checksum.

## Protocol checks

The Wooting port requires usage page `1337`, 129-byte input and output lengths including the report number and an eight-byte feature command. The first generation uses separate blocks for red, green and blue. The firmware layout includes a second Enter and Shift address for ISO boards. The last two bytes are a little-endian CRC-16/XMODEM. The PWM table represents the reachable RGB565 channel levels. Tests check the four/five page split, checksum, ISO aliases, numpad and the begin/reset sequence. Control is suspended for Wootility or an external OpenRGB session. The [manufacturer USB protocol](https://github.com/WootingKb/wooting-rgb-sdk/blob/main/src/wooting-usb.c) and [color mapping](https://github.com/WootingKb/wooting-rgb-sdk/blob/main/src/wooting-rgb-sdk.c) describe the wire format.

The Cooler Master paths use physical USB instance matching, reject ambiguous HID collections and yield to MasterPlus+, SignalRGB and external OpenRGB. No save-to-flash operation is issued. Verify persistence and shutdown behavior on each firmware. A CK keyboard may require reselecting a hardware effect to relight it. The prior MK850 effect is not available for readback.

| Model | Interface and usage on page FF00 | Frame layout and constraints |
| --- | --- | --- |
| [MK850](https://gitlab.com/signalrgb/signal-plugins/-/blob/master/Plugins/CoolerMaster/CoolerMaster_Mk850_Keyboard.js) | 1, usage 1 | Nine blocks of 20 RGB slots plus apply. Block nine carries addresses 160, 161, 162 and 164 for AimPad sensitivity up, numpad minus, plus and Enter. Both maps agree on these addresses. SignalRGB stops at eight blocks, so combining its layout with the ninth V2 block needs hardware confirmation. Num Lock stays excluded because the sources disagree. |
| [SK620 black and white](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/CoolerMasterController/CMKeyboardController/CMKeyboardDevices.cpp) | 1, usage 1 | [V2 format](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/CoolerMasterController/CMKeyboardController/CMKeyboardV2Controller.cpp), software control 05, selector 09, initial 40 bytes then nine 60-byte payloads. Control 00 on exit. Test physical ISO and ANSI positions and perimeter on both units. |
| [CK720](https://gitlab.com/signalrgb/signal-plugins/-/blob/Development/Plugins/CoolerMaster/CoolerMaster_CK720_Keyboard.js) | 1, usage 1 | 80 RGB slots with holes, writes of up to 18 slots with an offset |
| [CK721](https://gitlab.com/signalrgb/signal-plugins/-/blob/Development/Plugins/CoolerMaster/CoolerMaster_CK721_Keyboard.js) | 3, usage 2 | 71 four-byte slots, initial 58 bytes then four chunks of up to 62 bytes |

The CK formats were checked separately against the Development branch. A retail compatibility listing alone does not establish a wire format. The mocks verify address uniqueness, first and last packets, setup once per session and model-specific shutdown. The other detection-only Cooler Master models remain unchanged.

| Unconfirmed path | Missing evidence |
| --- | --- |
| CK351 `014F`, CK570 V2 `01E8`, MK721 `016F`, MK770 `01D5` | No verified key map and initialization for these PIDs. |
| SK631 Black `008B` or White `0125`, SK651 Black `0091` or White `0127` | The [model list](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/CoolerMasterController/CMKeyboardController/CMKeyboardDevices.h) mentions related implementations. [libcmmk](https://github.com/chmod222/libcmmk/blob/master/src/libcmmk.c) identifies SK630 and SK650. There is no confirmed matching transfer for these four variants. |
| MM531 `0097` | The [OpenRGB detector](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/CoolerMasterController/CoolerMasterControllerDetect.cpp) is disabled. No verified direct mode or release. |
| CK721 Line, receiver and Bluetooth | The wired collection alone cannot establish radio packet format or status handling. |
