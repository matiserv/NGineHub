# Corsair USB evidence in v0.4.4

The offline tests cover selected operations on **19 models** with vendor ID `1B1C`. The two K57 USB IDs count as one keyboard. Six models have packet captures, two have textual extracts from captures and eleven have HID logs. A recording covers only the fields listed below. No device received commands during the tests.

On Windows, run `cargo test -p corsair captures`. The [test port and Bragi cases](../integrations/corsair/src/protocols/captures.rs) and [NXP cases](../integrations/corsair/src/protocols/nxp/mouse/captures.rs) reconstruct individual requests and responses from measured field values, in the order NGineHub requests them. Tests compare output bytes, report ID, transfer type and padding, then feed the replies through production decoders. HID transport, timing, physical lights, buttons, reconnects and persistence still need hardware tests. No original capture files are bundled.

## USB captures

| Model | PID | Public source and check |
| --- | --- | --- |
| K100 AIR Wireless | 1BAB | [ckb-next #907](https://github.com/ckb-next/ckb-next/issues/907), `icue-space445566.pcapng`. The 1024-byte exchanges give 92% battery, 100% brightness, Windows key unlocked, 1000 Hz and a 15-minute sleep interval. |
| K100 RGB | 1B7C | [ckb-next #651](https://github.com/ckb-next/ckb-next/issues/651), `usbpcap_corsair_k100.pcapng.gz`. Brightness 720 in the 1024-byte SET and its successful reply. |
| K57 RGB Wireless | 1B6E, 1B62 | [ckb-next #505](https://github.com/ckb-next/ckb-next/issues/505), `usb_corsair_k57.zip`. Wired brightness level 2, receiver child mask 2, slot 1 keyboard ID, battery and brightness level 1. |
| K70 RGB RAPIDFIRE | 1B38 | [ckb #319](https://github.com/ccMSC/ckb/issues/319), `K70RGBRapidfire.pcap`. The identity reply reports a 1 ms polling interval. |
| K95 RGB PLATINUM | 1B2D | [ckb-next #730](https://github.com/ckb-next/ckb-next/issues/730), `k95_white_static.pcapng`. A profile-file reply must be rejected during identification. The positive polling test uses the separate [1B2D identity log](https://github.com/ckb-next/corsair-protocol/blob/master/sniffs/1b2d-en-US-jerryaldrichiii.txt). No profile-file writes are implemented. |
| IRONCLAW RGB Wireless | 1B4C | [Electro707 captures](https://github.com/Electro707/Ironclaw_Wireless_Reverse_Engineering/tree/master/Wireshark%20Captures) linked from [ckb-next #620](https://github.com/ckb-next/ckb-next/pull/620). Battery from Startup 1, angle snapping on, 2 ms polling code 3 and SET acknowledgments. |

## Extracts from USB captures

| Model | PID | Public source and check |
| --- | --- | --- |
| SCIMITAR RGB | 1B1E | [PeriHub #298](https://github.com/hex-dump/perihub/issues/298). Identity, three enabled regular stages, active stage 3, five little-endian stored DPI values from 400 to 6000 and a green stage indicator. The OS routing of replies across interfaces remains untested. |
| SCIMITAR ELITE RGB | 1BE3 | [OpenMouse property trace](https://github.com/OpenMouse-Project/mouse-protocol/blob/main/captures/corsair-scimitar-rgb-elite/properties.hex). Product ID and separate 1200/1500 DPI axis writes acknowledged on 128-byte Bragi reports. The similarly named 1B8B uses another protocol. |

## HID logs

| Model | PID | Public source and check |
| --- | --- | --- |
| K55 RGB PRO | 1BA4 | [PeriHub #281](https://github.com/hex-dump/perihub/issues/281). Hardware mode 1 and polling code 4 on 64-byte reports. |
| K70 PRO TKL | 2B14 | [PeriHub transcript](https://github.com/hex-dump/perihub/blob/main/crates/perihub-core/tests/fixtures/transcripts/corsair-k70-pro-tkl.json). Hardware mode 1 and polling code 4 on 256-byte reports. |
| KATAR PRO XT | 1BAC | [PeriHub transcript](https://github.com/hex-dump/perihub/blob/main/crates/perihub-core/tests/fixtures/transcripts/corsair-katar-pro-xt.json). Hardware mode 1, polling code 4 and 1500 DPI on X. |
| HARPOON RGB | 1B3C | [PeriHub transcript](https://github.com/hex-dump/perihub/blob/main/crates/perihub-core/tests/fixtures/transcripts/corsair-harpoon-rgb.json). NXP identity and 1 ms polling. |
| K70 LUX RGB, K70 RGB | 1B33, 1B13 | [K70 LUX RGB](https://github.com/ckb-next/corsair-protocol/blob/master/sniffs/1b33-adgelbfish.txt) and [K70 RGB](https://github.com/ckb-next/corsair-protocol/blob/master/sniffs/1b13-de-DE-fleischie.txt). NXP identity and 1 ms polling. |
| M65 RGB, M65 PRO RGB, GLAIVE RGB | 1B12, 1B2E, 1B34 | [M65](https://github.com/ckb-next/corsair-protocol/blob/master/sniffs/1b12-fleischie.txt), [M65 PRO](https://github.com/ckb-next/corsair-protocol/blob/master/sniffs/1b2e-ZirconiumX.txt) and [GLAIVE](https://github.com/ckb-next/corsair-protocol/blob/master/sniffs/1b34-jerryaldrichiii.txt). Identity fields and 1 ms polling, including the GLAIVE's nonzero third byte. |
| NIGHTSWORD RGB | 1B5C | [OpenMouse logs and hardware probes](https://github.com/OpenMouse-Project/mouse-protocol/tree/main/captures/corsair-nightsword). Firmware 3.41, active stage 2, 800/2400/5700 DPI, empty slot 4, lift height, snapping and RGB. A constructed 1000 DPI edit checks the measured write byte order. |
| IRONCLAW RGB wired | 1B5D | [OpenMouse hidraw log](https://github.com/OpenMouse-Project/mouse-protocol/tree/main/captures/corsair-ironclaw-rgb). Firmware 3.24, stage 1 at 1600 DPI, mask 3, unknown lift height. Synthetic populated slots 2 and 3 exercise the upper bound. |

## Changes to NXP settings

The [NIGHTSWORD observations](https://github.com/OpenMouse-Project/mouse-protocol/blob/main/captures/corsair-nightsword/PROTOCOL.md) and [wired IRONCLAW observations](https://github.com/OpenMouse-Project/mouse-protocol/blob/main/captures/corsair-ironclaw-rgb/README.md) identify a different sensor path for these two USB IDs. The driver uses 64-byte Feature reports on usage `FFC2:04`, selects live profile `00`, reads DPI high byte first and writes it low byte first. It checks the device identity again before a write. Regular stages stop at the first uninitialized entry. Wired IRONCLAW supports at most three regular stages plus the reserved sniper position.

Immediately before sending changes, the driver reads the live controls again. A changed value or an added or missing control cancels the entire operation before the first SET. Synthetic regression cases cover a newly empty IRONCLAW stage and a concurrent NIGHTSWORD colour change. The device does not provide an atomic transaction. A later interruption can still leave a partial edit.

Treat these settings as temporary. The NIGHTSWORD loses them on power loss and persistence on wired IRONCLAW has not been established. Polling rate is shown as information for these two IDs because changing it can reconnect the device and discard the active settings. Other NXP mice retain their stored-profile path.
