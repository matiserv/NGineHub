# USB regression samples for Logitech, SteelSeries and ASUS

These tests cover selected fields or transfers for **21 catalogue names**. Five have public USB captures and 16 have HID logs. A row counts once even if two connections appear in the source. Product IDs identify the catalogue entry, including when a receiver carried the actual exchange. The tests run against local protocol code without connecting to a device. They do not establish physical support, timing, complete LED placement, successful writes or persistence.

## Logitech

The [HID++ tests](../integrations/life/device/src/gadget/tests/captures.rs) use the observed feature `8100`, function 0, to check the onboard profile descriptor for 14 mice. They feed the response header and descriptor through `Call::answer` and `Shape::parse`. They first require rejection of the original client's software ID, then replace only that nibble with NGineHub's ID. A truncated reply must also be rejected. Profile count, button fields, sector length and G-Shift are checked separately. Button counts describe profile storage and can include wheel actions.

| Logitech product | PID | Profiles | Button fields | Bytes per sector | Source |
| --- | --- | ---: | ---: | ---: | --- |
| G502 | C07D | 3 | 11 | 256 | [ratbag-toolbox USB capture](https://github.com/libratbag/ratbag-toolbox/blob/master/dumps/logitech/g502-init.pcapng) |
| G502 Proteus Spectrum | C332 | 3 | 11 | 256 | [LGS startup USB capture](https://github.com/MatMoul/g810-led-resources/blob/master/dumps/g502-spectrum/lgs_program_startup.pcap) |
| G Pro Wireless | C088 | 5 | 8 | 255 | [libratbag #729, Initial.Start.pcapng.gz](https://github.com/libratbag/libratbag/issues/729) |
| G502 HERO | C08B | 5 | 11 | 256 | [libratbag #1205](https://github.com/libratbag/libratbag/issues/1205) |
| G502 LIGHTSPEED | C08D | 5 | 11 | 255 | [libratbag #1051](https://github.com/libratbag/libratbag/issues/1051) |
| G502 X PLUS | C095 | 5 | 11 | 255 | [libratbag #1770](https://github.com/libratbag/libratbag/issues/1770) |
| G903 HERO | C091 | 5 | 12 | 255 | [libratbag #774, both cable and receiver](https://github.com/libratbag/libratbag/issues/774) |
| G900 | C081 | 5 | 12 | 256 | [libratbag #1847](https://github.com/libratbag/libratbag/issues/1847) |
| G903 | C086 | 5 | 12 | 256 | [libratbag #1193](https://github.com/libratbag/libratbag/issues/1193) |
| G102/G203 LIGHTSYNC | C092 | 1 | 6 | 255 | [libratbag #1056](https://github.com/libratbag/libratbag/issues/1056) |
| G203 | C084 | 1 | 6 | 256 | [libratbag #1121](https://github.com/libratbag/libratbag/issues/1121) |
| G403 HERO | C08F | 1 | 6 | 256 | [libratbag #1654](https://github.com/libratbag/libratbag/issues/1654) |
| G402 | C07E | 1 | 8 | 1,024 | [libratbag #664](https://github.com/libratbag/libratbag/issues/664) |
| G703 HERO | C090 | 5 | 6 | 255 | [Solaar #2505](https://github.com/pwr-Solaar/Solaar/issues/2505) |

The three USB captures also supply DPI range data for feature `2201` and lighting discovery for `8070`. Both G502s report 50–12,000 DPI and G Pro Wireless reports 100–25,600 DPI in steps of 50. The original G502 returns feature index zero for `8070`. The two RGB mice present the same effects in different orders. The test checks the reported order in both zones. Discovery responses are reduced to fields the driver consumes.

| Additional Logitech product | PID | What the test checks | Source |
| --- | --- | --- | --- |
| G815 | C33F | Group and individual LED commands, G1–G5, logo, backlight, previous, play, next and mute addresses, RGB values and commit | [G815 USB captures](https://github.com/MatMoul/g810-led-resources/tree/master/dumps/g815) |
| G915 | C33E | Battery voltage feature v3 at index 7, 4,185 mV and charging flag. Per-key lighting v2 at index 11 | [Solaar #2253](https://github.com/pwr-Solaar/Solaar/issues/2253) |
| G PRO keyboard | C339 | Feature `8080` advertises 105 slots but key enumeration skips HID `53–63`. Both session types now omit the keypad. Mouse and headset variants are outside this result. | [PeriHub #365](https://github.com/hex-dump/perihub/issues/365) |
| G600 | C24A | [Active profile and third profile report](../integrations/life/device/src/report_mouse.rs), including colour, four DPI stages and default stage | [libratbag #1307](https://github.com/libratbag/libratbag/issues/1307) |
| G9x MW3 Edition | C249 | [HID++ 1.0 register reads](../integrations/life/device/src/legacy_mouse/tests.rs) for both axes at 2,500 DPI and a 1 ms polling interval | [libratbag #959, ratbagd-45e00ac.log](https://github.com/libratbag/libratbag/issues/959) |

The G815 samples are `G815-keys-G1_G5-FD7600`, `G815-keys-logo-FD7600` and `G815-keys-Backlight_rev_play_fwd_mute-8D40FF`. The test constructs a reduced availability bitmap. The captured software uses padding or an end marker for spare fields. NGineHub repeats an addressed zone in those fields. This test compares the active arguments and commit operation, leaving padding compatibility for physical verification.

## SteelSeries and ASUS

| Product | Evidence | What the test checks |
| --- | --- | --- |
| Rival 310, 1038:1720 | [ratbag-toolbox USB capture](https://github.com/libratbag/ratbag-toolbox/blob/master/dumps/steelseries/rival310-init.pcapng) | [Interface 0 and HID report types](../integrations/steel/core/src/mice.rs). Both DPI stages (800 and 1,600), 1,000 Hz and save use 64-byte Output reports. Default buttons and both LED zones use 262-byte Feature reports. |
| ROG Chakram X, 0B05:1A1A wireless | [G-Helper #2692](https://github.com/seerge/g-helper/issues/2692) | [Power query and response](../integrations/asus/src/protocols/mouse/tests.rs). The `12 07` query receives `FF AA` while unavailable and later a valid 58% response. The optional reading remains absent on refusal. |

Rival 310 originally used a short Output report for buttons. Its [new profile](../integrations/steel/core/data/mice.json) scopes the captured report types and lengths to PID `1720`. The Howl and PUBG editions keep their existing settings. The test compares whole DPI, polling, button and save payloads independently of transfer order. For LEDs only the report type, length, command and zone match the capture, which used an animation. The HID API's leading zero is separate from the recorded USB payload.

For Chakram X the power data and refusal come from separate points in the log. The remaining fields in the simulated read are synthetic. The test uses HIDAPI's convention for unnumbered reports and makes no claim about the wired model's battery.

## Running these tests

From a Windows checkout run `cargo test --locked -p lifengine-device -p steelngine-core -p asus --lib`. Source recordings, unrelated traffic and device serial numbers are not bundled. Only the small sets of protocol facts exercised by the tests are kept in the source tree.
