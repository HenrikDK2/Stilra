#!/usr/bin/env bash
# Keep all compiler queries identical while changing the effective compilation configuration.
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
  exec "$LAUNCHER_TEST_RUSTC" "$@" --cfg launcher_compiler_changed
fi
exec "$LAUNCHER_TEST_RUSTC" "$@"
