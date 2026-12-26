#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

udevadm verify packaging/linux/70-nginehub.rules

# The remaining workspace members require Windows drivers or SDKs.
packages=(nginehub ngine-platform ngine-ui ngine-core ngine-i18n
    asus gainward gigabyte razer nubi dark genesis via endorfy coolermaster msi aim)
args=()
for package in "${packages[@]}"; do args+=(-p "$package"); done
cargo build --locked -p nginehub --bins --example preview
cargo test --locked "${args[@]}"
for script in sdk/rgb-effect/examples/*.txt; do
    "${CARGO_TARGET_DIR:-target}/debug/nginehub" --check-effect "$script"
done
