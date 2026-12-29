# CorsNGine on Windows

CorsNGine communicates with Corsair peripherals without iCUE. This page covers classic Bragi, NXP and Void. See [additional peripherals](corsair-coverage.md), [Lighting Node and case controllers](corsair-nodes.md) and [iCUE LINK](corsair-link.md) for the other protocols. The driver selects the vendor collection for this instance using its HID usage or interface and checks report lengths provided by Windows.

Tests check the documented protocol bytes on simulated devices. The [USB evidence for 19 models](usb-corsair.md) lists the individual operations checked against public captures and HID logs. The original K55 RGB also passed a five-second hardware test with static red, green and blue zones and restoration of the previous effect. That was a short lighting check only, so the [catalogue](../checked.md#corsair) still lists it as expected to work.

## Available settings

| Devices | Protocol | Settings | Live colors |
| --- | --- | --- | --- |
| SABRE RGB PRO, HARPOON RGB Wireless, IRONCLAW RGB Wireless and SE, DARK CORE RGB PRO SE | Bragi, wired | current sensitivity, angle snapping, polling rate, sleep, battery | yes, but without DPI and profile buttons |
| Other Bragi mice: M55, M65 ULTRA, M75, KATAR PRO, NIGHTSABRE, DARKSTAR, SCIMITAR ELITE, DARK CORE RGB PRO | Bragi, wired | as above | no |
| SLIPSTREAM receiver mice | Bragi | as above, without polling rate | no |
| MM700 RGB and 3XL | Bragi | brightness | yes |
| K60 RGB PRO, K60 PRO SE, K60 PRO Low Profile, K70 RGB PRO, K70 CORE, K70 MAX, K70 PRO TKL | Bragi | brightness, polling rate, Windows key lock | yes, but media, brightness, and profile keys may not work |
| Other Bragi keyboards: K55, K57, K65, K70, K95 XT, K100, MAKR 75, VANGUARD | Bragi | as above and sleep and battery in wireless models | no |
| VIRTUOSO, VIRTUOSO SE and XT, HS80, HS55 Wireless | Bragi | battery, brightness, sleep | no |
| HS80 MAX, VOID Wireless V2, VIRTUOSO MAX | Bragi | as above and microphone monitoring, and muting in MAX | no |
| VOID, VOID PRO, VOID ELITE, HS70 | Void | microphone monitoring, battery | no |
| IRONCLAW RGB wired (`1B5D`), NIGHTSWORD RGB (`1B5C`) | NXP live profile | temporary DPI levels and colors, lift-off height when reported, angle snapping, read-only polling rate | yes, but without DPI, sniper, and profile buttons |
| GLAIVE, HARPOON RGB PRO, M65 PRO, M65 ELITE | NXP | DPI levels and their colors, lift-off distance, angle snapping, polling rate | yes, but without DPI, sniper, and profile buttons |
| SCIMITAR RGB, PRO and ELITE | NXP | as above | no |
| HARPOON RGB, M65 RGB, SABRE RGB, KATAR | NXP | polling rate, as the sensor range is not provided | no |
| K65 LUX, K65 RAPIDFIRE, K70 LUX RGB, STRAFE RGB | NXP | polling rate | yes |
| K55 RGB (1B1C:1B3D) | NXP | software key assignments | three RGB zones on the device page |
| Other NXP keyboards: K63, K65, K68, K70, K70 MK.2, K95, K95 PLATINUM, STRAFE | NXP | polling rate | no |
| MM800 RGB POLARIS, ST100 RGB | NXP | none | yes |

The full list with USB IDs is in the [catalog](../integrations/corsair/src/catalog.rs), and the protocols are in [protocols/](../integrations/corsair/src/protocols/). The panel hides properties that the Bragi device does not support.

## Onboard memory

- The [NIGHTSWORD RGB and wired IRONCLAW RGB](usb-corsair.md#changes-to-nxp-settings) use a live sensor profile. Treat changes as temporary. The driver checks the device identity before writing and reads back the result. It skips uninitialized levels and limits the wired IRONCLAW to three regular stages. The sniper slot stays reserved. Polling rate is read-only because changing it can reconnect the mouse and discard live settings.
- Other classic NXP mice with sensor controls save DPI levels, colors, lift-off distance and angle snapping in device memory. The panel reads them and checks after saving.
- For Bragi mice, including IRONCLAW RGB Wireless (`1B4C`) connected over USB, the app only changes the **current** sensitivity and warns that the mouse may not remember it.
- Void and HS70 monitoring cannot be read. The app remembers the last value until closing.
- The app does not have a command to save files in memory, start an update mode, reset the device, or change pairing. Tests monitor this list of allowed commands.

## Live colors

The original [K55 RGB](https://www.corsair.com/uk/en/p/keyboards/ch-9206015-uk/k55-rgb-gaming-keyboard-uk-ch-9206015-uk) has three zones. Its dedicated driver uses software control and sends a frame only when the colors change. Releasing control restores the keyboard effect. While the hub controls its lighting, extra keys such as G keys or brightness controls may be unavailable. Shared RGB skips this model to avoid automatically taking over those keys. The settings panel omits the polling-rate control. On the tested keyboard the identification query timed out despite a working lighting interface. The PRO, PRO XT and CORE variants have different IDs.

Bragi accepts colors only in software mode. In that mode the app must handle DPI and profile buttons, G keys and some media keys. NGineHub does not yet handle these inputs.

- models with side panels, G keys, dials, Fn layer in a small enclosure, and a second pair of buttons do not receive live colors,
- other models only light up with live colors after selecting an effect on the device page, and the panel indicates what will stop working,
- Shared RGB skips mice and keyboards where software mode could disable onboard controls. It includes the pads, stand, four NXP keyboards, HS80 RGB USB and supported lighting controllers.

Standard keys and left, right, middle, and side buttons work at all times. The device returns to hardware mode after releasing control, after an error, and after closing the app. If the app is forcibly interrupted, simply disconnect the device.

Changing the mode restores sensitivity from the mouse profile, so the app reads it before changing and sets it again. It also maintains the connection every 10 seconds because without this, the device returns to its own effects.

Some keyboards stop responding when a frame carries more colors than they expect, and work again only after reconnecting. The app sends exactly the confirmed number.

| Keyboard | LEDs | Evidence |
| --- | ---: | --- |
| K70 CORE | 123 | freeRGB checked every key on hardware |
| K70 MAX | 142 | owners confirmed every key and the logo; 193 stopped the keyboard |
| K70 PRO TKL | 125 | tested by an owner; 131 and 200 stopped the keyboard. The game mode button stays dark |

## Polling rate

M65 RGB ULTRA, M75, SABRE RGB PRO and SABRE PRO CS offer up to 8000 Hz on the cable. OpenLinkHub and Corsair's specifications agree on these four. Other Bragi devices offer up to 1000 Hz. The M75 AIR needs an additional command that no one has described, so the panel hides its polling rate.

## iCUE and OpenRGB

When `iCUE.exe` or `Corsair.Service.exe` is running, the app sends nothing and asks to close iCUE. It does not close it itself. After you quit iCUE and its service, lighting resumes on its own, and **Reload CorsNGine** in RGB Studio retries at once. If iCUE starts during an animation, CorsNGine interrupts it without changing the mode, because the device belongs to iCUE.

An external OpenRGB session also blocks native writes. The checks are cached briefly to avoid enumerating processes on every HID packet.

## Wireless variants

| Model | Verified conditions and limits |
| --- | --- |
| K57, K65 PLUS receivers | Requires exactly one known child reporting Bragi properties. See [coverage](corsair-coverage.md). |
| K63 receiver | NXP polling rate readout only |
| VIRTUOSO SE `0A45`, HS80 RGB Wireless `0A6A` | Battery query only, conditional on a compatible headset reply |

Standalone cooler, power supply and Commander CORE control remain excluded. The [iCUE LINK hub](corsair-link.md) supports lighting on listed cooling modules after explicit opt-in. The shared software mode may affect cooling ownership. NGineHub sends no speed settings. First-generation K70 and K95 keyboards do not communicate via HID.

## Open questions

- Whether the current sensitivity, polling rate, Windows key lock, and sleep will survive the disconnection of the Bragi device.
- What the audio monitoring switch on the VIRTUOSO XT means. Sources provide conflicting information, so the panel does not display it.
- Which zone of the HARPOON RGB PRO lights up. Sources provide information on the second and third, so both receive the same color.
- Whether Bragi mice accept sensitivity in hardware mode. If not, the panel will report that the mouse did not confirm the change.

## Sources

We obtained facts about protocols from these projects. We did not copy code.

- [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), CorsairPeripheral, CorsairPeripheralV2, and CorsairVoid drivers.
- [ckb-next](https://github.com/ckb-next/ckb-next) and its [NXP protocol description](https://github.com/ckb-next/corsair-protocol).
- [OpenLinkHub](https://github.com/jurkovic-nikola/OpenLinkHub), commit `4bf0a06`.
- [PeriHub](https://github.com/hex-dump/perihub), commit `acb5933`: LED counts and polling rates compared between sources, with reports from keyboard owners.
- [freeRGB](https://github.com/leotrax3d/freeRGB), commit `581efd4`: K70 CORE.
- [HeadsetControl](https://github.com/Sapd/HeadsetControl), Void, Virtuoso, and Void V2 headsets.
- [SignalRGB Plugins](https://gitlab.com/signalrgb/signal-plugins), Bragi LED order and properties.
- [m75tool](https://github.com/XPookachu/m75tool), report lengths and mode behavior on M75.

Run `cargo test --locked -p corsair --lib`.
