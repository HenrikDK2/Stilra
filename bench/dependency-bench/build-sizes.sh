#!/bin/sh
# Clean release build time (wall s) and stripped binary size per bench bin, own vs library.
# Usage: build-sizes.sh OUT_TSV. Fresh target dir per bin, registry cache warm (offline).
cd "$(dirname "$0")"
out=${1:-../../.target/dep-bench/build-sizes.tsv}
scratch=${BENCH_SCRATCH:-/tmp/dep-bench-build}
: > "$out"
build() { # bin features
  rm -rf "$scratch"
  start=$(date +%s.%N)
  CARGO_TARGET_DIR=$scratch cargo build --release --offline --features "$2" --bin "$1" >/dev/null 2>&1
  end=$(date +%s.%N)
  size=$(stat -c %s "$scratch/release/$1" 2>/dev/null || echo 0)
  printf '%s\t%.1f\t%s\n' "$1" "$(echo "$end - $start" | bc)" "$size" >> "$out"
}
build empty ""
build image-own own-image
build png-lib lib-png
build jpeg-zune lib-jpeg-zune
build jpeg-decoder lib-jpeg-decoder
build gif-lib lib-gif
build webp-lib lib-webp
build svg-own own-svg
build svg-lib lib-svg
build font-own own-font
build font-lib lib-font
build keymap-own own-keymap
build keymap-lib lib-keymap
build dbus-own own-dbus
build dbus-lib lib-dbus
build x11-own own-x11
build x11-lib lib-x11
rm -rf "$scratch"
cat "$out"
