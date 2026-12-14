#!/usr/bin/env bash
# Forward the real compiler, recording actual compilation rather than version/print probes.
set -euo pipefail
crate=
previous=
compiling=true
for argument in "$@"; do
  if [[ $previous == --crate-name ]]; then crate=$argument; fi
  case $argument in -V|-vV|--version|--print|--print=*) compiling=false ;; esac
  previous=$argument
done
if [[ $compiling == true && -n $crate ]]; then
  printf '%s\n' "$crate" >> "$LAUNCHER_TEST_RUSTC_LOG"
fi
exec "$LAUNCHER_TEST_RUSTC" "$@"
