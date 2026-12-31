NGineHub for Linux x86-64 (experimental)

Extract the complete archive. Run ./nginehub as your normal desktop user
from this directory. The program needs Wayland or X11, a working Vulkan
driver, fonts and the system libraries listed in the Linux guide.

The executable, menu launcher and icon can also be installed for your user.
Make sure $HOME/.local/bin is on the desktop session's PATH.

    data="${XDG_DATA_HOME:-$HOME/.local/share}"
    mkdir -p "$HOME/.local/bin"
    ln -sfn "$PWD/nginehub" "$HOME/.local/bin/nginehub"
    install -Dm644 nginehub.svg "$data/icons/hicolor/scalable/apps/nginehub.svg"
    install -Dm644 nginehub.desktop "$data/applications/nginehub.desktop"

If your user cannot access a supported USB peripheral, review the optional
70-nginehub.rules file. On a systemd-logind desktop it grants access to
matching hidraw devices to the active local user. Back up any existing
rule with the same name before installing this one.

    udevadm verify 70-nginehub.rules
    sudo install -Dm644 70-nginehub.rules /etc/udev/rules.d/70-nginehub.rules
    sudo udevadm control --reload-rules

Reconnect the device. Enable rgbNgine in Integrations to discover more lighting
controllers with OpenRGB. Discovery uses existing device permissions. The
bundled rules cover only selected hidraw devices. For other models, see the
single-device example in the Linux guide and openrgb/Documentation/UdevRules.md
in OpenRGB-source.tar.gz. Review any extra permissions before granting access.

To record what a program says to a USB device for a problem report, install the
optional helper from usb-capture/. Verify the archive and review both files
first. The system asks for an administrator password before every recording.

    sudo install -o root -g root -m 0755 -d /usr/lib/nginehub
    sudo install -o root -g root -m 0755 usb-capture/nginehub-usbmon \
        /usr/lib/nginehub/nginehub-usbmon
    sudo install -o root -g root -m 0644 \
        usb-capture/io.github.matiserv.nginehub.usbmon.policy \
        /usr/share/polkit-1/actions/io.github.matiserv.nginehub.usbmon.policy

To remove it, delete these two files and /usr/lib/nginehub.

Never run the graphical application as root.
Keep this directory in place. NGineHub verifies OpenRGB 1.1 in the adjacent
OpenRGB/ directory. Close other OpenRGB processes and leave port 6742 free.
The private server uses libusb 1.0, EGL, GLX and OpenGL. See the Linux guide.
See https://github.com/matiserv/NGineHub/blob/main/docs/linux.md for
dependencies, the list of panels, limitations and a single-device rule.

Source and license information
https://github.com/matiserv/NGineHub/releases
See LICENSE and THIRD-PARTY-NOTICES.txt in this directory.
