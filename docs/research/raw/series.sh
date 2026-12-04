set -eu
raw=$(cd "$(dirname "$0")" && pwd)
cd "$1"
for mode in x11 x11-noglx pixman gles smallvil smallvil-gpu; do
    GLOBALS=1 python3 "$raw/bench.py" "$mode" 1 0 >"$mode.probe"
    python3 "$raw/bench.py" "$mode" 10 0 >"$mode.starts"
    python3 "$raw/bench.py" "$mode" 3 0 trace >"$mode.opens"
    python3 "$raw/bench.py" "$mode" 3 30 >"$mode.settled"
    PAINT=1 python3 "$raw/bench.py" "$mode" 3 10 >"$mode.paint"
done
