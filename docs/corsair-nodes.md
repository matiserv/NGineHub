# Corsair Lighting Node, Commander PRO, LS100 and LT100

CorsNGine controls these seven USB devices directly on Windows. The driver sends RGB frames and returns lighting control to the device when the effect stops. It leaves fan speed, temperature probes, firmware, brightness registers and stored lighting profiles alone.

## Set up the outputs

Select the controller in the ARGB settings. Each USB instance has its own saved outputs. Set the **physical length** to the address count of the whole chain. Set **active LEDs** to shorten an effect while still sending black to the remaining addresses. On a two-channel model a physical length of zero skips that output completely. Use the LED test to check direction and length before enabling an effect: all active LEDs light up, the first one red and the last one green.

### Several controllers

Two or more identical controllers work side by side. Each one has its own entry, for example **Corsair Lighting Node CORE #2**, with its own outputs and its own effect. A controller without an effect is never opened and keeps showing the effect saved in it, which looks like the manufacturer's mode. Choose an effect for each controller, or add each one to the shared layout in RGB Studio. LED strips start outside the 2D layout, so look for them in the list below it.

If one controller stays in its own mode although it has an effect, open its page. The page says whether another program controls the lights or the controller cannot be reached.

| Controller | USB ID | Outputs | Addresses per output | Total limit | Reset values |
|---|---|---:|---|---:|---|
| Lighting Node CORE | `1B1C:0C1A` | 1 | 1–204 | 204 | 8 |
| Lighting Node PRO | `1B1C:0C0B` | 2 | 0–204 | 204 | 10, 0 |
| Commander PRO | `1B1C:0C10` | 2 | 0–204 | 408 | 10, 0 |
| Obsidian 1000D | `1B1C:1D00` | 2 | 0–204 | 408 | 10, 0 |
| SPEC OMEGA RGB | `1B1C:1D04` | 2 | 0–204 | 204 | 10, 0 |
| LS100 | `1B1C:0C1E` | 2 | 0–138 | 192 | 84, 0 |
| LT100 | `1B1C:0C23` | 1 | 27, 54, 81 or 108 | 108 | 54 |

These are address limits. Observe the power and wiring limits for your actual devices. Reset restores the defaults in the table. The driver does not scan for fans or reprogram the controller to discover its layout.

The [OpenLinkHub device registry](https://github.com/jurkovic-nikola/OpenLinkHub/blob/main/src/devices/devices.go) routes the Obsidian 1000D to Commander PRO and SPEC OMEGA RGB to Lighting Node PRO. The corresponding software limits apply to these case controllers. Count factory lighting when setting up the chain. Firmware and physical wiring can impose additional limits.

* **Node CORE** has six sockets on one serial chain. Use consecutive sockets starting with 1. A gap interrupts the data path. Three QL120 fans with 34 LEDs each use 102 addresses. Six use 204. See [Corsair’s wiring instructions](https://help.corsair.com/hc/en-us/articles/360042572531-Lighting-Node-Core-How-to-Install-a-Lighting-Node-Core) and [QL120 specifications](https://www.corsair.com/us/en/p/case-fans/co-9050098-ww/icue-ql120-rgb-120mm-pwm-triple-fan-with-lighting-node-core-co-9050098-ww).
* **Node PRO and Commander PRO** can drive a separate chain on each output. A chain can use a six-fan RGB hub. A parallel splitter mirrors each address across its branches, so count the longest branch once. Two chains of 102 addresses each fit both controllers. Two chains of 204 require a Commander PRO. The limits follow [OpenLinkHub Node PRO](https://github.com/jurkovic-nikola/OpenLinkHub/blob/main/src/devices/lnpro/lnpro.go), [Commander PRO](https://github.com/jurkovic-nikola/OpenLinkHub/blob/main/src/devices/cpro/cpro.go) and [CorsairLightingProtocol’s controller table](https://github.com/Legion2/CorsairLightingProtocol/wiki/How-to-use-Corsair-fans-or-other-hardware).
* **LS100** starts with two 15-LED and two 27-LED strips on the first output. The [Corsair LS100 manual](https://assets.corsair.com/image/upload/corsairmedia/sys_master/productcontent/iCUE_LS100_QSG.pdf#page=3) gives a limit of 138 per channel and 192 across both. With 138 on one channel the other has 54 left. These hardware limits take precedence over the smaller combinations in community iCUE tables.
* **LT100** exposes 27 addressable groups per tower through this protocol. The starter pair uses 54 groups. Up to four towers share one chain. [Corsair’s manual](https://assets.corsair.com/image/upload/corsairmedia/sys_master/productcontent/EU_iCUE_LT100_StarterKit_49_002022_AA.pdf#page=3) counts 46 physical LEDs in each tower. The 27-address grouping follows [OpenLinkHub LT100](https://github.com/jurkovic-nikola/OpenLinkHub/blob/main/src/devices/lt100/lt100.go) and the [controller table](https://github.com/Legion2/CorsairLightingProtocol/wiki/How-to-use-Corsair-fans-or-other-hardware). Use the tower button for hardware detection after changing the wiring, then set the matching address count in the app.

## HID and ownership

The [driver](../integrations/corsair/src/protocols/node.rs) matches the exact USB instance and requires one suitable HID collection. Windows supplies the outgoing report size. The driver accepts 63 or 64 bytes of payload and uses report number zero. It checks acknowledgments with a bounded wait. The [Linux Commander PRO driver](https://github.com/torvalds/linux/blob/master/drivers/hwmon/corsair-cpro.c) documents the 63-byte payload and 16-byte status reply. [liquidctl](https://github.com/liquidctl/liquidctl/blob/main/liquidctl/driver/commander_pro.py) also maps Node CORE, Node PRO and Commander PRO to one, two and two LED channels.

| Command | Use |
|---|---|
| `38 channel 02` | Select direct control for one output. |
| `32 channel start count component data…` | Write up to 50 values. Components 0, 1 and 2 are red, green and blue. Offsets restart at zero for each output. |
| `33 FF` | Show the prepared colors. During a static effect, refresh about every five seconds. |
| `38 channel 01` | Return the claimed output to its firmware effect, followed by a refresh. |

The packet layout and refresh behavior are based on [OpenRGB’s direct mode](https://github.com/CalcProgrammer1/OpenRGB/blob/master/Controllers/CorsairLightingNodeController/CorsairLightingNodeController.cpp) and [OpenLinkHub Node CORE](https://github.com/jurkovic-nikola/OpenLinkHub/blob/main/src/devices/lncore/lncore.go). Only the commands in the table are used. The hardware effect configuration sequence described by the [liquidctl guide](https://github.com/liquidctl/liquidctl/blob/main/docs/corsair-commander-guide.md) is outside the live path. No code from these projects was incorporated.

CorsNGine stops writing if it detects iCUE, its device service or an external OpenRGB session. It also avoids forcing hardware mode while one of these programs owns lighting. A short [shared Windows mutex](https://github.com/EvanMulawski/FanControl.CorsairLink#readme) protects individual request and reply pairs from other software that observes the same convention. Close any other RGB utility that independently sends colors.

The device page names the program that holds the lights. Quit iCUE completely, including its service. NGineHub checks once a second and resumes on its own. To retry at once, select **Reload CorsNGine** in RGB Studio or the reload button on the integrations page.

## Verification

Run `cargo test --locked --offline -p corsair --lib protocols::node`. The tests use simulated HID ports and check limits, geometry, payload sizes, offsets, color planes, keepalive, contention, malformed replies, timeouts and release. No physical unit was tested for this change. In particular, firmware-specific acknowledgments, actual color order, the LT100 group mapping and restoration of the previous standalone effect still need hardware verification.
