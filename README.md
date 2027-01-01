<p align="center"><strong>English</strong> · <a href="README.pl.md" lang="pl">Polski</a></p>

<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/nginehub-logo.svg">
    <img src="docs/images/nginehub-logo.png" width="353" alt="NGineHub">
  </picture>
</h1>

<p align="center">
  <strong>One app for your keyboard, mouse, headset and PC lighting.</strong><br>
  Arrange your devices on a map, sync lighting across brands and balance game audio with voice chat.
</p>

<p align="center">
  <a href="https://github.com/matiserv/NGineHub/releases"><strong>Windows and Linux downloads</strong></a> ·
  <a href="docs/v0.5.1.md">What's new in v0.5.1</a> ·
  <a href="docs/linux.md">Linux guide</a> ·
  <a href="#hardware">Hardware</a> ·
  <a href="#rgb-studio">RGB Studio</a> ·
  <a href="#audio-and-chatmix">Audio</a> ·
  <a href="#sdk">SDK</a> ·
  <a href="https://github.com/matiserv/NGineHub/wiki">Wiki</a> ·
  <a href="https://discord.gg/j3SacK3XWX">Discord</a> ·
  <a href="https://github.com/matiserv/NGineHub/issues/new/choose">Report a bug</a>
</p>

![RGB Studio 2D layout with a Rival 5 mouse on either side of an Apex 7 TKL, a headset above them and PC components on the right](docs/images/layout-en.png)

<p align="center"><em>Two Rival 5 mice in the preview. With Click ripple enabled, each mouse can start a wave from its own position.</em></p>

| Platform | [NGineHub downloads](https://github.com/matiserv/NGineHub/releases) |
| --- | --- |
| Windows x64 | `NGineHub-Setup-x64.exe` or `NGineHub-portable-x64.zip` · [Device support and hardware tests](checked.md) |
| Debian 13 x86_64 | `NGineHub-linux-debian13-x64.tar.gz` · [Experimental](#linux) |
| Fedora x86_64 | `NGineHub-linux-fedora-x64.tar.gz` · [Experimental](#linux) |
| Arch Linux x86_64 | `NGineHub-linux-arch-x64.tar.gz` · [Experimental](#linux) |

## Get started

> [!WARNING]
> **Risk of hardware damage**
>
> Use NGineHub and its integrations at your own risk. To the extent permitted by law, the authors and contributors are not liable for damage to or destruction of hardware caused by the software.

### Windows

1. Choose a package from [Releases](https://github.com/matiserv/NGineHub/releases). To verify it before installing, open **Verify a Windows download** below. Run `NGineHub-Setup-x64.exe` for a per-user install, or extract **all** of `NGineHub-portable-x64.zip` to a writable folder and run `nginehub.exe`. Development builds are available as artifacts of successful [Windows builds](https://github.com/matiserv/NGineHub/actions/workflows/windows.yml).
2. Select **EN** in the title bar on first launch. The app defaults to Polish and also supports German and French.
3. Under **Devices** in the sidebar, select your device by name. Click the thumbnail beside its name to enlarge the drawing. If a wireless device was asleep, wake it and press **F5**.
4. Open **RGB Studio → 2D layout** and drag the devices into position. Select **Preview wave** to watch a wave travel from **W** across the desk without sending the wave to your hardware.

[Updates](docs/updates.md) · [All guides](docs/README.md) · [Build from source](#build-and-test) · [Licenses](#licenses)

<details>
<summary><strong>Verify a Windows download</strong></summary>

Download `SHA256SUMS.txt` and your package from the same release. The Windows files have no Authenticode signature, so Windows may show an unknown publisher warning. Open PowerShell in your download folder. For the portable build, set `$file` to `'NGineHub-portable-x64.zip'`.

```powershell
$file = 'NGineHub-Setup-x64.exe'
(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
gh attestation verify $file --repo matiserv/NGineHub
```

Compare the first result with the SHA-256 value beside your filename in `SHA256SUMS.txt`. The last command uses the [GitHub CLI](https://cli.github.com/) to verify the build attestation and identify the repository, workflow and commit. Stop if the checksum differs or verification fails. The [Windows updater](docs/updates.md) checks the installer size and digest automatically. Attestation verification is manual.

</details>

### Linux

Download the archive for your distribution and `SHA256SUMS.txt`. Check the [system libraries and Vulkan driver](docs/linux.md#runtime-requirements), then [verify the checksum and GitHub attestation](docs/linux.md#verify-the-archive). On X11 or Wayland, run the app as your regular user. This example uses Debian 13. For Fedora or Arch, replace `debian13` with `fedora` or `arch` in both commands.

```sh
tar -xzf NGineHub-linux-debian13-x64.tar.gz
cd NGineHub-0.5.1-linux-debian13-x64
./nginehub
```

The experimental build includes [14 integration panels](docs/linux.md#devices-and-lighting), the desk editor and local API. Audio, global macros and live screen capture remain Windows features. See [per-user installation](docs/linux.md#optional-desktop-launcher), [optional udev rules](docs/linux.md#hid-permissions) and [Linux limitations](docs/linux.md#remaining-platform-work).

## Find your way around

![Dashboard with an RGB Studio preview, battery and charging indicators, quick actions and CPU, GPU and memory readings](docs/images/dashboard-en.png)

Choose **Edit dashboard** and select a connected device under **Pin device** for quick access. Drag a widget by its header to move it or use its right handle to resize it. You can add up to 16 widgets. In **My devices**, select **Requirements** on a card to check its connection, driver or RGB controller.

| In the sidebar | What it is for |
| --- | --- |
| **Dashboard** | Shared RGB, batteries, quick actions, sensor readings and pinned devices. On Windows, select **Check for updates** at the bottom to check manually. |
| **Devices** | One entry for each detected device. Its page covers the settings, lighting, assignments and battery that the model supports. |
| **RGB Studio** | [Shared effects, profiles, groups and the 2D layout](#rgb-studio). |
| **Screens** | [Layouts for LCD and OLED displays](#screenngine-for-lcd-and-oled-displays). |
| **Clips** | [Record a game, trim the clip and mix the audio](#momentsngine-game-clips) on Windows. |
| **Overlay** | [See game and PC performance, battery and clip status](#in-game-overlay-and-monitoring) on Windows. |
| **Game profiles** | App assignments and onboard profiles in one list. |
| **Macros** | [Shortcuts for any keyboard and macros for devices](#macros). |
| **Audio** | [Mixer, equalizer, microphone and ChatMix](#audio-and-chatmix) on Windows. |
| **Integrations** | Vendor panels, smart lights on your network and [external integrations](#sdk). |
| **Settings** | Startup, RGB zones and outputs, batteries and alerts, [NgineApp](#ngineapp-for-android), access for other programs, problem reports. |

## NgineApp for Android

On Windows, open **Settings → NgineApp**, select your PC’s IP address on the same private network as your phone and choose **Enable connections → Add phone**. In the separate NgineApp APK for Android 9 or later, scan the QR code. Compare the codes and approve the permissions on the PC. You can revoke each phone separately. The service works while the hub is in the tray. Leave the older HTTP API disabled unless another client needs it.

Switch between simple and advanced views without losing a draft. The phone uses the PC's RGB catalogue and previews. See [getting started](docs/v0.5.0.md#manage-the-hub-from-android) and the [mobile guide in Polish](docs/ngineapp.md).

## Hardware

Find your model in the [Windows device list](checked.md). Of the **1,834 names** in v0.5.1, 10 have been tested on hardware, 1,718 are expected to work and 106 have detection only. Support can be as limited as a battery reading. Check the [USB changes in 0.4.4](docs/v0.4.4.md#what-the-usb-tests-cover) and the [existing connection and feature limits](docs/v0.4.3.md) for your variant.

### Keyboard and mouse controls

Open **Response** on a [compatible keyboard](docs/keyboard-controls.md) to adjust one switch, a group or all of WASD. The graph shows actuation and Rapid Trigger distances. On [Wooting ARM](docs/review-wooting.md#dks-and-socd), assign actions at different depths or choose which key takes priority when you hold two together.

![Keyboard response editor with switch travel and per-key controls on a simulated device](docs/images/ux/0.5.1/en-response.png)

In a Windows profile, use [DPI Shift](docs/dpi-shift.md) to change sensitivity while holding a mouse button. You can also [draw a gesture or switch layers](docs/razer-profiles.md#mouse-gestures-and-dpi-shift).

Under **Analogue Xbox axes**, map key travel to sticks and triggers. Select **Test pressure for 10 s** to preview movement without sending input to a game. Game output requires a [separately installed controller driver](docs/keyboard-controls.md#analogue-xbox-axes-on-windows). The NGinePad driver is still in development.

![Xbox stick and trigger assignments and travel settings in a simulated keyboard profile](docs/images/ux/0.5.1/en-axes.png)

### Device illustrations

![NGineHub illustrations of the Thor 230 keyboard, six mice, an Alias microphone, Arena 7 speakers, a Kraken Kitty V2 Pro headset, a G923 wheel and a QcK Prism pad](docs/images/devices.png)

The [artwork index](docs/device-artwork.csv) maps all 1,696 model and device type combinations to 552 local SVGs. A few names cover more than one device type. Related models can share a drawing, so the shape and control positions may vary by revision. See the [reference models and comparison images](docs/artwork-review/README.md) in the Polish review.

The device panel adds the keyboard layout and marks supported controls and lighting zones. A marker can represent a whole zone. In RGB Studio, a device without a detailed LED map may show a color sample instead.

### USB checks

For **45 of the 117 models** in the [USB review](docs/usb-117.csv), public captures, extracts or HID logs let us test selected commands and replies offline. A check can cover just one operation. These tests leave the hardware ratings unchanged.

- The [keyboard lighting tests](docs/usb-razer-genesis.md) cover corrected row commands for the Razer Huntsman Mini and Huntsman V2 Analog.
- The [Logitech, SteelSeries and ASUS tests](docs/usb-logitech-steel-asus.md) cover the G PRO keyboard layout, Rival 310 button and LED settings, and Chakram X battery reports.
- The [Corsair tests](docs/usb-corsair.md) cover live DPI changes on NIGHTSWORD RGB and wired IRONCLAW RGB. These settings may be lost when power is removed.

**Genesis Thor 230 TKL** (`331A:5020`) has a separate check. All 87 LED addresses match a public controller descriptor. Tests use synthetic lighting reports because the raw USB recording is private. The Thor 230 Lite has detection only.

For [live RGB on the Thor 230 TKL](docs/review-genesis.md#live-colors), the keyboard must be in **Static** mode. Switching to it in the Genesis software replaces the stored effect, so note your current effect first. Close OemDrv before enabling shared RGB. NGineHub sends temporary colors and leaves the stored mode unchanged.

### Integration panels

The following walkthrough covers Windows. Pick a device in the sidebar, even if you have several from the same brand. You can also launch any of the 19 integrations on its own. The device notes cover model-specific support and limitations.

The installer creates only the NGineHub shortcut in the Start menu and optionally on the desktop. On upgrade it removes old integration shortcuts from its Start menu folder. The standalone programs remain in the installation folder.

**Settings → General → Start with Windows** has a switch for NGineHub, one for each integration and one for Audio. Connected brands come first, and you can still change the others. Built-in integrations share one background process, which can start at sign-in even when NGineHub does not. Changes apply from the next sign-in.

**Upgrading from 0.3.8 or older on Windows**

The Logitech G integration is now **LogiNGine**. Use `logingine.exe` for the panel and `logingine-engine.exe` for the engine. The installer migrates an existing startup entry for this installation. Update your custom shortcuts and scripts.

Extract the portable version into a fresh folder. Close the older version, copy your settings files including `lifengine.json` beside the new executables and enable startup again if needed. Profiles, macros and the `nginehub.exe --only lifengine` command still work. You can also use `nginehub.exe --only logingine`.

| Brand | Integration | Standalone app | Device notes |
| --- | --- | --- | --- |
| SteelSeries | SteelNGine | `steelngine.exe` | [Headsets, keyboards, mice, batteries, RGB and OLED](docs/review-steel.md) |
| HyperX | HyperNGine | `hyperngine.exe` | [Microphones, headsets, mice, keyboards and mouse pads](docs/review-hyper.md) |
| Logitech G | LogiNGine | `logingine.exe` | [G502 HERO and G29 tested on Windows](checked.md#logitech) · [Racing wheels, HID++ devices and profiles](docs/review-life.md) |
| Razer | RazeNGine | `razengine.exe` | [Profiles, bindings and macros](docs/razer-profiles.md) · [DPI, polling rate, game mode and onboard memory](docs/razer-settings.md) · [USB, RGB and LED strips](docs/review-razer.md) |
| GIGABYTE / AORUS | GigaNGine | `gigangine.exe` | [B550 AORUS ELITE V2 and RTX 3060 Ti tested on Windows](checked.md#gigabyte) · [Motherboards, graphics cards and RGB controllers](docs/review-gigabyte.md) |
| Gainward / Palit | GainNGine | `gainngine.exe` | [GPU readings, model labels and lighting](docs/review-gainward.md) |
| ASUS / ROG / TUF Gaming | AsuNGine | `asungine.exe` | [Mice, keyboards, headsets and PC parts](docs/review-asus.md) |
| Corsair | CorsNGine | `corsngine.exe` | [Mice, keyboards, headsets and mouse pads](docs/review-corsair.md) |
| Genesis | GeneNGine | `genengine.exe` | [Mice, keyboards and audio devices](docs/review-genesis.md) |
| Dark Project | DarkNGine | `darkngine.exe` | [Keyboards with onboard memory](docs/review-dark.md) |
| Nubi / AJAZZ | NubiNGine | `nubingine.exe` | [Keyboards with onboard memory and the AK820 Pro screen](docs/review-nubi.md) |
| MSI | MystNGine | `mystngine.exe` | [Motherboards, graphics cards, monitors, Vigor GK30 lighting and wireless mice](docs/review-msi.md) · [Look up an MS- code](checked.md#msi) |
| Cooler Master | CoolNGine | `coolngine.exe` | [Keyboards, mice and ARGB controllers](docs/review-coolermaster.md) |
| Other OpenRGB devices | rgbNgine | In the hub | [Automatic lighting discovery](docs/rgb.md#rgbngine) · enable in **Integrations**. Dedicated drivers take priority. |
| ROCCAT / Turtle Beach | RocNGine | `rocngine.exe` | [Mice, keyboards, mouse pads and headsets](docs/review-roccat.md) |
| Wooting | WootNGine | `wootngine.exe` | [Per-key lighting, profiles and magnetic switches](docs/review-wooting.md) |
| QMK / VIA / Vial / Keychron / Glorious and others | QmkNGine | `qmkngine.exe` | [Lighting and key mapping on open keyboards](docs/review-via.md) · [Selected keyboards with stock firmware](docs/keyboard-controls.md) |
| Endorfy / SPC Gear | EndoNGine | `endongine.exe` | [Keyboards, mice and a microphone](docs/review-endorfy.md) |
| Lamzu / Pulsar / Endgame Gear / Glorious / VXE / Zaopin and others | AimNGine | `aimngine.exe` | [Mice with onboard memory](docs/review-aim.md) · [Battery of headsets, keyboards and mice](docs/review-aim.md#battery-only-devices) · [All brands](checked.md#aimngine-multi-brand) |
| PlayStation / Xbox / Nintendo Switch / Steam and other game controllers | PadNGine | `padngine.exe` | [Battery, button and stick test, button mapping, profiles, lights, triggers and stick calibration](docs/review-pads.md) |
| Philips Hue / Govee / Nanoleaf / WLED / E1.31 | LumiNGine | `lumingine.exe` | [Smart lights in your home network](docs/review-network.md) |

Every brand uses the same settings page. **Save to device** writes your settings to the device, so they work on another computer and without NGineHub. If a device cannot store a setting, the button says **Apply** instead. See [which devices work and which still need testing](checked.md).

Before saving or resetting to factory defaults, NGineHub tries to keep the settings it last read from the device, up to five sets per device, on this computer. Pick one under **Earlier settings**, check what will change and save it. If a save fails halfway, use **Restore previous settings** in the error message. The offer stays after you reconnect the device or restart NGineHub. NGineHub then cannot be sure that it is the same device, so it asks you to check and only loads the earlier settings for you to review and save. The same applies when a wireless device stopped responding or its receiver does not say which model is behind it. Values the device never reported cannot be restored, and a set belongs to the onboard profile it was read from.

If the recovery point cannot be stored, NGineHub pauses the write. When offered, continuing without a backup authorises a single attempt. You may be unable to undo the changes. Save or discard pending edits before restoring. Recheck the device and active profile after reconnecting.

<details>
<summary><strong>App icons and microphone status in the system tray</strong></summary>

![Integration icons in the Windows notification area, including a microphone with a red mute badge](docs/images/tray.png)

Each integration has its own icon. HyperNGine shows a microphone when mute controls are available. A white minus on red means muted. Grey means disconnected. During charging, the lightning bolt turns dark below the battery level and stays white above it. Hover over the icon for the exact percentage if the device reports it.

![Charging icons at six sizes from empty to full. The lightning bolt changes from white to dark where the battery fills.](docs/images/tray-charging.png)

</details>

> **A device shows up but stays dark?** Check **Requirements** and make sure the device is visible in the saved 2D layout. Windows can identify a model even when its LED controller is unsupported. See [OpenRGB, drivers and troubleshooting](docs/rgb.md).

<details>
<summary><strong>Identical devices, receivers and background processes</strong></summary>

- **Rival 5 #1** and **Rival 5 #2** are positions in the current list. Profiles follow a device key. Moving a device without a serial number to another USB port may change its key. Its place on the 2D map then moves over by itself. A mouse connected by both cable and receiver is one entry. With two identical mice, every connection stays visible so that none gets lost. HyperNGine handles one microphone or headset of a given model at a time.
- The list follows HID connections. **Refresh** also checks devices behind receivers. You can configure startup and prepare OpenRGB files without starting a controller scan.
- Shared RGB starts background integrations only for connected devices included in the layout. An empty HyperX inventory no longer starts HyperNGine.
- With sync off, the hub starts hardware support when you open a panel. SteelNGine and LogiNGine can keep their engines running after you close a panel. HyperNGine keeps its tray icon in the same process as its window.
- Close other apps controlling the same hardware before testing. Keep your wheel's force feedback driver installed.

</details>

<details>
<summary><strong>Navigation and shortcuts</strong></summary>

| Shortcut | Action |
| --- | --- |
| **F5** or **Ctrl+R** | Refresh devices and the page while keeping the RGB draft. |
| **Alt+←** or **Alt+→** | Go back or forward, including the selected device. The title bar and mouse side buttons work too. |
| **Tab** or **Shift+Tab** | Move between controls. |
| **Arrow keys** | Move focus by position, adjust a slider or move a selected device. Hold **Shift** for larger steps. |
| **Enter** or **Esc** in an unsaved changes dialog | **Enter** confirms the selected action. The default is **Save** when available, otherwise **Cancel**. **Esc** cancels. |

</details>

## Macros

### Shortcuts for any keyboard

1. Open **Macros → General**. In **Sequences**, record a series of keys, mouse clicks and delays. Or use **Commands** to type text, optionally followed by Enter, or start a trusted local EXE with arguments. Quote arguments that contain spaces.
2. In **Shortcuts**, choose the action and **Record shortcut**. Press **Alt+3**, choose **Add shortcut** and select **Apply**. The first shortcut enables global shortcuts on Windows. Release the keys in another app to run it. **F12** stops a sequence.
3. For a game, choose **Add game** and select its executable or enter its file name, for example `game.exe`. Assign a different action to the same shortcut. While the game is in front, only matching shortcuts change. Reopen saved assignments from **Game profiles**.

Keep NGineHub running on Windows. Shortcuts pause while editing in the Hub. Avoid storing secrets in text commands. The Hub saves these actions locally in plain text, separately from device profiles. On Linux you can edit and save them.

### Device macros

Open **Macros** in the sidebar and choose the mouse or keyboard and profile. Pick **New macro**, start recording, then use keys, mouse buttons or the wheel inside the highlighted area. **Esc** or switching windows ends recording. **Preview** shows the steps without sending input. You can also add holds, releases and delays manually.

On Windows, choose the macro in the device’s button settings, enable bindings and select **Apply**. The common profile runs on this computer while NGineHub or the integration is running. It does not write macros into onboard memory. For existing LogiNGine assignments (including steering wheels) and SteelNGine triggers, select the integration name under **Macros**. Both use the same editor and retain their original settings files. On Linux you can edit these profiles and export them to a file.

## RGB zones and outputs

In **Settings → RGB zones and outputs**, select the device and physical port. Set the chain length, active LEDs, direction and channel order. On fixed outputs the inactive tail stays black and subsequent channels keep their offsets. See [ARGB setup](docs/argb-outputs.md) and [driver selection](docs/rgb-ownership.md).

In the device panel, click the thumbnail beside the name to enlarge the preview. On Windows, the [original K55 RGB](docs/review-corsair.md#live-colors) has three paintable zones. Selecting a key changes its whole zone.

Use the switch beside each port to turn off unused zones. The diagram hides that output and NGineHub sends black to it in both local effects and Shared RGB. Turning it back on keeps the channel number and any painted colors. **Restore default zones** resets the switches for that device. The device controls its onboard effects.

Choose RGB, RBG, GRB, GBR, BRG or BGR for the device. Each zone can inherit the device order or use its own. Two identical devices keep separate settings. OpenRGB outputs appear when the controller connects. For other integrations, open the device panel once to load its zones.

For adjustable ARGB outputs, enter the number of LEDs beside each port and choose **Save in hub**. For digital ports controlled through OpenRGB the button says **Apply lengths**. Use zero for an unused port where supported. Fixed lengths and automatic measurements are read-only. The Razer Chroma Addressable RGB Controller supports up to 80 LEDs per channel and 240 in total.

<a id="shared-rgb"></a>

## RGB Studio

Open **Effects** to try a look on the desk preview. The message under **RGB Studio** tells you whether changes stay in the preview or reach your devices immediately. Studio saves changes automatically after a short pause. Use **2D layout** to move devices and **Devices** to check which ones participate.

In **RGB Studio → Profiles & groups**, create a group such as “Desk” and add your devices. Under **Used in**, select the profiles that should include it. You can rename groups and profiles. Each profile saves an effect, background, path and 2D layout. With no groups selected, the entire visible layout participates.

**Run two effects at once.** Select “Desk” and “PC” in profile A. Under **Editing**, choose “Desk” and set a wave. Choose “PC” and set a solid color. Membership is shared, but each profile stores its own group effects. **Use profile effect** restores inheritance. Images, screen capture and scripts remain available for the profile effect.

When a device belongs to multiple selected groups, the first one in the list with a custom effect wins. The device row identifies that group. **Move group to top** changes the order across profiles. Close standalone engines before updating and replace the entire package. Old engines may not understand layouts with group effects.

Open **Lighting → Start painting** on a device or choose an effect. Pick a colour and click a lit area or its label. Drag across keyboard keys or individual strip LEDs. **Entire device** fills the visible zones. Use the eraser to reveal the effect underneath. **Undo** or **Ctrl+Z** reverses the last stroke. Choose **Rename zone** to label a connector. On the matching RTX 3060 Ti, **Light strip** represents channel 5.

**Game profiles** lists app assignments and the last known onboard profile of supported devices. Group by game or device. Open a linked panel to refresh readings or edit the corresponding settings.

**Try a ripple from your keyboard to a mouse of another brand.** You need two compatible devices with controllable lighting.

1. In **RGB Studio → 2D layout**, drag the devices to their real positions. The list shows the devices that NGineHub recognized, under their own names. **−** leaves a device out of shared RGB and **+** brings it back.
2. With shared RGB off, open **RGB Studio → Effects → On keypress → Click ripple**. Use **Test W** or **Test mouse** to preview a pulse. Once shared RGB is on and changes are saved, these buttons also send the pulse to your devices.
3. To aim the wave, open **Effect on the 2D map** under the effect settings, turn on **Set a path** and drag **Target** to the mouse. Adjust the width and intensity. For a continuous effect, set **Start** as well.
4. Select **Enable shared RGB** and press **W**. From now on, every change reaches the devices right away. The arrow next to the button undoes it. **Disable shared RGB** brings back local software profiles. PC controllers may retain the last frame.

![RGB Studio effect gallery with search and category filters on the left and a desk preview, brightness, speed and direction controls on the right](docs/images/rgb-en.png)

Explore **61 effects** in **Calm**, **Motion**, **On keypress**, **Music** and **Image and game**. The thumbnails are animated. Search by name, mark favorites with the star or let **Surprise me** choose. Keep the original colors, choose two colors or place a gradient along the path. Open **Background** to set a separate layer such as a solid color, a tide or northern lights. **Effect intensity** blends the effect with the background. **Brightness** changes both layers.

**RGB Studio → Effects → Image and game → Image** maps a PNG, JPEG, BMP or animated GIF across the desk. NGineHub keeps a local 64 × 36 copy. Transparency reveals the **Background** layer. **Two colors** maps luminance to your palette and **Gradient** distributes it across the map.

**Screen colors** samples the main display while shared RGB is on. Device colors may reflect what is visible on the screen. The active profile resumes at startup. Choose another effect or disable shared RGB to end sampling. [Preview an image across a keyboard and two mice](docs/images/image-en.png) · [Limits and file formats](docs/rgb.md#image)

Write **your own effect** in a plain text file. Saving it in Notepad refreshes the effect at once. [Guide and six examples](sdk/rgb-effect/README.md).

Keep a look under a name in **Saved looks**, below the effect settings. Bring it back with one click, from an alert rule or from another program.

<details>
<summary><strong>Edit the map, resize devices and restore a layout</strong></summary>

Open **RGB Studio → 2D layout** or run `nginehub.exe --layout`. In a standalone brand window, **RGB Studio** is in the title bar. The list shows detected devices with lighting. Select one to see its position and size below the map.

- Position each mouse or LED strip separately. Coordinates and dimensions are shown in centimeters. Hide an item with **−** to exclude it from sync while keeping its panel available.
- Drag the orange handle to resize an item. Hold **Shift** to change the width and height of a keyboard, mouse pad, monitor, case or LED strip independently. Other devices keep their shape. **Real size** restores the reference dimensions for that device type. Moving the case also moves visible parts whose centers are inside it.
- After you click an item on the map, the arrow keys move it and **Space** previews a wave. **Ctrl+Z** undoes up to 32 changes, including **Reset layout**, and **Ctrl+Y** redoes them. Changes are saved on their own.
- If another window saved a newer version, **Refresh** loads it.
- **Esc** returns to **Effects**. NGineHub asks about changes only if saving them failed.
- Each [map](core/runtime/src/layout.rs) uses a 64 × 36 grid. One unit represents a key pitch of about 19 mm. The default monitor measures roughly 57 × 41 cm and the keyboard 42 × 14 cm. The PC uses an [ATX board](https://www.gigabyte.com/Motherboard/B550-GAMING-X-V2-rev-10-11-12/sp) and a [three-fan card](https://www.gainward.com/main/vgapro.php?id=1233&lang=en) as references. Updates preserve dimensions that you changed yourself.

The [editor](core/ui/src/studio.rs) and [device illustrations](core/ui/src/studio/figures.rs) use the center of each item for its position. The editor saves `%LOCALAPPDATA%\NGineHub\layout.json` atomically. The [lighting profile](core/runtime/src/desk/sync.rs) in `desk.json` is shared across running integrations and restored at startup. Profiles and groups are in `rgb-studio.json` in the same folder.

</details>

<details>
<summary><strong>Mouse clicks, colors and zones</strong></summary>

Left, right, middle, X1 and X2 clicks can each start a ripple, even without a keyboard. [Windows Raw Input](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerrawinputdevices) identifies the mouse when available. If Windows reports a single ID for several mice on one receiver, the hub skips ambiguous clicks. A fallback can use a common mouse position. The hub does not log keystrokes or mouse movements to disk.

**Two colors** alternates the primary and secondary colors over time, or splits a static effect in half. **Gradient** follows the selected axis or path. The background has its own speed and brightness. It remains visible outside the path. Choose solid black for a fade to black. Individual panels can have their own backgrounds.

Single-color zones can vary in brightness on compatible SteelNGine and HyperNGine devices. A muted microphone may stay dark. LogiNGine runs compatible HID++ lighting independently of wheel support. Some mice and pads need reconnecting to restore factory behavior.

</details>

<details>
<summary><strong>Music and game events</strong></summary>

For **Music**, select a Windows input or output under **Settings → General → Audio source for RGB**, or in **RGB Studio** while a music effect is selected. The [level meter](core/runtime/src/audio.rs) defaults to the multimedia output, works independently of the audio module and reads levels without recording samples or changing Windows audio devices.

On Windows, choose **Image and game → Game** and enable shared RGB. Leave **All games → Automatic → Game lighting** selected. One profile accepts games using the supported GameSense, Chroma and LIGHTSYNC inputs. The foreground game has priority. Pin a detected executable to limit a layer to that game. Use a level bar, a pulse below a threshold, game lighting, or a flash for a kill, death, assist or any recognized action. Each group can display a different reaction. The NGine server runs locally in the SteelNGine process, even without SteelSeries hardware. A new assignment enables all inputs by default. Choose a specific source to limit them.

- **All games** needs no title list or per-game scripts. A level bar appears if the game only sends a meter. A live picture from any enabled SDK takes priority. The Riot match reader is an additional input for League of Legends when pinned to **Automatic** or **NGine**, or when automatic clips are enabled for that game.
- **GameSense** remains selected for existing profiles. Close SteelSeries GG before starting a [compatible game](https://github.com/SteelSeries/gamesense-sdk/blob/master/doc/api/sending-game-events.md). The receiver publishes its address in `coreProps.json` and restores the previous file if it still owns the entry. NGine renders colors, zones, keys and bitmaps. The bar prefers health, then the most recent eligible meter. The default range is 0–100.
- Start **Automatic → Game lighting** before the game. **Razer Chroma** supports local HTTP (54235), HTTPS (54236) and WSS (13339). Some games connect over TLS to `chromasdk.io`, which public DNS points at your own computer. For these turn on **Chroma games without Synapse** below **Game source** and confirm the Windows question. The SDK includes a [native provider](sdk/game-rgb/native/README.md) for clients that can select one. Games that load Razer’s signed library are outside this scope. See [local Chroma without Synapse](sdk/game-rgb/README.md#local-chroma-without-synapse).
- **LIGHTSYNC (LGS)** works without G HUB. Games with an LGS pipe client connect directly. For games that look up an LED SDK provider in Windows, close the games, set **Game source** to **Automatic** or **LIGHTSYNC (LGS)** and turn on **LIGHTSYNC without G HUB**. Confirm the Windows administrator prompt. Both installed and portable versions include the [32-bit and 64-bit providers](sdk/game-rgb/logitech/README.md). The switch applies to all users. NGine saves the standard G HUB entries for each architecture. Turning the switch off restores them wherever NGine is still registered. An unrecognized provider blocks activation. If G HUB is using the LGS pipe, close G HUB and restart the game.
- **NGine** identifies the game process and keeps one active picture, with other inputs on standby. The [server](core/runtime/src/game/router.rs) assigns an ID to each recognized occurrence. For example, a single step in a GameSense `PLAYER_KILLS` counter triggers one flash even while two other SDKs update colors. A color alone cannot identify a kill. See [protocols and limitations](sdk/game-rgb/README.md#existing-games).
- Expand **Game diagnostics** to see the last four action reports, their sources and IDs. The panel counts new events, duplicates, skipped standby reports and errors separately. The latest time, median (p50) and 95th percentile (p95) measure batch processing in NGine. They exclude transport and LED response time.

The effect background returns when data expires. Disable shared RGB to restore local lighting.

</details>

<details>
<summary><strong>Razer, GIGABYTE and Gainward lighting</strong></summary>

Windows and Linux packages include **OpenRGB 1.1 (8e16de2)**. Extract the complete package. NGineHub checks the files before starting its private server. If another OpenRGB is running, close it and free port 6742. Lighting resumes automatically. [Setup and upgrade procedure](docs/rgb.md)

Every controller has the same page as a SteelSeries keyboard: a drawing, the shared effect catalogue, painting and a live preview. **RGB Studio → Devices → Include PC components** decides whether the motherboard, GPU and RAM join the shared effect.

Motherboard identification and GPU readings also work independently of RGB. With a custom VBIOS, a Gainward card reported as Palit can have a display label. The original reading and hardware commands stay unchanged. See [OpenRGB and optional PawnIO](docs/rgb.md).

</details>

## momentsNgine game clips

On Windows, go to **Tools → Clips → Games → Add game**. Select a running window and save its profile. Recording is preselected for the chosen game. On later launches, [momentsNgine](moments/src/session.rs) buffers the approved window while it is in the foreground. Switching away, locking Windows or pausing from the tray ends the session, finalizes any marked footage and clears the buffer.

- **Ctrl+Shift+F8** keeps 30 seconds before and 10 seconds after the action by default. Change the shortcut and timing in Clips. Nearby actions share one file with multiple markers, up to 90 seconds. Boundaries depend on available keyframes and footage.
- **Every game** has the same action settings. New profiles preselect kills. You can also select deaths, assists and other keyed `player.*` events. Deselect every action for hotkey-only capture. Existing profiles keep their selections.
- Automatic clips use the local SDK listeners even with shared RGB off. The [server](integrations/steel/engine/src/gamesense.rs) accepts player counter increments from GameSense, keyed actions from the approved process and verified match data from available adapters. Use the hotkey when a game sends colors alone or has no reliable event source.
- Enable **In-game notification** in clip settings for a three-second confirmation over the approved game window once the file is saved. If Windows notifications are also on, they provide a fallback when the overlay is unavailable.
- Enable game sound, a specific microphone and the Discord desktop app independently in the game profile. All three are off by default. **Ctrl+Shift+M** mutes the microphone for clips only. Discord audio can include notifications and shared streams. Voice chat played by the game can remain on the game track.
- Choose **Library → Play and edit**. Press Space to play or pause, **I** to set the start and **O** to set the end. Adjust or mute individual tracks and click **Save a copy**.
- **Share the copy.** It contains the selection and a single mix, or video alone if you muted everything. The original MP4 retains its mix and separate AAC tracks for every recorded source. Older clips with a single audio track only support adjusting the full mix.
- Audio-only edits preserve the encoded H.264 video. Trimming re-encodes the selected frames. An accepted export can finish after you close the Hub.
- **Clips → Games** shows recording speed, encoder latency, queued frames and buffer usage. Repeated frames from a static image are counted separately from dropped frames. When the recorder detects overload, you can try 720p30 and save the profile to apply it.
- In **Library**, open a clip in your default player, pin it or confirm deletion. The default limit is 10 GiB. Automatic removal of the oldest unpinned clips is opt-in.

## In-game overlay and monitoring

On Windows, open **Tools → Overlay**, enable it, then use **Games** to add an open window or EXE and save. Automatic activation matches the full executable path. You can also use a shortcut in an unlisted window until you switch away. The overlay works independently of recording, RGB and device screens.

- **Ctrl+Alt+F9** shows or hides the panel. **Ctrl+Alt+F10** toggles performance metrics. Change or disable each key under **Shortcuts**.
- **Discreet** shows changes for three seconds. **Status bar** reports battery and charging, confirmed profiles, separate hardware and AudioNGine mute states, ChatMix and the clip buffer. **Performance** shows selected metrics and charts. Combine both panels if desired.
- **Widgets** controls order, battery threshold and device selection. Pick a specific microphone if multiple devices are connected. A dash indicates missing data. Clip confirmations require a completed file in the library.
- In **Widgets → Load and memory**, choose **Active game**, **Whole PC** or **Game and PC**. Compare CPU, GPU, RAM and VRAM side by side. The PC includes the game. Game readings cover the foreground process alone. Process RAM is its private working set. Both VRAM columns refer to the same adapter. Choose **GB** (one billion bytes) or **%** of capacity. Temperatures describe the hardware.
- **Game and display FPS** separates application frames (**Render**) from all displayed frames (**Display**), including generated frames. The FG indicator requires positive classification by the [game or driver](https://github.com/GameTechDev/PresentMon/blob/v2.6.1/README-ConsoleApplication.md). **Present** counts unclassified presentations. A single FPS reading cannot determine the number of generated frames. The editor uses labeled example readings.
- Current FPS covers about one second. Average FPS, mean frame time, P99 and lows use up to 60 seconds of frame intervals. Each low is 1000 divided by the mean duration in milliseconds of the slowest fraction. 1% low and P99 require 100 intervals, 0.1% low requires 1,000. The chart shows the last 60 intervals.
- A local CSV assigned under **Games** takes priority. Otherwise the bundled PresentMon can capture the active PID, with RTSS as a fallback. If an ETW session fails, check [capture permissions](https://github.com/GameTechDev/PresentMon/blob/v2.6.1/README.md#user-access-denied). NGineHub does not change Windows group membership. You can turn off live capture per layout.
- Choose **Games → Edit layout** to customize monitor, corner, margin, scale, contrast and opacity per game. Disable customization to inherit the default again. The overlay stays within the game area on the selected display and passes input through. Use windowed or borderless mode. Exclusive fullscreen may hide the overlay.

## ScreenNGine for LCD and OLED displays

![Screens editor with the clock selected on an Apex 7 TKL OLED, page thumbnails below the preview and position and size controls on the right](docs/images/screens-en.png)

Open **Tools → Screens** in the hub. If you see **No display found**, connect a device with a [supported LCD or OLED display](docs/screen-devices.md). It appears automatically. A standalone brand window shows **Screens** in its title bar once it detects a display.

1. Select the display at the top and open **Layout**. Under **Add widget**, pick a widget for the current page or choose **Ready-made views** to start a new page. Each display has its own project with up to 16 pages.
2. Drag a widget to move it or drag a corner to resize it. Use the arrow keys to move it one pixel at a time. Select a thumbnail below the preview to switch pages.
3. Select **Apply** to show the page on the display. To stop, choose **Display settings → Return the display to the device**. The AJAZZ AK820 Pro stores a picture or GIF. Use **Send to screen** there.

Widgets include clocks, a calendar, the moon phase, custom text, the current track, an audio spectrum, battery levels, CPU, GPU and memory readings, frame rate, animations, images, GIFs and video. **Display settings** controls brightness, rotation, notifications, OLED protection and blanking when idle.

On supported SteelSeries models the editor can import earlier OLED pages without modifying the original. Check [device limits and setup](docs/screen-devices.md), [media and sensor sources](docs/screen-renderer.md) and [OLED migration and app permissions](docs/screen-oled.md). Physical display output currently requires Windows and a supported USB interface.

On Windows, changing the Hub language updates built-in captions in the preview and on supported SteelSeries keyboards and base stations. This includes ChatMix, time meters, the empty media and image messages, and the low-battery alert. Edit a caption to replace it with your own fixed text. Track metadata, custom messages and images from the OLED SDK keep their original content.

## Audio and ChatMix

The balance source can be separate from the playback device. Choose an [input source](docs/chatmix-inputs.md) and optionally a second independent controller. Media volume keys keep their usual function unless explicitly mapped. [Session recovery](docs/audio-restore.md) accounts for subsequent manual changes.

On Windows, open **Tools → Audio** in NGineHub or launch `audiongine.exe` and turn on **Audio module**. The mixer, microphone processing, EQ, audio profiles and shortcuts run in `audiongine-engine.exe`. New installations start with audio off. The first launch imports audio settings from `steelngine.json` into `audiongine.json` beside the executable. The hub resumes audio only if you left it enabled. The physical ChatMix dial uses SteelNGine for compatible SteelSeries hardware. The software slider works independently.

![ChatMix with the game and chat levels balanced and USB Audio selected as the output](docs/images/ux/0.5.1/en-audio.png)

1. In **Audio → Mixer**, choose the Windows output used by your game and voice chat. Apps join **Game** by default and known voice apps join **Chat**. Move an app if needed. **None** restores the base volume and keeps the app out of the mix. You can also change an app's volume in the Windows volume mixer or in Xbox Game Bar (**Win+G**).
2. Select **Slider** to adjust the balance with any headset. **Center** removes the extra attenuation. Apps sharing one [Windows audio session](https://learn.microsoft.com/en-us/windows/win32/coreaudio/audio-sessions) share one volume.
3. Choose **Dial** if your SteelSeries headset or base station reports its position.

The tabs work with any headset and microphone.

- **Mixer** can also lower the game while someone speaks and clean up incoming voices through a virtual cable.
- **Equalizer** has separate curves for Game, Chat and the microphone. Use a preset, paste an Equalizer APO or AutoEq curve, or import your settings from Sonar.
- **Microphone** removes noise live, cuts rumble, evens out the volume and has a noise gate. Record a sample to compare the result with your own voice. **Clean audio directly on the mic** passes it to every app. Turning it on needs administrator approval and interrupts Windows sound for a few seconds.
- **Shortcuts** include push-to-talk and muting the microphone, Game or Chat.

If your output driver already manages its own effects, **Separate EQs without added latency** may be unavailable. ChatMix still works. For separate EQs, choose another output in **Mixer** or use two virtual cables with some added latency. See [Audio and ChatMix](https://github.com/matiserv/NGineHub/wiki/Audio-and-ChatMix) for microphone recovery after a Windows Audio restart.

Turning the module off stops processing and releases the shortcuts. It keeps your configuration and restores the Windows settings the mixer changed, unless you changed them yourself.

## Batteries and alerts

A current driver reading takes priority, followed by Windows. The last known value is marked stale. Zero is a valid percentage. Bluetooth LE battery reads are optional.

In **Settings → Batteries** you can:

- show icons next to the clock, one per device, as a battery drawing or a number,
- see the level in the window title bar and open the device with a click,
- build your own alert rules: low or charged battery, charging started or stopped, device connected or disconnected, or an event from another program. A rule can also turn Shared RGB off or switch to a saved look. Ready-made rules take one click.

Alerts and icons work while NGineHub is running. To keep them after you close the window, turn on **Keep running after the window is closed** in **Settings → General**. The app does not control fans. The motherboard and graphics card pages only show whether you have [FanControl](https://getfancontrol.com/).

### Switch colors when a render finishes

1. Set up a lighting effect in **RGB Studio** and save it under `Done` in **Saved looks**.
2. In **Settings → Batteries → Alerts**, select **Add your own** and set **When** to **Event from another program**. Enter `render_done`, choose `Done` and set its duration.
3. Enable the local API under **Settings → Programs**. Give the rendering app **Read and control** access. Leave home network access off for an app on the same PC.
4. Send `render_done` with the [Python client](sdk/hub-api/hub.py) or [`POST /v1/events`](docs/api.md). The hub must be running and the event name must match the rule.

## SDK

The [public session SDK v1](sdk/hub-api/README.md) has separate permissions for displays, ChatMix, shared RGB, battery readings and game profile summaries. After enabling the API, use `nginehub.exe --sdk` to run without the main window. Try the Python examples for [OLED text](sdk/hub-api/oled_text.py) and [ChatMix](sdk/hub-api/chatmix.py).

| What you want to build | Start here | Windows package |
| --- | --- | --- |
| A device integration in any language | [Integration SDK](sdk/README.md) · [Sample Mouse](sdk/sample-mouse/Provider.cs) and [Sample Light](sdk/sample-light/Provider.cs) in C# | `NGineHub-Integration-SDK.zip` |
| A keyboard or mouse on a protocol the hub already knows, or just a new drawing, without writing code | [Device package](sdk/README.md#device-package) · [Sample Device](sdk/sample-device/integration.json) | `NGineHub-Integration-SDK.zip` |
| Your own lighting effect in a plain text file | [RGB Effect SDK](sdk/rgb-effect/README.md) · [six examples](sdk/rgb-effect/examples) | `NGineHub-RGB-Effect-SDK.zip` |
| A ChatMix dial, shortcut or USB controller | [ChatMix API v1](docs/chatmix.md) · [Python client](examples/chatmix.py) | `NGineHub-ChatMix-SDK.zip` |
| Read devices and batteries, change Shared RGB and trigger rules from a Stream Deck, Home Assistant or a script | [Local API v1](docs/api.md) · [Python client](sdk/hub-api/hub.py) | `NGineHub-API-SDK.zip` |
| Text, progress bars or drawings on a SteelSeries OLED | [OLED SDK v1](sdk/oled/README.md) · [Python demo](sdk/oled/demo.py) | `NGineHub-OLED-SDK.zip` |
| Game levels, lighting and events for shared RGB or local frames for SteelNGine | [Game RGB SDK](sdk/game-rgb/README.md) · [Python demo](sdk/game-rgb/demo.py) | `NGineHub-Game-RGB-SDK.zip` |

Try the OLED and Game RGB demos offline with Python 3.11+ and no extra packages. Extract each ZIP into its own folder and run `python demo.py` for a terminal preview.

- To use a physical OLED, open **Tools → Screens**, choose the display, enable **Display settings → App content (OLED SDK)** and select **Apply**. Each display needs its own permission after migration. Run `python demo.py --list` to find its ID.
- For the shared Game RGB demo, close SteelSeries GG, select **RGB Studio → Effects → Image and game → Game → GameSense** and enable shared RGB. Run `python demo.py --send shared`. Choose **Disable shared RGB** to return to local lighting.

The Game RGB SDK sends game events over local HTTP. The local API uses HTTP and server-sent events. The ChatMix, OLED and executable integration protocols use JSON Lines.

<details>
<summary><strong>Run a community integration</strong></summary>

An integration is a separate process. The provider detects devices and handles hardware commands. The hub displays its devices and controls in the same categories as built-in integrations and sends LED colors during sync. You can build and test [Sample Light](sdk/sample-light/Provider.cs) with `.\sdk\test.ps1` without compiling NGineHub.

1. Open **Integrations → External integrations** and select **Open integrations folder**. Copy in the provider folder with `integration.json` and, unless it is a [device package](sdk/README.md#device-package), `provider.exe`. Refresh the list.
2. Check the source before choosing **Trust and enable**. The executable runs with your Windows permissions. Changing the manifest, executable or artwork requires new consent.
3. Disable the integration and refresh to stop its process.

</details>

<details>
<summary><strong>Control ChatMix from a script</strong></summary>

With the Audio module running, open PowerShell in the folder containing `ngine-chatmix.exe`. Positive values favor chat and negative ones favor the game.

```powershell
.\ngine-chatmix.exe get
.\ngine-chatmix.exe step 5
.\ngine-chatmix.exe set -25
.\ngine-chatmix.exe center
```

Use `stream` for a persistent JSON Lines connection. The [Python example](examples/chatmix.py) handles requests and replies.

</details>

<details>
<summary><strong>Build an integration into NGineHub with Rust</strong></summary>

The [core](core/runtime/src/lib.rs) provides color, geometry, effects, timing, IPC, OpenRGB and an optional [OLED renderer](core/oled/src/lib.rs). The [host](core/ui/src/host.rs) owns the window, navigation, language selection and single-instance handling. Integrations use the shared [controls](core/ui/src/widgets.rs) and [hardware panel](core/ui/src/hardware.rs). Device catalogs, protocols and vendor features belong in the integration.

Read the [integration contract](docs/integrations.md) and the [UI architecture](docs/ui-architecture.md) first. An integration supplies data and composes its page from shared components. It must not depend on GPUI or draw its own views. If a component is missing, add it to the core. `python scripts/check_ui_architecture.py` checks this rule.

1. Create a library under `integrations/<id>`. Register the crate in the workspace and `hub/Cargo.toml`. Export `pub const INTEGRATION: ngine_ui::Integration` with a unique ID, metadata, icon and color.
2. Declare categories in `devices`. All detectors share a [HardwareSnapshot](core/runtime/src/adapters.rs) of USB devices, DXGI adapters and the board. In `detect`, return one `DetectedDevice` per instance with a connection key in `instance` and a capability flag in `shared_rgb`. List the models in `catalogue`.
3. Use the [HID API](core/runtime/src/hid.rs) for paths, collections, hotplug and reports. `usb_instance_for_hid` follows the [Windows device tree](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_parent) to a USB parent. Profiles use a hash of the [instance ID](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/device-instance-ids). Decode replies in the integration and invalidate pending commands on disconnect.
4. `mount` returns a `PanelView`. Open the shared page with `device_panel::mount`, `mount_with` or `mount_from` and supply the devices, a `Connection`, lights and `Editor` entries. If the brand has its own engine, use the shared [engine connection](core/ui/src/link.rs). Use `settings` for brand-wide settings, `startup` for sign-in and `background` for resident tasks. Keep hardware I/O off the UI thread.
5. Declare an engine, embedded handler or OpenRGB controller in `rgb`. Check `SyncClock::frame_if` and `Layout::includes` for every target. Sample `SyncFrame::instance_color` or `SyncFrame::instance_point` with the same instance key as `detect`. Use `Layout::point` for coordinates and `Layout::strip` for strips.
6. Keep `game_events: false` unless you provide game data. SteelNGine publishes the game router state with `ngine_core::game::publish_live`. The older `publish` path carries a short-lived 0–1 value or a missing-data signal. Other integrations use `SyncFrame`.
7. Add the integration to the static [hub registry](hub/src/registry.rs), Windows package script and NSIS installer. For its own window, add `launchers/src/bin/<name>.rs` and the ID with its display name in [launchers/build.rs](launchers/build.rs). For example, `nubingine.rs` opens the ID `nubi`. This small program of about 0.5 MB starts `nginehub.exe --only <id>`, so the interface is installed only once. See [GigaNGine](integrations/gigabyte/src/lib.rs) for a small example and [SteelNGine](integrations/steel/panel/src/lib.rs) for one with its own engine and extra tabs. [Shared device page, lights and custom model artwork](docs/integrations.md) lists what NGineHub provides and what the brand supplies.

The [translation catalogs](core/runtime/i18n) share JSON keys across PL, EN, DE and FR. Use `ngine_core::t!("hub.title")` or `ngine_core::t!("hub.update.available", version)` for checked messages. Keep protocol IDs, model names and user data unchanged. The language is stored in `%LOCALAPPDATA%\NGineHub\language.txt`. Background processes may need a restart.

</details>

## Build and test

For Linux, [install the native dependencies and build the hub package](docs/linux.md#build-and-run). The full workspace includes Windows-only components.

On Windows x64, install stable Rust for MSVC, Visual Studio Build Tools with the **x86 and x64 C++ tools** and the Windows SDK. The hub embeds LIGHTSYNC providers for both client architectures. Packaging also needs Python 3.11+, PowerShell and NSIS 3 with `makensis.exe`. Run these commands from the repository root.

```powershell
cargo fmt --all -- --check
python -B scripts/check_ui_architecture.py
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python -B -m unittest discover -s examples
python -B -m unittest discover -s scripts
python -B -m unittest discover -s sdk/hub-api
python -B -m unittest discover -s sdk/oled
python -B -m unittest discover -s sdk/game-rgb
cargo test --workspace --locked --lib python_demo_server -- --ignored
.\scripts\test-languages.ps1
.\scripts\build-windows.ps1
```

`build-windows.ps1` builds the workspace three times to pin the checksums of the audio components, then puts the packages in `dist`. The first run downloads OpenRGB and `-Offline` uses the saved copy. `-SkipBuild` only repackages the result of an earlier full run.

For everyday development use `cargo build --workspace --release --locked`. Build the whole workspace so the engines and libraries sit beside the executables. Such a build cannot install the system audio effect. Some ignored tests require separate fixtures. Hardware support still needs testing on the target model and firmware.

<details>
<summary><strong>Reproduce the screenshots and build a release</strong></summary>

Run the [preview example](hub/examples/preview.rs) from the repository root. It uses a temporary profile and simulated devices. The desk demo shows SteelSeries peripherals on Windows and Razer peripherals on Linux.

```powershell
cargo run --locked -p nginehub --example preview -- --layout --desk-demo --pc --en
```

In the 2D layout, hide one of the two mice and press **F5**. Only the visible mouse should participate in shared RGB. For other views, replace the arguments after the standalone `--` in the command above.

| View | Preview arguments |
| --- | --- |
| Dashboard with readings | `--dashboard-data --en` |
| RGB Studio effects | `--rgb --desk-demo --en` |
| Image effect | `--rgb --desk-demo --image-demo --en` |
| OLED editor on Windows | `--panels --screens --en` |
| Mouse DPI, polling rate and buttons | `--device --mouse --en` |
| Wooting switch response | `--device --wooting --en --desk-demo` |
| Analogue Xbox axes | `--profiles --keyboard --axes --en` |

Use `--pl`, `--de` or `--fr` in place of `--en` to check translations.

The [release workflow](.github/workflows/windows.yml) tests the Windows build and calls the [Linux workflow](.github/workflows/linux.yml) for release tags. A new `vX.Y.Z` tag matching the workspace version in `matiserv/NGineHub` publishes the Windows installer and portable ZIP, Linux archives, SDK packages and `SHA256SUMS.txt` with GitHub build attestations. The release also needs `docs/releases/vX.Y.Z.md` with `# NGineHub vX.Y.Z` in its first line. Branch builds upload artifacts only.

</details>

## Report a bug

1. Repeat the problem, then open **Settings → About → Problem report**. Choose the device and describe what happened.
   If a control is missing or behaves differently in the manufacturer's app, you can [record one change at a time](docs/diagnostics.md#record-from-the-problem-report). Avoid typing on a keyboard being recorded.
2. Read the preview and select **Copy summary**. Paste it into the [report form](https://github.com/matiserv/NGineHub/issues/new?template=app_report.yml).
3. If you want to share the file, review the whole preview and select **Save report**. The conversation and USB recording are independent. Turning off the conversation leaves any recording attached. If in doubt, share only the reviewed summary.

If the window does not open, run `nginehub.exe --report`. If the app does not start at all, use the [bug form](https://github.com/matiserv/NGineHub/issues/new?template=bug_report.yml).

The report stays on your computer until you share it. See [what a report contains and how it protects your data](docs/diagnostics.md).

## Licenses

[**MPL-2.0**](LICENSE) covers NGineHub, its core and built-in integrations with the following exceptions. [**MIT**](sdk/LICENSE) covers the Integration, RGB Effect, API, ChatMix, OLED and Game RGB SDKs, their examples, the [OLED protocol](core/runtime/src/oled_sdk.rs) and the [shared pipe transport](core/runtime/src/sdk_pipe.rs). Third-party components retain their own licenses. See [license scope and distribution notes](docs/licenses.md).

Open **Settings → About** to see the running version, read both licenses offline and open the third-party notices that ship with Windows packages. Each Linux archive includes `LICENSE` and `THIRD-PARTY-NOTICES.txt`.

NGineHub is an independent open-source project. The hardware manufacturers listed here do not sponsor or endorse it. Brand and product names belong to their respective owners and identify compatible hardware and its limits. See the [project notice](NOTICE.md#english) and [artwork guidelines](CONTRIBUTING.md#device-artwork).

[GitHub](https://github.com/matiserv/NGineHub) · [Issues](https://github.com/matiserv/NGineHub/issues) · [Polski](README.pl.md)
