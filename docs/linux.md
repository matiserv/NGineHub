# NGineHub on Linux

NGineHub 0.5.0 has experimental x86_64 builds for Debian 13, Fedora and Arch Linux. Download the archive for your distribution or [build from source](#build-and-run). The main window, device panels, desk editor and RGB effects use the same Rust and GPUI code as the Windows app. Device support on Linux still needs tests with physical hardware. The compatibility ratings in [checked.md](../checked.md) do not establish Linux support.

![RGB Studio with a simulated desk on Debian 13 under X11](images/linux-rgb.png)

## Download and run

Choose one archive and `SHA256SUMS.txt` from the same [GitHub release](https://github.com/matiserv/NGineHub/releases). Each archive contains a compiled executable. Rust and Cargo are only needed for a source build.

| Distribution | Archive | Value of `distro` below |
| --- | --- | --- |
| Debian 13 | `NGineHub-linux-debian13-x64.tar.gz` | `debian13` |
| Fedora | `NGineHub-linux-fedora-x64.tar.gz` | `fedora` |
| Arch Linux | `NGineHub-linux-arch-x64.tar.gz` | `arch` |

### Runtime requirements

Use an up-to-date x86_64 desktop with Wayland or X11 and a working Vulkan driver for your GPU. The Vulkan loader alone is insufficient. The application uses Fontconfig, FreeType, libxkbcommon with X11 support, Wayland, X11/XCB, DejaVu fonts and XKB keyboard data. Install missing libraries with your distribution’s package manager. The [dependency script](../scripts/linux-deps.sh) also lists the development packages for these libraries.

| Distribution | Vulkan loader | Fonts and keyboard data | Bundled OpenRGB dependencies |
| --- | --- | --- | --- |
| Debian 13 | `libvulkan1` | `fonts-dejavu-core`, `xkb-data` | `libusb-1.0-0`, `libegl1`, `libglx0`, `libopengl0`, `libharfbuzz0b` |
| Fedora | `vulkan-loader` | `dejavu-sans-fonts`, `xkeyboard-config` | `libusb1`, `libglvnd-egl`, `libglvnd-glx`, `libglvnd-opengl`, `harfbuzz` |
| Arch Linux | `vulkan-icd-loader` | `ttf-dejavu`, `xkeyboard-config` | `libusb`, `libglvnd`, `harfbuzz` |

### Verify the archive

Open a terminal in the download directory. Set `distro` to the value from the table. The last command uses the [GitHub CLI](https://cli.github.com/) to verify the build attestation.

```sh
distro=debian13
archive="NGineHub-linux-$distro-x64.tar.gz"
sha256sum "$archive"
gh attestation verify "$archive" --repo matiserv/NGineHub
```

Compare the printed digest with the line for this exact archive in `SHA256SUMS.txt`. The attestation identifies the source repository, commit and workflow. Stop if the checksum differs or verification fails.

### Launch the app

In the same terminal, extract the archive and start the app as your regular desktop user. The example uses version 0.5.0.

```sh
tar -xzf "$archive"
cd "NGineHub-0.5.0-linux-$distro-x64"
./nginehub
```

The archive extracts to one directory named `NGineHub-<version>-linux-<distro>-x64`. It contains `nginehub`, `nginehub.desktop`, `nginehub.svg`, `70-nginehub.rules`, `README.txt`, `LICENSE` and `THIRD-PARTY-NOTICES.txt`. The `usb-capture/` directory holds the optional helper for [USB recording](#usb-recording). Keep `OpenRGB/`, `OpenRGB-LICENSE.txt` and `OpenRGB-source.tar.gz` with these files. Extraction leaves desktop entries and device permissions unchanged.

If a device appears but its settings are inaccessible, see [HID permissions](#hid-permissions). For PC lighting, see [OpenRGB and effects](#openrgb-and-effects). To update, close NGineHub, verify and extract the newer archive, then start the new copy or repeat the optional installation below. User data lives outside the release directory.

## Build and run

Use Rust 1.100.0 or a newer stable toolchain. The Linux backend of GPUI 0.3 supports Wayland and X11 and needs a working Vulkan driver. The [dependency script](../scripts/linux-deps.sh) selects the matching development libraries, loader, fonts and keyboard data. Install the graphics driver for your GPU separately.

| Distribution | Inspect the packages | Package manager and keyboard library |
|---|---|---|
| Debian 13 | `bash scripts/linux-deps.sh --print debian` | apt, [libxkbcommon-x11-dev](https://packages.debian.org/trixie/libxkbcommon-x11-dev) |
| Fedora | `bash scripts/linux-deps.sh --print fedora` | dnf, [libxkbcommon-x11-devel](https://packages.fedoraproject.org/pkgs/libxkbcommon/libxkbcommon-x11-devel/) |
| Arch Linux | `bash scripts/linux-deps.sh --print arch` | pacman, [libxkbcommon-x11](https://archlinux.org/packages/extra/x86_64/libxkbcommon-x11/) |

Use an up-to-date system. On Arch, complete a normal full system upgrade before installing packages. From the repository root, install the native packages, then build as your regular user. The example uses [rustup](https://rustup.rs/) to select the same compiler as CI.

```sh
sudo bash scripts/linux-deps.sh --install
python3 -I -c 'import tomllib'  # Python 3.11+ for the build scripts
rustup toolchain install 1.100.0 --profile minimal
cargo +1.100.0 build --locked -p nginehub
python3 -IB scripts/openrgb.py linux target/debug
./target/debug/nginehub
```

Build the `nginehub` package explicitly. The workspace also contains Windows-only engines, installers and launchers. To open one panel, run `./target/debug/nginehub --only razer` from the repository root or `./nginehub --only razer` from a release directory. Pass `--quit` to close an existing instance. The optional XDG autostart entry opens the hub window at login. Closing the window stops the app. There is no Linux tray service in this build.

### Package a local release

Run [`scripts/build-linux.sh`](../scripts/build-linux.sh) on the x86_64 distribution that will run the package. In addition to the native build dependencies, you need Python 3.11 or later, `udevadm`, `tar` and `gzip`. The script reads the version from `Cargo.toml`, builds the optimized binary, verifies the rules, collects third-party notices and tests the extracted program with a bundled lighting script.

```sh
RUSTUP_TOOLCHAIN=1.100.0 bash scripts/build-linux.sh
```

By default the archive and its individual `.sha256` file go to `dist/`. For a tagged release, the [publishing workflow](../.github/workflows/windows.yml) checks these digests and creates a single `SHA256SUMS.txt` covering all three Linux builds, the Windows packages and the SDKs.

## Optional desktop launcher

To add NGineHub to the current user’s application menu, run the following commands in the extracted directory. The [launcher](../packaging/linux/nginehub.desktop) runs `nginehub` by name, so your desktop session must include `$HOME/.local/bin` in its `PATH`. This step replaces any previous copy in those locations.

```sh
data="${XDG_DATA_HOME:-$HOME/.local/share}"
mkdir -p "$HOME/.local/bin"
ln -sfn "$PWD/nginehub" "$HOME/.local/bin/nginehub"
install -Dm644 nginehub.svg "$data/icons/hicolor/scalable/apps/nginehub.svg"
install -Dm644 nginehub.desktop "$data/applications/nginehub.desktop"
```

Keep the extracted directory in place. The symlink keeps the verified OpenRGB files next to the real executable. To upgrade, repeat the commands from the new extracted directory. For a source build, use `$PWD/target/debug/nginehub` for the symlink and the [icon](images/nginehub.svg) and [launcher](../packaging/linux/nginehub.desktop) from the repository.

## Devices and lighting

The [integration registry](../hub/src/registry.rs) includes fourteen panels in the Linux build.

| Panel IDs | Hardware families |
| --- | --- |
| `aim`, `coolermaster`, `dark`, `endorfy` | Lamzu, Pulsar, Endgame Gear, Glorious, VXE, Zaopin, Cooler Master, Dark Project, Endorfy, SPC Gear |
| `genesis`, `nubi`, `razer`, `via` | Genesis, Nubi, Razer, QMK, VIA, Vial |
| `asus`, `gainward`, `gigabyte`, `msi` | ASUS, ROG, TUF Gaming, Gainward, GIGABYTE, AORUS, MSI |
| `pads` | PlayStation, Nintendo Switch, Steam and other [game controllers](review-pads.md). Xbox controllers are listed without settings. |
| `rgbngine` | Additional lighting controllers discovered by OpenRGB when enabled in **Integrations** |

The hub reads USB, PCI and motherboard information from sysfs. It monitors changes to `/dev/hidraw*` and uses hidapi for device protocols. A device can appear in the list even when the current user lacks permission to open its HID interface. Run the app as your normal desktop user. The USB identifier includes the physical port so two devices reporting the same serial number remain distinct. Moving a device to a different port can change its settings association.

### HID permissions

If you see the device but cannot read or save its settings, check its permissions as your desktop user. The optional [70-nginehub.rules](../packaging/linux/70-nginehub.rules) file includes USB peripherals from the Linux catalogues and selected OpenRGB devices. It applies to `hidraw` nodes with specific vendor and product IDs. Some models also require a matching USB product name or serial marker. Gainward uses PCI, and keyboards running custom QMK, VIA or Vial firmware can choose their own IDs.

On a desktop using systemd-logind, the `uaccess` tag grants the active local user access to the matching interfaces. Other apps running as that user also gain access. Several brands share USB IDs. Review the list before installing or use the single-model option below. Keep the `70-` prefix so the tag exists when [systemd's 73-seat-late.rules](https://github.com/systemd/systemd/blob/main/rules.d/73-seat-late.rules.in) runs.

Run the commands below from the extracted release directory. For a source checkout, first change into `packaging/linux/`. Inspect the file and back up any existing local rules with the same filename before installing it with mode `0644`.

```sh
udevadm verify 70-nginehub.rules
sudo install -Dm0644 70-nginehub.rules /etc/udev/rules.d/70-nginehub.rules
sudo udevadm control --reload-rules
```

Reconnect the device and check the new node number. As your regular user, run `test -r /dev/hidrawN && test -w /dev/hidrawN && echo OK`, replacing `N` with that number. To undo the change, remove the file you installed or restore your previous version, reload the rules and reconnect.

**Single-model option.** Inspect the intended node with `udevadm info --attribute-walk --name=/dev/hidrawN`. Look for `idVendor` and `idProduct` on the same USB parent. An administrator can use this [udev rule](https://manpages.debian.org/trixie/udev/udev.7.en.html) in `/etc/udev/rules.d/70-nginehub-local.rules`. Replace the two placeholders with the four lowercase hexadecimal digits for your device. If its IDs are shared, add the product name condition from the catalogue.

```udev
SUBSYSTEM=="hidraw", KERNEL=="hidraw*", ATTRS{idVendor}=="vvvv", ATTRS{idProduct}=="pppp", TAG+="uaccess"
```

Reload the rules and reconnect as above. The build and dependency scripts leave device permissions unchanged.

### OpenRGB and effects

Enable [rgbNgine](rgb.md#rgbngine) in **Integrations** to discover additional OpenRGB controllers. Discovery depends on the interfaces your account can access. The bundled rules retain the AOC and ThingM grants. OpenRGB can discover other models without a change to NGineHub. For a missing HID device, check [HID permissions](#hid-permissions), reconnect it to the same USB port and refresh rgbNgine.

OpenRGB 1.1 generates its own rules. See `openrgb/Documentation/UdevRules.md` inside the bundled `OpenRGB-source.tar.gz` for the `--print-udev-rules` option. Use the output as a reference for the interface your device requires. Some upstream rules cover whole vendors or other buses. Prefer a single-device rule and ask your administrator about non-HID interfaces. NGineHub never installs these rules or grants access during discovery.

The release includes [OpenRGB 1.1 build 8e16de2](rgb.md#hub-managed-server) in the `OpenRGB/` directory beside `nginehub`. The hub verifies this copy and starts its own local server with a separate profile. Close any other OpenRGB instance and leave port 6742 free. The server requires libusb 1.0, EGL, GLX and OpenGL, included in the dependency list in [linux-deps.sh](../scripts/linux-deps.sh). FUSE and a system OpenRGB installation are unnecessary. Restricted access to procfs can prevent verification of the private connection.

[RGB Studio](rgb.md#rgb-studio) saves changes to profiles and layouts automatically. Leave shared RGB off to preview changes before sending them to the devices. The Linux editor supports time-based patterns, colors, file-backed images, animated GIFs and custom scripts. Effects requiring system audio, global keystrokes, live game inputs or live screen capture are unavailable. The editor warns when a script or an imported profile needs one of these sources. The local HTTP API and battery rules share the same app process. Desktop notifications use the session’s freedesktop notification service over D-Bus.

## USB recording

A [problem report](diagnostics.md) can include a recording of what a program says to a USB device. On Linux, NGineHub reads this from usbmon, a module of the standard kernel. It needs no Wireshark, tcpdump, libpcap or extra driver. The device keeps its HID driver and keeps working. You can record any program that talks to the device: OpenRGB, Solaar, ratbagd, a vendor app in Wine or NGineHub itself.

Live recording on Linux is experimental. It was tested on a real kernel with virtual devices, but not yet with a physical USB device or with the password window of a desktop.

### Install the helper

Only an administrator may read usbmon, because it shows the traffic of the whole USB bus, keyboards included. NGineHub never runs as root. A small helper does the reading and passes on only the device you selected. polkit asks for an administrator password before every recording.

The helper works only from a directory that a normal user cannot change, so it needs a one-time installation. You need `pkexec` (package `pkexec` on Debian, `polkit` on Fedora and Arch). Review the [policy file](../packaging/linux/io.github.matiserv.nginehub.usbmon.policy) and the [source](../core/usbmon), then run these commands from the extracted and verified release directory.

```sh
sudo install -o root -g root -m 0755 -d /usr/lib/nginehub
sudo install -o root -g root -m 0755 usb-capture/nginehub-usbmon /usr/lib/nginehub/nginehub-usbmon
sudo install -o root -g root -m 0644 usb-capture/io.github.matiserv.nginehub.usbmon.policy /usr/share/polkit-1/actions/io.github.matiserv.nginehub.usbmon.policy
```

Repeat them after updating NGineHub to get fixes of the helper. To remove it, run the following.

```sh
sudo rm /usr/lib/nginehub/nginehub-usbmon /usr/share/polkit-1/actions/io.github.matiserv.nginehub.usbmon.policy
sudo rmdir /usr/lib/nginehub
```

From a source checkout, build the helper with `cargo build --release --locked -p ngine-usbmon` and take it from `target/release/`. Systems with a read-only `/usr`, such as Fedora Silverblue or NixOS, need their own way to add the two files at these exact paths.

### What NGineHub tells you

| Situation | What happens |
| --- | --- |
| usbmon is loaded | After you press record, the system asks for a password |
| usbmon exists but is not loaded | The question also says that the module will be loaded. It is unloaded after the recording unless another program uses it |
| Your account can already read the device node | Recording starts at once, without the helper |
| Helper not installed | NGineHub shows the installation command |
| Helper or a directory above it can be changed by someone else | NGineHub refuses to run it and shows the installation command |
| No `pkexec` | NGineHub shows the command from [Without polkit](#without-polkit) |
| No window that could ask for the password | If `pkttyagent` is installed, use the command shown in the wizard and keep the terminal open while recording. Otherwise use a desktop polkit authentication agent or import an existing recording. |
| The kernel was updated and its old modules are gone | Restart the computer |
| Kernel without usbmon, container, Flatpak, WSL without USB | Recording is unavailable. You can still import a recording made elsewhere |

Nothing requires reconnecting the device or restarting a USB controller. If the device is unplugged, the recording ends. A device that later gets the same address is not recorded.

### Without polkit

An administrator can lend one bus to your account until the module is unloaded. Replace `N` with the bus number shown by `lsusb`.

```sh
sudo modprobe usbmon
sudo chown "$(id -un)" /dev/usbmonN
```

Until you take this back, every program of yours can read everything on that bus, including keyboards. Afterwards run `sudo modprobe -r usbmon`, or `sudo chown root /dev/usbmonN` if something else uses the module. Do not write a permanent udev rule for `/dev/usbmon*`.

### What is kept

NGineHub filters twice. The first filter runs before the data leaves the process that read it. Every event of the device keeps its time, address, status and length. The content stays only if a row below allows it.

| Data | Content is kept |
| --- | --- |
| Other devices, sound, video | Never, not even the event |
| Input from an interface with numbered reports | If the HID descriptor is complete and understood, the interface is not a boot keyboard or mouse, every input report has a number, all fields and collections with this number are on vendor pages (FF00 to FFFF), and the length matches |
| Input from an interface with one unnumbered report | As above, with no standard usage page in any input field |
| Reply to `GET_REPORT(Feature)` | If the request itself was seen and all fields of the report are on vendor pages |
| Reply to `GET_REPORT(Input)` | As for ordinary input of that interface |
| Device, configuration and report descriptors | Always, without text descriptors, which hold serial numbers |
| Output to HID and vendor interfaces | Always, except FIDO security keys |
| Anything else, such as storage | Never |

A vendor page is necessary but not sufficient. Some keyboards in software mode send key presses through the vendor channel. The second filter in NGineHub keeps input only if it looks like a reply to a request. Raw data stays in memory. It reaches the disk only if you [save the recording yourself](diagnostics.md#save-the-raw-recording).

The stream starts with the descriptors that the kernel has stored since the device was connected. Nothing is sent to the device to get them.

A virtual machine or a program that takes the interface away from the HID driver also hides its report descriptor. Start the recording first and give the device to the virtual machine afterwards. Otherwise replies are recorded only as lengths.

### Limits of the helper

- It accepts five arguments: `record` or `load`, the port, bus, address and model. It checks them against sysfs itself. It takes no paths, commands or options.
- It opens only `/dev/usbmonN` of that bus, never `usbmon0`, and writes only to the pipe it was given. It refuses a regular file as output.
- Before reading the first event it becomes the user 65534 with no groups, capabilities, new processes or files.
- If it loaded the module, a second process stays root only to wait and unload it. That process has no open files.
- It ends when NGineHub closes the pipe or dies, when the device disappears, after 15 minutes or after 512 MiB.

### Test it on a real kernel

The automatic tests need neither root nor a device. One ignored test runs the whole helper against the running kernel with virtual devices from `vhci-hcd`, without hardware. It checks the kernel interface, filter, dropped privileges, lost events, unplugging, address reuse, module loading and cleanup. It says nothing about a physical USB controller or the polkit window. Use a test machine, because the virtual keyboards also reach its console.

```sh
cargo test --locked -p ngine-usbmon --no-run
sudo modprobe vhci-hcd
sudo env NGINE_USBMON_HELPER="$PWD/target/debug/nginehub-usbmon" \
    target/debug/deps/end_to_end-HASH --ignored --nocapture --exact \
    the_whole_helper_on_a_real_kernel_with_virtual_devices
sudo modprobe -r vhci-hcd
```

Replace `HASH` with the name printed by the first command.

## Remaining platform work

Open **Macros**, choose a keyboard or mouse, edit a profile and use **Export** to save a JSON copy. You can import the file into NGineHub on Windows. Review the text and commands before sharing it. Macro playback and device bindings require Windows.

The dedicated SteelSeries, HyperX, Logitech, Corsair, Wooting, ROCCAT and network lighting integrations and the external device SDK are excluded from this build. A lighting controller detected by rgbNgine provides no brand-specific settings. Audio processing, ChatMix, wheel support, global shortcuts and macro playback, automatic installer updates and the Windows background engines remain outside the Linux build. The Windows hub also provides the NgineApp server, game SDK receiver, momentsNgine recorder and in-game overlay. These features are unavailable on Linux.

[core/platform](../core/platform/src/lib.rs) selects system services at compile time. It provides paths, the clock, startup, a single-instance mechanism and a capability list for the shared UI. The runtime keeps platform-specific USB enumeration, hotplug monitoring, preview memory and OpenRGB discovery beside their shared APIs. New integrations should use these APIs and keep device protocols independent of the OS.

| Data | Linux path |
| --- | --- |
| Settings, profiles and media | `$XDG_DATA_HOME/nginehub` or `~/.local/share/nginehub` |
| Session sockets, locks and preview memory | `$XDG_RUNTIME_DIR/nginehub` or `run` under the data directory, restricted to the current user |
| Optional login entry | `$XDG_CONFIG_HOME/autostart/nginehub.desktop` or `~/.config/autostart/nginehub.desktop` |

## Verification

The [Linux workflow](../.github/workflows/linux.yml) runs [the same checks](../scripts/test-linux.sh) inside Debian, Fedora and Arch containers. Tagged releases and manual runs also package each distribution separately. The checks verify the rules with `udevadm verify`, check the usbmon structures for other processors, build the hub and preview, run the Linux tests and validate the bundled scripts. The workflow also runs the [UI ownership check](../scripts/check_ui_architecture.py). If your system lacks `udevadm`, check the [Debian udev](https://packages.debian.org/trixie/amd64/udev/filelist), [Fedora systemd-udev](https://packages.fedoraproject.org/pkgs/systemd/systemd-udev/) or [Arch systemd](https://archlinux.org/packages/core/x86_64/systemd/files/) package.

After changing a USB catalogue, regenerate the file with `UPDATE_UDEV=1 cargo test --locked -p nginehub --test udev` and review the permission changes. To run the checks locally and open the optional preview, use the following commands.

```sh
RUSTUP_TOOLCHAIN=1.100.0 bash scripts/test-linux.sh
cargo +1.100.0 run --locked -p nginehub --example preview -- --rgb --desk-demo --en
cargo +1.100.0 run --locked -p nginehub --example preview -- --hotplug
```

In the hotplug preview, each refresh (F5) simulates connecting or disconnecting a keyboard. The RGB preview uses a temporary directory, a simulated keyboard, two mice and a headset. Open **2D layout** to position them independently. A preview image tests the interface only. It cannot verify access to a physical controller.

Local checks used Debian 13 on WSL2 with Rust 1.100.0. The debug hub, isolated preview and test suite built successfully. The shared RGB editor rendered in X11 under WSLg using Mesa software Vulkan. All six bundled effect scripts passed the command-line validator. Hardware-only tests were skipped. Fedora, Arch, native Wayland, physical hotplug, USB recording of a physical device, the polkit question, USB permissions, controller access, notifications, autostart and real RGB output still need validation.

### Shared receiver IDs

For `25a7:fa7b` and `25a7:fa7c` the optional rules require a product name
containing Lamzu, Pulsar, Zircon, Dark Project or ME4. A generic receiver
name alone does not grant access. Use an individual rule for an identified
unit. The driver still checks the protocol and paired device. Custom VIA
firmware and unlisted revisions can also need individual rules.
