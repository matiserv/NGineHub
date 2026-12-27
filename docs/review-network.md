# LumiNGine on Windows

LumiNGine controls lights and strips on your home network, including WLED, E1.31, Govee, Nanoleaf, and Philips Hue. It only communicates with devices the user has added, without using manufacturer clouds.

**These models still need hardware testing.** Tests check documented packet formats using sockets on a single computer.

## Supported features

| Lights | How to add | Colors | After releasing control |
| --- | --- | --- | --- |
| WLED | search or address | DDP, each LED, 30 to 40 frames per second depending on the LED count, up to 120 by choice | returns WLED effect |
| E1.31 (sACN) | address or entire network, universe, channel, LED count, color order, priority | each LED, up to 40 frames per second | three "end transmission" packets, controller decides next |
| Govee, single color | search or address, after enabling "LAN Control" | entire light, up to 10 frames per second | returns color or white from before takeover, but not scene |
| Govee, segments | as above and segment count in light settings | every segment, up to 20 frames per second | light returns to its scene automatically |
| Nanoleaf Light Panels, Canvas, Shapes, Elements, Lines | search or address, then power button | every panel in its place on the wall, 10 frames per second | returns previous effect, color, or white |
| Philips Hue | search, then bridge button and select entertainment area | every light in the selected area | description in [hue.md](protocols/hue.md) |

WLED, Govee and Nanoleaf lights that were off initially turn off again after release. The app preserves the configured brightness.

## Network

- Device detection reads only the saved list. Searching starts only after clicking and takes about three seconds.
- Discovery accepts only private, link-local and loopback addresses. Other addresses must be entered manually.
- Re-searching refreshes the address, LED count, and layout of added lights. The name remains.
- HTTP requests use no redirects or proxies. They time out after 1.2 seconds and read at most 256 kB.
- The hub sends each frame once. A separate thread repeats it twice immediately, and then once per second, because UDP loses packets, and WLED returns to its effect after 2.5 seconds of silence.
- If a user selects an effect in the Nanoleaf app, the app yields until the user changes something in NGineHub. WLED has its own switch in its app.

## If a light stays dark

The page provides the reason from the last attempt and advises what to do. A successful attempt removes the message.

| Reason | What the user sees |
| --- | --- |
| No response | prompt to check power or re-search |
| Bridge or panels do not accept key | "Connect" button on the light, and the bridge remains in the list |
| Hue zone removed | prompt to remove it from the app |
| Another program controls Hue zone | prompt to stop sync in that app. LumiNGine retries at most once every two minutes |

E1.31 sends no acknowledgments. For WLED and single-color Govee lights, the hub can detect a lost connection only when reconnecting.

## Storage

The list is located in `%LOCALAPPDATA%\NGineHub\network.json`. A corrupted file is an error visible on the page, and the app does not overwrite it. Windows encrypts the Nanoleaf and Hue keys for the current account using DPAPI. They do not appear in messages or errors. The Hue bridge key disappears with its last zone.

Removing a light does not delete the key in the device itself. Revoke it in the manufacturer's app.

## Protocol details

- **WLED**: description from `/json/info`, the key is the MAC address. One DDP packet supports up to 480 LEDs, and only the last packet carries the "show" flag. RGBW strips also receive RGB. WLED calculates white using its own settings. Above 512 points, adjacent LEDs share colors. The matrix retains both dimensions.
- **E1.31**: all 512 channels. An LED never spans two universes. Subsequent universes start from channel 1, just like WLED counts. There is no universe synchronization.
- **Govee**: responses always arrive on port 4002, so only one program can use it at a time. If the port is occupied, colors work, but the app does not know the state before takeover and will not restore it.
- **Nanoleaf**: the second version of the protocol is on port 60222, and the first version is in model NL22. The audio module, controller, and connectors do not receive colors.

## Unsupported features

| What | Reason |
| --- | --- |
| Nanoleaf Essentials | they do not provide the panel layout and do not have this stream |
| Govee segment count read from the light | the light does not provide it |
| RGBW channels in E1.31 | no consensus on computing the white channel |
| IPv6 addresses `fe80::` with interface index | the form does not accept them |

## Open questions

- Which Govee models support the segments mode. The manufacturer does not describe it. LedFx and OpenRGB send the same bytes, but we only know it works for some models.
- How Govee lights display black sent via the standard command and how many commands per second they accept. The manufacturer does not provide a limit.
- Which way Nanoleaf counts layout rotation. Only one source, openHAB, mentions this. A mistake will reverse the effect, but nothing will break.
- Nanoleaf’s recommended frame rate. We could not access the documentation page. Our limit of 10 frames per second follows the shortest transition of 100 ms and a report from the nanoleaf-api author that Shapes drops packets sent more often than every 50 ms.
- Whether Windows displays a firewall prompt. This depends on network settings.

## Sources

We obtained facts about protocols from these places. We did not copy code.

- [WLED](https://github.com/wled/WLED), DDP and E1.31 reception, `/json/info`, live mode exit.
- [DDP description](http://www.3waylabs.com/ddp/).
- [ETC sACN](https://github.com/ETCLabs/sACN) and [sacn for Node](https://www.npmjs.com/package/sacn), packet fields, end marker, and repetition. We could not retrieve the ANSI E1.31 standard text.
- [Govee guide](https://app-h5.govee.com/user-manual/wlan-guide), read via the description in [govee2mqtt](https://github.com/wez/govee2mqtt), because the page requires a browser.
- [LedFx](https://github.com/LedFx/LedFx), Govee segments and Nanoleaf stream.
- [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), Govee and Nanoleaf drivers.
- [openHAB](https://github.com/openhab/openhab-addons), types and rotation of Nanoleaf panels.
- [aionanoleaf](https://github.com/milanmeu/aionanoleaf) and [nanoleaf-api](https://github.com/rowak/nanoleaf-api), pairing, state, and timing for Nanoleaf.

Run `cargo test --locked -p network --lib`.
