# Corsair iCUE LINK on Windows

CorsNGine drives the System Hub (`1B1C:0C3F`) and the AIO (`1B1C:0C4E`) or XD5 (`1B1C:0C43`) pump display independently. Each USB instance has its own settings. The physical ring around the LCD belongs to the hub. The pixels inside it belong to the separate LCD device.

## Set up lighting

1. Close iCUE and other lighting programs. **Do not proceed if another program manages cooling through this hub.** LINK software mode applies to the whole controller. Select **LINK → Read layout** to opt in for this connection. The driver requires a recognized mode reply, checks for an existing owner, enters software mode to read the layout and requests the hardware profile back. Disconnecting or restarting clears the opt-in. Unknown mode replies block access.
2. Check the firmware, module names, positions, visible LED counts and brightness ceiling. Module numbers include empty positions. Each lit module appears in the shared ARGB settings under its physical port and slot. The hub fixes its length. Set the active LED count, direction or channel order there. Use the end test to check the selected range.
3. Choose a device effect or shared RGB. Starting lighting reads the real layout again. After changing modules, stop lighting and read the layout again. Settings stay with the port and slot. Verify the range before reusing a slot with a different model.

| Module | Type / variants (hex) | RGB addresses |
|---|---|---:|
| QX RGB, LX RGB | 01/00, 02/00 | 34, 18 |
| RX RGB MAX, RX RGB | 03/00, 0F/00 | 8 each |
| RX MAX, RX, VRM fan | 04/00, 13/00, 10/00 | 0 |
| H100i, H115i, H150i, H170i | 07 / 00–05 | 20 |
| TITAN 240, 280, 360, 420 | 11 / 00–05 | 20 |
| AIO LCD ring | 06/00 | 24 |
| XC7 ELITE, XG7 RGB | 09/00–01, 0D/00 | 24, 16 |
| XD5 ELITE, XD6 ELITE | 0C/00, 19/00 | 22 each |
| 9000D RGB AIRFLOW, 5000T RGB | 05/01, 05/02 | 22, 160 |

With an LCD cap, the AIO exposes 16 visible LEDs. The wire frame keeps the four covered positions black. The internal XD5 LCD entry (0E/00) adds no second ring. XG3 HYBRID (0A/00) and ORIGIN OA (14/00) occupy a slot with zero LED addresses. Unsupported combinations, including adapters with configurable lengths, stop RGB on that hub. Guessing their length would shift all later colours. The LINK tab identifies the unknown type, variant and position.

The [Corsair firmware 2.4 notes](https://www.corsair.com/ca/en/explorer/diy-builder/blogs/addressing-over-current-protection-issues-expanding-the-icue-link-system-hub-to-24-devices/) describe the move from 7 to 12 devices per port. The driver accepts up to 14 slots before 2.4 and 24 from 2.4. Both channels use the stricter of the slot and LED limits. Each slot beyond seven on the busiest port subtracts ten percentage points down to 10%. A port with 239–340 addresses caps both at 66%, 341–442 at 33%, and more at 10%. Firmware may reduce brightness further.

## Pump LCD

Open **Tools → Screens**, choose the pump LCD, set up a layout and select **Apply**. This [display project](screen-devices.md) runs independently of lighting and takes priority over LINK content.

When no layout is applied, an active LINK lighting effect can still show its original ring, local 24-hour clock or photo. The selected effect supplies the ring colours. An all-black frame blanks the display. Rotation and brightness change the pixels in software. To release the LCD, choose **Display settings → Return the display to the device** in Screens and return to the device effect.

The original LINK photo importer accepts JPEG, PNG, BMP and the first frame of a GIF up to 16 MiB and 4096 × 4096 pixels. It centre-crops to a square and stores a 480 × 480 RGB copy and settings under `%LOCALAPPDATA%\NGineHub\link-lcd`. The copy contains neither the source path nor metadata. **Remove photo** rewrites the settings without the image. Diagnostics suppress the JPEG payload and serial numbers in the hub inventory. For the shared editor, see [ScreenNGine media limits](screen-renderer.md#local-media).

## Protocol and limits of verification

The [hub driver](../integrations/corsair/src/protocols/link.rs) selects HID FF42/01 with a 512-byte payload. It reads firmware, enters software mode, reads resource 36 and writes packed RGB to resource 22 in up to 508-byte chunks. A short Windows mutex coordinates with cooperating monitors. Only lighting, enumeration and mode commands are implemented. The software mode applies to the whole hub. NGineHub sends no pump, fan speed, curve, configuration or flash writes. The driver requests hardware mode on release and on failed initialization after takeover. It yields without further writes when it detects iCUE or external OpenRGB.

The [LCD driver](../integrations/corsair/src/protocols/link/lcd.rs) requires one vendor collection on interface 0 or a single-interface device with no number. It sends a 480 × 480 JPEG at up to 10 frames/s using 1024-byte reports with 1016 data bytes. Frame numbering never wraps within an image. Two feature reports request restoration of hardware display mode. Other LCD product IDs are excluded.

Packet and model references include [LinkMystic's hardware list](https://github.com/woo-jobradovic/linkmystic/blob/main/docs/SUPPORTED_HARDWARE.md), [hub format](https://github.com/woo-jobradovic/linkmystic/blob/main/src/engine/proto/link.js), [LCD format](https://github.com/woo-jobradovic/linkmystic/blob/main/src/engine/proto/lcd.js), [OpenRGB's module assignments](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/master/Controllers/CorsairICueLinkController/CorsairICueLinkProtocol.h) and [OpenLinkHub's startup and release behaviour](https://github.com/jurkovic-nikola/OpenLinkHub/blob/main/src/devices/lsh/lsh.go). This is an independent Rust implementation. No source code or themes from those projects are included.

Run `cargo test --locked --offline -p corsair --lib protocols::link` and `cargo test --locked --offline -p ngine-core --lib privacy::tests::`. These tests use simulated HID reports, image encoding and decoding, and temporary settings. **No physical LINK device was used.** Firmware-specific replies, cable layouts, fan behaviour during software mode, colours, frame rates and the actual return to autonomous operation still require hardware verification.
