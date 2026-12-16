#!/usr/bin/env bash
# Check the native cache boundary without APT downloads or a real toolchain.
set -euo pipefail
repo=$(cd "$(dirname "$0")/../../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
mkdir -p tools/scripts/dev nix .cargo
cp "$repo"/tools/scripts/dev/{cloud-env,mold-linker} tools/scripts/dev/
cp "$repo"/nix/rust-toolchain.toml nix/
touch Cargo.lock .cargo/config.toml
cat >tools/scripts/dev/cloud-packages <<'SH'
#!/bin/sh
[ "$*" = "native --check" ] || touch unexpected-download
exit 1
SH
chmod +x tools/scripts/dev/cloud-packages
export STILRA_CLOUD_CACHE="$tmp/cache with spaces" STILRA_CLOUD_TOOLS="$tmp/tools"
unset CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR CARGO_BUILD_BUILD_DIR WM_COLD_TARGET
build_dir() (
    source tools/scripts/dev/cloud-env
    printf '%s' "${CARGO_BUILD_BUILD_DIR:-}"
)
first=$(build_dir)
[[ $first = "$STILRA_CLOUD_CACHE"/build-* ]]
touch source.rs
[[ $(build_dir) = "$first" ]]
echo changed >>Cargo.lock
[[ $(build_dir) != "$first" ]]
[[ $(CARGO_TARGET_DIR=private build_dir) = '' ]]
[[ $(WM_COLD_TARGET=1 build_dir) = '' ]]
[[ $(CARGO_BUILD_BUILD_DIR=custom build_dir) = custom ]]
[[ ! -e unexpected-download ]]
