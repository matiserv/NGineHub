# ScreenNGine display adapters

## Set up a display

1. In NGineHub open **Tools → Screens**. In Polish the path is **Narzędzia → Ekrany**. In a standalone brand window **Screens** appears in the title bar once a display is detected. A supported device also has a shortcut to its own display or display list.
2. Select the physical screen. Check its name, size and short identifier when several devices look alike. Each surface has a separate project. Without a display the page only says what to connect.
3. Under **Layout**, pick a ready-made view or a widget from **Add widget**. The pictures come from the same renderer as the display and use sample data. A view opens on a new page. Select a widget in the preview, drag it or move it with the arrow keys. Hold **Shift** for larger steps. **Delete** removes the selection and **Ctrl+Z** undoes an edit. Choose the active page from its thumbnail. Use **Display settings** for brightness, rotation, notifications, pixel shifting and idle blanking where available.
4. Select **Apply** to save the project and show it on the display. **Display settings → Return the display to the device** stops the output and keeps the project. The table below describes the fallback for each model.

![Display editor showing the selected page, widget settings and an OLED preview](images/screens-en.png)

Output on these devices currently requires Windows. If you unplug a display with unsaved edits, the editor keeps the preview and blocks saving until you reconnect it. If another window has changed the saved project, **Reload saved** discards your draft and opens that version. A read error blocks saving to protect the existing file. A temporary session SDK layout takes priority while its lease is valid. Releasing it restores the saved selection.

The table lists the Logitech and Corsair adapters. See also [SteelSeries OLED](screen-oled.md) and [Razer Switchblade](razer-coverage.md) for the main panel and ten key displays on supported Razer models. The [AJAZZ AK820 Pro](#ajazz-ak820-pro) takes single uploads. **No physical screen was used for verification.** The limits below are NGineHub scheduling ceilings. Actual rates depend on rendering and USB transfer time.

| Device | USB VID:PID | Image and transport | Editor limit | When disabled |
| --- | --- | --- | --- | --- |
| Logitech G13 | `046D:C21C` | 160 × 43 monochrome, HID | 10 fps | Session clock if selected, otherwise blank |
| Logitech G15 | `046D:C222` | 160 × 43 monochrome, HID | 10 fps | Same |
| Logitech G15 v2 | `046D:C227` | 160 × 43 monochrome, HID | 10 fps | Same |
| Logitech G510, including USB audio mode | `046D:C22D/C22E` | 160 × 43 monochrome, HID | 10 fps | Same |
| Logitech G19/G19s | `046D:C229` | 320 × 240 RGB565, existing WinUSB | 20 fps | Blank, then close the interface |
| Corsair iCUE LINK AIO LCD | `1B1C:0C4E` | 480 × 480 round color, JPEG over HID | 10 fps | LINK selection when active, otherwise request the hardware display |
| Corsair iCUE LINK XD5 RGB ELITE LCD | `1B1C:0C43` | 480 × 480 round color, JPEG over HID | 10 fps | Same |

## AJAZZ AK820 Pro

On its cable (`0C45:8009` or `0C45:800A`) the AK820 Pro has a 128 × 128 display that stores what you send. It does not take a live layout. Prepare a layout with a picture or one GIF, select **Apply** to save it and then **Send to screen**. An animation can have up to 140 frames. **Set time and show device clock** sets the keyboard's own clock. See [how the transfer works](v0.4.3.md#ajazz).

## Communication and release

- A scan registers the screen without writing to USB. The adapter opens an interface only for an active selection. Close competing software such as LGS, LCDMon, G HUB or iCUE. On conflict the app stops sending data. On loss of the device it drops the session and waits before retrying. Stopping the hub closes the display workers.
- The hub and standalone display workers use an exclusive lock per physical device in the same user data directory. Two programs can edit the project, but only one worker can send frames at a time. Closing the owner lets a waiting worker retry. This lock does not coordinate unrelated vendor software.
- GamePanel requires a vendor collection exposing output report 3, 992 bytes. It packs rows into six vertical pages after a 32-byte header. The legacy clock and editor share one writer. The previous LCD bitmap cannot be read back. The clock setting lasts for this app session.
- G19 requires an existing accessible WinUSB binding with interface 0 and bulk OUT endpoint 02. A matching name alone cannot establish that the binding exists. A stock HID-only installation may show the device without being able to drive its LCD. NGineHub neither changes drivers nor takes over the keyboard interface. The frame has 512 header bytes followed by 153,600 bytes in column order. G19 image data never enters the HID trace.
- LINK LCD and its physical LED ring have separate USB owners. ScreenNGine and the [LINK content controls](corsair-link.md) share the same per-instance display lock. The editor can run without the lighting engine. Each JPEG is split into sequential 1,016-byte chunks with explicit end-of-image marking. Release requests the original display mode without changing the pump speed or hardware brightness.
- These protocols provide complete image transfers. No reliable partial rectangle update has been established. NGineHub skips unchanged display frames, except for a LINK keepalive after eight seconds. JPEG chunks belong to one image and cannot be omitted when a later frame changes. USB diagnostic exports suppress GamePanel pixels and LINK JPEG data.
- The ASUS Cetra II OLED case `0B05:1D17` remains detection only. The headset's control protocol does not document the case pixel format or release sequence. Other Corsair USB product IDs do not inherit LINK control automatically.

## Verification and references

Tests simulate screen loss, retry delay, image packing, row and column boundaries, SDK takeover and return to the saved layout, frame suppression and release. Actual USB binding, color order on physical displays, sustained throughput, wake after sleep and hardware restoration remain to be verified on each model.

Protocol references include [LCDHost GamePanel](https://github.com/linkdata/LCDHost/tree/master/plugins/LH_Lg160x43), [Linux G15 family USB handling](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-lg-g15.c), [G19 USB endpoints](https://github.com/MagicMau/G19USB/blob/main/G19USB/G19Constants.cs), [G19 pixel order](https://github.com/MagicMau/G19USB/blob/main/G19USB/G19Helpers.cs), [G19 frame measurements](https://github.com/endlessmind/Logitech-G19-display-reverse-engineering), [OpenLinkHub LCD selection](https://github.com/jurkovic-nikola/OpenLinkHub/blob/main/src/devices/lcd/lcd.go), [LINK transfer and release](https://github.com/jurkovic-nikola/OpenLinkHub/blob/main/src/devices/lsh/lsh.go) and [Corsair XD5 specifications](https://www.corsair.com/uk/en/explorer/diy-builder/custom-cooling/corsair-icue-link-xd5-rgb-elite-lcd-everything-you-need-to-know/).
