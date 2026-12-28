# USB checks for Razer and Genesis

These are offline checks. The test binary never opens a USB device. No upstream
capture, driver or vendor configuration block is bundled with the application.

## Razer matrix uploads

The [row tests](../integrations/razer/src/settings/protocol/matrix/captures.rs)
exercise the same encoder as manual matrix edits. The regular suite includes
individual observed rows. An additional replay compared all 69,271 full
`0F 03` uploads in the five archives below, including unlit and repeated rows.
For each upload, the test supplies the row number and logical RGB values to
the encoder and compares all 90 resulting bytes to the USB transfer. This checks
transaction, length, addressing, channel order, padding and checksum. It cannot
establish which physical key a controller address lights.

| PID (VID 1532) | Device and capture source | Archive | Rows | Length | Last column |
|---|---|---|---:|---:|---:|
| 0228 | [BlackWidow Elite](https://github.com/openrazer/openrazer/issues/684) | [Razer.PCAPs.zip](https://github.com/openrazer/openrazer/files/2419572/Razer.PCAPs.zip) | 12,006 | 71 | 21 |
| 025D | [Ornata V2](https://github.com/openrazer/openrazer/issues/1187) | [ornata.zip](https://github.com/openrazer/openrazer/files/5433899/ornata.zip) | 9,658 | 71 | 21 |
| 025E | [Cynosa V2](https://github.com/openrazer/openrazer/issues/1240) | [test_pcaps.zip](https://github.com/openrazer/openrazer/files/5211111/test_pcaps.zip) | 5,112 | 71 | 21 |
| 0257 | [Huntsman Mini](https://github.com/openrazer/openrazer/pull/1431) | [wiresharkRazer.zip](https://github.com/openrazer/openrazer/files/5945193/wiresharkRazer.zip) | 15,495 | 50 | 14 |
| 0266 | [Huntsman V2 Analog](https://github.com/openrazer/openrazer/issues/1458) | [Synapse Open](https://github.com/openrazer/openrazer/files/6136692/Razer.Huntsman.v2.USB.Cap.-.Synapse.Open.tar.gz) | 27,000 | 74 | 22 |

All five use transaction `1F` for full rows. The Mini uses a 50-byte
argument length. Its activation command uses transaction `3F`. The Analog has 22 editable columns and a
final black triplet on the wire. That extra address stays outside saved
settings. On the Elite, the isolated Escape and Space traces use zero-based
coordinates (0, 1) and (5, 6).

The replay excludes short single-address writes, replies and mode transitions.
In particular, Ornata V2 and Huntsman V2 Analog show pairs of six-byte
`0F 02` commands around a frame. Their equivalence to the driver's separate
12-byte activation command is unverified. Activation, timings and the physical
result still need hardware checks.

### Reproduce the full replay

Extract the five archives into separate folders named by lowercase PID under
a local `captures` directory. Run this Python snippet from the repository root.
It reads only the little-endian pcapng layouts used by those archives, selects
USBPcap or usbmon HID SET_REPORT transfers and pipes the binary reports to the
ignored Rust test in table order. No capture is sent back to hardware.

```python
from pathlib import Path
import struct
import subprocess

def rows(data):
    pos = 0
    while pos < len(data):
        kind, size = struct.unpack_from("<II", data, pos)
        if not 12 <= size <= len(data) - pos:
            raise ValueError("Invalid pcapng block")
        if kind == 6:
            length = struct.unpack_from("<I", data, pos + 20)[0]
            p = data[pos + 28:pos + 28 + length]
            if (length == 154 and p[8:10] == b"S\x02") or (length == 126 and p[:2] == b"\x1c\0"):
                setup = p[40:48] if length == 154 else p[28:36]
                report = p[-90:]
                if (setup[:4] == bytes.fromhex("21 09 00 03") and setup[6:] == b"\x5a\0"
                        and report[6:8] == b"\x0f\x03" and report[5] > 8):
                    yield report
        pos += size

reports = b"".join(row for pid in ("0228", "025d", "025e", "0257", "0266")
                   for path in (Path("captures") / pid).rglob("*.pcapng")
                   for row in rows(path.read_bytes()))
subprocess.run(["cargo", "test", "-p", "razer", "--lib", "replay_public_rows",
                "--", "--ignored"], input=reports, check=True)
```

## Genesis Thor 230 TKL, 331A:5020

The [public project](https://github.com/tparzonka/thor230-rgb#vendor-derived-data)
provides extracted data and measurements. The original pcapng files are private.
The [controller snapshot](https://github.com/tparzonka/thor230-rgb/blob/main/tests/data/thor230_ctrl.bin)
is an OpenRGB descriptor. Its ordered list of 87 LED addresses matches the
NGineHub ANSI layout. The [extracted configuration](https://github.com/tparzonka/thor230-rgb/blob/main/templates.py)
also agrees for all 51 ordinary HID entries with selector zero in block `04 D4`.
The other selectors include remapped keys and modifiers.

The [Thor tests](../integrations/genesis/src/thor230.rs) follow named keys from
the lighting map into synthetic 382-byte feature reports. The
[published observations](https://github.com/tparzonka/thor230-rgb/blob/main/docs/NOTES.md)
describe report `08 0A 7A 01`, 126 RGB triples and a column stride of six.
There is no public raw live stream for the Razer-style byte comparison.
Only the selected device's interface 1, usage FF00:01 and feature 08 qualify.
The driver excludes the Lite PID, configuration reports 05 and 06, saved mode
changes and flash writes. Select Static and exit OemDrv before using live RGB.
