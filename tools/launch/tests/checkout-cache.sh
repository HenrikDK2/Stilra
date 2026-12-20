#!/usr/bin/env bash
# Warm both launchers after building two checkouts with formerly colliding names.
set -euo pipefail
tmp=$(mktemp -d /tmp/stilra-XXXXXXXX)
trap 'rm -rf "$tmp"' EXIT
export XDG_CACHE_HOME=$tmp/cache
prefix=$(cd -P "$tmp" && pwd)/
prefix=${prefix//_/_u}
prefix=${prefix//\//_s}
printf -v long '%0*d' "$((240 - ${#prefix}))" 0
(( ${#prefix} + ${#long} == 240 ))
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

hash=$(printf '%s' "$(cd -P "$tmp/$long" && pwd)" | sha256sum)
hash=${hash%% *}
[[ -f $XDG_CACHE_HOME/stilra-launcher/stamp-v2-$hash ]]
[[ -x $XDG_CACHE_HOME/stilra-run/run-v2-$hash ]]
