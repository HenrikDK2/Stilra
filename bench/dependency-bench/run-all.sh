#!/bin/sh
# Every case of every bench bin in its own process (clean peak RSS), 11 runs each.
# Usage: run-all.sh OUT [cpu-list]   cpu-list: empty = all 4 cpus, "0" = pinned to one cpu.
# Needs: gen-inputs.sh done, `cargo build --release --features <all> --bins` done, Xvfb for x11.
cd "$(dirname "$0")"
root=$(cd ../.. && pwd)
out=${1:-$root/.target/dep-bench/results.txt}
cpus=${2:-}
bin=${CARGO_TARGET_DIR:-$root/.target/dep-bench/cargo}/release
export BENCH_DATA=${BENCH_DATA:-$root/.target/dep-bench/data}
export BENCH_X_DISPLAY=97
pin=""
[ -n "$cpus" ] && pin="taskset -c $cpus"
: > "$out"
Xvfb :97 -ac -nolisten tcp -screen 0 640x480x24 >/dev/null 2>&1 &
xpid=$!
sleep 3
for b in image-own png-lib jpeg-zune jpeg-decoder gif-lib webp-lib svg-own svg-lib font-own font-lib font-fontations \
  keymap-own keymap-lib dbus-own dbus-lib x11-own x11-lib; do
  [ -x "$bin/$b" ] || continue
  BENCH_RUNS=1 BENCH_CASE=${BENCH_FILTER:-} $pin timeout 300 "$bin/$b" 2>/dev/null | grep ' runs=' | sed 's/ runs=.*//' | sed 's/^lib //; s/^own //' > "$out.cases"
  # x11 connect case is excluded: Xvfb resets rapid reconnects.
  grep -v 'x11-connect' "$out.cases" > "$out.cases2"
  while IFS= read -r name; do
    case_name=$(printf '%s' "$name" | sed 's/^[a-z0-9.+-]* \([a-z0-9]\)/\1/')
    line=$(BENCH_CASE="$case_name" $pin timeout 600 "$bin/$b" 2>/dev/null | grep ' runs=' | head -1)
    printf '%s\t%s\n' "$b" "$line" >> "$out"
  done < "$out.cases2"
done
kill $xpid 2>/dev/null
cat "$out"
