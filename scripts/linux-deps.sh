#!/usr/bin/env bash
# Print the native build dependencies. Installation is always explicit.
set -euo pipefail

case "${1:---print}" in
    --print|--install|--ci) mode=${1:---print} ;;
    *) echo "Usage: bash scripts/linux-deps.sh [--print [debian|fedora|arch] | --install | --ci]" >&2; exit 2 ;;
esac
. /etc/os-release
distro=$ID
if [[ $mode == --print && $# == 2 ]]; then distro=$2; fi

case "$distro" in
    debian)
        packages=(build-essential pkg-config libfontconfig-dev libfreetype-dev libxkbcommon-dev
            libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev libvulkan1
            fonts-dejavu-core xkb-data libusb-1.0-0 libegl1 libglx0 libopengl0 libharfbuzz0b)
        ;;
    fedora)
        packages=(gcc gcc-c++ make pkgconf-pkg-config fontconfig-devel freetype-devel
            libxkbcommon-devel libxkbcommon-x11-devel wayland-devel libX11-devel
            libxcb-devel vulkan-loader dejavu-sans-fonts xkeyboard-config libusb1
            libglvnd-egl libglvnd-glx libglvnd-opengl harfbuzz)
        ;;
    arch)
        packages=(base-devel pkgconf fontconfig freetype2 libxkbcommon libxkbcommon-x11
            wayland libx11 libxcb vulkan-icd-loader ttf-dejavu xkeyboard-config libusb libglvnd harfbuzz)
        ;;
    *) echo "Unknown distribution: $distro. See docs/linux.md." >&2; exit 2 ;;
esac

if [[ $mode == --print ]]; then
    echo "${packages[*]}"
    exit 0
fi
if (( EUID != 0 )); then
    echo "Install the packages as root. Build and run NGineHub as your desktop user." >&2
    exit 1
fi

options=()
if [[ $mode == --ci ]]; then
    packages+=(ca-certificates git tar gzip)
    case "$distro" in
        debian) packages+=(udev python3) ;;
        fedora) packages+=(systemd-udev python3) ;;
        arch) packages+=(systemd python) ;;
    esac
    if ! command -v curl >/dev/null; then packages+=(curl); fi
    if [[ $distro == arch ]]; then options+=(--noconfirm); else options+=(-y); fi
fi
case "$distro" in
    debian)
        apt-get update
        apt-get install "${options[@]}" --no-install-recommends "${packages[@]}"
        ;;
    fedora) dnf install "${options[@]}" "${packages[@]}" ;;
    arch)
        # A fresh CI container needs the current repository database. On a
        # user's machine leave the full system upgrade to the administrator.
        if [[ $mode == --ci ]]; then pacman -Syu --noconfirm; fi
        pacman -S --needed "${options[@]}" "${packages[@]}"
        ;;
esac
