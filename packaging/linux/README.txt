NGineHub for Linux x86-64 (experimental)

Extract the complete archive. Run ./nginehub as your normal desktop user
from this directory. The program needs Wayland or X11, a working Vulkan
driver, fonts and the system libraries listed in the Linux guide.

The executable, menu launcher and icon can also be installed for your user.
Make sure $HOME/.local/bin is on the desktop session's PATH.

    data="${XDG_DATA_HOME:-$HOME/.local/share}"
    install -Dm755 nginehub "$HOME/.local/bin/nginehub"
    install -Dm644 nginehub.svg "$data/icons/hicolor/scalable/apps/nginehub.svg"
    install -Dm644 nginehub.desktop "$data/applications/nginehub.desktop"

If your user cannot access a supported USB peripheral, review the optional
70-nginehub.rules file. On a systemd-logind desktop it grants access to
matching hidraw devices to the active local user. Back up any existing
rule with the same name before installing this one.

    udevadm verify 70-nginehub.rules
    sudo install -Dm644 70-nginehub.rules /etc/udev/rules.d/70-nginehub.rules
    sudo udevadm control --reload-rules

Reconnect the device. Never run the graphical application as root.
Some integrations, including OpenRGB, need additional setup.
See https://github.com/matiserv/NGineHub/blob/main/docs/linux.md for
dependencies, the list of panels, limitations and a single-device rule.

Source and license information
https://github.com/matiserv/NGineHub/releases
See LICENSE and THIRD-PARTY-NOTICES.txt in this directory.
