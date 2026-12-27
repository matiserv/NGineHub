#!/usr/bin/env bash
# Build the portable Linux archive in the distribution that will run it.
set -euo pipefail
cd "$(dirname "$0")/.."
if ! python3 -I -c 'import tomllib' 2>/dev/null; then
    echo "Python 3.11+ with tomllib is required. See docs/linux.md." >&2
    exit 1
fi
out=${1:-dist}
mkdir -p "$out"
out=$(realpath "$out")
. /etc/os-release
case "$ID" in
    debian) [[ $VERSION_ID == 13 ]] || { echo "Expected Debian 13" >&2; exit 1; }; distro=debian13 ;;
    fedora|arch) distro=$ID ;;
    *) echo "Unsupported build distribution: $ID" >&2; exit 1 ;;
esac
[[ $(uname -m) == x86_64 ]] || { echo "Expected Linux x86_64" >&2; exit 1; }
version=$(python3 -I -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["version"])')
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 1
if [[ -n ${RELEASE_TAG:-} && $RELEASE_TAG != "v$version" ]]; then
    echo "Expected tag v$version, got $RELEASE_TAG" >&2
    exit 1
fi

# Keep the release build within the memory budget of a hosted Linux runner.
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
cargo build --release --locked -p nginehub --bin nginehub
cargo build --release --locked -p ngine-usbmon --bin nginehub-usbmon
bin=${CARGO_TARGET_DIR:-target}/release/nginehub
udevadm verify packaging/linux/70-nginehub.rules

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
name="NGineHub-$version-linux-$distro-x64"
dir="$work/$name"
mkdir -p "$dir"
install -m755 "$bin" "$dir/nginehub"
# The USB recording helper stays inert here. It works only after an administrator
# installs it as described in docs/linux.md.
mkdir "$dir/usb-capture"
install -m755 "$bin-usbmon" "$dir/usb-capture/nginehub-usbmon"
install -m644 packaging/linux/io.github.matiserv.nginehub.usbmon.policy "$dir/usb-capture/"
python3 -IB scripts/openrgb.py linux "$dir"
install -m644 LICENSE docs/images/nginehub.svg packaging/linux/{70-nginehub.rules,nginehub.desktop,README.txt} "$dir/"
python3 -IB scripts/notices.py --linux --out "$dir/THIRD-PARTY-NOTICES.txt"
test -s "$dir/THIRD-PARTY-NOTICES.txt"
archive="NGineHub-linux-$distro-x64.tar.gz"
tar --owner=0 --group=0 --numeric-owner -czf "$out/$archive" -C "$work" "$name"

# Exercise the extracted executable without a display or real devices.
mkdir "$work/test"
tar -xzf "$out/$archive" -C "$work/test"
NGINE_TEST_OPENRGB_DIR="$work/test/$name" cargo test --locked -p ngine-core --lib \
    openrgb::managed::tests::real_server_without_hardware -- --ignored --exact
"$work/test/$name/nginehub" --check-effect sdk/rgb-effect/examples/fireworks.txt
# Without pkexec the helper must refuse with its own exit code and write nothing.
refused=0
"$work/test/$name/usb-capture/nginehub-usbmon" record 1-1 1 1 0000:0000:0000 >"$work/none" 2>/dev/null || refused=$?
[[ $refused == 10 && ! -s "$work/none" ]] || { echo "The USB helper did not refuse to start" >&2; exit 1; }
(cd "$out" && sha256sum "$archive" > "$archive.sha256" && sha256sum -c "$archive.sha256")
