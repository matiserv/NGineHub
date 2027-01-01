# RGB Studio and OpenRGB on Windows and Linux

## RGB Studio

1. Open **RGB Studio → 2D layout**. Find the connected devices by name. Use **+** to show a device on the map or **−** to hide it from sync. Drag a device or move it with the arrow keys. Drag a corner to scale it. Hold **Shift** while dragging a corner to stretch a keyboard, monitor or strip.
2. Choose **Preview wave** to see how a ripple travels from **W** across the desk. This button previews the wave on the map. To experiment with other effects without changing the lights, keep shared RGB off.
3. In **Effects**, search for an effect and check its preview. Choose **Enable shared RGB** to send it to eligible devices. Studio saves completed changes automatically after you stop editing. While sync is on, changes also go to the devices. **Disable shared RGB** ends shared control. Some PC controllers may retain the last color.

![Two mice placed on opposite sides of a keyboard in the 2D layout](images/layout-en.png)

### Use an effect on one device

Open the device's **Lighting** page. Search for an effect or open **Favorites**. The gallery, animated tiles, stars and effect controls work the same way as in Studio. The heading identifies what you are editing. Gallery colours are fixed for comparison. The device drawing shows your own settings and any keys or zones you have painted.

While shared RGB controls a device, **Live** shows the last colours sent to it. **No data** means no frame is available yet. Editing the local effect switches the drawing to **Local preview**. You can switch back to **Live** without losing the edit. The local effect takes over when shared control ends, subject to game and SDK overrides.

To reuse a Studio setup, save it under **Saved looks** in Studio. Choose the saved look on a device or in a group's editor to copy its effect and parameters. This keeps the desk power setting, group membership and hand-painted keys intact. The picker appears when compatible looks are available.

The gallery reflects the target's capabilities. For example, devices that write every change to onboard memory default to static effects. Local keyboard history and spectrum effects require their own inputs. Image, screen capture and the shared [Game effect](../sdk/game-rgb/README.md) use Studio. Game sources and views can be set independently for each group. The device panel shows the effective assignment. A device that can stream colours can also keep a copy of a selected script. Groups and game profiles use built-in effects.

### Animations and device memory

Some devices save each colour to permanent memory. On others the hub cannot confirm whether colours are temporary. If **Lighting → Allow animations and RGB Studio** appears, leave it off for normal use. Turning it on requires confirmation for that individual device. A moving effect can cause up to five writes a second and wear out the device's memory.

The hub keeps a copy of the previous lighting on the PC before sending the first frame. When you stop the effect or withdraw permission, keep the device connected so the hub can restore the settings. Restoring colours cannot undo the wear. For compatible Dark Project keyboards, check the [firmware and persistence tests](dark-project.md#gamma-live-colors) first. Some can use live colours without this option.

### Give a group its own effect

In **Profiles & groups**, create a group, add its devices and select it for the active profile. With no groups selected, the profile covers the whole visible layout. A dimmed device is outside the profile's selection.

Choose **Custom effect** for the selected group or choose it under **Editing** in **Effects**. Try a static color on the PC with a wave on the keyboard. **Use profile effect** restores inheritance. When groups overlap, the first matching group with its own effect takes priority. **Move group to top** changes the order across profiles. Each profile keeps its own effects.

![Effect search and preview in RGB Studio](images/rgb-en.png)

### Check a missing light

Start with the model's [device panel](device-panels.md) and the [driver that controls its lighting](rgb-ownership.md). Studio may show one color sample on a shared illustration when it lacks a detailed LED map. The locations in an illustration do not determine the hardware channel order. If the device is present but dark, check the selected groups and the switches under **Settings → RGB zones and outputs**. For the [Genesis Thor 230 TKL](review-genesis.md#live-colors), the keyboard must already be in Static mode.

## rgbNgine

Enable **Integrations → rgbNgine** to discover additional lighting controllers on Windows or Linux. This switch is off by default. The hub remembers it independently of the startup list. Close any other OpenRGB instance first. The bundled copy runs its own scan, which can change the current lighting on some devices.

Choose **Manage** to see what OpenRGB found. [rgbNgine](../integrations/rgb/src/lib.rs) uses the current SDK controller list. New models need no entry in a separate NGineHub catalogue. Coverage depends on the bundled version, the platform, device permissions and the capabilities reported by each controller. The [static support table](../checked.md#rgbngine-openrgb) excludes these dynamic results.

If a dedicated integration already controls the lights, keep using that device's page. If it only provides settings such as DPI or button assignments, rgbNgine can add lighting to the same card when the physical device matches. [Driver selection](rgb-ownership.md) prevents duplicate outputs. Two units of one model can have different owners.

For controllers that accept live colors, open **Lighting** on the device or use **RGB Studio** for the 2D layout, effects, groups and game profiles. The controller supplies its zones and LEDs. A controller without streaming can offer built-in effects that run without a permanent save. Detection alone does not guarantee live effects or a physically accurate LED map.

If a device is missing, check its dedicated integration, [Linux permissions](linux.md#openrgb-and-effects) and competing lighting applications. Refresh rgbNgine in **Integrations** after reconnecting a device or resolving a conflict. Turning the switch off stops this session and preserves the saved layout and other device settings. Some hardware retains its last color.

## When lighting starts

This applies to GigaNGine, GainNGine, RazeNGine, AsuNGine, MystNGine, and CoolNGine. Model and telemetry reading works without OpenRGB. Lights connect automatically after the first scan if the brand's hardware is detected. Each brand is a separate detector family and a separate session. No clicking is needed, and the device page looks the same as in other integrations.

NGineHub ships with **OpenRGB 1.1, build `8e16de2`**. Keep the entire release directory together. The app launches only its verified copy. It never uses the system search path, an external SDK server or a newer release downloaded at startup.

- If another OpenRGB process is running or port 6742 is occupied, NGineHub waits. Close the other app to resume lighting automatically. NGineHub leaves that process alone. On Windows, OpenRGB can also be installed as a service that starts with the computer and has no window or tray icon. RGB Studio then says that OpenRGB controls the lights. Stop the `OpenRGB` service and set its startup type to manual.
- If verification fails, restore the original files from the same NGineHub release and choose **Check files again**.

The color of each device comes from the first available source: game or SDK, Shared RGB, or saved appearance for that device. The hub sends nothing without any of these. The board, card, and memory participate in Shared RGB after you turn on **RGB Studio → Devices → Include PC components**, if visible on the 2D map.

If the server does not start or stops responding, the hub tries again after 5, 30, and 120 seconds. Then it waits for **Try again**, because every start might reset the lights.

## Hub-managed server

1. The [release lock](../core/runtime/src/openrgb/release.json) pins both official [OpenRGB archives](https://openrgb.org/releases.html) and their SHA-256 digests. [Windows](../core/runtime/src/openrgb/package.rs) verifies a cached copy or extracts the bundled `OpenRGB.zip` to `%LOCALAPPDATA%\NGineHub\OpenRGB-1.1-x64`. [Linux](../core/runtime/src/openrgb/linux_package.rs) checks the extracted AppImage tree under `OpenRGB/` next to the executable. Both check files and libraries before starting a session.
2. [The supervisor](../core/ui/src/openrgb/supervisor.rs) runs a private server for each detected family and a separate one for rgbNgine when enabled. Each uses a random loopback port. Before sending the first packet, the client checks the owner of the accepted connection with the Windows TCP table or Linux procfs. The SDK itself does not authenticate other local clients.
3. [The launcher](../core/runtime/src/openrgb/managed.rs) isolates the temporary profile. It closes the server on disconnect and uses a Windows job object or a Linux parent death signal for cleanup.
4. [OpenRGB opens the port before scanning](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/ResourceManager.cpp#L1239-1254). The client waits for a stable controller list. It allows eight seconds for an empty list and up to 25 seconds for a full startup. In SDK version 5, the scan completion event is unavailable, so very slow hardware may require refreshing.
5. [SDK client](../core/runtime/src/openrgb.rs) checks the identity of the selected device and the color handling mode of individual LEDs. The first sent frame is compared with the server buffer. For animations, it maintains one connection and checks the controller before every frame. Changing the list interrupts the stream. If another program selects its own effect on the controller, the hub keeps it until the device appearance or Shared RGB changes. Buffer confirmation does not guarantee physical LED reaction.

## Detection scope

[The list of names](../core/runtime/src/openrgb/detectors.txt) follows the [OpenRGB 1.1](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers) detector registrations. The literal sequence `\x20` means a trailing space in one of the keys. The six dedicated families cover RGB Fusion and GIGABYTE cards, Palit and Gainward cards, Razer, ASUS, MSI and Cooler Master. This includes older Palit GTX 10xx cards and AORUS peripherals. In those dedicated sessions, the SuperIO detector works only on two [supported boards](review-gigabyte.md#additional-models). MSI board detectors require an MSI board, and some of them also require a [known model](review-msi.md#motherboard-safety).

The optional rgbNgine session starts with OpenRGB's default detection and disables detectors in use by active dedicated families. It can discover devices beyond USB. The hub checks ownership again when combining SDK controllers with the device list. It never imports controllers from an external server.

The name filter limits scanning. It does not isolate hardware from the bus enumeration and OpenRGB initialization procedures. [Detection](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/DetectionManager.cpp) may activate detectors missing from the configuration. [GIGABYTE USB driver](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/release_1.1/Controllers/GigabyteRGBFusion2USBController/GigabyteRGBFusion2USBController.cpp#L79-94) may reset the controller state upon detection. If the LEDs belong to another application, first end the control in that application.

## Effects and LED layout

OpenRGB controllers have the same effects, preview, and options as keyboards and mice with their own protocol. The appearance is saved separately for each device and restored upon program startup. The hub migrates the test color from older versions once.

The SDK matrix defines LED positions if the controller provides it. Without a matrix, each zone occupies a separate row, so the effect runs through all board connectors simultaneously. LEDs from one zone are arranged in SDK order along the device's longer axis. The actual order on ARGB cables may differ.

## Colour order and painting

In **Settings → RGB zones and outputs**, find the device by name. Choose RGB, RBG, GRB, GBR, BRG or BGR for that device. Each zone can inherit the device order or use its own. Two identical devices keep separate settings. OpenRGB outputs appear when the controller connects. For other integrations, open the device panel once to load its zones.

For adjustable ARGB outputs, enter the number of LEDs beside each port and choose **Save in hub**. For digital ports controlled through OpenRGB the button says **Apply lengths**. Use zero for an unused port where supported. Fixed lengths and automatic measurements are read-only. The Razer Chroma Addressable RGB Controller supports up to 80 LEDs per channel and 240 in total.

Open **Lighting → Start painting** on a device or choose an effect. Pick a colour and click a lit area or its label. Drag across keyboard keys or individual strip LEDs. **Entire device** fills the visible zones. Use the eraser to reveal the effect underneath. **Undo** or **Ctrl+Z** reverses the last stroke. Choose **Rename zone** to label a connector. On the matching RTX 3060 Ti, **Light strip** represents channel 5.

## Digital LED lengths

See [physical outputs and active ranges](argb-outputs.md) for per-instance setup, direction, masks, the LED test and the limits of each transport.

Open **Settings → RGB zones and outputs** and find the device. Each connector has one row with its LED count, zone switch and channel order. Empty ports keep the length editor and gain a switch when the configured length is positive. **Restore default zones** resets the switches for just this device and keeps lengths and channel order. Use the device page to paint the configured LEDs. The hub shows recognized Gigabyte, MSI and Cooler Master USB headers even when their length is zero. A successful [Gigabyte Gen2 scan](review-gigabyte.md#digital-led-on-b550-aorus-elite-v2-and-other-boards) supplies the count automatically. On Windows, saved OpenRGB lengths for a matching controller can populate the controls as configured values.

For [one-way ARGB chains](https://openrgb.org/resize.html), enter the actual number of LEDs on each output. Add the lengths of strips connected end to end. A splitter that duplicates a signal sends the same sequence down each branch. Leave an unused output at zero where the controller permits it. The displayed limit only describes the controller's addressable range.

On supported dedicated drivers, choose **Apply lengths** to update the private server. The hub checks the controller and each returned zone after resizing and saves the lengths locally. The device preview follows changes to the port layout. rgbNgine uses the lengths reported by the controller and leaves them unchanged.

## Built-in effects

rgbNgine offers built-in effects that can run without writing settings to the device's permanent memory. The manual save procedure below applies to dedicated integrations.

GigaNGine, GainNGine, MystNGine, and CoolNGine also show effects running within the controller itself. The client uses [SDK version 5](https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Documentation/OpenRGBSDK.md). Brightness and mode saving have existed since version 3. Version 6 changes device numbering, so the hub does not negotiate it.

1. The hub searches for a controller with the same manufacturer, name, location, type, and number of LEDs. Two identical descriptions block the save.
2. If the effect differs, it sends `UPDATEMODE`. Values are clipped to the range from the description because the server rejects others without a message. Effects using the LED buffer also receive `UPDATELEDS`.
3. It waits 300 ms, reads the description, and compares the mode and colors. A difference ends the operation with an error, without saving.
4. `SAVEMODE` is sent only upon clicking and only for the mode with the manual save flag `0x100`. An effect already saved in this session is not saved again.

Animations and effect changes share a lock so a save cannot persist a stray frame. Controllers without per-LED colors show only an effect list. The panel reads the server buffer, which may contain defaults after a new scan even when a device has saved settings.

## ARGB header sizes

[The one-way ARGB bus](https://openrgb.org/resize.html) does not report chain length. For GIGABYTE and MSI boards on USB and two Cooler Master ARGB controllers, [zones.rs](../core/runtime/src/openrgb/zones.rs) reads the number of LEDs from `%APPDATA%\OpenRGB\Configuration.json` or, if it does not exist, from the older `sizes.ors`. It recognizes `D_LED` and `ARGB_V2` connectors, as well as those with the shared name, in MSI `JRAINBOW`, `JCORSAIR`, `JAF`, and `JARGB`, and in Cooler Master `Addressable RGB Header`. It requires manufacturer, type, model, HID path, and connector number compatibility. It skips duplicate entries, files larger than 1 MiB, and numbers outside the controller range. It reproduces only the size of the empty connector in a private session, without saving to the original profile. Without length data, it does not guess the number of LEDs. An unconfigured output may remain dark.

## Optional PawnIO installation

[PawnIO](https://pawnio.eu/) is an optional Windows kernel driver. It is not needed for reading NVIDIA telemetry or for controlling via HID USB. It may be needed for SMBus on older boards. GigaNGine skips this proposal upon recognizing the USB RGB Fusion controller. No result may also indicate an unsupported model.

- Consent applies to one attempt. **Not now** and Escape close the window. Only **I agree, install** starts the download from [official release 2.2.0](https://github.com/namazso/PawnIO.Setup/releases/tag/2.2.0).
- [Windows Module](../core/runtime/src/openrgb/pawnio.rs) checks size, SHA-256, and Authenticode signature. The UAC installer runs automatically after acceptance. The hub checks the exit code and driver registration. It does not remove the driver upon application uninstallation.
- [PawnIO Device Permissions](https://github.com/namazso/PawnIO/blob/master/PawnIO/PawnIO.inf.in) may prevent the regular process from accessing SMBus. The hub does not elevate permissions for the downloaded portable copy. Driver installation does not guarantee board compatibility.

## Tests without writing settings

Standard tests use local protocol stubs. Additional tests can be run if the appropriate files described in the code are available. The `real_server_without_hardware` test runs a server with `--nodetect`. The `official_archive_roundtrip` test verifies the real ZIP and local copy. The `verify_local_release_without_installation` test uses the file specified by `NGINE_PAWNIO_SETUP` and does not run the installer. None of these results confirm RGB operation on a specific hardware revision.

The [packaging script](../scripts/openrgb.py) stages the official files, license and source code. For development, run `python -IB scripts/openrgb.py windows target/debug` or `python3 -IB scripts/openrgb.py linux target/debug`. Use `--offline` to require existing, verified files in `target/openrgb-package`. Set `NGINE_TEST_OPENRGB_DIR` to the absolute staging directory and run `cargo test -p ngine-core --locked --lib openrgb::managed::tests::real_server_without_hardware -- --ignored --exact`. Only the test reads that variable.

### Changing the bundled release

1. Evaluate the new upstream tag in a test branch. Verify the commit, the two archives, matching sources and the extracted files independently. Update the [lock](../core/runtime/src/openrgb/release.json), Windows tree size and directory, detector names and version-specific UI messages together.
2. Review dedicated detector lists, rgbNgine discovery and duplicate handling, SDK packet formats, connection ownership, Gen2 command 1130 and zone mappings. Record the approved version and commit in [the qualification test](../core/runtime/src/openrgb/release.rs).
3. Run the protocol tests and package both platforms. Packaging checks the real private server with detection disabled. Test the supported boards, unplug and recovery, effects and a conflicting OpenRGB process on physical systems before distributing a new version.

## Image

**RGB Studio → Effects → Image and game** has **Image** for a file and **Screen colors** for the main Windows screen. The app samples color at each LED’s position on the 2D map. The path, brightness, intensity, palette, and background also work with this effect.

- PNG, JPEG, BMP, and GIF files up to 32 MiB and 16,777,216 pixels, with a maximum of 8192 on each axis. The animation limit is 300 frames and 160 million pixels before reduction. Frames are looped with timings saved in the GIF, with a minimum of 20 ms. The 40% speed matches the source speed. The preview in the editor slows down the animation independently of the hardware.
- The editor saves only a reduced copy in `%LOCALAPPDATA%\NGineHub\rgb-image-*.bin`. Settings include the image version number. Deleting the source file does not delete this copy. Choosing another file replaces it. Each frame is 64 × 36 pixels RGBA with a four-byte duration. [Loading and scaling](../core/ui/src/preferences/media.rs) occur outside the hardware loop.
- **Screen colors** needs shared RGB to be on. [Screen capture in Windows](../core/runtime/src/desk/media/screen.rs) uses [Desktop Duplication](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/desktop-dup-api): the graphics card shrinks the picture and the processor finishes it at 64 × 36 pixels, up to 120 times per second. The rate follows how often the devices need a new color. HDR brightness is mapped to the range of ordinary windows. [All NGineHub processes of one user share one capture](../core/runtime/src/desk/media/screen/shared.rs), because [Desktop Duplication serves at most four processes per session by default](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutput1-duplicateoutput). This limit does not apply to other capture methods in Windows. If the capturing process closes, another one takes over. When Windows refuses duplication, for example in some remote sessions, the app falls back to GDI at up to 12 pictures per second and tries again later. Nothing is captured when no effect needs the screen, and the picture stays in memory and is never saved. The lock screen and UAC prompts cannot be read. Protected content appears black.

## Timing and preview

The screen source runs only while an active consumer needs the global image. A group using its own effect can animate without requesting the screen. The shared preview uses a versioned mapping with room for 4,096 zones and 256 HID keys. One process owns the preview for a device. Restart the hub and separate engines together when upgrading.

The renderer schedules each output separately. Late frames and network repeats still observe the minimum start interval. A successful queue submission only means that a worker accepted the frame. The worker can replace it before sending. See [the report counters](diagnostics.md#what-it-contains).

Run `cargo run --release -p ngine-core --example rgb_bench` for 92 fixed input series. The 8 ms step represents 125 Hz of simulated time. The mean, per-LED cost and comparison factor omit the slowest 5% of samples. Percentiles use all timed frames. The preview case includes channel mapping and shared memory publication. It performs no hardware I/O. Run both revisions with the same workload to compare versions.

Run `cargo run --release -p ngine-core --example pacing` for synthetic send delays and separate counts of completed worker waits and settings watcher waits. The old loop is simulated. These measurements do not measure energy use.
