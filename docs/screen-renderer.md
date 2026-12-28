# ScreenNGine rendering and data sources

Open [**Tools → Screens**](screen-devices.md#set-up-a-display) to preview a project. ScreenNGine renders the editor preview and the device frame with the same code. A driver advertises its real width, height, round mask and monochrome mode during discovery. Rendering never opens a USB device. The device driver remains responsible for taking control, pacing transfers and restoring its previous mode where supported. The Linux column below describes renderer inputs. Physical output for the listed adapters currently requires Windows.

## Layout and ownership

- The layout belongs to one display ID. Its on-disk filename is derived from that ID. A saved photo or video path and user-entered text are part of the local layout file.
- A new project starts with a clock and disabled output. On SteelSeries OLEDs the defaults enable pixel shifting and blank the screen after ten minutes of inactivity. The editor can also import [earlier OLED pages](screen-oled.md) when there is no saved project. **Apply** saves the active page and turns the output on. Disconnecting a display leaves its saved project on disk.
- The session SDK uses a separate file with an eight-second lease. Refreshing it replaces only that lease. A clear request or an expired lease exposes the original saved layout on the next read. An invalid or future-dated lease is ignored. A temporary layout cannot grant permission to the separate [OLED SDK](../sdk/oled/README.md).
- A heartbeat updates only the lease timestamp. If a newer layout contains an
  unknown widget, playback can still show the other widgets. The editor keeps
  the original file intact and blocks saving until it can read the entire layout.
- Pixel shifting, inactivity blanking and notifications always come from the user's saved settings, including during SDK control. A notification appears above the active content for five seconds on displays that have opted in. The hub and the separate SteelSeries engine share this short-lived text through a local file.
- Pixel shifting moves the composition by up to one pixel once a minute through nine positions. Keep a margin around important details. The optional inactivity timer uses the [Windows session's last input time](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getlastinputinfo). Zero minutes disables blanking. When idle, the renderer returns black, even during notifications, and stops its media decoders. This feature does not switch off the display's power supply.

Widget coordinates and sizes use thousandths of the logical canvas. The renderer clips at the edges, composites widgets in list order, rotates by 0°, 90°, 180° or 270° and clips to the physical circle when required. For a one-bit display, text and line art use solid dots at native resolution. Ordered dithering and brightness adjustment preserve intermediate levels in pictures and backgrounds. Zero brightness blanks the entire frame. The preview can magnify a monochrome frame by an integer factor or show it at actual size. The frame contains RGB triples in row order. A monochrome adapter can request one byte per pixel and pack those bytes according to its protocol.

Unchanged frames reuse the previous composition. A moved or edited widget invalidates its old and new region. Other overlapping layers are reapplied within that area so that translucent images remain correct. The renderer caches text masks. A device may still need a full transfer or a heartbeat as required by its protocol.

## Sources

The Dashboard and ScreenNGine share the metric definitions, units and sampling service in `core/runtime/src/telemetry`. They render independently. The hub and a separate engine can share a producer for each sensor group. If shared memory is unavailable, the service falls back to local samples. Battery tiles and display widgets read the status published for the selected device. A disconnected device cannot supply the battery of another unit of the same model.

For CPU, GPU, VRAM and RAM traces, a single reading is displayed as a number. The second sample starts a line across the available width. Up to 60 distinct samples are retained. A missing value or a gap of at least five seconds breaks the trace. Percentages use a fixed scale. Temperature traces follow the observed values, including temperatures above 100 °C.

| Widget | Windows | Linux |
| --- | --- | --- |
| Clocks (digital, two-line, analogue, binary), date, weekday and calendar | Local system time | Local system time |
| Moon phase | Calculated from the date with the mean lunar month, accurate to about half a day | Same |
| Uptime | Time since the system started | Same |
| Text | Windows fonts with a bitmap fallback | Installed system font with a bitmap fallback |
| CPU and RAM load | Differences between system CPU time samples and current physical memory usage | `/proc/stat` and `MemAvailable` in `/proc/meminfo` |
| CPU temperature | Supported package or die labels from [HWiNFO shared memory](https://www.hwinfo.com/forum/threads/shared-memory-interface-v2-extension-to-support-utf-8-strings.8462/), with a fallback to CPU package and Tctl/Tdie readings published locally over WMI by LibreHardwareMonitor or OpenHardwareMonitor | Recognized `hwmon` CPU temperature input |
| GPU load and temperature | HWiNFO or the NVIDIA driver’s [NVML](https://docs.nvidia.com/deploy/nvml-api/) on its first adapter | Where available, the graphics driver's temperature input and `gpu_busy_percent` |
| GPU memory usage (VRAM) | NVIDIA memory usage when available from NVML | No built-in provider |
| FPS | The foreground process's recent frame sample from [RivaTuner Statistics Server](https://github.com/spencerhakim/RTSSSharedMemoryNET/blob/master/RTSSSharedMemoryNET/RTSSSharedMemory.h) or a selected CSV file | Selected CSV file |
| Current track, artist, time and progress | [Windows media session](https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessionmanager) in the playing state | [playerctl](https://man.archlinux.org/man/playerctl.1) at `/usr/bin/playerctl`, with a playing MPRIS source |
| RGB | A live lighting key if provided, then the active shared strip effect, then the widget colour | Same priority |

Other widgets need no data source: gradient, aurora, animated scenes, symbols, frames and lines. Gauges, rings, bars, columns, segments, graphs and a sound spectrum use the readings above. A number keeps room for three digits, so the text does not change size between 5%, 50% and 100%. Network speed, typing, ChatMix and microphone widgets appear only for displays driven by the SteelSeries engine, which measures them.

An em dash means a reading is missing. An ellipsis in a numeric widget marks a previous reading that is no longer current. CPU load needs a second sample. The renderer requests telemetry in the background only while a widget needs it. HWiNFO and RTSS are optional external providers. The app reads their existing shared memory, without starting either program or changing sensor, fan or game settings. HWiNFO shared memory must be enabled in HWiNFO for those readings. RTSS data requires the foreground application to have an active RTSS frame counter.

To use FPS without RTSS, choose a local CSV log for one game from [PresentMon](https://github.com/GameTechDev/PresentMon/blob/main/README-CaptureApplication.md) or [MangoHud](https://github.com/flightlessmango/MangoHud) in the editor. All screens share the selected input. A complete row with an `fps` field supplies the latest reading. For `FrameTime` or `MsBetweenPresents` in milliseconds the renderer uses 1,000 divided by the mean of up to 60 frame times. Use comma-separated data with decimal points. A fresh CSV value takes priority. A log older than five seconds expires. ScreenNGine neither starts a recorder nor injects code into a game. Windows CPU temperature requires an active provider that identifies a CPU sensor. A generic ACPI zone is insufficient.

## Local media

- Choose an absolute file path. PNG, JPEG, BMP, WebP still images and animated GIFs use the in-process image decoder. GIFs loop with per-frame delays. The renderer centres the image, preserves its aspect ratio and composites alpha onto lower layers.
- MP4, M4V, MOV, MKV, AVI, WebM and WMV are candidates for the platform decoder. Playback depends on the container and installed codecs. Windows uses [MediaComposition frame extraction](https://learn.microsoft.com/en-us/uwp/api/windows.media.editing.mediacomposition.getthumbnailasync) with the current clip time. Linux uses the optional system decoder at `/usr/bin/ffmpeg` with [local input restrictions](https://ffmpeg.org/ffmpeg-protocols.html). Video is silent and loops, with a target of about 15 frames per second before any device-specific limit.
- Animated sources adapt to the requested refresh interval from 2 to 20 frames per second. A fitted GIF loop can cache up to 128 frames within 4 MiB. Active GIF decoders share a 96 MiB process budget. A changed file or a failed decoder triggers another attempt with backoff. Decoding happens outside the display and editor threads. A missing or undecodable file flags a media error without logging its path.
- A project accepts up to 16 pages. Each page accepts at most 64 widgets, including up to four media widgets. Each widget text field has a 4,096-byte limit. The saved JSON project must fit in 1 MiB. Labels render up to 240 characters. Still images have a 64 MiB input limit, a maximum side of 8,192 pixels and a 20-megapixel cap. GIF limits are 32 MiB on disk, 2,048 pixels per side and 2,097,152 pixels in total. Displays have a 4,096-pixel side limit and a 4,194,304-pixel area limit.

## Verification scope

Tests exercise local synthetic PNG and GIF files, alpha compositing, rotation, dithering, round clipping, invalid layouts, lease expiry, protection settings, caching, absent readings and simulated sensor samples. The test suite does not establish physical display quality, sensor availability, actual game FPS, video decoder throughput or release behavior on a specific device.
