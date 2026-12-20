#!/usr/bin/env bash
# Warm both launchers after building two checkouts with formerly colliding names.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export XDG_CACHE_HOME=$tmp/cache
long=$(printf "%0220d" 0)
for name in wm-a wm_a "$long"; do
  root=$tmp/$name
  mkdir -p "$root"/tools/{common/src,launcher/src,scripts/dev/lib}
  cp tools/scripts/dev/lib/launcher "$root"/tools/scripts/dev/lib/
  cp tools/scripts/dev/run "$root"/tools/scripts/dev/
  touch "$root"/tools/{common/src/sha256,scripts/dev/lib/run_digest}.rs
  printf 'fn main(){println!("%s");}\n' "$name" >"$root/tools/launcher/src/main.rs"
  cp "$root/tools/launcher/src/main.rs" "$root/tools/scripts/dev/lib/run.rs"
done
for name in wm-a wm_a wm-a wm_a "$long"; do
  root=$tmp/$name
  [[ $("$root/tools/scripts/dev/lib/launcher" "$root" test) == "$name" ]]
  [[ $("$root/tools/scripts/dev/run") == "$name" ]]
done
