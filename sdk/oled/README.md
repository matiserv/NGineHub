# NGineHub OLED SDK

Display a match result, compilation progress, or your own drawing temporarily. The app passes the content to the local SteelNGine engine. The engine handles the device and returns to the normal view after the set time.

CPython 3.11 or newer is sufficient. The client uses the built-in Windows `_winapi` module. Drawing and offline testing also work outside of Windows. No packages need to be installed via pip.

## Offline preview

Unzip the archive and open a terminal in the directory with the `demo.py` file. In the repository, this is `sdk/oled`.

```powershell
python demo.py --progress 75
python demo.py --text "Build complete"
```

Without `--screen` the example shows a bar or text in the terminal. SteelNGine handles the font and scrolling on the device.

## First text on the device

1. In NGineHub open **Tools → Screens** or use **Screens** in the title bar of the standalone SteelNGine window, which appears once a display is detected. Choose a supported SteelSeries OLED and turn on **Use ScreenNGine**.
2. Open **Display settings**, enable **App content (OLED SDK)** and select **Apply**. Approve each display separately, even if you previously shared a keyboard or station in the older editor. The permission is now tied to the physical display.
3. Run `python demo.py --list`. The command provides identifiers, sizes, and names of the shared screens.
4. Use the identifier from the list. For example, `keyboard` means the keyboard screen, and `station` means the station screen.

```powershell
python demo.py --screen keyboard --text "3 laps left" --ttl-ms 5000
python demo.py --screen station --progress 75 --ttl-ms 3000
python demo.py --screen station --clear
```

Only the primary keyboard and station selected by the engine can receive this stream. Each screen stores the last SDK content until it expires, an application replaces it or a client sends `clear`. GameSense, active status overlays and idle blanking can take precedence. To revoke access, switch off **App content (OLED SDK)** and select **Apply**. Disabling **Use ScreenNGine** and applying also revokes access. This setting is independent of the session SDK permissions.

## Custom script

Copy [oled.py](oled.py) next to your file. `screens()` returns a list of `Screen` objects with `id`, `name`, `width`, and `height` fields. You can pass a screen object or its identifier to the `text`, `frame`, and `clear` methods.

```python
from oled import OLED, OLEDError

client = OLED()
try:
    client.text("keyboard", "Download\n75%", ttl_ms=3000)
except OLEDError as error:
    print("OLED error", error.code)
```

Send one to four lines separated by LF (`\n`). The text must contain no more than 256 Unicode characters in total. Whitespace-only strings, tabs and CR are invalid. The default duration is 2000 ms. Choose a value from 100 to 30 000 ms.

### One bit per pixel

The following script draws a frame, diagonal, and square. Dimensions are taken from the selected screen.

```python
from oled import OLED

client = OLED()
screen = next((s for s in client.screens() if s.id == "station"), None)
if screen is None:
    raise SystemExit("Enable app content for the base station in Tools → Screens → Display settings and apply.")

image = screen.canvas()
image.rect(0, 0, image.width, image.height)
image.line(1, image.height - 2, image.width - 2, 1)
image.rect(5, 5, 10, 10, fill=True)
image.pixel(8, 8, on=False)
client.frame(screen, image, ttl_ms=4000)
```

The point `(0, 0)` is in the top-left corner. X increases to the right, and Y increases downwards. `line` accepts the coordinates of both endpoints. `rect` accepts the starting point, width, and height. Setting the parameter `on=False` disables pixels. To test without a device, create `Canvas(128, 40)` and call `print(image.preview())`.

## Error handling

Calls are synchronous. In an application with a user interface, use a worker thread and send only the latest frame. The client sets a shared two-second limit for exchange and cancels any pending operation after the time limit is exceeded. Invalid arguments detected locally raise `ValueError` or `TypeError`.

| `OLEDError.code` | What to check |
|---|---|
| `unavailable` | Check if SteelNGine is running and if at least one screen has SDK support enabled. |
| `unknown_screen` | Re-fetch the screen list after changing the device or permissions. |
| `timeout` | Try again after a short break. |
| `invalid_frame`, `invalid_text`, `invalid_ttl` | Check dimensions, text characters, and visibility time. |
| `invalid_request`, `line_too_long`, `invalid_reply` | Check JSON format, length limit, and protocol version. |

## Protocol v1 for other languages

Each request opens a new local pipe named `\\.\pipe\nginehub-oled-v1-steelngine` on Windows. Send a single JSON object in UTF-8 terminated by LF. The limit is 16 384 bytes without LF. Read a single response terminated by LF, send an empty line (one byte `0A`) even after an error response, and close the handle.

```json
{"op":"list"}
```

A screen list response can look like this.

```json
{"version":1,"ok":true,"screens":[{"id":"keyboard","name":"SteelSeries Apex","width":128,"height":40}],"error":null}
```

Other operations return an empty `screens` array. On error, `ok` has the value `false`, and `error` contains a code. Each of the following lines requires its own connection.

```json
{"op":"text","screen":"keyboard","text":"Stage 1\nDone","ttl_ms":2000}
{"op":"clear","screen":"keyboard"}
```

The `frame` request replaces `text` with `hex`, which contains the image encoded in hexadecimal. Rows run from top to bottom, the most significant bit represents the leftmost pixel. Each row occupies `(width + 7) // 8` bytes. Unused bits at the end of the row must be zeros. A white pixel in the first and ninth column of a 9-pixel wide row yields `8080`.

## Tests and license

`python -B -m unittest -v test_oled` runs tests without a hub or hardware. A separate script `python -B test_pipe.py demo` requires a running test server from the NGineHub project and accepts only the `demo` provider.

The SDK code and examples are available under the MIT license. Include the license content with the copyright notice when distributing copies. In the repository, you can find the license in `sdk/LICENSE`, and in the archive next to the scripts.
