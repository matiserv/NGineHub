#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

udevadm verify packaging/linux/70-nginehub.rules

# The USB recording helper must keep the kernel's structure layout on every
# processor. Other targets are only checked, and only if rustup has them.
if command -v rustup >/dev/null; then
    for target in $(rustup target list --installed); do
        [[ $target == *-linux-* ]] || continue
        cargo check --locked --target "$target" -p ngine-usbmon --lib --bins
    done
fi

# The remaining workspace members require Windows drivers or SDKs.
packages=(nginehub ngine-platform ngine-ui ngine-core ngine-i18n ngine-usbmon
    asus gainward gigabyte razer nubi dark genesis via endorfy coolermaster msi aim rgbngine)
args=()
for package in "${packages[@]}"; do args+=(-p "$package"); done
cargo build --locked -p nginehub --bins --example preview
cargo test --locked "${args[@]}"
for script in sdk/rgb-effect/examples/*.txt; do
    "${CARGO_TARGET_DIR:-target}/debug/nginehub" --check-effect "$script"
done
