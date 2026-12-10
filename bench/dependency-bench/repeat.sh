#!/bin/sh
# Re-run selected cases REPEATS times, own and lib interleaved, to expose machine noise.
# Usage: repeat.sh OUT "bin:case bin:case ..." ; starts Xvfb :97 for the x11 bins.
root=$(cd "$(dirname "$0")/../.." && pwd)
bin=${CARGO_TARGET_DIR:-$root/.target/dep-bench/cargo}/release
export BENCH_DATA=${BENCH_DATA:-$root/.target/dep-bench/data} BENCH_X_DISPLAY=97
out=$1
: > "$out"
Xvfb :97 -ac -nolisten tcp -screen 0 640x480x24 >/dev/null 2>&1 &
xpid=$!
sleep 3
i=0
while [ $i -lt ${REPEATS:-3} ]; do
  for pair in $2; do
    b=${pair%%:*}
    c=${pair#*:}
    BENCH_CASE=$c timeout 200 "$bin/$b" 2>/dev/null | grep ' runs=' | sed "s/^/$b\t/; s/ runs=11 / /; s/min_ms=[0-9.]* max_ms=[0-9.]* //" >> "$out"
  done
  i=$((i + 1))
done
kill $xpid
