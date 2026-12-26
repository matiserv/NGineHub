# Lighting via OpenRGB on Windows

## When lighting starts

This applies to GigaNgine, GainNgine, RazeNGine, AsuNgine, MystNgine, and CoolNgine. Model and telemetry reading works without OpenRGB. Lights connect automatically after the first scan if the brand's hardware is detected. Each brand is a separate detector family and a separate session. No clicking is needed, and the device page looks the same as in other integrations.

| What is in the system | What the hub does |
|---|---|
| OpenRGB is stopped, package available | Starts its own server with detectors from this family |
| Package missing | Does not download anything. The page shows **Install OpenRGB**, and it connects automatically after installation |
| Your OpenRGB is running and sees this family | Connects to its SDK server on port `6742` |
| Your OpenRGB is running, but does not see this family | Starts a second server on another port for the missing family only |
| Your OpenRGB is running without an SDK server | Waits and asks to enable the server, as it is unknown what that program controls |

The color of each device comes from the first available source: game or SDK, Shared RGB, or saved appearance for that device. The hub sends nothing without any of these. The board, card, and memory participate in Shared RGB after selecting **Include PC Components**, if visible on the 2D map.

## Your OpenRGB server

The hub checks if the process `OpenRGB.exe` is listening on port `6742`, and rejects other programs. When attached to your server, it does not run detection, change zone sizes, save anything to devices, or close the server. When it stops lighting up, it restores the effect from before the first frame. It skips SteelSeries, Logitech, and HyperX controllers because we control these brands directly.

Two servers cannot control one device. The hub follows these rules to avoid conflicts.

- The family is considered absent only when the server list does not change for 10 seconds.
- Our own server enables detectors for one family. Family lists are mutually exclusive.
- Detectors for the system bus are disabled next to running OpenRGB: board via SMBus, SuperIO, and RAM. In [OpenRGB 1.1](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/DetectionManager.cpp), one enabled memory detector is enough for the app to poll all slots. USB devices and separate graphics card buses remain.
- After starting and every few seconds, the hub compares the position of controllers and USB instances with the user's list. A controller with an unclear description or a card without an address belongs to the user.
- When your OpenRGB later detects that family, the hub closes its own server and connects to yours. After three such changes, it does not return to its own.
- When your OpenRGB starts after the hub, our own server closes immediately. The division is then re-established.

If the server does not start or stops responding, the hub tries again after 5, 30, and 120 seconds. Then it waits for **Retry**, because every start might reset the lights.

## Hub-managed server

1. [package.rs](../core/runtime/src/openrgb/package.rs) checks the copy in `%LOCALAPPDATA%\NGineHub\OpenRGB-1.1-x64`. Clicking **Install OpenRGB** downloads the [official portable release](https://openrgb.org/releases.html) from Codeberg. The ZIP is 22,019,605 bytes. The code contains SHA-256 digests of the ZIP and of its extracted files. The sums were calculated during integration preparation. The release must be verified with a new package and detector list before changing it. The server is not part of the NGineHub installer.
2. [managed.rs](../core/runtime/src/openrgb/managed.rs) reserves a free port on `127.0.0.1` and releases it just before starting the server. Before sending the first packet on any connection, we check the TCP connection owner in [Windows](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedtcptable). If the PID on the server side differs from the PID of the running process, the connection is rejected. The SDK does not authenticate other local programs that might connect to the same server.
3. The hub launches the process without a window, with standard privileges and a separate temporary profile. It does not copy plug-ins or user setting files. The process ends with the app or upon disconnecting this family of hardware. [Windows Job Object](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) limits the risk of leaving the process running after a failure.
4. [OpenRGB opens the port before scanning](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/ResourceManager.cpp#L1239-1254). The client waits for a stable controller list. It allows eight seconds for an empty list and up to 25 seconds for a full startup. In SDK version 5, the scan completion event is unavailable, so very slow hardware may require refreshing.
5. [SDK client](../core/runtime/src/openrgb.rs) checks the identity of the selected device and the color handling mode of individual LEDs. The first sent frame is compared with the server buffer. For animations, it maintains one connection and checks the controller before every frame. Changing the list interrupts the stream. If another program selects its own effect on the controller, the hub keeps it until the device appearance or Shared RGB changes. Buffer confirmation does not guarantee physical LED reaction.

## Detection scope

[The list of names](../core/runtime/src/openrgb/detectors.txt) was prepared based on [OpenRGB 1.1](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers) detector registrations. The literal sequence `\x20` means a trailing space in one of the keys. The hub-launched server has enabled detectors for one family: RGB Fusion and GIGABYTE cards, Palit and Gainward cards, Razer, ASUS, MSI, or Cooler Master. This also includes older Palit GTX 10xx cards and AORUS peripherals. The SuperIO detector works only on two [supported boards](review-gigabyte.md#additional-models). MSI board detectors require an MSI board, and some of them also require a [known model](review-msi.md#motherboard-safety).

The name filter limits scanning. It does not isolate hardware from the bus enumeration and OpenRGB initialization procedures. [Detection](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/DetectionManager.cpp) may activate detectors missing from the configuration. [GIGABYTE USB driver](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/GigabyteRGBFusion2USBController.cpp#L79-94) may reset the controller state upon detection. If the LEDs belong to another application, first end the control in that application.

## Effects and LED layout

OpenRGB controllers have the same effects, preview, and options as keyboards and mice with their own protocol. The appearance is saved separately for each device and restored upon program startup. The hub migrates the test color from older versions once.

The SDK matrix defines LED positions if the controller provides it. Without a matrix, each zone occupies a separate row, so the effect runs through all board connectors simultaneously. LEDs from one zone are arranged in SDK order along the device's longer axis. The actual order on ARGB cables may differ.

## Built-in effects

GigaNgine, GainNgine, MystNgine, and CoolNgine also show effects running within the controller itself. The client uses [SDK version 5](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Documentation/OpenRGBSDK.md). Brightness and mode saving have existed since version 3. Version 6 changes device numbering, so the hub does not negotiate it.

1. The hub searches for a controller with the same manufacturer, name, location, type, and number of LEDs. Two identical descriptions block the save.
2. If the effect differs, it sends `UPDATEMODE`. Values are clipped to the range from the description because the server rejects others without a message. Effects using the LED buffer also receive `UPDATELEDS`.
3. It waits 300 ms, reads the description, and compares the mode and colors. A difference ends the operation with an error, without saving.
4. `SAVEMODE` is sent only upon clicking and only for the mode with the manual save flag `0x100`. An effect already saved in this session is not saved again.

In a session attached to your own OpenRGB, the hub can change an effect but never saves it to the controller. Animations and effect changes share a lock so a save cannot persist a stray frame. Controllers without per-LED colors show only an effect list. The panel reads the server buffer, which may contain defaults after a new scan even when a device has saved settings.

## ARGB header sizes

[The one-way ARGB bus](https://openrgb.org/resize.html) does not report chain length. For GIGABYTE and MSI boards on USB and two Cooler Master ARGB controllers, [zones.rs](../core/runtime/src/openrgb/zones.rs) reads the number of LEDs from `%APPDATA%\OpenRGB\Configuration.json` or, if it does not exist, from the older `sizes.ors`. It recognizes `D_LED` and `ARGB_V2` connectors, as well as those with the shared name, in MSI `JRAINBOW`, `JCORSAIR`, `JAF`, and `JARGB`, and in Cooler Master `Addressable RGB Header`. It requires manufacturer, type, model, HID path, and connector number compatibility. It skips duplicate entries, files larger than 1 MiB, and numbers outside the controller range. It reproduces only the size of the empty connector in a private session, without saving to the original profile. Without length data, it does not guess the number of LEDs. An unconfigured output may remain dark.

## Optional PawnIO installation

[PawnIO](https://pawnio.eu/) is an optional Windows kernel driver. It is not needed for reading NVIDIA telemetry or for controlling via HID USB. It may be needed for SMBus on older boards. GigaNgine skips this proposal upon recognizing the USB RGB Fusion controller. No result may also indicate an unsupported model.

- Consent applies to one attempt. **Not now** and Escape close the window. Only **I agree, install** starts the download from [official release 2.2.0](https://github.com/namazso/PawnIO.Setup/releases/tag/2.2.0).
- [Windows Module](../core/runtime/src/openrgb/pawnio.rs) checks size, SHA-256, and Authenticode signature. The UAC installer runs automatically after acceptance. The hub checks the exit code and driver registration. It does not remove the driver upon application uninstallation.
- [PawnIO Device Permissions](https://github.com/namazso/PawnIO/blob/master/PawnIO/PawnIO.inf.in) may prevent the regular process from accessing SMBus. The hub does not elevate permissions for the downloaded portable copy. Driver installation does not guarantee board compatibility.

## Tests without writing settings

Standard tests use local protocol stubs. Additional tests can be run if the appropriate files described in the code are available. The `real_server_without_hardware` test runs a server with `--nodetect`. The `official_archive_roundtrip` test verifies the real ZIP and local copy. The `verify_local_release_without_installation` test uses the file specified by `NGINE_PAWNIO_SETUP` and does not run the installer. None of these results confirm RGB operation on a specific hardware revision.

On Windows, we tested the startup of verified OpenRGB 1.1 without hardware detection, independent port, PID compatibility, reading an empty list, and terminating the process itself. To repeat this attempt after unpacking the official ZIP to `target/openrgb-package`, we use the command `cargo test -p ngine-core --locked --lib openrgb::managed::tests -- --include-ignored`. If the environment blocks `GetExtendedTcpTable`, the PID check will fail, and the app will terminate the connection before sending data.

## Image

**Shared RGB → Effects → Image** allows selecting a file or the main Windows screen. The app samples color at each LED’s position on the 2D map. The path, brightness, intensity, palette, and background also work with this effect.

- PNG, JPEG, BMP, and GIF files up to 32 MiB and 16,777,216 pixels, with a maximum of 8192 on each axis. The animation limit is 300 frames and 160 million pixels before reduction. Frames are looped with timings saved in the GIF, with a minimum of 20 ms. The 40% speed matches the source speed. The preview in the editor slows down the animation independently of the hardware.
- After applying, the editor saves only a reduced copy in `%LOCALAPPDATA%\NGineHub\rgb-image-*.bin`. Settings include the image version number. Deleting the source file does not delete this copy. We can replace it by applying another file. Each frame is 64 × 36 pixels RGBA with a four-byte duration. [Loading and scaling](../core/ui/src/preferences/media.rs) occur outside the hardware loop.
- **Main display** requires applying a profile. [Sampling in Windows](../core/runtime/src/desk/media/screen.rs) uses [StretchBlt function](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-stretchblt) and [DIB buffer](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-createdibsection). Each process samples the screen up to 12 times per second on one thread. The thread sleeps when idle. The desktop image is not saved. Some full-screen games and protected content may return black pixels.
